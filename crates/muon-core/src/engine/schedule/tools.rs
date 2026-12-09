//! The agent's side: `list_threads` to find the threads the user means, and
//! `schedule_thread` to propose a thread that starts after them (or at a
//! time). The user confirms, edits or cancels each proposal in the transcript.

use std::sync::Arc;

use serde::Deserialize;
use serde_json::{Value, json};
use tokio_util::sync::CancellationToken;

use super::{Confirmed, Inner, clock, dependency_ids, pending_in, recurrence, trigger::DepState};
use crate::engine::agent::Agent;
use crate::engine::runner::{PendingCall, finish_call};
use crate::engine::title_from;
use crate::protocol::{
    AgentEvent, AgentStatus, NotificationKind, RecurringPlan, ScheduleBase, ScheduleCondition,
    ScheduleProposal, ToolCall, WaitFor, now_ms,
};
use crate::tools::{self, ToolOutput};

pub(crate) const TOOL_NAME: &str = "schedule_thread";
pub(crate) const LIST_TOOL_NAME: &str = "list_threads";

/// Most threads `list_threads` shows, most recently active first.
const MAX_LISTED: usize = 40;
const MAX_SUMMARY_CHARS: usize = 120;

pub(crate) fn definition() -> Value {
    tools::definition(
        TOOL_NAME,
        "Schedule a new thread that starts later: after other threads finish, at a time, or \
         both. Use it when the user asks for work to happen after other work (\"after the UI \
         refactor finishes, run a linter audit\") or at a given time, instead of doing it now. \
         For work that repeats (\"every Monday at 9, update the dependencies\"), pass `repeat` \
         instead: each run starts a fresh thread. For a plain reminder or notification, where \
         nothing needs to run, use `schedule_reminder` instead. Find the threads with \
         `list_threads` first; waiting for a thread includes its subagents. The user confirms \
         before it's created. It makes no model calls until it starts; then it runs `prompt` in \
         its own worktree, built on the branch of the thread it waited for when exactly one has \
         unmerged work, with each one's final report.",
        json!({
            "type": "object",
            "properties": with_trigger(json!({
                "prompt": {"type": "string", "description": "The whole task, as for a new thread: it won't see this conversation. With `repeat`, what one run does"},
                "title": {"type": "string", "description": "A 2-5 word name, e.g. \"Linter audit\""},
                "repeat": {"type": "string", "description": "For work that repeats: a 5-field cron expression in the user's local time, e.g. \"0 9 * * 1\" for every Monday at 9:00. Not with after_threads, at or in_minutes"},
                "base": {"type": "string", "description": "With repeat: the branch each run starts from, e.g. \"origin/main\". Default: the project's main branch"},
                "fetch_first": {"type": "boolean", "description": "With repeat: run `git fetch` before each run, so it starts from the latest pushed code (\"pull and …\")"}
            })),
            "required": ["prompt"]
        }),
    )
}

/// `properties` with the trigger's fields, which `schedule_reminder` shares.
pub(super) fn with_trigger(mut properties: Value) -> Value {
    let trigger = json!({
        "after_threads": {"type": "array", "items": {"type": "string"}, "description": "Ids of threads (from list_threads) to wait for"},
        "wait_for": {"type": "string", "enum": ["all", "any"], "description": "Go when all of them are done (default) or the first one is"},
        "at": {"type": "string", "description": "A time, e.g. \"2026-12-05T18:00\" (the user's local time) or with an offset. `list_threads` says what time it is now"},
        "in_minutes": {"type": "number", "description": "Instead of `at`, for relative times: minutes from now, e.g. 10 for \"in 10 minutes\""}
    });
    if let (Some(properties), Value::Object(trigger)) = (properties.as_object_mut(), trigger) {
        properties.extend(trigger);
    }
    properties
}

