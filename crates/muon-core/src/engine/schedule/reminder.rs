//! Reminders (docs/scheduled-threads.md §8): a message for the user once a
//! trigger is met. A thread's agent sets one with `schedule_reminder`. It
//! lives in that thread's record and waits by the same rules as a scheduled
//! thread. When it fires, the user is notified and the thread's transcript
//! gets a quiet line; nothing starts and no model is called. Unlike
//! `schedule_thread` there's no confirmation card: the user asked for it in
//! plain words, and nothing runs.

use std::sync::Arc;

use anyhow::{Result, bail};
use serde::Deserialize;
use serde_json::{Value, json};

use super::tools::{When, with_trigger};
use super::trigger::{self, Evaluation, Verdict};
use super::{Inner, capitalized, clock, dep_or_deleted, drop_threads};
use crate::engine::agent::Agent;
use crate::engine::runner::{PendingCall, finish_call};
use crate::engine::{Engine, new_id};
use crate::protocol::{
    AgentEvent, Millis, Reminder, ScheduleCondition, ScheduleState, ToolCall, WaitFor,
};
use crate::tools::{self, ToolOutput};

pub(crate) const TOOL_NAME: &str = "schedule_reminder";

pub(crate) fn definition() -> Value {
    tools::definition(
        TOOL_NAME,
        "Remind or notify the user later: Muon shows `message` as a notification at a time, \
         after other threads finish, or both, and adds it to this thread. Use it for \"in 10 \
         minutes remind me to…\", \"notify me when the refactor is done\" and other nudges \
         where nothing needs to run; use `schedule_thread` for work. It survives Muon \
         restarting, shows in the sidebar's Scheduled group and makes no model calls. Never \
         use `sleep`, background timers, `at`/`cron` or `osascript` notifications instead. \
         For a time, pass `in_minutes` for relative times, or `at`; for threads, find their \
         ids with `list_threads`.",
        json!({
            "type": "object",
            "properties": with_trigger(json!({
                "message": {"type": "string", "description": "What the notification says, short and in the user's words, e.g. \"Hi\" or \"Check the deploy\""}
            })),
            "required": ["message"]
        }),
    )
}

#[derive(Deserialize)]
struct ReminderInput {
    message: String,
    #[serde(flatten)]
    when: When,
}

/// Set a reminder on the agent's thread. It's set at once: the result says when it fires.
pub(crate) async fn run(inner: &Arc<Inner>, agent: &Arc<Agent>, call: &PendingCall) -> ToolOutput {
    let reminder = match parse(inner, agent, call.input.clone()) {
        Ok(reminder) => reminder,
        Err(error) => return error,
    };
    let tool_call = ToolCall {
        id: call.id.clone(),
        name: TOOL_NAME.into(),
        title: format!("Reminder: {}", reminder.message),
        detail: None,
        child_agent_id: None,
        description: None,
    };
    agent.emit(&inner.emitter, AgentEvent::ToolStarted { call: tool_call });
    let when = inner.describe(&reminder.trigger, true);
    let summary = inner.describe(&reminder.trigger, false);
    let message = reminder.message.clone();
    agent
        .conversation
        .lock()
        .await
        .reminders
        .push(reminder.clone());
    agent.emit(&inner.emitter, AgentEvent::ReminderSet { reminder });
    inner.save(agent).await;
    inner.schedules.track(&agent.info.id);
    inner.schedules.wake();
    let output = ToolOutput::ok(
        format!(
            "Reminder set: Muon notifies the user “{message}” {when}. It fires on its own, even \
             after Muon restarts, and the user can cancel it from the sidebar. Don't wait for it \
             or set another timer."
        ),
        summary,
    );
    finish_call(inner, agent, &call.id, &output);
    output
}

#[allow(clippy::result_large_err)]
fn parse(inner: &Inner, agent: &Agent, input: Value) -> Result<Reminder, ToolOutput> {
    let input: ReminderInput = tools::parse_input(input)?;
    let message = input.message.trim();
    if message.is_empty() {
        return Err(ToolOutput::error("`message` is empty."));
    }
    let trigger = input.when.trigger(inner, agent)?;
    // The person who asked for it: the turn's author, or whoever's Muon runs it.
    let people = inner.turn_people(agent);
    Ok(Reminder {
        id: new_id("r"),
        message: message.to_owned(),
        trigger,
        state: ScheduleState::Waiting,
        blocked_reason: None,
        set_by: people.author.or(people.loop_owner),
    })
}

