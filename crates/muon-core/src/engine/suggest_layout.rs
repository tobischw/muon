//! The `suggest_layout` tool: an agent suggests a dock layout that suits the
//! work, as a contributed profile or a spec of its own. It only suggests: the
//! suggestion is a persisted `LayoutSuggested` event the UI offers, and the
//! call returns at once. The user applies it, or not.

use serde::Deserialize;
use serde_json::{Value, json};

use super::Inner;
use super::agent::Agent;
use super::runner::{PendingCall, finish_call};
use crate::layout;
use crate::preferences::{Prefs, keys};
use crate::protocol::{
    AgentEvent, AgentKind, LayoutProfileContribution, LayoutSpec, LayoutSuggestion, ToolCall,
};
use crate::tools::{self, ToolOutput};

pub(crate) const TOOL_NAME: &str = "suggest_layout";

/// The longest reason kept, in characters.
const MAX_REASON_CHARS: usize = 160;
pub(super) const MAX_TITLE_CHARS: usize = 40;

/// Offered to threads, and to a context agent building a project's document
/// (not to one updating it), while the setting is on.
pub(crate) fn offered(agent: &Agent, prefs: &Prefs) -> bool {
    if !prefs.bool(keys::LAYOUT_SUGGESTIONS) || agent.own_tools_only {
        return false;
    }
    match agent.info.kind {
        AgentKind::Thread | AgentKind::Fork => agent.inbox().is_some(),
        AgentKind::Context => !agent.info.updates_context,
        AgentKind::Subagent => false,
    }
}

pub(crate) fn definition(inner: &Inner, agent: &Agent) -> Value {
    let profiles = profiles(inner, agent);
    let listed = profiles
        .iter()
        .map(|p| {
            format!(
                "{} ({}): {}",
                layout::short_id(&profiles, p),
                p.title,
                p.description
            )
        })
        .collect::<Vec<_>>()
        .join("; ");
    let when = if agent.info.kind == AgentKind::Context {
        "While building project context, suggest at most one profile, and only when the stack \
         clearly matches it (a Vite site, a Godot game)."
    } else {
        "Suggest one when the work clearly calls for it: you started a dev server (a browser \
         beside the thread), a game or another loop that keeps running (a terminal), or a \
         review (the changes beside the thread)."
    };
    let description = format!(
        "Suggest a panel layout for the user's workspace. {when} The user sees a small \
         suggestion and applies it or not; nothing changes until then, and the call returns at \
         once. Suggest each kind of change at most once; a repeated suggestion only nags. Name a profile, \
         or give your own spec: {{\"sidebar\": [refs], \"main\": node}}, where a node is \
         {{\"panels\": [refs], \"size\"?: fraction}} or {{\"split\": \"row\"|\"column\", \
         \"children\": [nodes], \"size\"?: fraction}}. Refs: \"thread\" (the thread in focus; \
         each further \"thread\" is another thread), \"changes\", \"fileTree\", \"search\", \
         \"artifacts\", \"processes\", \"project\", \"terminal\", {{\"browser\": url}}. Threads \
         always stay in the sidebar. Profiles: {}.",
        if listed.is_empty() { "none" } else { &listed }
    );
    tools::definition(
        TOOL_NAME,
        &description,
        json!({
            "type": "object",
            "properties": {
                "profile": {"type": "string", "description": "A profile's id"},
                "spec": {"type": "object", "description": "Your own layout, when no profile fits"},
                "title": {"type": "string", "description": "A short name for your own spec, e.g. \"Browser and logs\""},
                "reason": {"type": "string", "description": "Why it suits the work, in one short sentence"}
            },
            "required": ["reason"]
        }),
    )
}

#[derive(Deserialize)]
struct SuggestInput {
    profile: Option<String>,
    spec: Option<Value>,
    title: Option<String>,
    reason: String,
}

