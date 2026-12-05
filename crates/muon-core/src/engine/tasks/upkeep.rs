//! Nudges that keep task lists current. Agents tend to plan, then stop
//! updating the list, so the user watches a stale plan. Two reminders, both
//! delivered as notes at the agent's next step:
//!
//! - after `STEPS_BEFORE_REMINDER` tool calls without a `tasks` call while
//!   tasks are open (pending or in progress), naming where the plan stands;
//! - once per turn, when the agent ends its turn with a task in progress.

use serde_json::Value;

use super::TOOL_NAME;
use crate::engine::Inner;
use crate::engine::agent::Agent;
use crate::engine::runner::PendingCall;
use crate::protocol::{Task, TaskStatus};

/// Tool calls without touching the list before the agent is reminded of it.
pub(crate) const STEPS_BEFORE_REMINDER: usize = 8;

/// How the turn-end reminder starts; also how a subagent's report is found around it.
const TURN_END_REMINDER: &str = "[Muon] You're ending your turn while";

/// One agent run's reminder state: a turn of a thread, or a subagent's run.
#[derive(Default)]
pub(crate) struct Upkeep {
    /// Tool calls since the agent last called `tasks` (or was last reminded).
    steps: usize,
    reminded_at_end: bool,
}

impl Upkeep {
    /// Count a round of tool calls, and leave a reminder once enough have gone
    /// by without a `tasks` call while tasks are open.
    pub(crate) fn after_calls(&mut self, inner: &Inner, agent: &Agent, calls: &[PendingCall]) {
        if calls.iter().any(|call| call.name == TOOL_NAME) {
            self.steps = 0;
            return;
        }
        self.steps += calls.len();
        if self.steps < STEPS_BEFORE_REMINDER {
            return;
        }
        // Counting starts over either way: with nothing open there's nothing to remind of yet.
        let tasks = inner.tasks.get(&inner.emitter, &agent.info.id);
        if let Some(note) = step_note(&tasks, self.steps) {
            inner.leave_note(&agent.info.id, note);
        }
        self.steps = 0;
    }

    /// Before the agent ends its turn: with a task still in progress, leave a
    /// reminder and return true so the loop gives it one more step. Once per
    /// run, so the turn always ends.
    pub(crate) fn remind_at_turn_end(&mut self, inner: &Inner, agent: &Agent) -> bool {
        if self.reminded_at_end {
            return false;
        }
        let tasks = inner.tasks.get(&inner.emitter, &agent.info.id);
        let Some(note) = turn_end_note(&tasks) else {
            return false;
        };
        self.reminded_at_end = true;
        inner.leave_note(&agent.info.id, note);
        true
    }
}

fn step_note(tasks: &[Task], steps: usize) -> Option<String> {
    let standing = match tasks.iter().find(|t| t.status == TaskStatus::InProgress) {
        Some(current) => format!("{} is still in progress", label(current)),
        None => {
            let next = tasks.iter().find(|t| t.status == TaskStatus::Pending)?;
            format!("nothing is in progress and {} is next", label(next))
        }
    };
    Some(format!(
        "[Muon] You haven't updated your task list in {steps} steps; {standing}. Update it if that's out of date."
    ))
}

fn turn_end_note(tasks: &[Task]) -> Option<String> {
    let open: Vec<String> = tasks
        .iter()
        .filter(|t| t.status == TaskStatus::InProgress)
        .map(label)
        .collect();
    let (verb, which) = match open.len() {
        0 => return None,
        1 => ("is", "it"),
        _ => ("are", "each"),
    };
    Some(format!(
        "{TURN_END_REMINDER} {} {verb} still in progress. Mark {which} done, blocked (with a note) or cancelled with `tasks`, then end your turn. Your reply above stands; don't repeat it.",
        open.join(", "),
    ))
}

fn label(task: &Task) -> String {
    format!("#{} \"{}\"", task.id, task.title)
}

