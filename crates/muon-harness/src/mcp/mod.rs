//! MCP client: tools from the MCP servers that extensions declare, and that
//! the user approved in a project's `.mcp.json`. One client per (project,
//! server), started when a thread in that project first needs it, stopped
//! after a while without use and on exit.
//!
//! Tools are named `mcp__<server>__<tool>`. Only a server's `read_only_tools`
//! run without asking; MCP's own annotations aren't trusted.
//!
//! Users and agents add servers through `add.rs`: into the project's
//! `.mcp.json`, or for all projects into the `user.mcp` extension. Secret
//! values stay in `config.json` (`secrets.rs`).

pub mod add;
mod client;
#[cfg(any(test, feature = "testing"))]
pub mod fixture;
pub mod project_file;
pub mod secrets;
mod server;
#[cfg(test)]
mod tests;
mod tool;

pub use project_file::{McpServerDecl, ServerDecision};

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use futures::future::join_all;
use tokio::sync::mpsc;

use self::server::Server;
use crate::protocol::McpTransport;
use crate::tools::Tool;

/// Per call, unless a server sets `timeoutSeconds`.
pub const DEFAULT_TIMEOUT: Duration = Duration::from_secs(120);
pub const MAX_TIMEOUT: Duration = Duration::from_secs(600);
/// A client unused for this long is stopped; the next call starts it again.
const IDLE_TIMEOUT: Duration = Duration::from_secs(10 * 60);

/// One server to run, with variables already substituted.
#[derive(Debug, Clone, PartialEq)]
pub struct ServerSpec {
    /// The server key, unique within a project after clash renames.
    pub name: String,
    pub origin: ServerOrigin,
    pub transport: ServerTransport,
    /// Tools that only read, from the manifest the user consented to.
    pub read_only_tools: Vec<String>,
    pub timeout: Duration,
}

impl ServerSpec {
    /// What the user consents to: the full command line, or the URL.
    pub fn target(&self) -> String {
        match &self.transport {
            ServerTransport::Stdio { command, args, .. } => std::iter::once(command)
                .chain(args)
                .cloned()
                .collect::<Vec<_>>()
                .join(" "),
            ServerTransport::Http { url, .. } => url.clone(),
        }
    }

    pub fn transport_kind(&self) -> McpTransport {
        match self.transport {
            ServerTransport::Stdio { .. } => McpTransport::Stdio,
            ServerTransport::Http { .. } => McpTransport::Http,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ServerOrigin {
    /// The extension id.
    Extension(String),
    /// The project's `.mcp.json`, approved per server.
    ProjectFile,
}

/// Claude Code's `.mcp.json` shapes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ServerTransport {
    Stdio {
        command: String,
        args: Vec<String>,
        env: BTreeMap<String, String>,
        /// Binaries that must be on PATH, e.g. `uvx`.
        requires: Vec<String>,
    },
    /// Streamable HTTP.
    Http {
        url: String,
        headers: BTreeMap<String, String>,
    },
}

/// News for the engine, which tells the UI.
#[derive(Debug, Clone, PartialEq)]
pub enum ServerEvent {
    /// A server of `project` started, stopped or failed.
    StatusChanged { project: PathBuf },
    /// A server failed to start or stopped unexpectedly.
    Problem {
        project: PathBuf,
        server: String,
        origin: ServerOrigin,
        message: String,
    },
}

/// Where a server is in its life, for the UI.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ServerState {
    Stopped,
    Running {
        tools: Vec<String>,
    },
    /// Gave up after too many crashes, or couldn't start. `stderr` is the
    /// end of what the server printed.
    Failed {
        message: String,
        stderr: String,
    },
}

/// Runs MCP clients and hands their tools to new threads.
pub struct McpManager {
    servers: Mutex<HashMap<(PathBuf, String), Arc<Server>>>,
    events: mpsc::UnboundedSender<ServerEvent>,
}

impl McpManager {
    pub fn new(events: mpsc::UnboundedSender<ServerEvent>) -> Self {
        Self {
            servers: Mutex::new(HashMap::new()),
            events,
        }
    }

    /// The tools `servers` offer to a thread starting in `project`, starting
    /// any client that isn't running. Threads keep this list for their whole
    /// life so tool definitions stay byte-stable. A server that fails is left
    /// out and reported as a [`ServerEvent::Problem`].
    ///
    /// `servers` is the project's whole current list (see [`Self::set_servers`]).
    pub async fn tools(&self, project: &Path, servers: &[ServerSpec]) -> Vec<Arc<dyn Tool>> {
        self.set_servers(project, servers);
        let servers: Vec<Arc<Server>> = {
            let mut known = self.servers.lock().expect("servers lock");
            servers
                .iter()
                .map(|spec| {
                    let key = (project.to_path_buf(), spec.name.clone());
                    known
                        .entry(key)
                        .or_insert_with(|| Server::new(project, spec.clone(), self.events.clone()))
                        .clone()
                })
                .collect()
        };
        let lists = join_all(servers.iter().map(|server| server.tools())).await;
        let mut tools: Vec<Arc<dyn Tool>> = Vec::new();
        for (server, list) in servers.iter().zip(lists) {
            for tool in list.unwrap_or_default() {
                let tool = tool::McpTool::new(server.clone(), tool);
                // Sanitizing can make two names equal; the first one wins.
                if tools.iter().all(|t| t.name() != tool.name()) {
                    tools.push(Arc::new(tool));
                }
            }
        }
        tools
    }

    /// The state of each of `project`'s servers that has been used.
    pub fn states(&self, project: &Path) -> HashMap<String, ServerState> {
        let servers = self.servers.lock().expect("servers lock");
        servers
            .iter()
            .filter(|((path, _), _)| path == project)
            .map(|((_, name), server)| (name.clone(), server.state()))
            .collect()
    }

    /// Make `servers` the project's list: clients of servers no longer in
    /// it, or whose spec changed (an extension was disabled, an approval
    /// withdrawn), stop for good. Threads holding their tools are told so.
    pub fn set_servers(&self, project: &Path, servers: &[ServerSpec]) {
        let mut retired = Vec::new();
        self.servers
            .lock()
            .expect("servers lock")
            .retain(|(path, name), server| {
                let keep =
                    path != project || servers.iter().any(|s| &s.name == name && *s == server.spec);
                if !keep {
                    retired.push(server.clone());
                }
                keep
            });
        for server in retired {
            server.retire();
        }
    }

    /// Stop clients nobody used for [`IDLE_TIMEOUT`]. They start again on
    /// the next call. The engine calls this now and then.
    pub fn stop_idle(&self) {
        let servers = self.servers.lock().expect("servers lock");
        for server in servers.values() {
            server.stop_if_idle(IDLE_TIMEOUT);
        }
    }

    /// Stop every client, on exit.
    pub fn shutdown(&self) {
        let servers = std::mem::take(&mut *self.servers.lock().expect("servers lock"));
        for server in servers.into_values() {
            server.retire();
        }
    }
}

/// `mcp__<server>__<tool>`, with anything outside `[a-zA-Z0-9_-]` replaced by
/// `_` and cut to the 64 characters tool names may have.
pub fn tool_name(server: &str, tool: &str) -> String {
    format!("mcp__{server}__{tool}")
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' {
                c
            } else {
                '_'
            }
        })
        .take(64)
        .collect()
}
