//! What the engine does with remote turns (docs/multiplayer/plan.md WP4):
//! on a host, a thread's turns that run in a member's Muon, served for the
//! Chamber host loop (WP2); on a client, running one on this Muon's own
//! account for the hub (WP5).

use std::collections::HashMap;
use std::sync::{Arc, Mutex, Weak};
use std::time::Duration;

use anyhow::{Result, anyhow};
use serde_json::Value;
use tokio::sync::broadcast;

use super::local::LocalTurnHost;
use super::offer::{ScheduleRecords, TurnNews};
use super::remote::{Checks, Paused, RemoteTurnHost, Retry};
use super::serve::{Backend, Opened, Start, TurnServer};
use super::{TurnCommand, TurnEnd, TurnHost, TurnLink, TurnOffer, TurnOfferReason};
use crate::chamber::redact::Redactor;
use crate::engine::agent::{Agent, Conversation};
use crate::engine::emitter::ACTOR;
use crate::engine::runner::{self, LoopError};
use crate::engine::{Engine, Inner, new_id, settings};
use crate::preferences::keys;
use crate::protocol::{
    AgentEvent, AgentInfo, AgentKind, AgentStatus, AwayRuns, DeviceId, MemberId, ProjectId,
    ProjectPolicy, ScheduleState, TurnMode, now_ms,
};
use crate::store::Store;
use crate::tools::ToolSet;

/// How long a scheduled run waits for its offline payer before it's
/// recorded as missed (protocol §9.9).
const SCHEDULED_RUN_WAITS: Duration = Duration::from_secs(12 * 60 * 60);

/// The engine's remote-turn state, both sides.
pub(crate) struct Turns {
    /// This engine as a host: the turns members' Muons run.
    pub server: Arc<TurnServer>,
    /// This engine as a client: the shared schedules its person pays for.
    pub schedules: ScheduleRecords,
    /// Shared projects, as the engine's sharing (WP3) sets them.
    shared: Mutex<HashMap<ProjectId, Shared>>,
    /// Turns opened while their author was offline, for the run that follows.
    opened: Mutex<HashMap<String, Opened>>,
    scheduled_run_waits: Mutex<Duration>,
    /// How this engine as a client retries a host that stopped answering.
    retry: Mutex<Retry>,
}

/// A shared project, as remote turns need it.
#[derive(Debug, Clone)]
struct Shared {
    /// The host's operator: their turns run here, on its keys.
    owner: MemberId,
    policy: ProjectPolicy,
}

impl Turns {
    pub fn open(store: &Store) -> Self {
        let records = store
            .settings_path()
            .with_file_name("shared-schedules.json");
        Self {
            server: Arc::new(TurnServer::new()),
            schedules: ScheduleRecords::open(records),
            shared: Mutex::default(),
            opened: Mutex::default(),
            scheduled_run_waits: Mutex::new(SCHEDULED_RUN_WAITS),
            retry: Mutex::new(Retry::default()),
        }
    }

    /// `project` is shared under `policy`, with `owner` as the host's
    /// operator: called when it's shared and whenever its policy changes.
    pub fn set_shared(&self, project: &str, owner: &MemberId, policy: ProjectPolicy) {
        let shared = Shared {
            owner: owner.clone(),
            policy,
        };
        let mut projects = self.shared.lock().expect("shared lock");
        projects.insert(project.to_owned(), shared);
    }

    /// `project` isn't shared any more.
    pub fn unshare(&self, project: &str) {
        self.shared.lock().expect("shared lock").remove(project);
    }

    fn shared(&self, project: &str) -> Option<Shared> {
        self.shared
            .lock()
            .expect("shared lock")
            .get(project)
            .cloned()
    }

    /// Wait this long for a scheduled run's payer, in place of 12 hours.
    #[cfg(test)]
    pub fn set_scheduled_run_waits(&self, wait: Duration) {
        *self.scheduled_run_waits.lock().expect("waits lock") = wait;
    }

    /// Retry an unreachable host this way, in place of for two minutes.
    #[cfg(test)]
    pub fn set_retry(&self, retry: Retry) {
        *self.retry.lock().expect("retry lock") = retry;
    }
}

/// This engine, as serving remote turns sees it.
struct EngineBackend(Weak<Inner>);

