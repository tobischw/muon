//! Scheduled threads (docs/scheduled-threads.md): threads that wait for other
//! threads, or a time, before they run their prompt. A pending one is a real
//! thread with a worktree and no turns. The scheduler looks at every pending
//! schedule whenever a thread's lifecycle changes (and on a slow timer), and
//! fires one by queuing its prompt with a note about what it waited for.
//! Until then it makes no model calls. Reminders (`reminder`) wait the same
//! way, but only notify the user when they fire.

mod clock;
mod cron;
mod fire;
mod recurrence;
mod recurring;
mod reminder;
mod tools;
mod trigger;

pub(crate) use reminder::{
    TOOL_NAME as REMINDER_TOOL_NAME, definition as reminder_definition, run as set_reminder,
};
pub(crate) use tools::{LIST_TOOL_NAME, TOOL_NAME, definition, list_definition, list_threads, run};

use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, Weak};
use std::time::Duration;

use anyhow::{Result, bail};
use tokio::sync::Notify;
use tokio_util::sync::CancellationToken;

use self::trigger::{Dep, DepState, Evaluation, Verdict};
use super::agent::{Agent, Conversation};
use super::{Engine, EventSink, Inner, new_id, title_from};
use crate::git;
use crate::pending::Pending;
use crate::protocol::{
    AgentEvent, AgentId, AgentInfo, AgentKind, AgentOptions, AgentStatus, EngineEvent, Envelope,
    MemberId, Millis, Project, ProjectId, RecurringRequest, RecurringSchedule, Schedule,
    ScheduleBase, ScheduleCondition, ScheduleEdit, ScheduleProposal, ScheduleRequest,
    ScheduleState, now_ms,
};

/// How often pending schedules are looked at even without news: a safety net
/// for a turn that was still settling when its `Idle` arrived.
const SAFETY_TICK: Duration = Duration::from_secs(10);

/// A time a little in the past still counts (the user picked "now").
const PAST_TIME_SLACK: u64 = 60_000;

pub(crate) struct Scheduler {
    /// Rung on every lifecycle event; the scheduler's loop waits on it.
    wake: Arc<Notify>,
    /// Threads whose schedule or reminders haven't fired, so a check doesn't visit every thread.
    pending: Mutex<HashSet<AgentId>>,
    /// Scheduled threads and reminders held for the user even once their
    /// trigger is met (a time that passed while Muon was closed).
    held: Mutex<HashSet<String>>,
    /// Agents' `schedule_thread` proposals waiting for the user.
    proposals: Mutex<HashMap<String, Proposal>>,
    /// What each proposal created, or `None` when the user cancelled it.
    answers: Pending<Option<Confirmed>>,
    /// When pending schedules were last looked at; 0 until the first look.
    last_check: AtomicU64,
    /// Muon is closing: nothing fires any more.
    stopped: CancellationToken,
    /// How far tests moved the scheduler's clock on, to play out a wait without waiting.
    #[cfg(test)]
    skipped: AtomicU64,
}

/// What confirming a proposal created.
pub(crate) enum Confirmed {
    Thread(AgentId),
    Recurring(Box<RecurringSchedule>),
}

/// A proposal and the agent that made it.
struct Proposal {
    proposal: ScheduleProposal,
    by: Arc<Agent>,
}

impl Default for Scheduler {
    fn default() -> Self {
        Self {
            wake: Arc::new(Notify::new()),
            pending: Mutex::default(),
            held: Mutex::default(),
            proposals: Mutex::default(),
            answers: Pending::new("schedule"),
            last_check: AtomicU64::new(0),
            stopped: CancellationToken::new(),
            #[cfg(test)]
            skipped: AtomicU64::new(0),
        }
    }
}

impl Scheduler {
    /// `sink`, also waking the scheduler whenever an agent's lifecycle changes.
    pub fn watch(&self, sink: Arc<dyn EventSink>) -> Arc<dyn EventSink> {
        Arc::new(WakingSink {
            sink,
            wake: self.wake.clone(),
        })
    }

