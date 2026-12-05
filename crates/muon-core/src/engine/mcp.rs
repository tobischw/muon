//! The engine's side of MCP: which servers a project runs, giving agents
//! their tools, approving a project's own servers, and telling the UI when
//! servers start, stop or fail.

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use anyhow::{Result, anyhow};
use tokio::sync::mpsc;

use super::agent::Agent;
use super::{Engine, Inner};
use crate::mcp::project_file::{self, Approval, ProjectSecrets, ProjectServer, ProtectedKeys};
use crate::mcp::{ServerEvent, ServerOrigin, ServerSpec, ServerState};
use crate::protocol::{
    AgentEvent, AgentKind, AgentStatus, EngineEvent, McpServerState, McpServerStatus, Project,
};

/// How often idle MCP servers are looked for.
const IDLE_CHECK: Duration = Duration::from_secs(60);

/// Forward the MCP manager's news to the UI and stop idle servers, for as
/// long as the engine lives.
pub(super) fn start(inner: &Arc<Inner>, mut events: mpsc::UnboundedReceiver<ServerEvent>) {
    let weak = Arc::downgrade(inner);
    tokio::spawn(async move {
        while let Some(event) = events.recv().await {
            let Some(inner) = weak.upgrade() else { break };
            inner.on_mcp_event(event);
        }
    });
    let weak = Arc::downgrade(inner);
    tokio::spawn(async move {
        let mut ticks = tokio::time::interval(IDLE_CHECK);
        loop {
            ticks.tick().await;
            let Some(inner) = weak.upgrade() else { break };
            inner.mcp.stop_idle();
        }
    });
}

impl Inner {
    /// Give `agent` its MCP tools before its first step, starting the
    /// project's servers if they aren't running. Loaded again only at the
    /// start of a turn (`turn_start`) after a server was added, since a
    /// changed tool list re-sends the whole prompt uncached.
    pub(super) async fn load_mcp_tools(&self, agent: &Agent, turn_start: bool) {
        if !agent.tools.wants_mcp_tools(turn_start) {
            return;
        }
        let Ok(project) = self.project(&agent.info.project_id) else {
            agent.tools.set_mcp_tools(Vec::new());
            return;
        };
        // Muon's uv (or another managed runtime) is set up on first need,
        // then the list is read again to use it. A server whose runtime
        // couldn't be set up is left out.
        // Servers the model makes unneeded (it reads pages itself) are left
        // out before their runtime is set up.
        let covered = self.servers_covered_natively(agent, &project);
        let (servers, _) = self.mcp_servers_of(&project);
        let servers: Vec<ServerSpec> = servers
            .into_iter()
            .filter(|s| !covered.contains(&s.name))
            .collect();
        let without = self.set_up_server_runtimes(agent, &servers).await;
        let (servers, pending) = self.mcp_servers_of(&project);
        let servers: Vec<ServerSpec> = servers
            .into_iter()
            .filter(|s| !without.contains(&s.name) && !covered.contains(&s.name))
            .collect();
        if !pending.is_empty() && matches!(agent.info.kind, AgentKind::Thread | AgentKind::Fork) {
            let message = format!(
                "This project's .mcp.json has MCP servers waiting for your approval: {}. \
                 Threads started after you approve them get their tools.",
                pending.join(", ")
            );
            agent.emit(&self.emitter, AgentEvent::ApprovalsPending { message });
        }
        if !servers.is_empty() {
            let activity = Some("Starting MCP servers".to_owned());
            agent.set_status(&self.emitter, AgentStatus::Thinking, activity);
        }
        let tools = self.mcp.tools(Path::new(&project.path), &servers).await;
        agent.tools.set_mcp_tools(tools);
    }

    /// Stop servers that the extensions and approvals now in effect no longer
    /// include. Called whenever the registry is replaced.
    pub(super) fn refresh_mcp_servers(&self) {
        let projects = self.projects.lock().expect("projects lock").clone();
        for project in projects {
            let (servers, _) = self.mcp_servers_of(&project);
            self.mcp.set_servers(Path::new(&project.path), &servers);
        }
    }