pub(crate) fn list_definition() -> Value {
    tools::definition(
        LIST_TOOL_NAME,
        "List this project's threads, most recently active first: id, title, status (running, \
         done, failed, stopped, scheduled), last activity and the start of their last answer. \
         Use it to find the threads the user means, e.g. before `schedule_thread` or \
         `schedule_reminder`, and to learn the current time.",
        json!({ "type": "object", "properties": {} }),
    )
}

#[derive(Deserialize)]
struct ScheduleInput {
    prompt: String,
    title: Option<String>,
    repeat: Option<String>,
    base: Option<String>,
    #[serde(default)]
    fetch_first: bool,
    #[serde(flatten)]
    when: When,
}

/// What `schedule_thread` asks for: a thread that waits, or work that repeats.
enum Asked {
    Once(Vec<ScheduleCondition>),
    Repeating(RecurringPlan),
}

/// When a scheduled thread starts or a reminder fires, as the agent writes it.
#[derive(Deserialize)]
pub(super) struct When {
    #[serde(default)]
    after_threads: Vec<String>,
    wait_for: Option<String>,
    at: Option<String>,
    in_minutes: Option<f64>,
}

impl When {
    fn is_empty(&self) -> bool {
        self.after_threads.is_empty() && self.at.is_none() && self.in_minutes.is_none()
    }

    /// The trigger it describes, checked against the project's threads and
    /// the time. The error is a ready-made tool result.
    #[allow(clippy::result_large_err)]
    pub(super) fn trigger(
        self,
        inner: &Inner,
        agent: &Agent,
    ) -> Result<Vec<ScheduleCondition>, ToolOutput> {
        let mut trigger = Vec::new();
        if !self.after_threads.is_empty() {
            let when = match self.wait_for.as_deref() {
                None | Some("all") => WaitFor::AllDone,
                Some("any") => WaitFor::AnyDone,
                Some(other) => {
                    return Err(ToolOutput::error(format!(
                        "`wait_for` is \"all\" or \"any\", not \"{other}\"."
                    )));
                }
            };
            trigger.push(ScheduleCondition::AfterThreads {
                thread_ids: self.after_threads,
                when,
            });
        }
        let time = match (&self.at, self.in_minutes) {
            (Some(_), Some(_)) => {
                return Err(ToolOutput::error("Give `at` or `in_minutes`, not both."));
            }
            (Some(at), None) => Some(clock::parse(at).ok_or_else(|| {
                ToolOutput::error(format!(
                    "Couldn't read the time \"{at}\". Write it like 2026-12-05T18:00 (local) or \
                     2026-12-05T18:00:00+01:00. It's {} now.",
                    clock::format_local(now_ms())
                ))
            })?),
            (None, Some(minutes)) if minutes.is_finite() && minutes > 0.0 => {
                Some(now_ms() + (minutes * 60_000.0).round() as u64)
            }
            (None, Some(_)) => {
                return Err(ToolOutput::error("`in_minutes` is a number above 0."));
            }
            (None, None) => None,
        };
        if let Some(time) = time {
            trigger.push(ScheduleCondition::At { time });
        }
        inner
            .check_trigger(&agent.info.project_id, trigger, None)
            .map_err(ToolOutput::error)
    }
}

