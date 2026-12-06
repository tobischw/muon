//! Remote turns (docs/multiplayer/plan.md WP4): a host engine and members'
//! client engines in one process, each with its own scripted model, joined
//! by in-memory turn links that send every command through JSON. A
//! member's turn runs on their own model while its tools run on the host.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use anyhow::{Result, anyhow};
use async_trait::async_trait;
use bytes::Bytes;
use serde_json::{Value, json};
use tokio_util::sync::CancellationToken;

use super::{Recorder, bundled_extensions, git, is_idle, reply, tool_use, use_model};
use crate::chamber::Roster;
use crate::engine::turns::{Retry, StreamDelta, TurnCommand, TurnLink, TurnNews, TurnOffer};
use crate::engine::{Engine, NewMessage, NewThread, as_actor};
use crate::protocol::{
    AgentEvent, AgentOptions, AwayRuns, Effort, Envelope, MemberInfo, MessageMode,
    PermissionDecision, PermissionMode, Project, ProjectPolicy, Role, ScheduleCondition,
    ScheduleRequest, now_ms,
};
use crate::provider::{
    ModelRequest, ModelResponse, Provider, ProviderError, StopReason, StreamEvent,
};

const OWNER: &str = "m_tobi";
const ANA: &str = "m_ana";
const SAM: &str = "m_sam";
const CLIENT_KEY: &str = "sk-ant-client-secret-0000000000";

type Script = dyn Fn(usize, &ModelRequest) -> ModelResponse + Send + Sync;

/// One engine's model: answers its `n`th request from a script, and keeps
/// every request it got.
struct Model {
    script: Box<Script>,
    requests: Mutex<Vec<String>>,
}

impl Model {
    fn new(
        script: impl Fn(usize, &ModelRequest) -> ModelResponse + Send + Sync + 'static,
    ) -> Arc<Self> {
        Arc::new(Self {
            script: Box::new(script),
            requests: Mutex::default(),
        })
    }

    fn requests(&self) -> Vec<String> {
        self.requests.lock().unwrap().clone()
    }
}

#[async_trait]
impl Provider for Model {
    async fn stream(
        &self,
        request: &ModelRequest,
        _: &mut (dyn FnMut(StreamEvent) + Send),
        _: &CancellationToken,
    ) -> Result<ModelResponse, ProviderError> {
        let n = {
            let mut requests = self.requests.lock().unwrap();
            requests.push(serde_json::to_string(&(&request.messages, &request.tools)).unwrap());
            requests.len() - 1
        };
        Ok((self.script)(n, request))
    }
}

fn say(text: &str) -> ModelResponse {
    reply(
        vec![json!({ "type": "text", "text": text })],
        StopReason::EndTurn,
    )
}

fn calling(id: &str, name: &str, input: Value) -> ModelResponse {
    reply(vec![tool_use(id, name, input)], StopReason::ToolUse)
}

/// Never called: the host's model in `members` mode.
fn untouchable() -> Arc<Model> {
    Model::new(|_, _| say("The host's model ran."))
}

/// How a link's claims go: an offer, someone's turn taken over, or one's own resumed.
#[derive(Clone, Copy, PartialEq)]
enum Claim {
    Offer,
    TakeOver,
    Resume,
}

/// A member's session with the host, through JSON, as WP5's link and WP2's
/// host loop carry it. While `down`, every call fails as a dropped connection would.
struct Link {
    host: Engine,
    member: String,
    claim: Claim,
    down: AtomicBool,
    sent: Mutex<Vec<String>>,
}

#[async_trait]
impl TurnLink for Link {
    async fn call(&self, cmd: TurnCommand) -> Result<Value> {
        let cmd = match (self.claim, cmd) {
            (Claim::TakeOver, TurnCommand::ClaimTurn { agent_id, turn }) => {
                TurnCommand::TakeOverTurn { agent_id, turn }
            }
            (Claim::Resume, TurnCommand::ClaimTurn { agent_id, .. }) => {
                TurnCommand::ResumeTurn { agent_id }
            }
            (_, cmd) => cmd,
        };
        let wire = serde_json::to_string(&cmd)?;
        self.sent.lock().unwrap().push(wire.clone());
        if self.down.load(Ordering::SeqCst) {
            return Err(anyhow!("connection reset"));
        }
        let member = self.member.clone();
        let answer = as_actor(
            Some(member.clone()),
            self.host.serve_turn(&member, serde_json::from_str(&wire)?),
        )
        .await?;
        Ok(serde_json::from_str(&answer.to_string())?)
    }