pub(crate) fn run(inner: &Inner, agent: &Agent, call: &PendingCall) -> ToolOutput {
    let input: SuggestInput = match tools::parse_input(call.input.clone()) {
        Ok(input) => input,
        Err(error) => return error,
    };
    let reason = tidy(&input.reason, MAX_REASON_CHARS);
    if reason.is_empty() {
        return ToolOutput::error("Say in one short sentence why the layout suits the work.");
    }
    let suggestion = match (&input.profile, input.spec) {
        (Some(name), None) => {
            let profiles = profiles(inner, agent);
            match layout::find_profile(&profiles, name) {
                Ok(profile) => LayoutSuggestion {
                    id: call.id.clone(),
                    profile: Some(profile.id.clone()),
                    spec: None,
                    title: profile.title.clone(),
                    reason,
                },
                Err(message) => return ToolOutput::error(message),
            }
        }
        (None, Some(raw)) => match own_spec(raw) {
            Ok(spec) => LayoutSuggestion {
                id: call.id.clone(),
                profile: None,
                spec: Some(spec),
                title: input
                    .title
                    .as_deref()
                    .map(|t| tidy(t, MAX_TITLE_CHARS))
                    .filter(|t| !t.is_empty())
                    .unwrap_or_else(|| "Suggested layout".into()),
                reason,
            },
            Err(message) => return ToolOutput::error(message),
        },
        _ => return ToolOutput::error("Give either a profile or a spec."),
    };
    if already_suggested(inner, agent, &suggestion) {
        return ToolOutput::error(
            "This layout was already suggested in this project. Don't suggest it again.",
        );
    }

    let tool_call = ToolCall {
        id: call.id.clone(),
        name: TOOL_NAME.into(),
        title: format!("Suggested a layout: {}", suggestion.title),
        detail: None,
        child_agent_id: None,
        description: None,
    };
    agent.emit(&inner.emitter, AgentEvent::ToolStarted { call: tool_call });
    agent.emit(&inner.emitter, AgentEvent::LayoutSuggested { suggestion });
    let output = ToolOutput::ok(
        "Suggested. The user applies it or not; nothing changed yet. Carry on, and don't \
         bring it up again unless they ask.",
        "suggested",
    );
    finish_call(inner, agent, &call.id, &output);
    output
}

/// The profiles of the agent's project, as its extensions contribute them now.
fn profiles(inner: &Inner, agent: &Agent) -> Vec<LayoutProfileContribution> {
    let effective = inner.extensions().effective(Some(&agent.info.project_id));
    effective.ui().layout_profiles.clone()
}

fn own_spec(raw: Value) -> Result<LayoutSpec, String> {
    let spec: LayoutSpec = serde_json::from_value(raw).map_err(|e| {
        format!(
            "That spec doesn't parse ({e}). A node is {{\"panels\": [...]}} or {{\"split\": \
             \"row\", \"children\": [...]}}."
        )
    })?;
    let problems = layout::problems(&spec);
    if problems.is_empty() {
        Ok(spec)
    } else {
        Err(format!(
            "Fix the spec: {}.",
            layout::describe_problems(&problems)
        ))
    }
}

/// Whether any agent of the project already suggested the same profile, or
/// the same spec: the user has seen it, and either took it or passed.
fn already_suggested(inner: &Inner, agent: &Agent, suggestion: &LayoutSuggestion) -> bool {
    let earlier: Vec<(String, LayoutSuggestion)> = inner.emitter.read(|events| {
        events
            .iter()
            .filter_map(|e| match &e.event {
                AgentEvent::LayoutSuggested { suggestion } => {
                    Some((e.agent_id.clone(), suggestion.clone()))
                }
                _ => None,
            })
            .collect()
    });
    earlier.into_iter().any(|(by, earlier)| {
        let same = match (&suggestion.profile, &earlier.profile) {
            (Some(profile), Some(other)) => profile == other,
            (None, None) => suggestion.spec == earlier.spec,
            _ => false,
        };
        same && inner
            .emitter
            .info_of(&by)
            .is_some_and(|info| info.project_id == agent.info.project_id)
    })
}

/// One line, at most `max` characters.
pub(super) fn tidy(text: &str, max: usize) -> String {
    let line = text.split_whitespace().collect::<Vec<_>>().join(" ");
    match line.char_indices().nth(max) {
        Some((cut, _)) => format!("{}…", line[..cut].trim_end()),
        None => line,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reasons_are_one_short_line() {
        assert_eq!(
            tidy("  The dev server\n is up. ", 80),
            "The dev server is up."
        );
        assert_eq!(tidy("abcdef", 3), "abc…");
    }

    #[test]
    fn own_specs_are_checked() {
        assert!(own_spec(json!({ "main": { "panels": ["thread", "terminal"] } })).is_ok());
        let error = own_spec(json!({ "main": { "panels": ["threads"] } })).unwrap_err();
        assert!(
            error.contains("Threads always stays in the sidebar"),
            "{error}"
        );
        let error = own_spec(json!({ "main": { "columns": [] } })).unwrap_err();
        assert!(error.contains("doesn't parse"), "{error}");
    }
}
