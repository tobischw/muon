//! Serving remote turns on the host (protocol §9.3–§9.7): a shared
//! project's `members` mode, where the model is called from the Muon of the
//! person whose turn it is, and everything that touches the project
//! happens here.
//!
//! The thread's worker opens a turn and waits; the turn is offered to its
//! author's online devices, and the first `claimTurn` gets its lease. From
//! then on each command from the loop owner's Muon is checked against the
//! lease and served through this engine's own [`TurnHost`], the one its
//! local turns use, so a remote tool call takes the code path a local one
//! takes, permission checks included. Nothing here trusts the client: a
//! tool call must name a tool of the thread's set with an input that fits
//! its schema, a step must have a step's shape, and retries never run
//! anything twice.
//!
//! A turn never moves to another account by itself (§9.7). Its loop owner's
//! last device going away pauses it once [`LEASE_GRACE`] has passed; the
//! owner resumes it, or someone else takes it over on their own account.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use anyhow::Result;
use serde_json::{Value, json};
use tokio::sync::{broadcast, watch};
use tokio::time::Instant;
use tokio_util::sync::CancellationToken;

use super::lease::{LEASE_GRACE, Leases, Online, no_lease};
use super::offer::TurnNews;
use super::provider_state::{account_change_note, for_account, is_loop_marker, loop_marker};
use super::{
    LeaseId, PauseReason, ReplyEnd, Step, StreamDelta, ToolCallRequest, ToolCallResult, TurnClaim,
    TurnCommand, TurnContext, TurnEnd, TurnHost, TurnOffer, TurnOfferReason, schema,
};
use crate::chamber::{ChamberError, ErrorCode};
use crate::engine::emitter::LOOP;
use crate::protocol::{AgentEvent, AgentId, MemberId, now_ms};

/// The most a step's content may hold. A reply is rarely more than a few
/// hundred kilobytes; this leaves room and bounds what a client can make
/// the host store.
const MAX_STEP_BYTES: usize = 4 << 20;

/// Live deltas forwarded per turn per second (§9.6).
const DELTAS_PER_SECOND: u32 = 20;

/// How long a claim waits for the worker to put the turn's message into the history.
const DELIVERY_TIMEOUT: Duration = Duration::from_secs(30);

/// Tools that call a model where they run: on the host they'd run on the
/// host's keys, so remote turns aren't offered them (protocol §9.8 has
/// their loops run in the client, which 0.1's turn commands can't carry yet).
const HOST_MODEL_TOOLS: [&str; 2] = ["task", "scout"];

/// What serving remote turns needs from this engine.
pub(crate) trait Backend: Send + Sync {
    /// The engine's own [`TurnHost`] for `agent`'s turn: its context,
    /// permission checks and recording. One serves the whole turn, whoever
    /// runs it; calls made for a loop owner run with them as `loop`.
    fn turn_host(&self, agent: &str) -> Result<Arc<dyn TurnHost>>;
    /// Record `event` on `agent`, done by `by`.
    fn record(&self, agent: &str, event: AgentEvent, by: Option<&MemberId>);
    /// Rewrite what leaves the host for a member: secrets and host paths.
    fn redact(&self, value: &mut Value);
    /// A member's name in `agent`'s project, for notes the model reads.
    fn name_of(&self, agent: &str, member: &MemberId) -> String;
    /// `member`'s Muon runs `agent`'s turn from now on: it's shared-input
    /// for the permission floor.
    fn loop_owner(&self, agent: &str, member: &MemberId);
    /// A note `agent`'s model reads with the turn's next context.
    fn note(&self, agent: &str, text: String);
}

/// How a remote turn's start was decided, for the thread's worker.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Start {
    /// `loop_owner` claimed it, or took it over.
    By(MemberId),
    /// An approver moved its waiting message to the end of the queue.
    Requeued,
    /// It was stopped before anyone started it.
    Stopped,
}

/// What the thread's worker waits on for the turn it opened.
pub(crate) struct Opened {
    started: watch::Receiver<Option<Start>>,
    ended: watch::Receiver<Option<TurnEnd>>,
}

/// Serves every remote turn of this host.
pub(crate) struct TurnServer {
    state: Mutex<State>,
    news: broadcast::Sender<TurnNews>,
    grace: Mutex<Duration>,
}

#[derive(Default)]
struct State {
    leases: Leases,
    online: Online,
    turns: HashMap<AgentId, Served>,
}

