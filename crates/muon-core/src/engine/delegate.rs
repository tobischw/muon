//! The `task` tool: hand a self-contained job to a subagent.
//!
//! Subagents are full agents in the tree with their own transcript, status and
//! usage, so the UI can follow them like any thread. Several `task` calls in
//! one reply run in parallel. Subagents can delegate too, down to
//! [`MAX_DEPTH`] levels below their thread; context agents never delegate.
//!
//! Their conversations are saved, so an agent can see its subagents with
//! `list_subagents` and continue one (`task` with `resume`) instead of
//! starting over: after a stop, a failure, or a restart.

use std::sync::Arc;

use serde::Deserialize;
use serde_json::{Value, json};
use tokio_util::sync::CancellationToken;

use super::agent::Agent;
use super::routing::{self, TierRequest};
use super::runner::{LoopError, PendingCall, finish_call, run_loop};
use super::turns::LocalTurnHost;
use super::{Inner, tasks};
use crate::preferences::keys;
use crate::protocol::{AgentEvent, AgentKind, AgentOptions, AgentStatus, Outcome, ToolCall};
use crate::store::SubagentRecord;
use crate::tools::{self, ToolOutput};

pub(crate) const TOOL_NAME: &str = "task";
pub(crate) const LIST_TOOL_NAME: &str = "list_subagents";

/// How many levels of subagents may sit below a thread.
pub(crate) const MAX_DEPTH: usize = 3;

/// Whether `agent` may start subagents: threads and forks always, subagents
/// until the depth limit, context agents never (they stay read-only).
pub(crate) fn can_delegate(inner: &Inner, agent: &Agent) -> bool {
    match agent.info.kind {
        AgentKind::Thread | AgentKind::Fork => true,
        AgentKind::Subagent => inner.subagent_depth(agent) < MAX_DEPTH,
        AgentKind::Context => false,
    }
}

/// The `task` tool; with smart models on, it takes a `tier` for the
/// subagent's model (see `routing`).
pub(crate) fn definition(smart_models: bool) -> Value {
    let mut description = String::from(
        "Start a subagent on a self-contained task: a broad search, an investigation, or a \
         separable piece of implementation. It has your tools, works in the same directory, sees \
         only the prompt you give it, and returns its final report. It's worth it when parts of \
         the work are independent and can run in parallel (put several task calls in one reply), \
         or when the searching and output would crowd your own context. You get only its report, \
         so ask for what you'll need rather than redoing its lookups, and do small or tightly \
         coupled work yourself. A subagent can split its own work the same way, a few levels \
         deep. To continue a subagent that \
         stopped, failed, was interrupted or needs follow-up, pass its id as `resume` (see \
         `list_subagents`): it keeps everything it did and gets `prompt` as the next instruction.",
    );
    let mut properties = json!({
        "description": {"type": "string", "description": "3-6 word title shown to the user (new subagents)"},
        "prompt": {"type": "string", "description": "Complete instructions, including the context it needs and what to report back; when resuming, what to do next"},
        "resume": {"type": "string", "description": "Id of one of your subagents to continue instead of starting a new one"}
    });
    if smart_models {
        description.push_str(
            " Set `tier` to match the work: `fast` for mechanical work, `frontier` only for the \
             genuinely hard parts.",
        );
        properties["tier"] = json!({
            "type": "string",
            "enum": ["auto", "fast", "standard", "frontier"],
            "description": "How capable a model the subagent needs; it never gets one above yours. fast: searching, reading, summarizing, renaming, formatting, boilerplate. standard: ordinary implementation, fixes and debugging. frontier: hard reasoning, design, subtle bugs. auto (the default) guesses from the description. Resumed subagents keep their model."
        });
    }
    tools::definition(
        TOOL_NAME,
        &description,
        json!({ "type": "object", "properties": properties, "required": ["prompt"] }),
    )
}

pub(crate) fn list_definition() -> Value {
    tools::definition(
        LIST_TOOL_NAME,
        "List the subagents you started in this thread, with their ids, status (running, done, \
         stopped, failed, interrupted), how far along their task lists are, and the start of \
         their reports. Call this before starting new subagents when the user asks to continue, \
         retry or follow up on earlier ones.",
        json!({ "type": "object", "properties": {} }),
    )
}