    /// Stop firing schedules, as Muon closes. Those due by then fire on the next launch.
    pub fn stop(&self) {
        self.stopped.cancel();
    }

    pub(super) fn wake(&self) {
        self.wake.notify_one();
    }

    fn track(&self, thread: &str) {
        let mut pending = self.pending.lock().expect("schedule lock");
        pending.insert(thread.to_owned());
    }

    fn forget(&self, thread: &str) {
        self.pending.lock().expect("schedule lock").remove(thread);
        self.release(thread);
    }

    fn hold(&self, id: &str) {
        self.held
            .lock()
            .expect("schedule lock")
            .insert(id.to_owned());
    }

    fn release(&self, id: &str) {
        self.held.lock().expect("schedule lock").remove(id);
    }

    fn pending(&self) -> Vec<AgentId> {
        let pending = self.pending.lock().expect("schedule lock");
        pending.iter().cloned().collect()
    }

    fn is_held(&self, id: &str) -> bool {
        self.held.lock().expect("schedule lock").contains(id)
    }

    /// The time triggers are measured against.
    fn now(&self) -> Millis {
        #[cfg(test)]
        let skipped = self.skipped.load(Ordering::Relaxed);
        #[cfg(not(test))]
        let skipped = 0;
        now_ms() + skipped
    }

    /// Move the clock on by `by` and look again, as if that much time had passed.
    #[cfg(test)]
    pub(crate) fn skip(&self, by: Duration) {
        let by = u64::try_from(by.as_millis()).unwrap_or(u64::MAX);
        self.skipped.fetch_add(by, Ordering::Relaxed);
        self.wake();
    }

    /// Move the clock on to `at` (if it's ahead) and look again.
    #[cfg(test)]
    pub(crate) fn skip_to(&self, at: Millis) {
        let now = self.now();
        if at > now {
            self.skip(Duration::from_millis(at - now));
        }
    }
}

/// Forwards every event and wakes the scheduler on the ones that can meet a trigger.
struct WakingSink {
    sink: Arc<dyn EventSink>,
    wake: Arc<Notify>,
}

impl EventSink for WakingSink {
    fn emit(&self, envelope: &Envelope) {
        let lifecycle = matches!(
            envelope.event,
            AgentEvent::Status { .. }
                | AgentEvent::Archived { .. }
                | AgentEvent::Deleted
                | AgentEvent::Finished { .. }
                | AgentEvent::Checkpoint { .. }
        );
        if lifecycle {
            self.wake.notify_one();
        }
        self.sink.emit(envelope);
    }

    fn engine_event(&self, event: &EngineEvent) {
        self.sink.engine_event(event);
    }
}

/// Look at pending schedules on every wake and timer, until the engine is dropped.
/// Schedules met while Muon was closed fire on the first look.
pub(super) fn start(inner: Weak<Inner>) {
    let Some((wake, stopped)) = inner
        .upgrade()
        .map(|i| (i.schedules.wake.clone(), i.schedules.stopped.clone()))
    else {
        return;
    };
    tokio::spawn(async move {
        if let Some(inner) = inner.upgrade() {
            inner.find_pending_schedules().await;
        }
        loop {
            let Some(engine) = inner.upgrade().filter(|_| !stopped.is_cancelled()) else {
                break;
            };
            let next = engine.check_schedules().await;
            let next = engine.check_recurring().await.map_or(next, |r| next.min(r));
            drop(engine);
            tokio::select! {
                _ = wake.notified() => {}
                _ = tokio::time::sleep(next) => {}
                _ = stopped.cancelled() => break,
            }
        }
    });
}

/// Threads' own agents schedule threads; subagents, context agents and scouts don't.
pub(crate) fn offered(agent: &Agent) -> bool {
    agent.inbox().is_some()
        && !agent.own_tools_only
        && matches!(agent.info.kind, AgentKind::Thread | AgentKind::Fork)
}

