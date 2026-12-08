//! The `collapse_steps` tool: once an agent has settled on a result after
//! iterating (redrawing a diagram, retrying a layout, fixing and re-running),
//! it folds the superseded attempts into one line in the user's transcript.
//!
//! Display only. The model's history is never touched (it stays append-only
//! for prompt caching and preserved thinking); the fold is a persisted
//! `StepsCollapsed` event that replays after a restart, and the user can
//! always expand it.
//!
//! The model names the range by step numbers rather than tool_use ids: models
//! don't reliably see or reproduce call ids, but they can count their own
//! calls, and calling the tool without a range lists the numbers. The event
//! carries the resolved call ids, which is what the UI anchors on.

use std::collections::HashSet;

use serde::Deserialize;
use serde_json::{Value, json};

use super::agent::Agent;
use super::runner::{PendingCall, finish_call};
use super::{Inner, ask, delegate, widgets};
use crate::protocol::{AgentEvent, AgentKind, ToolCall};
use crate::tools::{self, ToolOutput};

pub(crate) const TOOL_NAME: &str = "collapse_steps";

/// The longest summary kept, in characters.
const MAX_SUMMARY_CHARS: usize = 100;

/// Calls the user answers or follows (questions, widgets, subagents): never folded away.
const NEVER_FOLDED: [&str; 3] = [ask::TOOL_NAME, widgets::TOOL_NAME, delegate::TOOL_NAME];

pub(crate) fn definition() -> Value {
    tools::definition(
        TOOL_NAME,
        "Fold a run of your earlier steps into one collapsed line in the user's transcript, \
         labeled with your summary. Use it once you've settled on a result after iterating \
         (redrawing a diagram, retrying a layout, fixing and re-running): fold the superseded \
         attempts so the user sees the result, not the churn. Leave the final attempt, and \
         anything the user needs to see (decisions, failures that matter), outside the range. It \
         only changes what the user sees: your history stays as it is, and the user can expand \
         the steps. Steps are your tool calls since the user's latest message, numbered from 1 \
         in the order you made them (calls in one reply count left to right). Call it without a \
         range to list them with their numbers.",
        json!({
            "type": "object",
            "properties": {
                "summary": {"type": "string", "description": "One short line saying what the folded steps did, e.g. \"Tried three layouts for the flow diagram\""},
                "from_step": {"type": "integer", "description": "The first step to fold"},
                "to_step": {"type": "integer", "description": "The last step to fold"}
            }
        }),
    )
}

#[derive(Deserialize)]
struct CollapseInput {
    summary: Option<String>,
    from_step: Option<usize>,
    to_step: Option<usize>,
}

/// One of the agent's earlier tool calls, as the model sees it in its history.
#[derive(Debug, Clone, PartialEq)]
struct Step {
    id: String,
    name: String,
    title: String,
    failed: bool,
}

pub(crate) async fn run(inner: &Inner, agent: &Agent, call: &PendingCall) -> ToolOutput {
    if agent.info.kind == AgentKind::Context {
        return ToolOutput::error(
            "Collapsing steps isn't available while building project context.",
        );
    }
    let input: CollapseInput = match tools::parse_input(call.input.clone()) {
        Ok(input) => input,
        Err(error) => return error,
    };
    let (before, shown) = started_calls(inner, agent);
    let steps = {
        let conversation = agent.conversation.lock().await;
        steps_since(
            earlier_messages(&conversation.messages),
            &before,
            |name, input| agent.tools.get(name).map(|tool| tool.view(input).title),
        )
    };
    let (from, to) = match (input.from_step, input.to_step) {
        (None, None) => return ToolOutput::ok(list(&steps), "listed"),
        (Some(from), Some(to)) => (from, to),
        _ => {
            return ToolOutput::error(
                "Give both from_step and to_step, or neither to list your steps.",
            );
        }
    };
    let summary = match tidy_summary(input.summary.as_deref()) {
        Some(summary) => summary,
        None => return ToolOutput::error("Give a one-line summary of what the folded steps did."),
    };
    let (first, last) = match resolve(&steps, from, to, &shown) {
        Ok(range) => range,
        // Rejected before anything was shown; like other invalid input, it only goes back to the model.
        Err(message) => return ToolOutput::error(message),
    };

    let tool_call = ToolCall {
        id: call.id.clone(),
        name: TOOL_NAME.into(),
        title: format!("Collapsed: {summary}"),
        detail: None,
        child_agent_id: None,
        description: None,
    };
    agent.emit(&inner.emitter, AgentEvent::ToolStarted { call: tool_call });
    agent.emit(
        &inner.emitter,
        AgentEvent::StepsCollapsed {
            from_call_id: first.id.clone(),
            to_call_id: last.id.clone(),
            summary: summary.clone(),
        },
    );
    let count = to - from + 1;
    let output = ToolOutput::ok(
        format!(
            "Folded steps {from}-{to} ({} … {}) into \"{summary}\". Your history is unchanged; the user can expand them.",
            first.title, last.title
        ),
        format!("{count} steps"),
    );
    finish_call(inner, agent, &call.id, &output);
    output
}