#[derive(Deserialize)]
struct TaskInput {
    description: Option<String>,
    prompt: String,
    resume: Option<String>,
    #[serde(default)]
    tier: TierRequest,
}

pub(crate) async fn run(
    inner: &Arc<Inner>,
    parent: &Arc<Agent>,
    call: &PendingCall,
    cancel: &CancellationToken,
) -> ToolOutput {
    let input: TaskInput = match tools::parse_input(call.input.clone()) {
        Ok(input) => input,
        Err(error) => return error,
    };
    let child = match (&input.resume, &input.description) {
        (Some(id), _) => match inner.resume_subagent(parent, id, cancel.child_token()) {
            Ok(child) => child,
            Err(message) => return ToolOutput::error(message),
        },
        (None, Some(description)) => {
            let options = subagent_options(inner, parent, description, &input);
            inner.spawn_subagent(parent, description, options, cancel.child_token())
        }
        (None, None) => return ToolOutput::error("A new subagent needs a `description`."),
    };
    let title = child.info.title.clone();

    let tool_call = ToolCall {
        id: call.id.clone(),
        name: TOOL_NAME.into(),
        title: title.clone(),
        detail: Some(input.prompt.clone()),
        child_agent_id: Some(child.info.id.clone()),
        description: None,
    };
    parent.emit(&inner.emitter, AgentEvent::ToolStarted { call: tool_call });
    parent.tool_started(&inner.emitter, &call.id, &format!("Waiting on {title}"));

    let id = child.info.id.clone();
    let output = match run_subagent(inner, &child, &input.prompt, |_| {}).await {
        RunEnd::Done(report) => ToolOutput::ok(
            format!("Subagent {id} ({title}) reported:\n\n{report}"),
            "done",
        ),
        RunEnd::Stopped => ToolOutput::error(format!(
            "Subagent {id} ({title}) was stopped before finishing. It keeps its work: continue it with \
             `task` and `resume: \"{id}\"` instead of starting a new one."
        )),
        RunEnd::Failed(error) => ToolOutput::error(format!(
            "Subagent {id} ({title}) failed: {error}. To retry with its work so far, use `task` with `resume: \"{id}\"`."
        )),
    };
    finish_call(inner, parent, &call.id, &output);
    output
}

/// The options a new subagent of `parent` runs with: with smart models on,
/// routed to the tier the work calls for (from the chosen model profile or
/// `parent`'s provider), never above `parent`'s model.
fn subagent_options(
    inner: &Inner,
    parent: &Agent,
    description: &str,
    input: &TaskInput,
) -> AgentOptions {
    let wanted = inner.prefs().bool(keys::SMART_MODELS).then(|| {
        let depth = inner.subagent_depth(parent) + 1;
        routing::wanted_tier(input.tier, description, &input.prompt, depth)
    });
    inner.router().options(&parent.options(), wanted)
}

/// How one run of a subagent ended.
pub(crate) enum RunEnd {
    Done(String),
    Stopped,
    Failed(String),
}