    async fn blob(&self, id: u32) -> Result<Bytes> {
        Err(anyhow!("no blob {id}"))
    }

    fn stream(&self, lease: &str, delta: StreamDelta) {
        if self.down.load(Ordering::SeqCst) {
            return;
        }
        let (host, member) = (self.host.clone(), self.member.clone());
        let cmd = TurnCommand::Stream {
            lease: lease.to_owned(),
            delta,
        };
        tokio::spawn(async move { host.serve_turn(&member, cmd).await });
    }
}

/// A member's Muon: its engine, model and home.
struct Client {
    engine: Engine,
    recorder: Arc<Recorder>,
    model: Arc<Model>,
    _home: tempfile::TempDir,
}

struct World {
    /// The Chamber host's subscription to offers (WP2's part): with it,
    /// members' turns run in their Muons.
    _relay: tokio::sync::broadcast::Receiver<TurnNews>,
    host: Engine,
    recorder: Arc<Recorder>,
    model: Arc<Model>,
    project: Project,
    clients: HashMap<&'static str, Client>,
    links: Mutex<Vec<Arc<Link>>>,
    _dirs: (tempfile::TempDir, tempfile::TempDir),
}

async fn repo() -> tempfile::TempDir {
    let repo = tempfile::tempdir().unwrap();
    git(repo.path(), &["init", "-q", "-b", "main"]).await;
    git(repo.path(), &["config", "user.email", "t@example.com"]).await;
    git(repo.path(), &["config", "user.name", "t"]).await;
    std::fs::write(repo.path().join("README.md"), "hello\n").unwrap();
    git(repo.path(), &["add", "-A"]).await;
    git(repo.path(), &["commit", "-qm", "init"]).await;
    repo
}

const SETTINGS: &str = r#"{ "context.projectContext": false, "threads.autoTitle": false,
    "threads.autoGroup": false, "agent.defaultModel": "test", "agent.defaultEffort": "low" }"#;

/// Tobi shares the project with Ana and Sam.
fn roster() -> Roster {
    let member = |id: &str, label: &str, role| MemberInfo {
        id: id.into(),
        label: label.into(),
        name: label.into(),
        color: 0,
        role,
        avatar: None,
    };
    Roster {
        owner: OWNER.into(),
        members: vec![
            member(OWNER, "Tobi", Role::Owner),
            member(ANA, "Ana", Role::Collaborator),
            member(SAM, "Sam", Role::Collaborator),
        ],
    }
}

fn quick_retry() -> Retry {
    Retry {
        hold: Duration::from_millis(300),
        first: Duration::from_millis(20),
        longest: Duration::from_millis(50),
    }
}