/// Calls of this agent that showed in the transcript, split at its latest user
/// message: (before it, after it).
fn started_calls(inner: &Inner, agent: &Agent) -> (HashSet<String>, HashSet<String>) {
    inner.emitter.read(|events| {
        let mut before = HashSet::new();
        let mut after = HashSet::new();
        for envelope in events.iter().filter(|e| e.agent_id == agent.info.id) {
            match &envelope.event {
                AgentEvent::UserMessage { .. } => before.extend(after.drain()),
                AgentEvent::ToolStarted { call } => {
                    after.insert(call.id.clone());
                }
                _ => {}
            }
        }
        (before, after)
    })
}

/// The history without the reply making this call: its sibling calls may still be running.
fn earlier_messages(messages: &[Value]) -> &[Value] {
    match messages.split_last() {
        Some((last, rest)) if last["role"] == "assistant" => rest,
        _ => messages,
    }
}

/// The tool calls in `messages` after the last one made before the user's
/// latest message (`before`), in order. `title` names a call of a regular tool.
fn steps_since(
    messages: &[Value],
    before: &HashSet<String>,
    title: impl Fn(&str, &Value) -> Option<String>,
) -> Vec<Step> {
    let calls = tool_calls(messages);
    let start = calls
        .iter()
        .rposition(|(id, _, _)| before.contains(id))
        .map_or(0, |i| i + 1);
    let failed = failed_results(messages);
    calls[start..]
        .iter()
        .map(|(id, name, input)| Step {
            id: id.clone(),
            name: name.clone(),
            title: title(name, input).unwrap_or_else(|| name.replace('_', " ")),
            failed: failed.contains(id.as_str()),
        })
        .collect()
}

/// (id, name, input) of every tool_use block, in order.
fn tool_calls(messages: &[Value]) -> Vec<(String, String, Value)> {
    messages
        .iter()
        .filter(|m| m["role"] == "assistant")
        .filter_map(|m| m["content"].as_array())
        .flatten()
        .filter(|block| block["type"] == "tool_use")
        .map(|block| {
            let text = |key: &str| block[key].as_str().unwrap_or_default().to_owned();
            (text("id"), text("name"), block["input"].clone())
        })
        .collect()
}

fn failed_results(messages: &[Value]) -> HashSet<&str> {
    messages
        .iter()
        .filter(|m| m["role"] == "user")
        .filter_map(|m| m["content"].as_array())
        .flatten()
        .filter(|block| block["type"] == "tool_result" && block["is_error"] == true)
        .filter_map(|block| block["tool_use_id"].as_str())
        .collect()
}

fn tidy_summary(summary: Option<&str>) -> Option<String> {
    let line = summary?.lines().map(str::trim).find(|l| !l.is_empty())?;
    Some(line.chars().take(MAX_SUMMARY_CHARS).collect())
}

/// The first and last step of `from..=to` (1-based) that showed in the
/// transcript, or why the range can't be folded.
fn resolve<'a>(
    steps: &'a [Step],
    from: usize,
    to: usize,
    shown: &HashSet<String>,
) -> Result<(&'a Step, &'a Step), String> {
    if steps.is_empty() {
        return Err("You haven't made any earlier steps since the user's latest message.".into());
    }
    if from == 0 || from > to || to > steps.len() {
        return Err(format!(
            "Steps go from 1 to {}, and from_step can't come after to_step.",
            steps.len()
        ));
    }
    let range = &steps[from - 1..to];
    if let Some((n, step)) = (from..)
        .zip(range)
        .find(|(_, s)| NEVER_FOLDED.contains(&s.name.as_str()))
    {
        return Err(format!(
            "Step {n} ({}) is something the user answers or follows, so it stays visible. Fold the steps before or after it.",
            step.title
        ));
    }
    let mut visible = range.iter().filter(|s| shown.contains(&s.id));
    match (visible.next(), visible.next_back()) {
        (Some(first), last) => Ok((first, last.unwrap_or(first))),
        (None, _) => Err(format!(
            "Steps {from}-{to} never ran, so there's nothing to fold."
        )),
    }
}