/// What the user or an agent asked to schedule.
struct NewSchedule {
    title: Option<String>,
    prompt: String,
    trigger: Vec<ScheduleCondition>,
    options: AgentOptions,
    scheduled_by: Option<AgentId>,
}

impl Engine {
    /// Create a scheduled thread from the composer. It starts once `request.trigger` is met.
    pub async fn schedule_thread(
        &self,
        project_id: &str,
        request: ScheduleRequest,
    ) -> Result<AgentId> {
        let project = self.inner.project(project_id)?;
        let trigger = self
            .inner
            .check_trigger(&project.id, request.trigger, None)
            .map_err(anyhow::Error::msg)?;
        let new = NewSchedule {
            title: request.title,
            prompt: request.prompt,
            trigger,
            options: request.options,
            scheduled_by: None,
        };
        self.inner.create_scheduled_thread(&project, new).await
    }

    /// Change a schedule that hasn't fired. A blocked one waits again.
    pub async fn update_schedule(&self, thread_id: &str, edit: ScheduleEdit) -> Result<()> {
        let thread = self.inner.agent(thread_id)?;
        let trigger = match edit.trigger {
            Some(trigger) => {
                let project = &thread.info.project_id;
                let checked = self.inner.check_trigger(project, trigger, Some(thread_id));
                Some(checked.map_err(anyhow::Error::msg)?)
            }
            None => None,
        };
        let base = match &trigger {
            Some(trigger) => {
                let project = self.inner.project(&thread.info.project_id)?;
                Some(self.inner.planned_base(&project, trigger).await)
            }
            None => None,
        };
        let schedule = {
            let mut conversation = thread.conversation.lock().await;
            let Some(schedule) = pending_mut(&mut conversation) else {
                bail!("This thread isn't waiting to start");
            };
            let mut changed = false;
            if let Some(prompt) = edit.prompt.filter(|p| !p.trim().is_empty()) {
                schedule.prompt = prompt;
                changed = true;
            }
            if let Some(trigger) = trigger {
                schedule.trigger = trigger;
                changed = true;
            }
            // Whoever changes what it does or when becomes its payer.
            if changed {
                schedule.payer = acting_member();
            }
            if let Some(base) = base {
                schedule.base = base;
            }
            schedule.state = ScheduleState::Waiting;
            schedule.blocked_reason = None;
            schedule.clone()
        };
        self.inner.schedules.release(thread_id);
        thread.emit(
            &self.inner.emitter,
            AgentEvent::ScheduleChanged { schedule },
        );
        self.inner.save(&thread).await;
        if let Some(title) = edit.title.filter(|t| !t.trim().is_empty()) {
            self.rename_thread(thread_id, &title).await?;
        }
        self.inner.schedules.wake();
        Ok(())
    }

    /// Drop a scheduled thread that hasn't started. It never ran, so nothing is kept.
    pub async fn cancel_schedule(&self, thread_id: &str) -> Result<()> {
        self.inner.pending_thread(thread_id).await?;
        self.inner.schedules.forget(thread_id);
        self.delete_thread(thread_id).await
    }

    /// Start a scheduled thread now, whatever it waits for (also "Run anyway" when blocked).
    pub async fn run_now(&self, thread_id: &str) -> Result<()> {
        let thread = self.inner.pending_thread(thread_id).await?;
        self.inner.fire(&thread, "Started by you".into()).await
    }