impl Engine {
    /// Drop a reminder before it fires.
    pub async fn cancel_reminder(&self, thread_id: &str, reminder_id: &str) -> Result<()> {
        let thread = self.inner.agent(thread_id)?;
        if self
            .inner
            .take_reminder(&thread, reminder_id)
            .await
            .is_none()
        {
            bail!("This reminder already went off or was cancelled");
        }
        let event = AgentEvent::ReminderCancelled {
            reminder_id: reminder_id.to_owned(),
        };
        thread.emit(&self.inner.emitter, event);
        self.inner.save(&thread).await;
        Ok(())
    }
}

impl Inner {
    /// Look at one of `thread`'s reminders: fire, block or unblock it.
    pub(super) async fn check_reminder(
        &self,
        thread: &Agent,
        reminder: &Reminder,
        now: Millis,
        last_check: Millis,
    ) {
        let deps = self.dependencies(&reminder.trigger).await;
        let Evaluation { verdict, deleted } = trigger::evaluate(
            &reminder.trigger,
            |id| dep_or_deleted(&deps, id),
            now,
            last_check,
        );
        if !deleted.is_empty() {
            self.change_reminder(thread, &reminder.id, |r| {
                drop_threads(&mut r.trigger, &deleted);
            })
            .await;
        }
        let held = self.schedules.is_held(&reminder.id);
        match verdict {
            Verdict::Ready { reason } if !held => {
                self.fire_reminder(thread, &reminder.id, capitalized(&reason))
                    .await;
            }
            Verdict::Ready { .. } => {}
            Verdict::Waiting => {
                if reminder.state == ScheduleState::Blocked && !held {
                    self.change_reminder(thread, &reminder.id, |r| {
                        r.state = ScheduleState::Waiting;
                        r.blocked_reason = None;
                    })
                    .await;
                }
            }
            Verdict::Blocked { reason, hold } => {
                if hold {
                    self.schedules.hold(&reminder.id);
                }
                if reminder.blocked_reason.as_deref() != Some(reason.as_str()) {
                    self.change_reminder(thread, &reminder.id, |r| {
                        r.state = ScheduleState::Blocked;
                        r.blocked_reason = Some(reason);
                    })
                    .await;
                }
            }
        }
    }

    /// Notify the user: the thread's transcript gets the line, and the UI the notification.
    async fn fire_reminder(&self, thread: &Agent, id: &str, reason: String) {
        let Some(reminder) = self.take_reminder(thread, id).await else {
            return;
        };
        let event = AgentEvent::ReminderFired {
            reminder_id: reminder.id,
            message: reminder.message,
            reason,
        };
        thread.emit(&self.emitter, event);
        self.save(thread).await;
    }

    /// Remove a reminder that hasn't fired from `thread`.
    async fn take_reminder(&self, thread: &Agent, id: &str) -> Option<Reminder> {
        let mut conversation = thread.conversation.lock().await;
        let index = conversation.reminders.iter().position(|r| r.id == id)?;
        self.schedules.release(id);
        Some(conversation.reminders.remove(index))
    }

    /// Change a reminder that hasn't fired, and announce it whole.
    async fn change_reminder(&self, thread: &Agent, id: &str, change: impl FnOnce(&mut Reminder)) {
        let reminder = {
            let mut conversation = thread.conversation.lock().await;
            let Some(reminder) = conversation.reminders.iter_mut().find(|r| r.id == id) else {
                return;
            };
            change(reminder);
            reminder.clone()
        };
        thread.emit(&self.emitter, AgentEvent::ReminderSet { reminder });
        self.save(thread).await;
    }

    /// When a trigger fires: "at 18:10", "after “UI refactor” finishes", or both
    /// ("after … finishes, not before 18:10"). `long` adds the date and offset, for the agent.
    fn describe(&self, trigger: &[ScheduleCondition], long: bool) -> String {
        let mut after = None;
        let mut at = None;
        for condition in trigger {
            match condition {
                ScheduleCondition::AfterThreads { thread_ids, when } => {
                    let titles: Vec<String> = thread_ids
                        .iter()
                        .map(|id| match self.agent(id) {
                            Ok(thread) => format!("“{}”", thread.title()),
                            Err(_) => id.clone(),
                        })
                        .collect();
                    after = Some(match (titles.as_slice(), when) {
                        ([one], _) => format!("after {one} finishes"),
                        (_, WaitFor::AllDone) => format!("after {} finish", titles.join(", ")),
                        (_, WaitFor::AnyDone) => {
                            format!("after the first of {} finishes", titles.join(", "))
                        }
                    });
                }
                ScheduleCondition::At { time } => {
                    at = Some(if long {
                        clock::format_local(*time)
                    } else {
                        clock::format_time(*time)
                    });
                }
            }
        }
        match (after, at) {
            (Some(after), Some(at)) => format!("{after}, not before {at}"),
            (Some(after), None) => after,
            (None, Some(at)) => format!("at {at}"),
            (None, None) => String::new(),
        }
    }
}