    /// The servers `project`'s threads get: the active extensions' first, then
    /// the approved ones from the project's files. Also returns the names of
    /// project servers still waiting for approval.
    pub(super) fn mcp_servers_of(&self, project: &Project) -> (Vec<ServerSpec>, Vec<String>) {
        let mut servers = self.extension_mcp_servers(project);
        let mut pending = Vec::new();
        for (key, server) in self.project_servers(project, &servers) {
            match (server.approval, server.spec) {
                (Approval::Approved, Ok(spec)) => servers.push(ServerSpec { name: key, ..spec }),
                (Approval::Pending, _) => pending.push(server.name),
                (Approval::Approved | Approval::Denied, _) => {}
            }
        }
        let servers = servers
            .into_iter()
            .map(|spec| self.with_managed_runtimes(spec))
            .collect();
        (servers, pending)
    }

    /// The servers in the project's own files, each with the name it runs
    /// under (`project_<name>` when an extension's server has its name) and
    /// the user's decision about it.
    pub(super) fn project_servers(
        &self,
        project: &Project,
        extension_servers: &[ServerSpec],
    ) -> Vec<(String, ProjectServer)> {
        let decisions = self.store.rules(&project.id).project_servers;
        let secrets = self.project_secrets(&project.id);
        project_file::read(
            Path::new(&project.path),
            &decisions,
            &self.protected_keys(),
            &secrets,
        )
            .into_iter()
            .map(|server| {
                let key = if extension_servers.iter().any(|s| s.name == server.name) {
                    format!("project_{}", server.name)
                } else {
                    server.name.clone()
                };
                (key, server)
            })
            .collect()
    }

    /// Muon's own credentials, which a project server gets only when the
    /// user approved that exact reference: every provider's key variable,
    /// and the keys and MCP secrets saved in `config.json` by value.
    pub(super) fn protected_keys(&self) -> ProtectedKeys {
        let key_envs = self
            .providers()
            .summaries()
            .into_iter()
            .filter_map(|p| p.key_env);
        let config = self.store.config();
        let secrets = config.mcp_secrets.into_values().flat_map(BTreeMap::into_values);
        ProtectedKeys::new(key_envs, config.api_keys.into_values().chain(secrets))
    }

    /// The secrets saved for the servers in `project_id`'s `.mcp.json`.
    pub(super) fn project_secrets(&self, project_id: &str) -> ProjectSecrets {
        self.store
            .config()
            .mcp_secrets
            .into_iter()
            .filter_map(|(owner, values)| {
                let (project, server) = owner.split_once('/')?;
                (project == project_id).then(|| (server.to_owned(), values))
            })
            .collect()
    }

    pub(super) fn extension_mcp_servers(&self, project: &Project) -> Vec<ServerSpec> {
        let servers = self
            .extensions()
            .effective(Some(&project.id))
            .mcp_servers()
            .to_vec();
        // Tests never reach the network: bundled servers (Web research runs
        // `uvx mcp-server-fetch`) don't start in them.
        #[cfg(test)]
        let servers: Vec<ServerSpec> = servers
            .into_iter()
            .filter(
                |s| !matches!(&s.origin, ServerOrigin::Extension(id) if id.starts_with("muon.")),
            )
            .collect();
        servers
    }

    fn on_mcp_event(&self, event: ServerEvent) {
        let project = match &event {
            ServerEvent::StatusChanged { project } => project,
            ServerEvent::Problem {
                project,
                server,
                origin,
                message,
            } => {
                // A project server's failure shows in its status; an
                // extension's is also one of the extension's problems.
                if let ServerOrigin::Extension(id) = origin {
                    self.record_extension_problem(id, &format!("mcpServers.{server}"), message);
                }
                project
            }
        };
        let projects = self.projects.lock().expect("projects lock").clone();
        for changed in projects.iter().filter(|p| Path::new(&p.path) == project) {
            let project_id = changed.id.clone();
            self.emitter
                .engine_event(EngineEvent::McpServersChanged { project_id });
        }
    }
}

