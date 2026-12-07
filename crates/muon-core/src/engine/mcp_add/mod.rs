//! Adding MCP servers, from Settings or an agent's `add_mcp_server` that the
//! user confirmed. A server goes into the project's `.mcp.json` (written
//! there by the user, so it counts as approved) or, for all projects, into
//! `user.mcp`, the extension Muon keeps for them. Secret values go to
//! `config.json`, under the server they belong to (`mcp::secrets`).
//!
//! New tools change a thread's tool list, which re-sends its whole prompt
//! uncached, so running threads get them at the start of their next turn
//! rather than mid-turn.

mod tool;

pub(crate) use tool::{Proposals, TOOL_NAME, definition, offered, run};

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Arc;

use anyhow::{Result, anyhow, bail};
use serde_json::Value;

use super::{Engine, Inner};
use crate::extensions::install::{self, package_dir};
use crate::extensions::manifest::{self, FILE_NAME};
use crate::extensions::{Installed, USER_MCP, capabilities, is_server_name, user_mcp};
use crate::mcp::{add, project_file, secrets};
use crate::protocol::{EngineEvent, ExtensionSource, McpScope, McpServerAdd, Project, now_ms};

impl Engine {
    /// Add an MCP server to `project_id`'s `.mcp.json`, or to every project.
    /// Running threads get its tools from their next turn.
    pub fn add_mcp_server(&self, project_id: &str, add: McpServerAdd) -> Result<()> {
        let project = self.inner.project(project_id)?;
        self.inner.add_mcp_server(&project, add)
    }

    /// The user-scope `mcpServers` of Claude Code's `~/.claude.json`, as
    /// written, for "Import from Claude Code". The file is only read.
    pub fn claude_code_mcp_servers(&self) -> Result<Option<Value>> {
        let Some(home) = dirs::home_dir() else {
            return Ok(None);
        };
        match std::fs::read_to_string(home.join(".claude.json")) {
            Ok(text) => Ok(claude_code_servers(&text)),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(anyhow!("Can't read ~/.claude.json: {e}")),
        }
    }
}

impl Inner {
    pub(super) fn add_mcp_server(self: &Arc<Self>, project: &Project, add: McpServerAdd) -> Result<()> {
        let McpServerAdd {
            name,
            server,
            scope,
            secrets: values,
        } = add;
        self.check_new_server(project, &name, &server, scope)
            .map_err(anyhow::Error::msg)?;
        let values = needed_secrets(&server, values)?;
        let owner = match scope {
            McpScope::Project => secrets::project_owner(&project.id, &name),
            McpScope::AllProjects => secrets::all_projects_owner(&name),
        };
        // Saved first, so the server finds them when it starts.
        self.save_secrets(&owner, Some(values))?;
        let written = match scope {
            McpScope::Project => add::add_to_project_file(Path::new(&project.path), &name, &server)
                // Written by the user, so they've approved this exact definition.
                .and_then(|()| self.decide_project_server(project, &name, true)),
            McpScope::AllProjects => self.add_to_user_extension(&name, &server),
        };
        if let Err(e) = written {
            self.save_secrets(&owner, None)?;
            return Err(e);
        }
        self.after_adding(project, scope);
        Ok(())
    }

    /// Why `name` and `server` can't be added, if they can't: an invalid
    /// name or definition, or a name already in use where it would go.
    pub(super) fn check_new_server(
        &self,
        project: &Project,
        name: &str,
        server: &Value,
        scope: McpScope,
    ) -> Result<(), String> {
        if !is_server_name(name) {
            return Err(format!(
                "“{name}” can't name an MCP server: use letters, digits, '_' and '-', at most 32."
            ));
        }
        if !server.is_object() {
            return Err("The server must be a JSON object, as in .mcp.json.".into());
        }
        project_file::check(name, server)?;
        // A server for every project would take Muon's keys into all of them.
        let protected = self.protected_keys().in_definition(server);
        if scope == McpScope::AllProjects && !protected.is_empty() {
            return Err(format!(
                "It reads {}, one of Muon's own keys, which servers for all projects can't use. \
                 Save the value as a secret instead, or add it to one project.",
                protected.join(", ")
            ));
        }
        let mut taken: Vec<String> = self
            .extension_mcp_servers(project)
            .into_iter()
            .map(|s| s.name)
            .collect();
        taken.extend(project_file::names(Path::new(&project.path)));
        if scope == McpScope::AllProjects {
            taken.extend(user_mcp::server_names(self.user_mcp_manifest().as_ref()));
        }
        if taken.iter().any(|t| t == name) {
            return Err(format!(
                "There's already an MCP server called “{name}” in {}. Pick another name.",
                project.name
            ));
        }
        Ok(())
    }

    /// Replace the secrets saved for `owner`; `None` (or none at all) removes them.
    fn save_secrets(&self, owner: &str, values: Option<BTreeMap<String, String>>) -> Result<()> {
        self.store.update_config(|config| {
            config.mcp_secrets.remove(owner);
            if let Some(values) = values.filter(|v| !v.is_empty()) {
                config.mcp_secrets.insert(owner.to_owned(), values);
            }
        })
    }