/// The steps, numbered, for the model to pick a range from.
fn list(steps: &[Step]) -> String {
    if steps.is_empty() {
        return "You haven't made any earlier steps since the user's latest message.".into();
    }
    let lines: Vec<String> = (1..)
        .zip(steps)
        .map(|(n, step)| {
            let failed = if step.failed { " (failed)" } else { "" };
            format!("{n}. {}{failed}", step.title)
        })
        .collect();
    format!(
        "Your steps since the user's latest message:\n{}",
        lines.join("\n")
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn step(id: &str, name: &str) -> Step {
        Step {
            id: id.into(),
            name: name.into(),
            title: format!("{name} {id}"),
            failed: false,
        }
    }

    fn ids(list: &[&str]) -> HashSet<String> {
        list.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn resolves_ranges_to_the_calls_that_showed() {
        let steps = [
            step("a", "write_file"),
            step("b", "bad"),
            step("c", "screenshot"),
        ];
        let shown = ids(&["a", "c"]);
        let (first, last) = resolve(&steps, 1, 3, &shown).unwrap();
        assert_eq!((first.id.as_str(), last.id.as_str()), ("a", "c"));
        // A step that never ran (invalid input) is skipped at the edges.
        let (first, last) = resolve(&steps, 2, 3, &shown).unwrap();
        assert_eq!((first.id.as_str(), last.id.as_str()), ("c", "c"));
        assert!(resolve(&steps, 2, 2, &shown).is_err());
    }

    #[test]
    fn rejects_out_of_order_or_out_of_range_steps() {
        let steps = [step("a", "write_file"), step("b", "screenshot")];
        let shown = ids(&["a", "b"]);
        assert!(resolve(&steps, 2, 1, &shown).is_err());
        assert!(resolve(&steps, 0, 1, &shown).is_err());
        assert!(resolve(&steps, 1, 3, &shown).is_err());
        assert!(resolve(&[], 1, 1, &shown).is_err());
    }

    #[test]
    fn never_folds_questions_widgets_or_subagents() {
        for name in NEVER_FOLDED {
            let steps = [
                step("a", "write_file"),
                step("q", name),
                step("b", "write_file"),
            ];
            let error = resolve(&steps, 1, 3, &ids(&["a", "q", "b"])).unwrap_err();
            assert!(error.starts_with("Step 2"), "{error}");
        }
    }

    #[test]
    fn steps_start_after_the_users_latest_message_and_skip_the_current_reply() {
        let messages = vec![
            json!({"role": "user", "content": "Draw it"}),
            json!({"role": "assistant", "content": [{"type": "tool_use", "id": "old", "name": "read_file", "input": {}}]}),
            json!({"role": "user", "content": [{"type": "tool_result", "tool_use_id": "old", "content": "x"}, {"type": "text", "text": "Make it blue"}]}),
            json!({"role": "assistant", "content": [
                {"type": "text", "text": "Sure"},
                {"type": "tool_use", "id": "w1", "name": "write_file", "input": {}},
                {"type": "tool_use", "id": "s1", "name": "screenshot", "input": {}}
            ]}),
            json!({"role": "user", "content": [
                {"type": "tool_result", "tool_use_id": "w1", "content": "ok"},
                {"type": "tool_result", "tool_use_id": "s1", "content": "no browser", "is_error": true}
            ]}),
            json!({"role": "assistant", "content": [{"type": "tool_use", "id": "now", "name": "collapse_steps", "input": {}}]}),
        ];
        let steps = steps_since(earlier_messages(&messages), &ids(&["old"]), |name, _| {
            (name == "write_file").then(|| "Write flow.mmd".to_owned())
        });
        let expected = [
            Step {
                id: "w1".into(),
                name: "write_file".into(),
                title: "Write flow.mmd".into(),
                failed: false,
            },
            Step {
                id: "s1".into(),
                name: "screenshot".into(),
                title: "screenshot".into(),
                failed: true,
            },
        ];
        assert_eq!(steps, expected);
        // Without an earlier message from the user, every call counts.
        assert_eq!(
            steps_since(earlier_messages(&messages), &HashSet::new(), |_, _| None).len(),
            3
        );
    }

    #[test]
    fn lists_steps_with_numbers_and_failures() {
        let mut steps = vec![step("a", "write_file"), step("b", "screenshot")];
        steps[1].failed = true;
        let text = list(&steps);
        assert!(
            text.contains("1. write_file a\n2. screenshot b (failed)"),
            "{text}"
        );
    }

    #[test]
    fn summaries_are_one_short_line() {
        assert_eq!(
            tidy_summary(Some("\n  Tried three layouts \nmore")).as_deref(),
            Some("Tried three layouts")
        );
        assert_eq!(tidy_summary(Some("   ")), None);
        assert_eq!(tidy_summary(None), None);
        assert_eq!(
            tidy_summary(Some(&"x".repeat(300))).unwrap().len(),
            MAX_SUMMARY_CHARS
        );
    }
}