    /// Answer an agent's `schedule_thread` proposal: `None` cancels it, an edit
    /// (maybe empty) confirms it with those changes. Returns the new thread.
    pub async fn resolve_schedule_proposal(
        &self,
        proposal_id: &str,
        edit: Option<ScheduleEdit>,
    ) -> Result<Option<AgentId>> {
        let Some(Proposal { proposal, by }) = self.inner.schedules.take_proposal(proposal_id)
        else {
            bail!("This schedule is no longer waiting for an answer");
        };
        let confirmed = match edit {
            None => None,
            Some(edit) => match self.inner.confirm(&proposal, &by, edit).await {
                Ok(confirmed) => Some(confirmed),
                Err(e) => {
                    // Still unanswered: the user can fix it and confirm again.
                    let entry = Proposal { proposal, by };
                    let mut proposals = self.inner.schedules.proposals.lock().expect("lock");
                    proposals.insert(proposal_id.to_owned(), entry);
                    return Err(e);
                }
            },
        };
        let (thread, recurring_id) = match &confirmed {
            Some(Confirmed::Thread(thread)) => (Some(thread.clone()), None),
            Some(Confirmed::Recurring(schedule)) => (None, Some(schedule.id.clone())),
            None => (None, None),
        };
        let event = AgentEvent::ScheduleProposalResolved {
            proposal_id: proposal_id.to_owned(),
            thread_id: thread.clone(),
            recurring_id,
        };
        by.emit(&self.inner.emitter, event);
        self.inner.schedules.answers.resolve(proposal_id, confirmed);
        Ok(thread)
    }
}

impl Scheduler {
    fn take_proposal(&self, id: &str) -> Option<Proposal> {
        self.proposals.lock().expect("schedule lock").remove(id)
    }
}

impl Inner {
    /// Remember which restored threads still wait to start or have reminders.
    async fn find_pending_schedules(&self) {
        for thread in self.threads() {
            let conversation = thread.conversation.lock().await;
            if pending_in(&conversation).is_some() || !conversation.reminders.is_empty() {
                self.schedules.track(&thread.info.id);
            }
        }
    }

    /// Every thread (not subagents or context agents).
    fn threads(&self) -> Vec<Arc<Agent>> {
        let agents = self.agents.lock().expect("agents lock");
        agents
            .values()
            .filter(|a| a.inbox().is_some())
            .filter(|a| matches!(a.info.kind, AgentKind::Thread | AgentKind::Fork))
            .cloned()
            .collect()
    }

    /// A scheduled thread that hasn't fired.
    async fn pending_thread(&self, id: &str) -> Result<Arc<Agent>> {
        let thread = self.agent(id)?;
        if pending_schedule(&thread).await.is_none() {
            bail!("This thread isn't waiting to start");
        }
        Ok(thread)
    }

    /// Look at every pending schedule and reminder: fire, block or unblock
    /// it. Returns how long until the next look is due anyway.
    async fn check_schedules(self: &Arc<Self>) -> Duration {
        let now = self.schedules.now();
        let last_check = self.schedules.last_check.swap(now, Ordering::Relaxed);
        let mut next = SAFETY_TICK;
        for id in self.schedules.pending() {
            let Ok(thread) = self.agent(&id) else {
                self.schedules.forget(&id);
                continue;
            };
            let (schedule, reminders, archived) = {
                let conversation = thread.conversation.lock().await;
                let schedule = pending_in(&conversation).cloned();
                (
                    schedule,
                    conversation.reminders.clone(),
                    conversation.archived,
                )
            };
            if schedule.is_none() && reminders.is_empty() {
                self.schedules.forget(&id);
                continue;
            }
            // Moved to Done before it started: it waits there until reopened.
            // Reminders fire wherever their thread is.
            let schedule = schedule.filter(|_| !archived);
            let triggers = schedule.iter().map(|s| &s.trigger);
            for condition in triggers
                .chain(reminders.iter().map(|r| &r.trigger))
                .flatten()
            {
                if let ScheduleCondition::At { time } = condition
                    && *time > now
                {
                    next = next.min(Duration::from_millis(time - now));
                }
            }
            if let Some(schedule) = &schedule {
                self.check_schedule(&thread, schedule, now, last_check)
                    .await;
            }
            for reminder in &reminders {
                self.check_reminder(&thread, reminder, now, last_check)
                    .await;
            }
        }
        next
    }