impl World {
    /// A host sharing a project in `members` mode under `policy`, and a
    /// client for each of `members` with its model.
    async fn new(policy: ProjectPolicy, members: Vec<(&'static str, Arc<Model>)>) -> Self {
        Self::with_host_model(policy, members, untouchable()).await
    }

    async fn with_host_model(
        policy: ProjectPolicy,
        members: Vec<(&'static str, Arc<Model>)>,
        model: Arc<Model>,
    ) -> Self {
        let (repo, home) = (repo().await, tempfile::tempdir().unwrap());
        std::fs::write(home.path().join("settings.json"), SETTINGS).unwrap();
        let recorder = Arc::new(Recorder::default());
        let host =
            Engine::open(home.path().into(), bundled_extensions(), recorder.clone()).unwrap();
        use_model(&host, model.clone());
        host.inner
            .turns
            .server
            .set_grace(Duration::from_millis(200));
        let project = host
            .add_project(repo.path().to_str().unwrap())
            .await
            .unwrap();
        host.share_project(&project.id, roster(), policy).unwrap();
        let mut clients = HashMap::new();
        for (member, model) in members {
            let home = tempfile::tempdir().unwrap();
            std::fs::write(home.path().join("settings.json"), SETTINGS).unwrap();
            let config = json!({ "apiKeys": { "anthropic": CLIENT_KEY } });
            std::fs::write(home.path().join("config.json"), config.to_string()).unwrap();
            let recorder = Arc::new(Recorder::default());
            let engine =
                Engine::open(home.path().into(), bundled_extensions(), recorder.clone()).unwrap();
            use_model(&engine, model.clone());
            engine.inner.turns.set_retry(quick_retry());
            let client = Client {
                engine,
                recorder,
                model,
                _home: home,
            };
            clients.insert(member, client);
        }
        Self {
            _relay: host.turn_news(),
            host,
            recorder,
            model,
            project,
            clients,
            links: Mutex::default(),
            _dirs: (repo, home),
        }
    }

    fn connect(&self, member: &str, device: &str) {
        self.host
            .turn_device_connected(&member.into(), &device.into());
    }

    fn disconnect(&self, member: &str, device: &str) {
        self.host
            .turn_device_disconnected(&member.into(), &device.into());
    }

    fn link(&self, member: &str, claim: Claim) -> Arc<Link> {
        let link = Arc::new(Link {
            host: self.host.clone(),
            member: member.into(),
            claim,
            down: AtomicBool::new(false),
            sent: Mutex::default(),
        });
        self.links.lock().unwrap().push(link.clone());
        link
    }

    /// Everything any member's Muon sent the host.
    fn sent(&self) -> String {
        let links = self.links.lock().unwrap();
        links
            .iter()
            .flat_map(|l| l.sent.lock().unwrap().clone())
            .collect::<Vec<_>>()
            .join("\n")
    }

    /// Run `member`'s Muon on `offer` (or take over or resume), in the background.
    fn run(&self, member: &'static str, offer: TurnOffer, claim: Claim) -> Arc<Link> {
        let link = self.link(member, claim);
        let engine = self.clients[member].engine.clone();
        let turn_link = link.clone();
        tokio::spawn(async move {
            if let Err(e) = engine.claim_remote_turn(turn_link, offer).await {
                tracing::debug!("a remote turn ended early: {e:#}");
            }
        });
        link
    }

    /// Claim every offer made to `member`, as their Muon does for their own messages.
    fn claim_offers(self: &Arc<Self>, member: &'static str) {
        let mut news = self.host.turn_news();
        let world = Arc::downgrade(self);
        tokio::spawn(async move {
            while let Ok(news) = news.recv().await {
                let Some(world) = world.upgrade() else { return };
                if let TurnNews::Offer { member: to, offer } = news
                    && to == member
                {
                    world.run(member, offer, Claim::Offer);
                }
            }
        });
    }

    async fn thread_by(&self, member: &str, prompt: &str, mode: PermissionMode) -> String {
        let options = AgentOptions {
            model: "test".into(),
            effort: Effort::Low,
            mode,
        };
        let new = NewThread::new(&self.project.id, prompt, options);
        as_actor(Some(member.into()), self.host.create_thread(new))
            .await
            .unwrap()
    }

    async fn idle(&self, thread: &str) {
        self.recorder
            .wait_for("the thread idle", |e| is_idle(e, thread))
            .await;
    }

    /// Wait for turn `turn` of `thread` to be checkpointed: its very end.
    async fn turn_done(&self, thread: &str, turn: u32) {
        let done = |e: &Envelope| {
            e.agent_id == thread
                && matches!(e.event, AgentEvent::Checkpoint { turn: t, .. } if t == turn)
        };
        self.recorder.wait_for("the turn's checkpoint", done).await;
    }

    fn host_events(&self, thread: &str) -> Vec<Envelope> {
        let events = self.recorder.events();
        events
            .into_iter()
            .filter(|e| e.agent_id == thread)
            .collect()
    }

    fn worktree(&self, thread: &str) -> std::path::PathBuf {
        let info = self.host.inner.agent(thread).unwrap().info.clone();
        info.cwd.into()
    }
}

/// Writes the notes on the host, then says it's done.
fn writes_notes() -> Arc<Model> {
    Model::new(|n, _| match n {
        0 => calling(
            "w1",
            "write_file",
            json!({ "path": "notes.txt", "content": "Ana's notes\n" }),
        ),
        _ => say("Wrote the notes."),
    })
}

#[tokio::test(flavor = "multi_thread")]
async fn a_members_turn_runs_on_their_model_and_its_tools_on_the_host() {
    let world = Arc::new(World::new(ProjectPolicy::default(), vec![(ANA, writes_notes())]).await);
    world.connect(ANA, "d_ana");
    world.claim_offers(ANA);
    let thread = world
        .thread_by(ANA, "Write the notes", PermissionMode::FullAuto)
        .await;
    world.turn_done(&thread, 1).await;

    // Keys never cross: Ana's model ran the turn, the host's never did,
    // and nothing Ana's Muon sent names her key.
    assert_eq!(world.model.requests().len(), 0);
    assert_eq!(world.clients[ANA].model.requests().len(), 2);
    assert!(!world.sent().contains(CLIENT_KEY));
    assert!(!world.sent().contains("apiKeys"));

    // The tool ran in the host's worktree, and its transcript has the
    // turn's events, those of Ana's loop marked as hers.
    let notes = world.worktree(&thread).join("notes.txt");
    assert_eq!(std::fs::read_to_string(notes).unwrap(), "Ana's notes\n");
    let events = world.host_events(&thread);
    let finished = events
        .iter()
        .find(|e| matches!(e.event, AgentEvent::ToolFinished { .. }))
        .expect("the tool call is in the host's transcript");
    assert_eq!(finished.loop_owner.as_deref(), Some(ANA));
    assert!(
        events
            .iter()
            .any(|e| matches!(e.event, AgentEvent::Checkpoint { .. }))
    );
    assert!(events.iter().any(
        |e| matches!(e.event, AgentEvent::Usage { .. }) && e.loop_owner.as_deref() == Some(ANA)
    ));

    // Her own Muon shows nothing of the loop twice: the host's stream is the transcript.
    let local = world.clients[ANA].recorder.events();
    assert!(local.iter().all(|e| e.agent_id != thread), "{local:#?}");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_call_that_needs_an_approver_waits_and_a_denial_reaches_the_model() {
    let model = Model::new(|n, request| match n {
        0 => calling("b1", "bash", json!({ "command": "touch deployed.txt" })),
        1 => calling("x1", "launch_rockets", json!({})),
        _ => {
            let history = serde_json::to_string(&request.messages).unwrap();
            assert!(history.contains("denied"), "{history}");
            assert!(history.contains("Unknown tool launch_rockets"), "{history}");
            say("Understood.")
        }
    });
    let world = Arc::new(World::new(ProjectPolicy::default(), vec![(ANA, model)]).await);
    world.connect(ANA, "d_ana");
    world.claim_offers(ANA);
    let thread = world
        .thread_by(ANA, "Deploy", PermissionMode::AutoEdit)
        .await;
    let asked = world
        .recorder
        .wait_for("the approval", |e| {
            e.agent_id == thread && matches!(e.event, AgentEvent::PermissionRequested { .. })
        })
        .await;
    let AgentEvent::PermissionRequested { request } = asked.event else {
        unreachable!()
    };
    world
        .host
        .resolve_permission(&request.id, PermissionDecision::Deny)
        .unwrap();
    world.idle(&thread).await;
    assert!(!world.worktree(&thread).join("deployed.txt").exists());
    assert_eq!(world.clients[ANA].model.requests().len(), 3);
    assert_eq!(world.model.requests().len(), 0);
}

/// Ana's model: reads with a signed thought, then her connection drops as
/// she writes; on her next request (after resuming) she finishes.
fn drops_mid_turn(down: Arc<AtomicBool>) -> Arc<Model> {
    Model::new(move |n, _| match n {
        0 => reply(
            vec![
                json!({ "type": "thinking", "thinking": "Let me look", "signature": "ana-sig" }),
                tool_use("r1", "read_file", json!({ "path": "README.md" })),
            ],
            StopReason::ToolUse,
        ),
        1 => {
            down.store(true, Ordering::SeqCst);
            calling(
                "w1",
                "write_file",
                json!({ "path": "half.txt", "content": "half\n" }),
            )
        }
        _ => say("Finished it after all."),
    })
}

/// Starts Ana's turn and drops her mid-turn; returns the thread once the host paused it.
async fn paused_turn(world: &Arc<World>, down: &Arc<AtomicBool>) -> String {
    world.connect(ANA, "d_ana_mac");
    let mut news = world.host.turn_news();
    let thread = world
        .thread_by(ANA, "Fix the README", PermissionMode::FullAuto)
        .await;
    let offer = loop {
        if let TurnNews::Offer { offer, .. } = news.recv().await.unwrap() {
            break offer;
        }
    };
    let link = world.run(ANA, offer, Claim::Offer);
    // The model's second reply takes her link down with it.
    let watch = down.clone();
    tokio::spawn(async move {
        while !watch.load(Ordering::SeqCst) {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        link.down.store(true, Ordering::SeqCst);
    });
    world
        .recorder
        .wait_for("Ana's second request", |_| down.load(Ordering::SeqCst))
        .await;
    world.disconnect(ANA, "d_ana_mac");
    world
        .recorder
        .wait_for("the turn paused", |e| {
            e.agent_id == thread && matches!(e.event, AgentEvent::TurnPaused { .. })
        })
        .await;
    thread
}

#[tokio::test(flavor = "multi_thread")]
async fn a_dropped_loop_owner_pauses_and_resumes_from_another_device() {
    let down = Arc::new(AtomicBool::new(false));
    let world = Arc::new(
        World::new(
            ProjectPolicy::default(),
            vec![(ANA, drops_mid_turn(down.clone()))],
        )
        .await,
    );
    let thread = paused_turn(&world, &down).await;

    world.connect(ANA, "d_ana_laptop");
    let offer = TurnOffer {
        agent_id: thread.clone(),
        turn: 1,
        reason: crate::protocol::TurnOfferReason::Message,
    };
    world.run(ANA, offer, Claim::Resume);
    world.idle(&thread).await;
    let events = world.host_events(&thread);
    assert!(
        events
            .iter()
            .any(|e| matches!(e.event, AgentEvent::TurnResumed { .. }))
    );
    assert_eq!(
        world.model.requests().len(),
        0,
        "nothing falls back to the host"
    );
    // Ana's own thinking stays in her own requests.
    let requests = world.clients[ANA].model.requests();
    assert!(requests.last().unwrap().contains("ana-sig"));
}

#[tokio::test(flavor = "multi_thread")]
async fn someone_else_takes_over_on_their_account_without_anas_provider_state() {
    let down = Arc::new(AtomicBool::new(false));
    let sams = Model::new(|_, _| say("Done, on Sam's account."));
    let members = vec![(ANA, drops_mid_turn(down.clone())), (SAM, sams)];
    let world = Arc::new(World::new(ProjectPolicy::default(), members).await);
    let thread = paused_turn(&world, &down).await;

    world.connect(SAM, "d_sam");
    let offer = TurnOffer {
        agent_id: thread.clone(),
        turn: 1,
        reason: crate::protocol::TurnOfferReason::Message,
    };
    world.run(SAM, offer, Claim::TakeOver);
    world.idle(&thread).await;

    let events = world.host_events(&thread);
    let taken = events
        .iter()
        .find(|e| matches!(e.event, AgentEvent::TurnTakenOver { .. }))
        .expect("taken over");
    assert_eq!(taken.by.as_deref(), Some(SAM));
    // Sam's request has the note about the change, and not Ana's signed thinking.
    let requests = world.clients[SAM].model.requests();
    assert_eq!(requests.len(), 1);
    assert!(requests[0].contains("The previous turn ran in Ana's Muon"));
    assert!(!requests[0].contains("ana-sig"));
    // His steps carry his loop; nothing ran on the host's model.
    let last_usage = events
        .iter()
        .rev()
        .find(|e| matches!(e.event, AgentEvent::Usage { .. }))
        .unwrap();
    assert_eq!(last_usage.loop_owner.as_deref(), Some(SAM));
    assert_eq!(world.model.requests().len(), 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn shared_turns_offer_no_tool_that_would_call_the_hosts_models() {
    let world = Arc::new(World::new(ProjectPolicy::default(), vec![(ANA, writes_notes())]).await);
    world.connect(ANA, "d_ana");
    world.claim_offers(ANA);
    let thread = world
        .thread_by(ANA, "Write the notes", PermissionMode::FullAuto)
        .await;
    world.idle(&thread).await;
    let first = &world.clients[ANA].model.requests()[0];
    let tools: Value = serde_json::from_str::<(Value, Value)>(first).unwrap().1;
    let names: Vec<&str> = tools
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|t| t["name"].as_str())
        .collect();
    assert!(names.contains(&"write_file"));
    assert!(
        !names.contains(&"task") && !names.contains(&"scout"),
        "{names:?}"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_turn_of_an_offline_author_waits_and_can_be_moved_or_taken_over() {
    let sams = Model::new(|_, _| say("Sam ran Ana's message."));
    let world = Arc::new(World::new(ProjectPolicy::default(), vec![(SAM, sams)]).await);
    // The owner's own thread, on the host's keys, and a message from Ana while she's away.
    let thread = world
        .thread_by(OWNER, "Plan the release", PermissionMode::FullAuto)
        .await;
    world.idle(&thread).await;
    let message = NewMessage::new("and add a changelog", MessageMode::Queue);
    as_actor(Some(ANA.into()), async {
        world.host.send_message(&thread, message)
    })
    .await
    .unwrap();
    let waiting = |count: usize| {
        let (thread, world) = (thread.clone(), world.clone());
        move |_: &Envelope| {
            world
                .host_events(&thread)
                .iter()
                .filter(|e| matches!(e.event, AgentEvent::TurnWaiting { .. }))
                .count()
                >= count
        }
    };
    world
        .recorder
        .wait_for("Ana's turn waiting", waiting(1))
        .await;

    // An approver moves it to the end of the queue: it comes up again, and waits again.
    world.host.move_waiting_turn_to_end(&thread).unwrap();
    world.recorder.wait_for("waiting again", waiting(2)).await;

    // Sam takes it over on his account.
    world.connect(SAM, "d_sam");
    let offer = TurnOffer {
        agent_id: thread.clone(),
        turn: 2,
        reason: crate::protocol::TurnOfferReason::Queued,
    };
    world.run(SAM, offer, Claim::TakeOver);
    world
        .recorder
        .wait_for("Sam's turn ran", |e| {
            e.agent_id == thread && matches!(e.event, AgentEvent::Checkpoint { turn: 2, .. })
        })
        .await;
    assert_eq!(world.clients[SAM].model.requests().len(), 1);
    let text = world.clients[SAM].model.requests()[0].clone();
    assert!(text.contains("and add a changelog"));
}

fn scheduled(prompt: &str) -> ScheduleRequest {
    ScheduleRequest {
        prompt: prompt.into(),
        trigger: vec![ScheduleCondition::At { time: now_ms() }],
        title: Some("Nightly".into()),
        options: AgentOptions {
            model: "test".into(),
            effort: Effort::Low,
            mode: PermissionMode::FullAuto,
        },
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_schedule_waits_for_its_offline_payer_and_runs_when_they_connect() {
    let anas = Model::new(|_, _| say("Ran the nightly check."));
    let world = Arc::new(World::new(ProjectPolicy::default(), vec![(ANA, anas)]).await);
    world.claim_offers(ANA);
    let schedule = as_actor(
        Some(ANA.into()),
        world
            .host
            .schedule_thread(&world.project.id, scheduled("Check the build")),
    );
    let thread = schedule.await.unwrap();
    let spawned = world.recorder.wait_for("the schedule", |e| {
        e.agent_id == thread && matches!(e.event, AgentEvent::Scheduled { .. })
    });
    let AgentEvent::Scheduled { schedule } = spawned.await.event else {
        unreachable!()
    };
    assert_eq!(
        schedule.payer.as_deref(),
        Some(ANA),
        "whoever created it pays"
    );
    world
        .recorder
        .wait_for("the run waiting for Ana", |e| {
            e.agent_id == thread && matches!(e.event, AgentEvent::TurnWaiting { .. })
        })
        .await;
    assert_eq!(world.clients[ANA].model.requests().len(), 0);

    world.connect(ANA, "d_ana");
    world.idle(&thread).await;
    assert_eq!(world.clients[ANA].model.requests().len(), 1);
    assert_eq!(world.model.requests().len(), 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_schedule_whose_payer_stays_away_is_missed() {
    let world = Arc::new(World::new(ProjectPolicy::default(), vec![(ANA, untouchable())]).await);
    world
        .host
        .inner
        .turns
        .set_scheduled_run_waits(Duration::from_millis(200));
    let schedule = as_actor(
        Some(ANA.into()),
        world
            .host
            .schedule_thread(&world.project.id, scheduled("Check the build")),
    );
    let thread = schedule.await.unwrap();
    world
        .recorder
        .wait_for("the missed run", |e| {
            e.agent_id == thread && matches!(e.event, AgentEvent::ScheduleRunMissed { .. })
        })
        .await;
    // Connecting later starts nothing.
    world.connect(ANA, "d_ana");
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!(world.clients[ANA].model.requests().len(), 0);
    assert_eq!(world.model.requests().len(), 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn with_away_runs_on_the_host_a_scheduled_run_uses_the_hosts_model() {
    let policy = ProjectPolicy {
        away_runs: AwayRuns::Host,
        ..ProjectPolicy::default()
    };
    let host_model = Model::new(|_, _| say("Ran on the host's keys."));
    let world =
        Arc::new(World::with_host_model(policy, vec![(ANA, untouchable())], host_model).await);
    let schedule = as_actor(
        Some(ANA.into()),
        world
            .host
            .schedule_thread(&world.project.id, scheduled("Check the build")),
    );
    let thread = schedule.await.unwrap();
    world.idle(&thread).await;
    assert_eq!(world.model.requests().len(), 1);
    assert_eq!(world.clients[ANA].model.requests().len(), 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_host_secret_a_tool_prints_is_redacted_for_the_members_model() {
    const HOST_KEY: &str = "sk-ant-host-secret-1111111111111111";
    let model = Model::new(|n, _| match n {
        0 => calling("r1", "read_file", json!({ "path": "deploy.txt" })),
        _ => say("Read it."),
    });
    let world = Arc::new(World::new(ProjectPolicy::default(), vec![(ANA, model)]).await);
    let config = json!({ "apiKeys": { "anthropic": HOST_KEY } });
    let host_home = world._dirs.1.path();
    std::fs::write(host_home.join("config.json"), config.to_string()).unwrap();
    // The project has a file with the host's key in it.
    let repo = world._dirs.0.path();
    std::fs::write(repo.join("deploy.txt"), format!("KEY={HOST_KEY}\n")).unwrap();
    git(repo, &["add", "-A"]).await;
    git(repo, &["commit", "-qm", "deploy"]).await;
    world.connect(ANA, "d_ana");
    world.claim_offers(ANA);
    let thread = world
        .thread_by(ANA, "What's in deploy.txt?", PermissionMode::FullAuto)
        .await;
    world.turn_done(&thread, 1).await;
    let requests = world.clients[ANA].model.requests();
    assert_eq!(requests.len(), 2);
    assert!(!requests[1].contains(HOST_KEY), "{}", requests[1]);
    assert!(requests[1].contains("[redacted]"));
}