/// What an agent ended its run with, from that run's messages. After a
/// turn-end reminder, its reply before the reminder is the real one; anything
/// it said after is added below.
pub(crate) fn final_reply(run: &[Value]) -> String {
    let last_reply = |messages: &[Value]| {
        messages
            .iter()
            .rev()
            .find(|m| m["role"] == "assistant")
            .map(reply_text)
            .unwrap_or_default()
    };
    let Some(at) = run.iter().rposition(is_turn_end_reminder) else {
        return last_reply(run);
    };
    let parts = [last_reply(&run[..at]), last_reply(&run[at..])];
    let parts: Vec<&str> = parts
        .iter()
        .map(|p| p.trim())
        .filter(|p| !p.is_empty())
        .collect();
    parts.join("\n\n")
}

fn is_turn_end_reminder(message: &Value) -> bool {
    message["role"] == "user"
        && message["content"].as_array().is_some_and(|blocks| {
            blocks.iter().any(|b| {
                b["text"]
                    .as_str()
                    .is_some_and(|t| t.starts_with(TURN_END_REMINDER))
            })
        })
}

fn reply_text(message: &Value) -> String {
    let blocks = message["content"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default();
    let text: Vec<&str> = blocks
        .iter()
        .filter(|b| b["type"] == "text")
        .filter_map(|b| b["text"].as_str())
        .collect();
    text.join("\n\n")
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn task(id: u32, title: &str, status: TaskStatus) -> Task {
        Task {
            id,
            title: title.into(),
            detail: None,
            status,
            note: None,
        }
    }

    #[test]
    fn step_note_names_the_task_in_progress_or_the_next_one() {
        use TaskStatus::*;
        let working = [task(1, "Read", Done), task(2, "Write tests", InProgress)];
        assert_eq!(
            step_note(&working, 8).unwrap(),
            "[Muon] You haven't updated your task list in 8 steps; #2 \"Write tests\" is still in progress. Update it if that's out of date."
        );
        let between = [task(1, "Read", Done), task(2, "Ship", Pending)];
        assert!(
            step_note(&between, 9)
                .unwrap()
                .contains("nothing is in progress and #2 \"Ship\" is next")
        );
        let settled = [
            task(1, "Read", Done),
            task(2, "Ask", Blocked),
            task(3, "X", Cancelled),
        ];
        assert_eq!(step_note(&settled, 8), None);
    }

    #[test]
    fn turn_end_note_lists_every_task_in_progress() {
        use TaskStatus::*;
        assert_eq!(turn_end_note(&[task(1, "Read", Pending)]), None);
        let one = turn_end_note(&[task(1, "Read", InProgress)]).unwrap();
        assert!(one.starts_with("[Muon] You're ending your turn while #1 \"Read\" is still in progress. Mark it done"), "{one}");
        let two = turn_end_note(&[task(1, "A", InProgress), task(2, "B", InProgress)]).unwrap();
        assert!(
            two.contains("#1 \"A\", #2 \"B\" are still in progress. Mark each done"),
            "{two}"
        );
    }

    #[test]
    fn the_reply_before_a_turn_end_reminder_is_kept() {
        let text = |role: &str, text: &str| json!({"role": role, "content": [{"type": "text", "text": text}]});
        let run = [text("user", "Do it"), text("assistant", "Report")];
        assert_eq!(final_reply(&run), "Report");

        let note = turn_end_note(&[task(1, "Read", TaskStatus::InProgress)]).unwrap();
        let reminded = [
            text("user", "Do it"),
            text("assistant", "Report"),
            text("user", &note),
            json!({"role": "assistant", "content": [{"type": "tool_use", "id": "t", "name": "tasks", "input": {}}]}),
            json!({"role": "user", "content": [{"type": "tool_result", "tool_use_id": "t", "content": "ok"}]}),
            text("assistant", ""),
        ];
        assert_eq!(final_reply(&reminded), "Report");
        let mut added = reminded.to_vec();
        added[5] = text("assistant", "Also: the build is slow.");
        assert_eq!(final_reply(&added), "Report\n\nAlso: the build is slow.");
    }
}