pub(crate) async fn run(
    inner: &Arc<Inner>,
    agent: &Arc<Agent>,
    call: &PendingCall,
    cancel: &CancellationToken,
) -> ToolOutput {
    let (title, prompt, asked) = match parse(inner, agent, call.input.clone()) {
        Ok(parsed) => parsed,
        Err(error) => return error,
    };
    let tool_call = ToolCall {
        id: call.id.clone(),
        name: TOOL_NAME.into(),
        title: format!("Schedule: {title}"),
        detail: None,
        child_agent_id: None,
        description: None,
    };
    agent.emit(&inner.emitter, AgentEvent::ToolStarted { call: tool_call });

    let project = match inner.project(&agent.info.project_id) {
        Ok(project) => project,
        Err(e) => return ToolOutput::error(e.to_string()),
    };
    let (trigger, recurring) = match asked {
        Asked::Once(trigger) => (trigger, None),
        Asked::Repeating(plan) => (Vec::new(), Some(plan)),
    };
    let base = match &recurring {
        Some(plan) => ScheduleBase {
            thread_id: None,
            branch: plan.base.clone(),
        },
        None => inner.planned_base(&project, &trigger).await,
    };
    let (proposal, answer) = inner.propose(agent, |id| ScheduleProposal {
        id,
        title: title.clone(),
        prompt,
        trigger,
        base,
        recurring,
    });
    let proposal_id = proposal.id.clone();
    agent.emit(&inner.emitter, AgentEvent::ScheduleProposed { proposal });
    let activity = format!("Confirm schedule: {title}");
    agent.set_status(&inner.emitter, AgentStatus::Waiting, Some(activity.clone()));
    inner.notify_hooks(agent, NotificationKind::Waiting, &activity);

    let thread = tokio::select! {
        answer = answer => answer.unwrap_or(None),
        _ = cancel.cancelled() => {
            inner.withdraw_proposal(agent, &proposal_id);
            None
        }
    };
    let output = match (thread, cancel.is_cancelled()) {
        (_, true) => ToolOutput::error("Cancelled."),
        (Some(Confirmed::Recurring(schedule)), false) => {
            let first = schedule
                .next_run
                .map(|at| format!("; the first run is {}", clock::format_local(at)))
                .unwrap_or_default();
            ToolOutput::ok(
                format!(
                    "The user confirmed. Recurring schedule {} “{}” starts a new thread {}{first}. \
                     Don't do its task yourself now.",
                    schedule.id,
                    schedule.title,
                    recurrence::describe(&schedule.recurrence)
                ),
                "scheduled",
            )
        }
        (Some(Confirmed::Thread(thread)), false) => {
            let title = inner.agent(&thread).map(|t| t.title()).unwrap_or(title);
            ToolOutput::ok(
                format!(
                    "The user confirmed. Scheduled thread {thread} “{title}”; it starts on its own \
                     when its trigger is met. Don't do its task yourself."
                ),
                "scheduled",
            )
        }
        (None, false) => ToolOutput::ok(
            "The user cancelled this schedule. Don't schedule it again unless they ask.",
            "cancelled",
        ),
    };
    finish_call(inner, agent, &call.id, &output);
    if !cancel.is_cancelled() {
        agent.report_running(&inner.emitter);
    }
    output
}

/// The proposal's title, prompt and when, checked. The error is a ready-made tool result.
#[allow(clippy::result_large_err)]
fn parse(
    inner: &Inner,
    agent: &Agent,
    input: Value,
) -> Result<(String, String, Asked), ToolOutput> {
    let input: ScheduleInput = tools::parse_input(input)?;
    if input.prompt.trim().is_empty() {
        return Err(ToolOutput::error("`prompt` is empty."));
    }
    let asked = match input.repeat {
        Some(repeat) => {
            if !input.when.is_empty() {
                return Err(ToolOutput::error(
                    "With `repeat`, leave out `after_threads`, `at` and `in_minutes`.",
                ));
            }
            let recurrence = recurrence::from_cron(&repeat).map_err(|e| {
                ToolOutput::error(format!("{e} It's {} now.", clock::format_local(now_ms())))
            })?;
            let time_zone = recurrence::system_time_zone();
            let zone = recurrence::time_zone(&time_zone).map_err(ToolOutput::error)?;
            Asked::Repeating(RecurringPlan {
                next_run: recurrence::next_after(&recurrence, &zone, now_ms()),
                recurrence,
                time_zone,
                base: input.base.filter(|b| !b.trim().is_empty()),
                fetch_first: input.fetch_first,
            })
        }
        None => Asked::Once(input.when.trigger(inner, agent)?),
    };
    let title = input
        .title
        .filter(|t| !t.trim().is_empty())
        .unwrap_or_else(|| title_from(&input.prompt));
    Ok((title, input.prompt, asked))
}

