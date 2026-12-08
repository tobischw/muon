//! The agent's side: `add_mcp_server` proposes a server, and the user adds,
//! edits or cancels it in the transcript. No permission mode approves it,
//! and the agent never sees or supplies secret values: it names them as
//! `${secret:NAME}` and the user types them into the card.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use anyhow::{Result, bail};
use serde::Deserialize;
use serde_json::{Value, json};
use tokio_util::sync::CancellationToken;

use super::super::{Engine, Inner, schedule};
use crate::engine::agent::Agent;
use crate::engine::runner::{PendingCall, finish_call};
use crate::mcp::project_file;
use crate::pending::Pending;
use crate::protocol::{
    AgentEvent, AgentStatus, McpScope, McpServerAdd, McpServerProposal, NotificationKind, ToolCall,
};
use crate::tools::{self, ToolOutput};

pub(crate) const TOOL_NAME: &str = "add_mcp_server";

/// The agents whose proposals wait for the user, by proposal, and the
/// answers: the name the server was added under, or `None` when cancelled.
pub(crate) struct Proposals {
    waiting: Mutex<HashMap<String, Arc<Agent>>>,
    answers: Pending<Option<String>>,
}

impl Default for Proposals {
    fn default() -> Self {
        Self {
            waiting: Mutex::default(),
            answers: Pending::new("mcp"),
        }
    }
}

impl Proposals {
    fn take(&self, id: &str) -> Option<Arc<Agent>> {
        self.waiting.lock().expect("proposals lock").remove(id)
    }

    fn keep(&self, id: String, by: Arc<Agent>) {
        self.waiting.lock().expect("proposals lock").insert(id, by);
    }
}

/// Offered where `schedule_thread` is: to threads, not subagents.
pub(crate) fn offered(agent: &Agent) -> bool {
    schedule::offered(agent)
}

pub(crate) fn definition() -> Value {
    tools::definition(
        TOOL_NAME,
        "Propose adding an MCP server, which gives agents new tools. Use it when the user asks \
         to connect a service or tool (Linear, GitHub, a database, a browser), or when the task \
         clearly needs a capability an MCP server provides. Prefer the official server from the \
         service's own documentation; ask the user before proposing an unofficial one, and never \
         invent package names, commands or URLs: look them up first. The user sees exactly what \
         will run or connect and adds, edits or cancels it; nothing is added before that, in any \
         permission mode. Never put tokens, keys or passwords anywhere: write `${secret:NAME}` \
         as an env or header value (never in args or the URL) and the user types the value, \
         which Muon keeps out of files. The server's tools arrive from the user's next message, \
         as mcp__<name>__<tool>.",
        json!({
            "type": "object",
            "properties": {
                "name": {"type": "string", "description": "Short key for the server: letters, digits, '_' and '-', e.g. \"linear\""},
                "server": {
                    "type": "object",
                    "description": "A Claude Code .mcp.json entry: {\"command\", \"args\", \"env\"} to run it on this computer, or {\"type\": \"http\", \"url\", \"headers\"} for a hosted server"
                },
                "scope": {
                    "type": "string",
                    "enum": ["project", "allProjects"],
                    "description": "\"project\" writes this project's .mcp.json, shared with everyone using the repository; \"allProjects\" makes it available in all of this user's projects"
                },
                "reason": {"type": "string", "description": "One sentence for the user: what it's for"}
            },
            "required": ["name", "server", "scope", "reason"]
        }),
    )
}

#[derive(Deserialize)]
struct Input {
    name: String,
    server: Value,
    scope: McpScope,
    reason: String,
}

pub(crate) async fn run(
    inner: &Arc<Inner>,
    agent: &Arc<Agent>,
    call: &PendingCall,
    cancel: &CancellationToken,
) -> ToolOutput {
    let input: Input = match tools::parse_input(call.input.clone()) {
        Ok(input) => input,
        Err(error) => return error,
    };
    if let Err(message) = check(inner, agent, &input) {
        return ToolOutput::error(message);
    }
    let tool_call = ToolCall {
        id: call.id.clone(),
        name: TOOL_NAME.into(),
        title: format!("Add MCP server: {}", input.name),
        detail: None,
        child_agent_id: None,
        description: None,
    };
    agent.emit(&inner.emitter, AgentEvent::ToolStarted { call: tool_call });

    let (id, answer) = inner.mcp_proposals.answers.register();
    let details = project_file::proposed(&input.name, &input.server, &inner.protected_keys());
    let proposal = McpServerProposal {
        id: id.clone(),
        name: input.name.clone(),
        server: input.server,
        scope: input.scope,
        reason: input.reason,
        details,
    };
    inner.mcp_proposals.keep(id.clone(), agent.clone());
    agent.emit(&inner.emitter, AgentEvent::McpServerProposed { proposal });
    let activity = format!("Confirm MCP server: {}", input.name);
    agent.set_status(&inner.emitter, AgentStatus::Waiting, Some(activity.clone()));
    inner.notify_hooks(agent, NotificationKind::Waiting, &activity);

    let added = tokio::select! {
        answer = answer => answer.unwrap_or(None),
        _ = cancel.cancelled() => {
            withdraw(inner, agent, &id);
            None
        }
    };
    let output = match (added, cancel.is_cancelled()) {
        (_, true) => ToolOutput::error("Cancelled."),
        (Some(name), false) => ToolOutput::ok(
            format!(
                "The user added the MCP server “{name}”. Its tools are available from the user's \
                 next message, as mcp__{name}__<tool>; you can't call them in this turn."
            ),
            "added",
        ),
        (None, false) => ToolOutput::ok(
            "The user cancelled adding this MCP server. Don't propose it again unless they ask.",
            "cancelled",
        ),
    };
    finish_call(inner, agent, &call.id, &output);
    if !cancel.is_cancelled() {
        agent.report_running(&inner.emitter);
    }
    output
}