impl EngineBackend {
    fn inner(&self) -> Result<Arc<Inner>> {
        self.0.upgrade().ok_or_else(|| anyhow!("Muon is closing"))
    }
}

impl Backend for EngineBackend {
    fn turn_host(&self, agent: &str) -> Result<Arc<dyn TurnHost>> {
        let inner = self.inner()?;
        let agent = inner.agent(agent)?;
        let cancel = agent.turn_token();
        Ok(Arc::new(LocalTurnHost::new(&inner, &agent, cancel)))
    }

    fn record(&self, agent: &str, event: AgentEvent, by: Option<&MemberId>) {
        let Ok(inner) = self.inner() else { return };
        let Ok(agent) = inner.agent(agent) else {
            return;
        };
        match by {
            Some(by) => ACTOR.sync_scope(by.clone(), || agent.emit(&inner.emitter, event)),
            None => agent.emit(&inner.emitter, event),
        }
    }

    fn redact(&self, value: &mut Value) {
        if let Ok(inner) = self.inner() {
            Redactor::for_engine(&Engine { inner }).value(value);
        }
    }

    fn name_of(&self, member: &MemberId) -> String {
        // [WP3] The project's roster names its members.
        member.clone()
    }

    fn note(&self, agent: &str, text: String) {
        if let Ok(inner) = self.inner() {
            inner.leave_note(&agent.to_owned(), text);
        }
    }
}

fn backend(inner: &Arc<Inner>) -> Arc<dyn Backend> {
    Arc::new(EngineBackend(Arc::downgrade(inner)))
}

// ---- The host's thread worker ---------------------------------------------

/// Whose Muon runs the turn of a message `by` sent to `agent`'s thread: in
/// a project shared with turns on each person's account, a member's own,
/// unless they're the owner (whose turns run here). A scheduled run whose
/// payer is away runs here too when the policy says so (`awayRuns: host`).
pub(crate) async fn remote_author(
    inner: &Inner,
    agent: &Agent,
    by: Option<&MemberId>,
) -> Option<MemberId> {
    let by = by?;
    // Only threads take messages; subagents run as part of a turn.
    agent.inbox()?;
    let shared = inner.turns.shared(&agent.info.project_id)?;
    let uses_host_keys = shared
        .policy
        .budgets
        .members
        .get(by)
        .is_some_and(|b| b.uses_host_keys);
    if shared.policy.turns != TurnMode::Members || by == &shared.owner || uses_host_keys {
        return None;
    }
    let away = !inner.turns.server.is_online(by);
    if away && shared.policy.away_runs == AwayRuns::Host && starts_schedule(agent).await {
        return None;
    }
    Some(by.clone())
}

/// The thread's next turn is its schedule's first run.
async fn starts_schedule(agent: &Agent) -> bool {
    is_first_run(&*agent.conversation.lock().await)
}

fn is_first_run(conversation: &Conversation) -> bool {
    conversation.turn_ends.is_empty()
        && conversation
            .schedule
            .as_ref()
            .is_some_and(|s| s.state == ScheduleState::Fired)
}

/// What the worker does with a turn whose author is away.
pub(crate) enum Gate {
    /// Someone started it: deliver its message and run it.
    Run,
    /// An approver moved it to the end of the queue.
    Requeue,
    /// It was stopped, or a scheduled run was missed.
    Drop,
}

/// Before a remote turn starts: if its author is offline, it waits at the
/// front of the queue (§9.7) until they connect and claim it, someone takes
/// it over, or an approver moves it to the end. A scheduled run waits at
/// most 12 hours for its payer, then is recorded as missed (§9.9).
pub(crate) async fn wait_for_author(
    inner: &Arc<Inner>,
    agent: &Arc<Agent>,
    author: &MemberId,
    queued: bool,
) -> Gate {
    let server = inner.turns.server.clone();
    if server.is_online(author) {
        return Gate::Run;
    }
    let (turn, schedule) = {
        let conversation = agent.conversation.lock().await;
        (conversation.next_turn(), is_first_run(&conversation))
    };
    let reason = match (schedule, queued) {
        (true, _) => TurnOfferReason::Schedule,
        (false, true) => TurnOfferReason::Queued,
        (false, false) => TurnOfferReason::Message,
    };
    let id = agent.info.id.clone();
    let mut opened = server.open(&*backend(inner), &id, turn, author, reason, false);
    let activity = format!("Waiting for {}", backend(inner).name_of(author));
    agent.set_status(&inner.emitter, AgentStatus::Waiting, Some(activity));
    let cancel = agent.side_token();
    let missed_after = *inner.turns.scheduled_run_waits.lock().expect("waits lock");
    let due = now_ms();
    let start = tokio::select! {
        start = server.until_started(&id, &mut opened, &cancel) => start,
        () = tokio::time::sleep(missed_after), if schedule => {
            cancel.cancel();
            server.until_started(&id, &mut opened, &cancel).await;
            agent.emit(&inner.emitter, AgentEvent::ScheduleRunMissed { due });
            Start::Stopped
        }
    };
    match start {
        Start::By(_) => {
            inner
                .turns
                .opened
                .lock()
                .expect("opened lock")
                .insert(id, opened);
            Gate::Run
        }
        Start::Requeued => {
            agent.set_status(&inner.emitter, AgentStatus::Idle, None);
            Gate::Requeue
        }
        Start::Stopped => {
            agent.set_status(&inner.emitter, AgentStatus::Idle, None);
            Gate::Drop
        }
    }
}