    async fn check_schedule(
        self: &Arc<Self>,
        thread: &Arc<Agent>,
        schedule: &Schedule,
        now: u64,
        last_check: u64,
    ) {
        let deps = self.dependencies(&schedule.trigger).await;
        let Evaluation { verdict, deleted } = trigger::evaluate(
            &schedule.trigger,
            |id| dep_or_deleted(&deps, id),
            now,
            last_check,
        );
        if !deleted.is_empty() {
            self.drop_deleted(thread, &deleted).await;
        }
        let held = self.schedules.is_held(&thread.info.id);
        match verdict {
            Verdict::Ready { reason } if !held => {
                if let Err(e) = self.fire(thread, capitalized(&reason)).await {
                    tracing::warn!("couldn't start scheduled thread {}: {e:#}", thread.info.id);
                }
            }
            Verdict::Ready { .. } => {}
            Verdict::Waiting => {
                if schedule.state == ScheduleState::Blocked && !held {
                    self.set_blocked(thread, None).await;
                }
            }
            Verdict::Blocked { reason, hold } => {
                if hold {
                    self.schedules.hold(&thread.info.id);
                }
                if schedule.blocked_reason.as_deref() != Some(reason.as_str()) {
                    self.set_blocked(thread, Some(reason)).await;
                }
            }
        }
    }

    /// Block a schedule with `reason`, or (`None`) let it wait again.
    async fn set_blocked(&self, thread: &Agent, reason: Option<String>) {
        let schedule = {
            let mut conversation = thread.conversation.lock().await;
            let Some(schedule) = pending_mut(&mut conversation) else {
                return;
            };
            schedule.state = match reason {
                Some(_) => ScheduleState::Blocked,
                None => ScheduleState::Waiting,
            };
            schedule.blocked_reason = reason.clone();
            schedule.clone()
        };
        let event = match reason {
            Some(reason) => AgentEvent::ScheduleBlocked { reason },
            None => AgentEvent::ScheduleChanged { schedule },
        };
        thread.emit(&self.emitter, event);
        self.save(thread).await;
    }

    /// Stop waiting for deleted threads, and say so.
    async fn drop_deleted(&self, thread: &Agent, deleted: &[AgentId]) {
        let schedule = {
            let mut conversation = thread.conversation.lock().await;
            let Some(schedule) = pending_mut(&mut conversation) else {
                return;
            };
            drop_threads(&mut schedule.trigger, deleted);
            schedule.clone()
        };
        let message = match deleted.len() {
            1 => "A thread this one waited for was deleted, so it no longer waits for it.".into(),
            n => format!(
                "{n} threads this one waited for were deleted, so it no longer waits for them."
            ),
        };
        thread.emit(&self.emitter, AgentEvent::Notice { message });
        thread.emit(&self.emitter, AgentEvent::ScheduleChanged { schedule });
        self.save(thread).await;
    }

    /// Where each thread `trigger` waits for is.
    async fn dependencies(&self, trigger: &[ScheduleCondition]) -> HashMap<AgentId, Dep> {
        let mut deps = HashMap::new();
        for id in dependency_ids(trigger) {
            let dep = match self.agent(&id) {
                Ok(agent) => Dep {
                    id: id.clone(),
                    title: agent.title(),
                    state: self.dep_state(&agent).await,
                },
                Err(_) => dep_or_deleted(&HashMap::new(), &id),
            };
            deps.insert(id, dep);
        }
        deps
    }