/// One thread's remote turn.
struct Served {
    turn: u32,
    /// Whose turn it is: the message's author, or the schedule's payer.
    author: MemberId,
    reason: TurnOfferReason,
    phase: Phase,
    /// The engine's host for the turn, from when someone first started it.
    host: Option<Arc<dyn TurnHost>>,
    /// The loop owner and what serving them needs, once someone started it.
    run: Option<Run>,
    /// Steps recorded in this turn: the index the next one takes.
    steps: u32,
    /// A step is being recorded right now.
    recording: bool,
    /// The turn's message is in the history, so its context can be built.
    delivered: watch::Sender<bool>,
    started: watch::Sender<Option<Start>>,
    ended: watch::Sender<Option<TurnEnd>>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Phase {
    /// The author is offline (§9.7, §9.9).
    Waiting,
    /// Offered to the author's devices.
    Offered,
    Running {
        lease: LeaseId,
    },
    Paused,
}

struct Run {
    loop_owner: MemberId,
    host: Arc<dyn TurnHost>,
    /// The thread's tool set as last sent to the loop owner: name, then input schema.
    tools: HashMap<String, Value>,
    /// Each tool call by `callId`: its result once it ran, so a retry gets it again.
    calls: HashMap<String, watch::Receiver<Option<Result<ToolCallResult, String>>>>,
    throttle: Throttle,
    /// The latest `goesOn` answer, by the steps recorded when it was given:
    /// a retry gets it again rather than running the stop hooks twice.
    goes_on: Option<(u32, bool)>,
    /// Cancels the countdown to pausing, started when the loop owner went offline.
    grace: Option<CancellationToken>,
}

impl TurnServer {
    pub fn new() -> Self {
        Self::with_grace(LEASE_GRACE)
    }

    /// A server whose leases outlive their holder's connection by `grace`.
    pub fn with_grace(grace: Duration) -> Self {
        Self {
            state: Mutex::default(),
            news: broadcast::channel(256).0,
            grace: Mutex::new(grace),
        }
    }

    /// Let leases outlive their holder's connection by `grace` from now on.
    #[cfg(test)]
    pub fn set_grace(&self, grace: Duration) {
        *self.grace.lock().expect("grace lock") = grace;
    }

    /// What to tell people's devices about turns waiting for them.
    pub fn news(&self) -> broadcast::Receiver<TurnNews> {
        self.news.subscribe()
    }

    /// Whether anyone relays offers to people's devices: a Chamber host
    /// subscribed to [`Self::news`]. Without one nothing could claim a turn.
    pub fn relayed(&self) -> bool {
        self.news.receiver_count() > 0
    }

    fn tell(&self, news: TurnNews) {
        // Nobody listening (no Chamber host running) is fine.
        let _ = self.news.send(news);
    }

    pub fn is_online(&self, member: &MemberId) -> bool {
        self.lock().online.is_online(member)
    }