/// A remote turn's run on the host, once its message is in: offered to its
/// author's devices (or, after waiting, already started), then served
/// until its loop owner ends it. In place of the loop: nothing here calls
/// a model.
pub(crate) async fn run_remote(
    inner: &Arc<Inner>,
    agent: &Arc<Agent>,
    turn: u32,
    author: &MemberId,
    cancel: &tokio_util::sync::CancellationToken,
) -> Result<(), LoopError> {
    let server = inner.turns.server.clone();
    let id = agent.info.id.clone();
    let waited = inner.turns.opened.lock().expect("opened lock").remove(&id);
    let mut opened = match waited {
        Some(opened) => {
            server.delivered(&id);
            opened
        }
        None => {
            let reason = match starts_schedule(agent).await {
                true => TurnOfferReason::Schedule,
                false => TurnOfferReason::Message,
            };
            server.open(&*backend(inner), &id, turn, author, reason, true)
        }
    };
    let activity = format!("In {}'s Muon", backend(inner).name_of(author));
    agent.set_status(&inner.emitter, AgentStatus::Thinking, Some(activity));
    match server.until_ended(&id, &mut opened, cancel).await {
        Some(TurnEnd::Done) => Ok(()),
        Some(TurnEnd::Cancelled) | None => Err(LoopError::Cancelled),
        Some(TurnEnd::Failed { error }) => Err(LoopError::Failed(error)),
    }
}

impl Engine {
    fn turn_backend(&self) -> Arc<dyn Backend> {
        backend(&self.inner)
    }

    // ---- As a host (WP2 calls these) -------------------------------------

    /// Where `project`'s turns run: whenever it's shared or its policy
    /// changes, sharing (WP3) says so here, with the host's operator as
    /// `owner`. Turns that already started keep the mode they started in.
    pub fn set_turn_policy(&self, project: &str, owner: &MemberId, policy: ProjectPolicy) {
        self.inner.turns.set_shared(project, owner, policy);
    }

    /// `project` isn't shared any more: its turns run here again.
    pub fn clear_turn_policy(&self, project: &str) {
        self.inner.turns.unshare(project);
    }

    /// One turn command from `member`'s Muon, after the role check.
    pub(crate) async fn serve_remote_turn(
        &self,
        member: &MemberId,
        cmd: TurnCommand,
    ) -> Result<Value> {
        let server = self.inner.turns.server.clone();
        server.serve(self.turn_backend(), member, cmd).await
    }

    /// What to tell people's devices about turns waiting for them: send
    /// each `turnOffer` and `turnOfferGone` to the member's online devices.
    pub fn turn_news(&self) -> broadcast::Receiver<TurnNews> {
        self.inner.turns.server.news()
    }

    /// One of `member`'s devices opened a session: a lease they hold
    /// carries on, and turns waiting for them are offered.
    pub fn turn_device_connected(&self, member: &MemberId, device: &DeviceId) {
        self.inner.turns.server.connected(member, device);
    }

    /// One of `member`'s devices' sessions ended. Once their last one has
    /// been gone for two minutes, the turns they run pause.
    pub fn turn_device_disconnected(&self, member: &MemberId, device: &DeviceId) {
        let server = self.inner.turns.server.clone();
        server.disconnected(self.turn_backend(), member, device);
    }

