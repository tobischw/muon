//! The agent's side: `remember` saves or updates one entry, `forget`
//! removes one. Private memory just changes. Shared memory is a file in the
//! user's checkout that teammates see, so changing it asks first in every
//! permission mode, until the user always allows it for the project.

use std::sync::Arc;

use serde::Deserialize;
use serde_json::{Value, json};
use tokio_util::sync::CancellationToken;

use super::{Change, Edit};
use crate::engine::Inner;
use crate::engine::agent::Agent;
use crate::engine::runner::{PendingCall, decide};
use crate::hooks::Hooks;
use crate::memory::{self, SHARED_FILE};
use crate::permissions;
use crate::protocol::{AgentEvent, AgentKind, HookDecision, MemoryScope};
use crate::tools::{self, CallView, ToolOutput};

const REMEMBER: &str = "remember";
const FORGET: &str = "forget";

const PRIVATE_IN_SHARED: &str = "This project is shared, so its agents work for several people \
     and keep nobody's private memory. Save facts the whole team should know to shared memory; \
     leave personal preferences out.";

/// Agents that work for the user get memory tools; context agents and
/// scouts run unattended and read-only.
pub(crate) fn offered(agent: &Agent) -> bool {
    matches!(
        agent.info.kind,
        AgentKind::Thread | AgentKind::Fork | AgentKind::Subagent
    ) && !agent.own_tools_only
}

pub(crate) fn is_tool(name: &str) -> bool {
    name == REMEMBER || name == FORGET
}

pub(crate) fn definitions() -> [Value; 2] {
    let scope = json!({
        "type": "string",
        "enum": ["shared", "private"],
        "description": "\"shared\": a fact about the project the whole team should know, saved in MEMORY.md in the project's checkout (the user approves). \"private\": this user's own preference, kept outside the repository. If unclear, private."
    });
    [
        tools::definition(
            REMEMBER,
            "Keep one short fact or preference for every future agent in this project. Use it \
             when the user asks you to remember something, or states a lasting preference or \
             project fact (\"we deploy with fly\", \"I prefer small commits\"); not for details \
             of the current task. Team facts go to shared memory, personal preferences to \
             private; if unclear, private. To change an entry, pass its current text as \
             `replaces` instead of adding a near-duplicate; current entries are listed in your \
             instructions under project memory. Never put secrets (keys, tokens, passwords) in \
             memory. Don't edit MEMORY.md, CLAUDE.md or AGENTS.md to remember things.",
            json!({
                "type": "object",
                "properties": {
                    "text": {"type": "string", "description": "The entry: one plain sentence, e.g. \"We deploy with fly\""},
                    "scope": scope,
                    "replaces": {"type": "string", "description": "The exact text of an existing entry this updates"}
                },
                "required": ["text", "scope"]
            }),
        ),
        tools::definition(
            FORGET,
            "Remove one project memory entry, when the user asks you to forget it or it's no \
             longer true. Pass its exact text as listed in your instructions.",
            json!({
                "type": "object",
                "properties": {
                    "text": {"type": "string", "description": "The entry's exact text"},
                    "scope": scope
                },
                "required": ["text", "scope"]
            }),
        ),
    ]
}

#[derive(Deserialize)]
struct Input {
    text: String,
    scope: MemoryScope,
    replaces: Option<String>,
}

pub(crate) async fn run(
    inner: &Arc<Inner>,
    agent: &Arc<Agent>,
    hooks: &Hooks,
    call: &PendingCall,
    hook_decision: Option<HookDecision>,
    cancel: &CancellationToken,
) -> ToolOutput {
    let input: Input = match tools::parse_input(call.input.clone()) {
        Ok(input) => input,
        Err(error) => return error,
    };
    let change = if call.name == REMEMBER {
        match memory::clean_entry(&input.text) {
            Ok(text) => Change::Save {
                text,
                replaces: input.replaces.filter(|r| !r.trim().is_empty()),
            },
            Err(message) => return ToolOutput::error(message),
        }
    } else {
        Change::Remove { text: input.text }
    };
    // Several people's turns share a shared project's agents: one person's
    // preference would be taken as everyone's, and the entries would reach them.
    if input.scope == MemoryScope::Private && inner.shared_project(&agent.info.project_id).is_some()
    {
        return ToolOutput::error(PRIVATE_IN_SHARED);
    }
    let project = match inner.project(&agent.info.project_id) {
        Ok(project) => project,
        Err(e) => return ToolOutput::error(e.to_string()),
    };
    // Nothing to ask about when it would change nothing or can't be made.
    match inner.try_memory_change(&project, input.scope, &change) {
        Ok(true) => {}
        Ok(false) => return ToolOutput::ok("That's already in memory.", "unchanged"),
        Err(message) => return ToolOutput::error(message),
    }
    if input.scope == MemoryScope::Shared {
        let policy = permissions::shared_memory_policy(&inner.store.rules(&project.id));
        let view = view(&change);
        if let Err(denied) = decide(
            inner,
            agent,
            hooks,
            call,
            policy,
            hook_decision,
            &view,
            cancel,
        )
        .await
        {
            return ToolOutput::error(denied);
        }
    }
    match inner.change_memory(&project, input.scope, &change, Some(&agent.info.id)) {
        Ok(Some(edit)) => {
            let output = ToolOutput::ok(result(&edit), "saved");
            let Edit {
                scope,
                text,
                previous,
            } = edit;
            let event = AgentEvent::MemoryChanged {
                scope,
                text,
                previous,
            };
            agent.emit(&inner.emitter, event);
            output
        }
        Ok(None) => ToolOutput::ok("That's already in memory.", "unchanged"),
        Err(message) => ToolOutput::error(message),
    }
}

/// What the permission prompt shows.
fn view(change: &Change) -> CallView {
    let (title, text) = match change {
        Change::Save { text, .. } => (format!("Remember in {SHARED_FILE}"), text),
        Change::Remove { text } => (format!("Forget from {SHARED_FILE}"), text),
    };
    CallView {
        title,
        detail: Some(text.clone()),
    }
}

/// What the agent is told.
fn result(edit: &Edit) -> String {
    let place = match edit.scope {
        MemoryScope::Shared => format!("shared memory ({SHARED_FILE} in the project's checkout)"),
        MemoryScope::Private => "private memory".to_owned(),
    };
    match (&edit.text, &edit.previous) {
        (Some(_), Some(_)) => format!("Updated in {place}. Other threads hear about it."),
        (Some(_), None) => format!("Saved to {place}. Other threads hear about it."),
        _ => format!("Removed from {place}. Other threads hear about it."),
    }
}