    /// Where a thread is, as a schedule waiting for it sees it. Watching a
    /// thread means its subagents too: it's done only when none is running.
    async fn dep_state(&self, thread: &Agent) -> DepState {
        let settled = {
            let conversation = thread.conversation.lock().await;
            if pending_in(&conversation).is_some() {
                return DepState::Scheduled;
            }
            if conversation.archived {
                return DepState::Done;
            }
            // `Idle` is announced a moment before the turn's end (its last
            // commit and checkpoint) is recorded.
            let end = conversation.turn_ends.last().copied();
            end.is_some_and(|end| end >= conversation.messages.len())
        };
        match thread.status() {
            AgentStatus::Failed => DepState::Failed,
            AgentStatus::Cancelled | AgentStatus::Interrupted => DepState::Stopped,
            AgentStatus::Idle
                if settled && !thread.is_busy() && !self.has_running_subagents(&thread.info.id) =>
            {
                DepState::Done
            }
            _ => DepState::Running,
        }
    }

    fn has_running_subagents(&self, thread: &str) -> bool {
        let agents = self.agents.lock().expect("agents lock");
        agents
            .values()
            .any(|a| a.info.root_id == thread && a.info.id != thread && a.status().is_active())
    }

    /// Check a trigger from the user or an agent: at least one condition,
    /// threads of this project that exist (and aren't `own`), times to come.
    /// The error is what the agent or the user is told.
    fn check_trigger(
        &self,
        project: &ProjectId,
        trigger: Vec<ScheduleCondition>,
        own: Option<&str>,
    ) -> Result<Vec<ScheduleCondition>, String> {
        if trigger.is_empty() {
            return Err("Say what it waits for: threads to finish, a time, or both.".into());
        }
        let threads = self.threads();
        let mut checked = Vec::with_capacity(trigger.len());
        for condition in trigger {
            match condition {
                ScheduleCondition::AfterThreads { thread_ids, when } => {
                    let mut ids: Vec<AgentId> = Vec::new();
                    for id in thread_ids {
                        if Some(id.as_str()) == own {
                            return Err("A thread can't wait for itself.".into());
                        }
                        let known = threads
                            .iter()
                            .any(|t| t.info.id == id && &t.info.project_id == project);
                        if !known {
                            return Err(format!(
                                "There's no thread {id} in this project. `list_threads` shows them."
                            ));
                        }
                        if !ids.contains(&id) {
                            ids.push(id);
                        }
                    }
                    if ids.is_empty() {
                        return Err("Name at least one thread to wait for.".into());
                    }
                    checked.push(ScheduleCondition::AfterThreads {
                        thread_ids: ids,
                        when,
                    });
                }
                ScheduleCondition::At { time } => {
                    if time + PAST_TIME_SLACK < now_ms() {
                        return Err(format!("{} has already passed.", clock::format_local(time)));
                    }
                    checked.push(ScheduleCondition::At { time });
                }
            }
        }
        Ok(checked)
    }

    /// What a scheduled thread is planned to build on: the branch of the one
    /// thread it waits for that has one, else the project's checkout.
    /// `fire` decides again with what the branches hold by then.
    async fn planned_base(&self, project: &Project, trigger: &[ScheduleCondition]) -> ScheduleBase {
        if !project.is_git {
            return ScheduleBase::default();
        }
        let branched: Vec<(AgentId, String)> = dependency_ids(trigger)
            .into_iter()
            .filter_map(|id| {
                let thread = self.agent(&id).ok()?;
                Some((id, thread.info.branch.clone()?))
            })
            .collect();
        match branched.as_slice() {
            [(thread_id, branch)] => ScheduleBase {
                thread_id: Some(thread_id.clone()),
                branch: Some(branch.clone()),
            },
            _ => ScheduleBase {
                thread_id: None,
                branch: git::current_branch(Path::new(&project.path)).await,
            },
        }
    }