    /// `member` left the project: the turns they run pause. (For a removed
    /// member, the engine stops them instead.)
    pub fn turn_member_left(&self, member: &MemberId) {
        let backend = self.turn_backend();
        self.inner.turns.server.left(&*backend, member);
    }

    /// An approver moves a queued turn that waits for its offline author
    /// to the end of the thread's queue.
    pub fn move_waiting_turn_to_end(&self, agent_id: &str) -> Result<()> {
        self.inner.turns.server.move_to_end(agent_id)
    }

    // ---- As a client (WP5 calls these) -----------------------------------

    /// This person created or confirmed a schedule on a shared host: its
    /// turns are claimed without asking while `multiplayer.runMySchedules` is on.
    pub fn remember_shared_schedule(&self, thread: &str) {
        self.inner.turns.schedules.remember(thread);
    }

    /// Someone else changed the schedule, and pays for it now.
    pub fn forget_shared_schedule(&self, thread: &str) {
        self.inner.turns.schedules.forget(thread);
    }

    /// Whether to claim a schedule's turn offer without asking.
    pub fn claims_shared_schedule(&self, thread: &str) -> bool {
        self.inner.prefs().bool(keys::MULTIPLAYER_RUN_MY_SCHEDULES)
            && self.inner.turns.schedules.contains(thread)
    }

    /// Claim `offer` and run its turn here, on this person's default model,
    /// keys, routing and compaction settings, until it ends or pauses. The
    /// link turns the claim into a takeover or a resume when that's what
    /// the person chose.
    pub(crate) async fn run_remote_turn(
        &self,
        link: Arc<dyn TurnLink>,
        offer: TurnOffer,
    ) -> Result<()> {
        let inner = &self.inner;
        let options = settings::defaults(&inner.prefs());
        let registry = inner.providers();
        // Nothing is claimed without a provider to run it on.
        registry.route(&options.model)?;
        let checks = Checks {
            budget_reached: spending_limit(inner, registry.provider_id(&options.model)),
            window: registry
                .model_def(&options.model)
                .and_then(|m| m.context_window),
        };
        let claim = TurnCommand::ClaimTurn {
            agent_id: offer.agent_id.clone(),
            turn: offer.turn,
        };
        let retry = *inner.turns.retry.lock().expect("retry lock");
        let host = RemoteTurnHost::claim(link, claim, checks, retry).await?;
        // The loop's own record of the turn: the host's thread, run here
        // under a name of its own so nothing it says shows twice.
        let info = AgentInfo {
            id: offer.agent_id.clone(),
            parent_id: None,
            root_id: new_id("remote"),
            project_id: String::new(),
            kind: AgentKind::Thread,
            title: String::new(),
            color: 0,
            options,
            cwd: String::new(),
            branch: None,
            forked_from: None,
            created_at: now_ms(),
            updates_context: false,
            runner: None,
            started_by: None,
        };
        // Its tools are the host's: nothing runs here.
        let agent = Arc::new(Agent::new(
            info,
            String::new(),
            ToolSet::read_only(),
            Conversation::default(),
            tokio_util::sync::CancellationToken::new(),
            None,
        ));
        inner.emitter.mute(&agent.info.root_id);
        let cancel = agent.turn_token();
        let result = runner::run_loop(inner, &agent, &host, &cancel).await;
        inner.emitter.unmute(&agent.info.root_id);
        match result {
            Ok(()) | Err(LoopError::Cancelled) => Ok(()),
            Err(LoopError::Host(e)) if e.downcast_ref::<Paused>().is_some() => Ok(()),
            Err(e) => Err(anyhow!(e.reason())),
        }
    }
}

/// True once the provider paying for the turn says no credit is left: the
/// spending limit this person set with their provider (protocol §9.11).
fn spending_limit(
    inner: &Arc<Inner>,
    provider: Option<String>,
) -> Box<dyn Fn() -> bool + Send + Sync> {
    let inner = Arc::downgrade(inner);
    Box::new(move || {
        let (Some(inner), Some(provider)) = (inner.upgrade(), provider.as_deref()) else {
            return false;
        };
        inner
            .provider_limits
            .all()
            .iter()
            .find(|limits| limits.provider_id == provider)
            .and_then(|limits| limits.balance.as_ref()?.remaining)
            .is_some_and(|remaining| remaining <= 0.0)
    })
}