impl Engine {
    /// Every MCP server `project_id`'s threads get or could get, with its state.
    pub fn mcp_servers(&self, project_id: &str) -> Result<Vec<McpServerStatus>> {
        let inner = &self.inner;
        let project = inner.project(project_id)?;
        let path = Path::new(&project.path);
        let states = inner.mcp.states(path);
        let running = |name: &str| match states.get(name) {
            Some(state) => to_wire(state),
            None => McpServerState::Stopped,
        };
        let extension_servers = inner.extension_mcp_servers(&project);
        let mut list: Vec<McpServerStatus> = extension_servers
            .iter()
            .map(|spec| extension_status(spec, running(&spec.name)))
            .collect();
        for (key, server) in inner.project_servers(&project, &extension_servers) {
            let state = match (server.approval, &server.spec) {
                (Approval::Pending, _) => McpServerState::NeedsApproval,
                (Approval::Denied, _) => McpServerState::Denied,
                (Approval::Approved, Err(message)) => McpServerState::Invalid {
                    message: message.clone(),
                },
                (Approval::Approved, Ok(_)) => running(&key),
            };
            list.push(project_status(&server, key, state));
        }
        Ok(list)
    }

    /// Approve or deny a server from the project's `.mcp.json`. A denied
    /// server stops; an approved one starts for threads started from now on.
    pub fn set_mcp_server_approval(
        &self,
        project_id: &str,
        name: &str,
        approved: bool,
    ) -> Result<()> {
        let project = self.inner.project(project_id)?;
        self.inner.decide_project_server(&project, name, approved)
    }
}

impl Inner {
    /// Record the user's decision about the server `name` in the project's
    /// files, as defined now, and start or stop it to match.
    pub(super) fn decide_project_server(
        &self,
        project: &Project,
        name: &str,
        approved: bool,
    ) -> Result<()> {
        let decisions = self.store.rules(&project.id).project_servers;
        let server = project_file::read(
            Path::new(&project.path),
            &decisions,
            &self.protected_keys(),
            &self.project_secrets(&project.id),
        )
        .into_iter()
        .find(|s| s.name == name)
        .ok_or_else(|| anyhow!("This project's .mcp.json has no server called {name}"))?;
        self.store.update_rules(&project.id, |rules| {
            project_file::decide(&mut rules.project_servers, &server, approved);
            true
        })?;
        let (servers, _) = self.mcp_servers_of(project);
        self.mcp.set_servers(Path::new(&project.path), &servers);
        let project_id = project.id.clone();
        self.emitter
            .engine_event(EngineEvent::McpServersChanged { project_id });
        Ok(())
    }
}

fn extension_status(spec: &ServerSpec, state: McpServerState) -> McpServerStatus {
    McpServerStatus {
        name: spec.name.clone(),
        extension_id: match &spec.origin {
            ServerOrigin::Extension(id) => Some(id.clone()),
            ServerOrigin::ProjectFile => None,
        },
        transport: spec.transport_kind(),
        target: spec.target(),
        details: Vec::new(),
        state,
    }
}

/// A project server's status, showing its definition as written, so
/// variables like `${env:TOKEN}` stay unexpanded.
fn project_status(server: &ProjectServer, key: String, state: McpServerState) -> McpServerStatus {
    McpServerStatus {
        name: key,
        extension_id: None,
        transport: server.transport_kind(),
        target: server.target(),
        details: server.details(),
        state,
    }
}

fn to_wire(state: &ServerState) -> McpServerState {
    match state {
        ServerState::Stopped => McpServerState::Stopped,
        ServerState::Running { tools } => McpServerState::Running {
            tools: tools.clone(),
        },
        ServerState::Failed { message, stderr } => McpServerState::Failed {
            message: message.clone(),
            stderr: stderr.clone(),
        },
    }
}