    /// A proposal the user confirmed, with their edits applied: a
    /// scheduled thread, or a recurring schedule.
    async fn confirm(
        self: &Arc<Self>,
        proposal: &ScheduleProposal,
        by: &Agent,
        edit: ScheduleEdit,
    ) -> Result<Confirmed> {
        let Some(plan) = &proposal.recurring else {
            let thread = self.create_from_proposal(proposal, by, edit).await?;
            return Ok(Confirmed::Thread(thread));
        };
        let request = RecurringRequest {
            title: edit.title.unwrap_or_else(|| proposal.title.clone()),
            prompt: edit.prompt.unwrap_or_else(|| proposal.prompt.clone()),
            recurrence: plan.recurrence.clone(),
            time_zone: Some(plan.time_zone.clone()),
            base: plan.base.clone(),
            fetch_first: plan.fetch_first,
            options: by.options(),
            folder_id: None,
        };
        let project = self.project(&by.info.project_id)?;
        let template = self.template(&project.id, request)?;
        let schedule = self.add_recurring(&project.id, template)?;
        Ok(Confirmed::Recurring(Box::new(schedule)))
    }

    /// A proposal the user confirmed, with their edits applied.
    async fn create_from_proposal(
        self: &Arc<Self>,
        proposal: &ScheduleProposal,
        by: &Agent,
        edit: ScheduleEdit,
    ) -> Result<AgentId> {
        let project = self.project(&by.info.project_id)?;
        let trigger = match edit.trigger {
            Some(trigger) => self
                .check_trigger(&project.id, trigger, None)
                .map_err(anyhow::Error::msg)?,
            None => proposal.trigger.clone(),
        };
        let new = NewSchedule {
            title: Some(edit.title.unwrap_or_else(|| proposal.title.clone())),
            prompt: edit.prompt.unwrap_or_else(|| proposal.prompt.clone()),
            trigger,
            options: by.options(),
            scheduled_by: Some(by.info.root_id.clone()),
        };
        self.create_scheduled_thread(&project, new).await
    }

    /// Create a thread that waits for `new.trigger`: its worktree, its
    /// `Spawned` and `Scheduled` events, saved, and no turn yet.
    async fn create_scheduled_thread(
        self: &Arc<Self>,
        project: &Project,
        new: NewSchedule,
    ) -> Result<AgentId> {
        if new.prompt.trim().is_empty() {
            bail!("Say what the thread should do once it starts");
        }
        let given_title = new.title.filter(|t| !t.trim().is_empty());
        let title = given_title
            .clone()
            .unwrap_or_else(|| title_from(&new.prompt));
        let id = new_id("t");
        let workspace = self.prepare_workspace(project, &title, &id, None).await?;
        let schedule = Schedule {
            prompt: new.prompt,
            base: self.planned_base(project, &new.trigger).await,
            trigger: new.trigger,
            state: ScheduleState::Waiting,
            blocked_reason: None,
            scheduled_by: new.scheduled_by,
            payer: acting_member(),
            recurring: None,
        };
        let info = AgentInfo {
            id: id.clone(),
            parent_id: None,
            root_id: id.clone(),
            project_id: project.id.clone(),
            kind: AgentKind::Thread,
            title,
            color: self.next_color(),
            options: new.options,
            cwd: workspace.cwd.to_string_lossy().into_owned(),
            branch: workspace.branch,
            forked_from: None,
            created_at: now_ms(),
            updates_context: false,
            runner: None,
            started_by: None,
        };
        let conversation = Conversation {
            base_sha: workspace.base_sha,
            // A name the user or agent gave stays.
            title_locked: given_title.is_some(),
            schedule: Some(schedule.clone()),
            ..Conversation::default()
        };
        let thread = self.start_thread(info.clone(), conversation);
        thread.emit(&self.emitter, AgentEvent::Spawned { agent: info });
        if let Some(reason) = workspace.in_place {
            let message = reason.notice().to_owned();
            thread.emit(&self.emitter, AgentEvent::Notice { message });
        }
        thread.emit(&self.emitter, AgentEvent::Scheduled { schedule });
        self.save(&thread).await;
        self.schedules.track(&id);
        self.schedules.wake();
        Ok(id)
    }