/// Give a subagent its next instruction and run it until it reports, stops or
/// fails: announce how it ended, save its conversation, and release it.
/// `before_finish` runs before the end is announced, so anything it sets up is
/// in place by the time listeners hear the subagent is done.
pub(crate) async fn run_subagent(
    inner: &Arc<Inner>,
    child: &Arc<Agent>,
    prompt: &str,
    before_finish: impl FnOnce(&RunEnd),
) -> RunEnd {
    // Where this run starts in the history; its report comes from what follows.
    let (turn, run_start) = {
        let mut conversation = child.conversation.lock().await;
        let turn = user_turns(&conversation.messages) + 1;
        let run_start = conversation.messages.len();
        conversation.push_user_text(prompt);
        (turn, run_start)
    };
    child.emit(
        &inner.emitter,
        AgentEvent::UserMessage {
            turn,
            text: prompt.to_owned(),
            attachments: vec![],
            mentions: Vec::new(),
            skills: Vec::new(),
        },
    );
    // Its loop runs against a host of its own, as its parent's does. Boxed:
    // run_loop → the host's tool_call → delegate::run → here → run_loop is a recursive future.
    let cancel = child.turn_token();
    let host = LocalTurnHost::new(inner, child, cancel.clone());
    let result = Box::pin(run_loop(inner, child, &host, &cancel)).await;

    let (status, outcome, end) = match result {
        Ok(()) => {
            let report = final_report(child, run_start).await;
            let summary = report
                .lines()
                .find(|l| !l.trim().is_empty())
                .unwrap_or("Done")
                .chars()
                .take(160)
                .collect();
            (
                AgentStatus::Done,
                Outcome::Done { summary },
                RunEnd::Done(report),
            )
        }
        Err(LoopError::Cancelled) => (AgentStatus::Cancelled, Outcome::Cancelled, RunEnd::Stopped),
        Err(error) => {
            let error = error.reason();
            (
                AgentStatus::Failed,
                Outcome::Failed {
                    error: error.clone(),
                },
                RunEnd::Failed(error),
            )
        }
    };
    let activity = match &end {
        RunEnd::Done(_) => None,
        RunEnd::Stopped => Some("Stopped".to_owned()),
        RunEnd::Failed(error) => Some(error.clone()),
    };
    before_finish(&end);
    child.set_status(&inner.emitter, status, activity);
    child.emit(&inner.emitter, AgentEvent::Finished { outcome });
    let report = match &end {
        RunEnd::Done(report) => Some(report.clone()),
        _ => None,
    };
    inner.save_subagent(child, status, report).await;
    inner.unregister(&child.info.id);
    end
}

/// `list_subagents`: the calling agent's subagents in this thread.
pub(crate) fn list(inner: &Inner, agent: &Agent, call: &PendingCall) -> ToolOutput {
    let tool_call = ToolCall {
        id: call.id.clone(),
        name: LIST_TOOL_NAME.into(),
        title: "List subagents".into(),
        detail: None,
        child_agent_id: None,
        description: None,
    };
    agent.emit(&inner.emitter, AgentEvent::ToolStarted { call: tool_call });
    let records: Vec<SubagentRecord> = inner
        .store
        .subagents(&agent.info.root_id)
        .into_iter()
        .filter(|r| r.info.parent_id.as_deref() == Some(agent.info.id.as_str()))
        .collect();
    let output = if records.is_empty() {
        ToolOutput::ok("You haven't started any subagents in this thread.", "none")
    } else {
        let lines: Vec<String> = records.iter().map(|r| describe(inner, r)).collect();
        ToolOutput::ok(lines.join("\n"), format!("{}", records.len()))
    };
    finish_call(inner, agent, &call.id, &output);
    output
}

fn describe(inner: &Inner, record: &SubagentRecord) -> String {
    let status = if inner.is_registered(&record.info.id) {
        "running"
    } else {
        match record.status {
            AgentStatus::Done => "done",
            AgentStatus::Cancelled => "stopped",
            AgentStatus::Failed => "failed",
            // It was mid-run when Muon closed, or it was saved mid-round.
            _ => "interrupted",
        }
    };
    let tasks = tasks::progress_line(inner, &record.info.id)
        .map(|line| format!(" · tasks {line}"))
        .unwrap_or_default();
    let report = record
        .report
        .as_deref()
        .and_then(|r| r.lines().find(|l| !l.trim().is_empty()))
        .map(|line| format!(" — {}", line.chars().take(120).collect::<String>()))
        .unwrap_or_default();
    format!(
        "- {} · {} · {status}{tasks}{report}",
        record.info.id, record.info.title
    )
}

/// How many instructions the agent has been given (user messages with text).
fn user_turns(messages: &[Value]) -> u32 {
    messages
        .iter()
        .filter(|m| m["role"] == "user")
        .filter(|m| {
            m["content"]
                .as_array()
                .is_some_and(|blocks| blocks.iter().any(|b| b["type"] == "text"))
        })
        .count() as u32
}

/// The subagent's last reply, as the report its parent receives.
async fn final_report(agent: &Agent, run_start: usize) -> String {
    let report = tasks::upkeep::final_reply(&agent.conversation.lock().await.messages[run_start..]);
    if report.trim().is_empty() {
        "The subagent finished without a report.".into()
    } else {
        report
    }
}