    /// `user.mcp` was deleted: its servers' secrets go with it.
    pub(super) fn forget_secrets_of_all_projects_servers(&self) -> Result<()> {
        let prefix = secrets::all_projects_owner("");
        self.store.update_config(|config| {
            config
                .mcp_secrets
                .retain(|owner, _| !owner.starts_with(&prefix));
        })
    }

    /// Write `user.mcp` again with the server added, turn it on, and record
    /// the user's consent to the server.
    fn add_to_user_extension(self: &Arc<Self>, name: &str, server: &Value) -> Result<()> {
        let previous = self.extensions().state().installed.get(USER_MCP).cloned();
        if previous
            .as_ref()
            .is_some_and(|p| p.source != ExtensionSource::Managed)
        {
            bail!("An installed extension uses the id {USER_MCP}, which Muon keeps for your MCP servers. Uninstall it first.");
        }
        let decl = project_file::to_decl(server).map_err(anyhow::Error::msg)?;
        let manifest = user_mcp::with_server(self.user_mcp_manifest().as_ref(), name, &decl)?;
        let report = install::install_managed(
            &self.store.extensions_dir(),
            &manifest,
            crate::preferences::is_core_key,
        )?;
        // Muon wrote every server in it, each one when the user added it.
        let granted = manifest::parse(&manifest.to_string()).map_err(anyhow::Error::msg)?;
        let granted = capabilities::capabilities(&granted, &[])
            .into_iter()
            .map(|c| c.id)
            .collect();
        self.update_state(|state| {
            state.installed.insert(
                USER_MCP.to_owned(),
                Installed {
                    version: report.version.clone(),
                    enabled: true,
                    installed_at: previous.as_ref().map_or_else(now_ms, |p| p.installed_at),
                    source: ExtensionSource::Managed,
                    granted,
                },
            );
            Ok(())
        })?;
        self.reload_extensions();
        Ok(())
    }

    /// `user.mcp`'s manifest as written, if it's installed.
    fn user_mcp_manifest(&self) -> Option<Value> {
        let registry = self.extensions();
        let installed = registry.state().installed.get(USER_MCP)?;
        let dir = package_dir(&self.store.extensions_dir(), USER_MCP, &installed.version);
        let text = std::fs::read_to_string(dir.join(FILE_NAME)).ok()?;
        serde_json::from_str(&text).ok()
    }

    /// Threads that could use the server get its tools at their next turn,
    /// and the settings list refreshes.
    fn after_adding(&self, project: &Project, scope: McpScope) {
        let covers = |project_id: &str| scope == McpScope::AllProjects || project_id == project.id;
        let agents: Vec<_> = self.agents.lock().expect("agents lock").values().cloned().collect();
        for agent in agents.iter().filter(|a| covers(&a.info.project_id)) {
            agent.tools.reload_mcp_tools_next_turn();
        }
        let projects = self.projects.lock().expect("projects lock").clone();
        for changed in projects.into_iter().filter(|p| covers(&p.id)) {
            self.emitter.engine_event(EngineEvent::McpServersChanged {
                project_id: changed.id,
            });
        }
    }
}

/// The values of the secrets `server` names, each required.
fn needed_secrets(
    server: &Value,
    mut values: BTreeMap<String, String>,
) -> Result<BTreeMap<String, String>> {
    let mut needed = BTreeMap::new();
    for name in secrets::in_definition(server) {
        match values.remove(&name).filter(|v| !v.trim().is_empty()) {
            Some(value) => needed.insert(name, value),
            None => bail!("Enter a value for the secret {name}"),
        };
    }
    Ok(needed)
}

/// `mcpServers` from the text of `~/.claude.json`, if it has any.
fn claude_code_servers(text: &str) -> Option<Value> {
    let root: Value = serde_json::from_str(text).ok()?;
    root.get("mcpServers")
        .filter(|servers| servers.as_object().is_some_and(|s| !s.is_empty()))
        .cloned()
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn only_user_scope_servers_are_read_from_claude_code() {
        let text = json!({
            "projects": { "/repo": { "mcpServers": { "local": { "command": "x" } } } },
            "mcpServers": { "fetch": { "command": "uvx", "args": ["mcp-server-fetch"] } },
        })
        .to_string();
        let servers = claude_code_servers(&text).unwrap();
        assert_eq!(servers.as_object().unwrap().len(), 1);
        assert!(claude_code_servers(r#"{ "mcpServers": {} }"#).is_none());
        assert!(claude_code_servers("not json").is_none());
    }

    #[test]
    fn every_named_secret_needs_a_value() {
        let server = json!({ "url": "https://x.dev", "headers": { "Authorization": "Bearer ${secret:T}" } });
        let given = BTreeMap::from([
            ("T".to_owned(), "tok".to_owned()),
            ("UNUSED".to_owned(), "x".to_owned()),
        ]);
        let needed = needed_secrets(&server, given).unwrap();
        assert_eq!(needed, BTreeMap::from([("T".to_owned(), "tok".to_owned())]));
        let missing = needed_secrets(&server, BTreeMap::new()).unwrap_err();
        assert!(missing.to_string().contains("secret T"));
    }
}