    /// A proposal for the user to confirm; resolved through
    /// [`Engine::resolve_schedule_proposal`].
    fn propose(
        &self,
        by: &Arc<Agent>,
        proposal: impl FnOnce(String) -> ScheduleProposal,
    ) -> (
        ScheduleProposal,
        tokio::sync::oneshot::Receiver<Option<Confirmed>>,
    ) {
        let (id, answer) = self.schedules.answers.register();
        let proposal = proposal(id.clone());
        let entry = Proposal {
            proposal: proposal.clone(),
            by: by.clone(),
        };
        let mut proposals = self.schedules.proposals.lock().expect("schedule lock");
        proposals.insert(id, entry);
        (proposal, answer)
    }

    /// Withdraw an unanswered proposal (its agent was stopped). False if the
    /// user answered it first.
    fn withdraw_proposal(&self, by: &Agent, id: &str) -> bool {
        if self.schedules.take_proposal(id).is_none() {
            return false;
        }
        self.schedules.answers.forget(id);
        let event = AgentEvent::ScheduleProposalResolved {
            proposal_id: id.to_owned(),
            thread_id: None,
            recurring_id: None,
        };
        by.emit(&self.emitter, event);
        true
    }
}

/// The thread's schedule, if it hasn't fired.
async fn pending_schedule(thread: &Agent) -> Option<Schedule> {
    let conversation = thread.conversation.lock().await;
    pending_in(&conversation).cloned()
}

/// The conversation is a scheduled thread's that hasn't started.
pub(crate) fn is_waiting(conversation: &Conversation) -> bool {
    pending_in(conversation).is_some()
}

fn pending_in(conversation: &Conversation) -> Option<&Schedule> {
    conversation
        .schedule
        .as_ref()
        .filter(|s| s.state != ScheduleState::Fired)
}

fn pending_mut(conversation: &mut Conversation) -> Option<&mut Schedule> {
    conversation
        .schedule
        .as_mut()
        .filter(|s| s.state != ScheduleState::Fired)
}

/// Stop waiting for `deleted` threads. A condition with nothing left to wait
/// for is gone; with no conditions left at all, the evaluation blocks it for the user.
fn drop_threads(trigger: &mut Vec<ScheduleCondition>, deleted: &[AgentId]) {
    for condition in trigger.iter_mut() {
        if let ScheduleCondition::AfterThreads { thread_ids, .. } = condition {
            thread_ids.retain(|id| !deleted.contains(id));
        }
    }
    let emptied = |c: &ScheduleCondition| matches!(c, ScheduleCondition::AfterThreads { thread_ids, .. } if thread_ids.is_empty());
    if !trigger.iter().all(emptied) {
        trigger.retain(|c| !emptied(c));
    }
}

/// Every thread a trigger waits for, once each, in order.
fn dependency_ids(trigger: &[ScheduleCondition]) -> Vec<AgentId> {
    let mut ids: Vec<AgentId> = Vec::new();
    for condition in trigger {
        if let ScheduleCondition::AfterThreads { thread_ids, .. } = condition {
            for id in thread_ids {
                if !ids.contains(id) {
                    ids.push(id.clone());
                }
            }
        }
    }
    ids
}

fn dep_or_deleted(deps: &HashMap<AgentId, Dep>, id: &str) -> Dep {
    deps.get(id).cloned().unwrap_or_else(|| Dep {
        id: id.to_owned(),
        title: "A deleted thread".into(),
        state: DepState::Deleted,
    })
}

/// Who pays for a schedule someone creates, confirms or changes now: the
/// member a shared host runs the command for (protocol §9.9). `None` is
/// this machine's own person, whose turns run on its keys.
fn acting_member() -> Option<MemberId> {
    super::emitter::ACTOR.try_with(Clone::clone).ok()
}

fn capitalized(text: &str) -> String {
    let mut chars = text.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().chain(chars).collect(),
        None => String::new(),
    }
}