    /// The thread lease `id` is for, whoever holds it: for the host's role
    /// check, which comes before the lease check (WP2).
    pub fn lease_thread(&self, id: &str) -> Option<AgentId> {
        self.lock().leases.thread_of(id)
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, State> {
        self.state.lock().expect("turn server lock")
    }

    // ---- The thread's worker ---------------------------------------------

    /// Open `agent`'s turn `turn` for `author`'s Muon: offered to their
    /// devices, or waiting until one connects. `delivered`: its message is
    /// already in the history (a message sent while they were here).
    pub fn open(
        &self,
        backend: &dyn Backend,
        agent: &str,
        turn: u32,
        author: &MemberId,
        reason: TurnOfferReason,
        delivered: bool,
    ) -> Opened {
        let mut state = self.lock();
        let online = state.online.is_online(author);
        let (started, ended) = (watch::channel(None), watch::channel(None));
        let opened = Opened {
            started: started.1,
            ended: ended.1,
        };
        let served = Served {
            turn,
            author: author.clone(),
            reason,
            phase: if online {
                Phase::Offered
            } else {
                Phase::Waiting
            },
            host: None,
            run: None,
            steps: 0,
            recording: false,
            delivered: watch::channel(delivered).0,
            started: started.0,
            ended: ended.0,
        };
        state.turns.insert(agent.to_owned(), served);
        drop(state);
        if online {
            self.offer(agent, turn, author, reason);
        } else {
            let waiting_for = author.clone();
            backend.record(agent, AgentEvent::TurnWaiting { turn, waiting_for }, None);
        }
        opened
    }

    fn offer(&self, agent: &str, turn: u32, author: &MemberId, reason: TurnOfferReason) {
        let offer = TurnOffer {
            agent_id: agent.to_owned(),
            turn,
            reason,
        };
        let member = author.clone();
        self.tell(TurnNews::Offer { member, offer });
    }

    /// Wait until someone starts `agent`'s turn, it's moved to the end of
    /// the queue, or `cancel` stops it.
    pub async fn until_started(
        &self,
        agent: &str,
        opened: &mut Opened,
        cancel: &CancellationToken,
    ) -> Start {
        tokio::select! {
            start = opened.started.wait_for(Option::is_some) => match start {
                Ok(start) => start.clone().unwrap_or(Start::Stopped),
                Err(_) => Start::Stopped,
            },
            () = cancel.cancelled() => {
                self.close(agent);
                Start::Stopped
            }
        }
    }

    /// The turn's message is in the history now: claims may build its context.
    pub fn delivered(&self, agent: &str) {
        if let Some(served) = self.lock().turns.get(agent) {
            served.delivered.send_replace(true);
        }
    }

    /// Wait for the loop owner to end `agent`'s turn. `None`: `cancel`
    /// stopped it first, and its lease is gone.
    pub async fn until_ended(
        &self,
        agent: &str,
        opened: &mut Opened,
        cancel: &CancellationToken,
    ) -> Option<TurnEnd> {
        tokio::select! {
            end = opened.ended.wait_for(Option::is_some) => end.ok().and_then(|end| end.clone()),
            () = cancel.cancelled() => {
                self.close(agent);
                None
            }
        }
    }

    /// Forget `agent`'s turn: its lease lapses and an open offer is withdrawn.
    fn close(&self, agent: &str) {
        let mut state = self.lock();
        state.leases.revoke(agent);
        let Some(served) = state.turns.remove(agent) else {
            return;
        };
        drop(state);
        served.started.send_replace(Some(Start::Stopped));
        if served.phase == Phase::Offered {
            self.withdrawn(agent, &served, None);
        }
    }

    fn withdrawn(&self, agent: &str, served: &Served, claimed_by: Option<MemberId>) {
        self.tell(TurnNews::OfferGone {
            member: served.author.clone(),
            agent_id: agent.to_owned(),
            turn: served.turn,
            claimed_by,
        });
    }

    /// An approver moved a queued turn that waits for its author to the
    /// end of the queue (§9.7). Only before its message was delivered.
    pub fn move_to_end(&self, agent: &str) -> Result<()> {
        let mut state = self.lock();
        let Some(served) = state.turns.get(agent) else {
            return Err(ChamberError::new(ErrorCode::NotFound, "No turn waits here.").into());
        };
        let waiting = matches!(served.phase, Phase::Waiting | Phase::Offered);
        if !waiting || *served.delivered.borrow() {
            return Err(conflict("This turn has already started.", None).into());
        }
        let served = state.turns.remove(agent).expect("checked above");
        drop(state);
        if served.phase == Phase::Offered {
            self.withdrawn(agent, &served, None);
        }
        served.started.send_replace(Some(Start::Requeued));
        Ok(())
    }

    // ---- Sessions --------------------------------------------------------

    /// One of `member`'s devices connected. A lease they hold carries on,
    /// and turns waiting for them are offered.
    pub fn connected(&self, member: &MemberId, device: &str) {
        let mut offers = Vec::new();
        {
            let mut state = self.lock();
            if !state.online.connect(member, &device.to_owned()) {
                return;
            }
            for (agent, served) in state.turns.iter_mut() {
                if let Some(run) = served.run.as_mut().filter(|r| &r.loop_owner == member)
                    && let Some(grace) = run.grace.take()
                {
                    grace.cancel();
                }
                if served.phase == Phase::Waiting && &served.author == member {
                    served.phase = Phase::Offered;
                    offers.push((agent.clone(), served.turn, served.reason));
                }
            }
        }
        for (agent, turn, reason) in offers {
            self.offer(&agent, turn, member, reason);
        }
    }

    /// One of `member`'s devices disconnected. If it was their last, the
    /// turns they run pause once the lease's grace has passed, and turns
    /// offered to them wait.
    pub fn disconnected(
        self: &Arc<Self>,
        backend: Arc<dyn Backend>,
        member: &MemberId,
        device: &str,
    ) {
        let mut waiting = Vec::new();
        let mut countdowns = Vec::new();
        {
            let mut state = self.lock();
            if !state.online.disconnect(member, &device.to_owned()) {
                return;
            }
            for (agent, served) in state.turns.iter_mut() {
                if served.phase == Phase::Offered && &served.author == member {
                    served.phase = Phase::Waiting;
                    waiting.push((agent.clone(), served.turn));
                }
                let Phase::Running { lease } = &served.phase else {
                    continue;
                };
                if let Some(run) = served.run.as_mut().filter(|r| &r.loop_owner == member) {
                    let grace = CancellationToken::new();
                    run.grace = Some(grace.clone());
                    countdowns.push((agent.clone(), lease.clone(), grace));
                }
            }
        }
        for (agent, turn) in waiting {
            let waiting_for = member.clone();
            backend.record(&agent, AgentEvent::TurnWaiting { turn, waiting_for }, None);
        }
        for (agent, lease, grace) in countdowns {
            let period = *self.grace.lock().expect("grace lock");
            let (server, backend) = (Arc::clone(self), backend.clone());
            tokio::spawn(async move {
                tokio::select! {
                    () = tokio::time::sleep(period) => {
                        server.pause_lease(&*backend, &agent, &lease, PauseReason::LoopGone, true);
                    }
                    () = grace.cancelled() => {}
                }
            });
        }
    }

    /// `member` left the project: the turns they run pause (§9.7).
    pub fn left(&self, backend: &dyn Backend, member: &MemberId) {
        let held: Vec<(AgentId, LeaseId)> = {
            let state = self.lock();
            state
                .leases
                .held_by(member)
                .into_iter()
                .filter_map(|agent| {
                    let lease = state.leases.of_thread(&agent)?.id.clone();
                    Some((agent, lease))
                })
                .collect()
        };
        for (agent, lease) in held {
            self.pause_lease(backend, &agent, &lease, PauseReason::Left, false);
        }
    }

    /// Pause `agent`'s turn if `lease` still runs it; with `unless_online`,
    /// only while its loop owner has no device connected.
    fn pause_lease(
        &self,
        backend: &dyn Backend,
        agent: &str,
        lease: &str,
        reason: PauseReason,
        unless_online: bool,
    ) {
        let paused = {
            let mut state = self.lock();
            let state = &mut *state;
            let Some(served) = state.turns.get_mut(agent) else {
                return;
            };
            if served.phase
                != (Phase::Running {
                    lease: lease.to_owned(),
                })
            {
                return;
            }
            if unless_online
                && served
                    .run
                    .as_ref()
                    .is_some_and(|r| state.online.is_online(&r.loop_owner))
            {
                return;
            }
            served.phase = Phase::Paused;
            state.leases.revoke(agent);
            served
                .run
                .as_ref()
                .map(|r| (served.turn, r.loop_owner.clone(), r.host.clone()))
        };
        if let Some((turn, loop_owner, host)) = paused {
            let pausing = in_loop(&loop_owner, async move {
                if let Err(e) = host.pause(reason).await {
                    tracing::warn!("couldn't pause a remote turn: {e:#}");
                }
            });
            backend.record(
                agent,
                AgentEvent::TurnPaused {
                    turn,
                    reason,
                    loop_owner,
                },
                None,
            );
            tokio::spawn(pausing);
        }
    }

    // ---- Turn commands ---------------------------------------------------

    /// One turn command from `member`'s Muon, after the role check.
    pub async fn serve(
        self: &Arc<Self>,
        backend: Arc<dyn Backend>,
        member: &MemberId,
        cmd: TurnCommand,
    ) -> Result<Value> {
        match cmd {
            TurnCommand::ClaimTurn { agent_id, turn } => {
                self.start(&*backend, member, &agent_id, Some(turn), How::Claim)
                    .await
            }
            TurnCommand::TakeOverTurn { agent_id, turn } => {
                self.start(&*backend, member, &agent_id, Some(turn), How::TakeOver)
                    .await
            }
            TurnCommand::ResumeTurn { agent_id } => {
                self.start(&*backend, member, &agent_id, None, How::Resume)
                    .await
            }
            TurnCommand::TurnContext { lease, after } => {
                let (agent, run) = self.leased(&lease, member)?;
                let context = in_loop(member, run.host.context(Some(after))).await?;
                let context = self.for_loop_owner(&agent, &lease, member, context);
                to_member(&*backend, &context)
            }
            TurnCommand::Step { lease, step } => self.step(member, &lease, step).await,
            TurnCommand::ToolCall { lease, call } => {
                let result = self.tool_call(member, &lease, call).await?;
                to_member(&*backend, &result)
            }
            TurnCommand::RefuseCall {
                lease,
                call_id,
                error,
            } => {
                let call = ToolCallRequest {
                    call_id,
                    name: String::new(),
                    input: Value::Null,
                };
                self.run_call(member, &lease, call, Some(error)).await?;
                Ok(json!({}))
            }
            TurnCommand::GoesOn {
                lease,
                cut_off,
                empty,
            } => {
                let reply = ReplyEnd::from_flags(cut_off, empty);
                self.goes_on(member, &lease, reply).await
            }
            TurnCommand::PauseTurn { lease, reason } => {
                let (agent, _) = self.leased(&lease, member)?;
                self.pause_lease(&*backend, &agent, &lease, reason, false);
                Ok(json!({}))
            }
            TurnCommand::EndTurn { lease, stop } => self.end(member, &lease, stop).await,
            TurnCommand::Stream { lease, delta } => {
                self.stream(member, &lease, delta);
                Ok(Value::Null)
            }
        }
    }

    /// Claim, take over or resume `agent`'s turn: the lease, and the
    /// context to start from.
    async fn start(
        &self,
        backend: &dyn Backend,
        member: &MemberId,
        agent: &str,
        turn: Option<u32>,
        how: How,
    ) -> Result<Value> {
        let (lease, host, mut delivered, steps) = {
            let mut state = self.lock();
            let state = &mut *state;
            let served = state
                .turns
                .get_mut(agent)
                .filter(|s| turn.is_none_or(|t| t == s.turn))
                .ok_or_else(|| {
                    ChamberError::new(ErrorCode::NotFound, "No such turn waits here.")
                })?;
            let current = served.run.as_ref().map(|r| r.loop_owner.clone());
            let event = transition(how, &served.phase, member, &served.author, current.as_ref())?;
            let host = match &served.host {
                Some(host) => host.clone(),
                None => backend.turn_host(agent)?,
            };
            served.host = Some(host.clone());
            let lease = state.leases.grant(agent, served.turn, member);
            backend.loop_owner(agent, member);
            let was_offered = served.phase == Phase::Offered;
            served.phase = Phase::Running {
                lease: lease.clone(),
            };
            if let Some(grace) = served.run.take().and_then(|r| r.grace) {
                grace.cancel();
            }
            served.run = Some(Run {
                loop_owner: member.clone(),
                host: host.clone(),
                tools: HashMap::new(),
                calls: HashMap::new(),
                throttle: Throttle::default(),
                goes_on: None,
                grace: None,
            });
            if was_offered {
                self.withdrawn(agent, served, Some(member.clone()));
            }
            if let Some(event) = event.event(served.turn, member) {
                backend.record(agent, event, Some(member));
            }
            served.started.send_replace(Some(Start::By(member.clone())));
            (lease, host, served.delivered.subscribe(), served.steps)
        };
        let context = match self
            .first_context(backend, agent, member, &host, &mut delivered)
            .await
        {
            Ok(context) => self.for_loop_owner(agent, &lease, member, context),
            Err(e) => {
                // The claimant never got the lease: the turn waits for someone to resume it.
                self.pause_lease(backend, agent, &lease, PauseReason::LoopGone, false);
                return Err(e);
            }
        };
        let claim = TurnClaim {
            lease,
            context,
            you: member.clone(),
            step: steps,
        };
        to_member(backend, &claim)
    }

    /// The whole context a turn starts from, once its message is in, with
    /// the note of a change of account (§9.6).
    async fn first_context(
        &self,
        backend: &dyn Backend,
        agent: &str,
        member: &MemberId,
        host: &Arc<dyn TurnHost>,
        delivered: &mut watch::Receiver<bool>,
    ) -> Result<TurnContext> {
        let delivery = tokio::time::timeout(DELIVERY_TIMEOUT, delivered.wait_for(|d| *d));
        if !matches!(delivery.await, Ok(Ok(_))) {
            let message = "The turn didn't start in time.";
            return Err(ChamberError::new(ErrorCode::Unreachable, message).into());
        }
        let mut context = in_loop(member, host.context(None)).await?;
        let name = |id: &str| backend.name_of(agent, &id.to_owned());
        if let Some(note) = account_change_note(&context.history, Some(member), name) {
            backend.note(agent, note);
            context = in_loop(member, host.context(None)).await?;
        }
        Ok(context)
    }

    /// The turn `lease` runs, if `member` holds it.
    fn leased(&self, lease: &str, member: &MemberId) -> Result<(AgentId, LeasedRun)> {
        let state = self.lock();
        let agent = state.leases.check(lease, member)?.agent_id.clone();
        let run = state
            .turns
            .get(&agent)
            .and_then(|s| s.run.as_ref())
            .ok_or_else(no_lease)?;
        Ok((
            agent,
            LeasedRun {
                host: run.host.clone(),
                tools: run.tools.clone(),
            },
        ))
    }

    /// A context as the loop owner gets it: without the tools that would
    /// call the host's models, and with other accounts' provider state
    /// dropped. The tools it lists are the ones their calls may name.
    fn for_loop_owner(
        &self,
        agent: &str,
        lease: &str,
        member: &MemberId,
        mut context: TurnContext,
    ) -> TurnContext {
        context
            .tools
            .retain(|tool| !HOST_MODEL_TOOLS.contains(&tool["name"].as_str().unwrap_or_default()));
        context.history = for_account(&context.history, Some(member));
        let mut state = self.lock();
        let run = state
            .turns
            .get_mut(agent)
            .filter(|s| {
                s.phase
                    == (Phase::Running {
                        lease: lease.to_owned(),
                    })
            })
            .and_then(|s| s.run.as_mut());
        if let Some(run) = run {
            run.tools = context
                .tools
                .iter()
                .filter_map(|t| Some((t["name"].as_str()?.to_owned(), t["input_schema"].clone())))
                .collect();
        }
        context
    }

    /// Record a finished step, once per index, in order.
    async fn step(&self, member: &MemberId, lease: &str, mut step: Step) -> Result<Value> {
        let (agent, run) = self.leased(lease, member)?;
        check_step(&step)?;
        {
            let mut state = self.lock();
            let served = state.turns.get_mut(&agent).ok_or_else(no_lease)?;
            if step.index < served.steps {
                return Ok(json!({ "at": now_ms() }));
            }
            if step.index > served.steps || served.recording {
                let message = format!("Steps are recorded in order: the next is {}.", served.steps);
                return Err(ChamberError::new(ErrorCode::Unreachable, message).into());
            }
            served.recording = true;
        }
        // Who ran it is the host's to say, never the client's. Markers
        // (compaction, cleared outputs) aren't replies and stay as they are.
        step.content.retain(|block| !is_loop_marker(block));
        if !is_marker(&step.content) {
            step.content.push(loop_marker(member));
        }
        let recorded = in_loop(member, run.host.step(step)).await;
        let mut state = self.lock();
        if let Some(served) = state.turns.get_mut(&agent) {
            served.recording = false;
            if recorded.is_ok() {
                served.steps += 1;
            }
        }
        recorded.map(|()| json!({ "at": now_ms() }))
    }

    /// Run a tool call once, whatever retries arrive. It runs on its own,
    /// so it finishes and is recorded even if the session drops.
    async fn tool_call(
        &self,
        member: &MemberId,
        lease: &str,
        call: ToolCallRequest,
    ) -> Result<ToolCallResult> {
        self.run_call(member, lease, call, None).await
    }

    /// Run `call`, or with `refused`, record that error as its result: a
    /// call that doesn't fit the tool set is refused the same way. Either
    /// happens once per `callId`.
    async fn run_call(
        &self,
        member: &MemberId,
        lease: &str,
        call: ToolCallRequest,
        refused: Option<String>,
    ) -> Result<ToolCallResult> {
        let (agent, run) = self.leased(lease, member)?;
        let refused = refused.or_else(|| check_call(&call, &run.tools).err());
        let mut result = {
            let mut state = self.lock();
            let run_state = state
                .turns
                .get_mut(&agent)
                .and_then(|s| s.run.as_mut())
                .ok_or_else(no_lease)?;
            match run_state.calls.get(&call.call_id) {
                Some(result) => result.clone(),
                None => {
                    let (sender, result) = watch::channel(None);
                    run_state.calls.insert(call.call_id.clone(), result.clone());
                    let host = run.host.clone();
                    let work = async move {
                        let outcome = match refused {
                            Some(problem) => {
                                host.refuse_call(&call.call_id, &problem).await.map(|()| {
                                    ToolCallResult {
                                        ok: false,
                                        content: Value::String(problem),
                                        summary: "Refused".into(),
                                    }
                                })
                            }
                            None => host.tool_call(call).await,
                        };
                        sender.send_replace(Some(outcome.map_err(|e| format!("{e:#}"))));
                    };
                    let actor = Some(member.clone());
                    tokio::spawn(crate::engine::as_actor(actor, in_loop(member, work)));
                    result
                }
            }
        };
        let outcome = result
            .wait_for(Option::is_some)
            .await
            .map_err(|_| ChamberError::new(ErrorCode::Internal, "The tool call was lost."))?
            .clone()
            .expect("waited for a result");
        outcome.map_err(|e| ChamberError::new(ErrorCode::Internal, e).into())
    }

    /// Whether the turn goes on after a reply without tool calls: the
    /// host's to say, once per step.
    async fn goes_on(&self, member: &MemberId, lease: &str, reply: ReplyEnd) -> Result<Value> {
        let (agent, run) = self.leased(lease, member)?;
        let steps = {
            let state = self.lock();
            let served = state.turns.get(&agent).ok_or_else(no_lease)?;
            let answered = served.run.as_ref().and_then(|r| r.goes_on);
            if let Some((_, goes_on)) = answered.filter(|(at, _)| *at == served.steps) {
                return Ok(json!({ "goesOn": goes_on }));
            }
            served.steps
        };
        let goes_on = in_loop(member, run.host.goes_on(reply)).await?;
        let mut state = self.lock();
        if let Some(run) = state.turns.get_mut(&agent).and_then(|s| s.run.as_mut()) {
            run.goes_on = Some((steps, goes_on));
        }
        Ok(json!({ "goesOn": goes_on }))
    }

    async fn end(&self, member: &MemberId, lease: &str, stop: TurnEnd) -> Result<Value> {
        let (agent, run) = self.leased(lease, member)?;
        in_loop(member, run.host.end(stop.clone())).await?;
        let mut state = self.lock();
        if state.leases.check(lease, member).is_err() {
            return Err(no_lease().into());
        }
        state.leases.revoke(&agent);
        if let Some(served) = state.turns.remove(&agent) {
            served.ended.send_replace(Some(stop));
        }
        Ok(json!({}))
    }

    /// Forward a live delta, at most [`DELTAS_PER_SECOND`] a turn. The
    /// finished step replaces them, so dropping some loses nothing.
    fn stream(&self, member: &MemberId, lease: &str, delta: StreamDelta) {
        let host = {
            let mut state = self.lock();
            let Ok(agent) = state
                .leases
                .check(lease, member)
                .map(|l| l.agent_id.clone())
            else {
                return;
            };
            let Some(run) = state.turns.get_mut(&agent).and_then(|s| s.run.as_mut()) else {
                return;
            };
            if !run.throttle.allow(Instant::now()) {
                return;
            }
            run.host.clone()
        };
        LOOP.sync_scope(member.clone(), || host.stream(delta));
    }
}

impl Default for TurnServer {
    fn default() -> Self {
        Self::new()
    }
}

/// What a leased command needs, copied out of the lock.
struct LeasedRun {
    host: Arc<dyn TurnHost>,
    tools: HashMap<String, Value>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum How {
    Claim,
    TakeOver,
    Resume,
}

/// What starting a turn records.
#[derive(Debug, PartialEq, Eq)]
enum Change {
    /// Its author starts it: nothing to record.
    Claimed,
    Resumed,
    TakenOver {
        from: MemberId,
    },
}

impl Change {
    fn event(self, turn: u32, member: &MemberId) -> Option<AgentEvent> {
        match self {
            Self::Claimed => None,
            Self::Resumed => Some(AgentEvent::TurnResumed {
                turn,
                loop_owner: member.clone(),
            }),
            Self::TakenOver { from } => Some(AgentEvent::TurnTakenOver {
                turn,
                from,
                to: member.clone(),
            }),
        }
    }
}

/// Whether `member` may start a turn in `phase` this way, and what it records.
fn transition(
    how: How,
    phase: &Phase,
    member: &MemberId,
    author: &MemberId,
    loop_owner: Option<&MemberId>,
) -> Result<Change, ChamberError> {
    let own = Some(member) == loop_owner;
    match (phase, how) {
        (Phase::Running { .. }, _) => Err(conflict(
            "Someone else runs this turn.",
            loop_owner.cloned(),
        )),
        (Phase::Offered | Phase::Waiting, How::Claim | How::Resume) if member == author => {
            Ok(Change::Claimed)
        }
        (Phase::Waiting, How::TakeOver) if member == author => Ok(Change::Claimed),
        (Phase::Waiting, How::TakeOver) => Ok(Change::TakenOver {
            from: author.clone(),
        }),
        (Phase::Paused, How::Resume | How::Claim | How::TakeOver) if own => Ok(Change::Resumed),
        (Phase::Paused, How::TakeOver) => Ok(Change::TakenOver {
            from: loop_owner.unwrap_or(author).clone(),
        }),
        (Phase::Offered, How::TakeOver) => Err(conflict(
            "This turn is offered to its author, who is online.",
            None,
        )),
        _ => Err(ChamberError::new(
            ErrorCode::Forbidden,
            "This turn isn't yours. Take it over to continue it on your account.",
        )),
    }
}

fn conflict(message: &str, held_by: Option<MemberId>) -> ChamberError {
    let mut error = ChamberError::new(ErrorCode::Conflict, message);
    if let Some(member) = held_by {
        error.details.insert("heldBy".into(), Value::String(member));
    }
    error
}

/// A step must be what a model could have written: content blocks and
/// whole tool calls, within the size limit. A call naming a tool outside
/// the set is kept, as a model's mistake: running it is refused.
fn check_step(step: &Step) -> Result<(), ChamberError> {
    let invalid = |message: String| ChamberError::new(ErrorCode::Invalid, message);
    let size = serde_json::to_vec(&step.content).map_or(usize::MAX, |b| b.len());
    if size > MAX_STEP_BYTES {
        return Err(ChamberError::new(
            ErrorCode::TooLarge,
            "The step is too large.",
        ));
    }
    if step.content.is_empty() || step.model.trim().is_empty() {
        return Err(invalid(
            "A step needs content and the model that wrote it.".into(),
        ));
    }
    for block in &step.content {
        let Some(kind) = block["type"].as_str() else {
            return Err(invalid("Every content block needs a type.".into()));
        };
        if kind == "tool_use" {
            let named = block["id"].as_str().is_some_and(|id| !id.is_empty());
            if !named || !block["name"].is_string() || !block["input"].is_object() {
                return Err(invalid(
                    "A tool call needs an id, a name and an input.".into(),
                ));
            }
        }
    }
    Ok(())
}

/// Why a tool call can't run, as the model is told.
fn check_call(call: &ToolCallRequest, tools: &HashMap<String, Value>) -> Result<(), String> {
    let Some(schema) = tools.get(&call.name) else {
        return Err(format!("Unknown tool {}.", call.name));
    };
    schema::check(schema, &call.input).map_err(|problem| format!("Invalid input: {problem}."))
}

/// A compaction or cleared-outputs marker rather than a reply: the shape
/// the engine's host records as a marker.
fn is_marker(content: &[Value]) -> bool {
    matches!(content, [block] if block["type"] == "compaction" || block["type"] == crate::provider::CLEARED_BLOCK)
}

/// `work`, with what it records marked as run in `member`'s Muon.
fn in_loop<F: std::future::Future>(
    member: &MemberId,
    work: F,
) -> impl std::future::Future<Output = F::Output> + use<F> {
    LOOP.scope(member.clone(), work)
}

/// `value` as it leaves the host for a member.
fn to_member(backend: &dyn Backend, value: &impl serde::Serialize) -> Result<Value> {
    let mut value = serde_json::to_value(value)?;
    backend.redact(&mut value);
    Ok(value)
}

/// Counts deltas per second.
#[derive(Debug)]
struct Throttle {
    since: Instant,
    sent: u32,
}

impl Default for Throttle {
    fn default() -> Self {
        Self {
            since: Instant::now(),
            sent: 0,
        }
    }
}

impl Throttle {
    fn allow(&mut self, now: Instant) -> bool {
        if now.duration_since(self.since) >= Duration::from_secs(1) {
            self.since = now;
            self.sent = 0;
        }
        self.sent += 1;
        self.sent <= DELTAS_PER_SECOND
    }
}

#[cfg(test)]
mod tests;