pub(crate) async fn list_threads(inner: &Inner, agent: &Agent, call: &PendingCall) -> ToolOutput {
    let tool_call = ToolCall {
        id: call.id.clone(),
        name: LIST_TOOL_NAME.into(),
        title: "List threads".into(),
        detail: None,
        child_agent_id: None,
        description: None,
    };
    agent.emit(&inner.emitter, AgentEvent::ToolStarted { call: tool_call });
    let mut threads: Vec<Arc<Agent>> = inner
        .threads()
        .into_iter()
        .filter(|t| t.info.project_id == agent.info.project_id)
        .collect();
    threads.sort_by_key(|t| std::cmp::Reverse(t.last_activity()));
    let now = now_ms();
    let mut lines = vec![format!(
        "It's {} now. Threads in this project, most recently active first:",
        clock::format_local(now)
    )];
    for thread in threads.iter().take(MAX_LISTED) {
        lines.push(line(inner, agent, thread, now).await);
    }
    if threads.len() > MAX_LISTED {
        lines.push(format!(
            "…and {} older threads.",
            threads.len() - MAX_LISTED
        ));
    }
    let output = ToolOutput::ok(lines.join("\n"), format!("{} threads", threads.len()));
    finish_call(inner, agent, &call.id, &output);
    output
}

/// `- t_ab12 “UI refactor” · running · active 3 min ago · branch … · <summary>`
async fn line(inner: &Inner, caller: &Agent, thread: &Agent, now: u64) -> String {
    let state = inner.dep_state(thread).await;
    let (summary, waits_for) = {
        let conversation = thread.conversation.lock().await;
        match pending_in(&conversation) {
            Some(schedule) => (
                format!("waits to run: {}", first_line(&schedule.prompt)),
                dependency_ids(&schedule.trigger).len(),
            ),
            None => (first_line(&conversation.last_reply()), 0),
        }
    };
    let mut parts = vec![
        format!("- {} “{}”", thread.info.id, thread.title()),
        state.label().to_owned(),
    ];
    if thread.info.id == caller.info.root_id {
        parts.push("this thread".into());
    }
    if state != DepState::Scheduled {
        parts.push(format!(
            "active {}",
            ago(now.saturating_sub(thread.last_activity()))
        ));
    } else if waits_for > 0 {
        parts.push(format!("waits for {waits_for} thread(s)"));
    }
    if let Some(branch) = &thread.info.branch {
        parts.push(format!("branch {branch}"));
    }
    if !summary.is_empty() {
        parts.push(summary);
    }
    parts.join(" · ")
}

fn first_line(text: &str) -> String {
    let line = text
        .lines()
        .map(str::trim)
        .find(|l| !l.is_empty())
        .unwrap_or("");
    if line.chars().count() <= MAX_SUMMARY_CHARS {
        return line.to_owned();
    }
    let cut: String = line.chars().take(MAX_SUMMARY_CHARS).collect();
    format!("{cut}…")
}

fn ago(ms: u64) -> String {
    let minutes = ms / 60_000;
    match minutes {
        0 => "just now".into(),
        1..=59 => format!("{minutes} min ago"),
        60..=1439 => format!("{} h ago", minutes / 60),
        _ => format!("{} days ago", minutes / 1440),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn summaries_are_one_short_line() {
        assert_eq!(
            first_line("\n  Done: refactored.\nMore"),
            "Done: refactored."
        );
        assert!(first_line(&"x".repeat(500)).ends_with('…'));
        assert_eq!(ago(30_000), "just now");
        assert_eq!(ago(3 * 60_000), "3 min ago");
        assert_eq!(ago(3 * 3_600_000), "3 h ago");
    }
}