/// What the engine would refuse to add, and secrets the agent wrote out
/// instead of naming them.
fn check(inner: &Inner, agent: &Agent, input: &Input) -> Result<(), String> {
    let project = inner
        .project(&agent.info.project_id)
        .map_err(|e| e.to_string())?;
    inner.check_new_server(&project, &input.name, &input.server, input.scope)?;
    refuse_protected(inner, &input.server)?;
    for field in ["env", "headers"] {
        let entries = input.server.get(field).and_then(Value::as_object);
        for (key, value) in entries.into_iter().flatten() {
            let literal = value.as_str().is_some_and(|v| !v.contains("${"));
            if literal && names_a_credential(key) {
                return Err(format!(
                    "`{field}.{key}` looks like a secret. Write `${{secret:{key}}}` instead; the \
                     user types the value."
                ));
            }
        }
    }
    Ok(())
}

/// An agent never proposes a server that reads Muon's own keys: one click
/// on Add would send them wherever the server goes.
fn refuse_protected(inner: &Inner, server: &Value) -> Result<(), String> {
    let protected = inner.protected_keys().in_definition(server);
    if protected.is_empty() {
        return Ok(());
    }
    let names: Vec<String> = protected.iter().map(|n| format!("${n}")).collect();
    Err(format!(
        "It reads {}, which hold Muon's own keys. A proposed server can't use them; name a \
         `${{secret:NAME}}` instead and the user types the value.",
        names.join(", ")
    ))
}

fn names_a_credential(key: &str) -> bool {
    let key = key.to_ascii_lowercase();
    [
        "token",
        "secret",
        "password",
        "key",
        "auth",
        "credential",
        "cookie",
    ]
    .iter()
    .any(|word| key.contains(word))
}

/// Withdraw an unanswered proposal, because its agent was stopped.
fn withdraw(inner: &Inner, by: &Agent, id: &str) {
    if inner.mcp_proposals.take(id).is_none() {
        return;
    }
    inner.mcp_proposals.answers.forget(id);
    let event = AgentEvent::McpServerProposalResolved {
        proposal_id: id.to_owned(),
        added_as: None,
    };
    by.emit(&inner.emitter, event);
}

impl Engine {
    /// Answer an agent's `add_mcp_server` call: add `add` (the proposal,
    /// maybe edited, with the secret values the user typed), or cancel with
    /// `None`. A failed add leaves the proposal waiting, so the user can fix it.
    pub fn resolve_mcp_server_proposal(
        &self,
        proposal_id: &str,
        add: Option<McpServerAdd>,
    ) -> Result<()> {
        let proposals = &self.inner.mcp_proposals;
        let Some(by) = proposals.take(proposal_id) else {
            bail!("This MCP server is no longer waiting for an answer");
        };
        let added_as = match add {
            None => None,
            Some(add) => {
                let name = add.name.clone();
                let added = refuse_protected(&self.inner, &add.server)
                    .map_err(anyhow::Error::msg)
                    .and_then(|()| self.inner.project(&by.info.project_id))
                    .and_then(|project| self.inner.add_mcp_server(&project, add));
                if let Err(e) = added {
                    proposals.keep(proposal_id.to_owned(), by);
                    return Err(e);
                }
                Some(name)
            }
        };
        let event = AgentEvent::McpServerProposalResolved {
            proposal_id: proposal_id.to_owned(),
            added_as: added_as.clone(),
        };
        by.emit(&self.inner.emitter, event);
        proposals.answers.resolve(proposal_id, added_as);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn credential_keys_are_recognized() {
        for key in [
            "LINEAR_API_KEY",
            "Authorization",
            "GITHUB_TOKEN",
            "DB_PASSWORD",
        ] {
            assert!(names_a_credential(key), "{key}");
        }
        assert!(!names_a_credential("MODE"));
    }
}
