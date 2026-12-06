//! The host's side of remote turns against a fake engine: leases, offers,
//! checks, retries, pausing and taking over.

use std::sync::atomic::{AtomicUsize, Ordering};

use async_trait::async_trait;
use serde_json::json;

use super::*;
use crate::protocol::{StreamedKind, Usage};

/// Stands in for the engine's own `TurnHost`.
#[derive(Default)]
struct FakeHost {
    history: Mutex<Vec<Value>>,
    steps: Mutex<Vec<Step>>,
    calls: AtomicUsize,
    streamed: AtomicUsize,
    ended: Mutex<Vec<TurnEnd>>,
    /// How long each tool call takes.
    call_time: Duration,
}

#[async_trait]
impl TurnHost for FakeHost {
    async fn context(&self, after: Option<u64>) -> Result<TurnContext> {
        let history = self.history.lock().unwrap().clone();
        let from = after.unwrap_or(0) as usize;
        Ok(TurnContext {
            system: "You are Muon".into(),
            tools: vec![json!({
                "name": "bash",
                "input_schema": {
                    "type": "object",
                    "properties": { "command": { "type": "string" } },
                    "required": ["command"]
                }
            })],
            history: history[from.min(history.len())..].to_vec(),
            at: history.len() as u64,
        })
    }

    async fn tool_call(&self, call: ToolCallRequest) -> Result<ToolCallResult> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        tokio::time::sleep(self.call_time).await;
        Ok(ToolCallResult {
            ok: true,
            content: json!(format!("ran {} with SECRET-KEY", call.input["command"])),
            summary: "exit 0".into(),
        })
    }

    async fn step(&self, step: Step) -> Result<()> {
        let message = json!({ "role": "assistant", "content": step.content });
        self.history.lock().unwrap().push(message);
        self.steps.lock().unwrap().push(step);
        Ok(())
    }

    fn stream(&self, _delta: StreamDelta) {
        self.streamed.fetch_add(1, Ordering::SeqCst);
    }

    async fn pause(&self, _reason: PauseReason) -> Result<()> {
        Ok(())
    }

    async fn end(&self, end: TurnEnd) -> Result<()> {
        self.ended.lock().unwrap().push(end);
        Ok(())
    }
}

/// Stands in for the engine: one host for every loop owner, and what it recorded.
#[derive(Default)]
struct FakeBackend {
    host: Arc<FakeHost>,
    events: Mutex<Vec<(AgentEvent, Option<MemberId>)>>,
    notes: Mutex<Vec<String>>,
}

impl Backend for FakeBackend {
    fn turn_host(&self, _agent: &str) -> Result<Arc<dyn TurnHost>> {
        Ok(self.host.clone())
    }

    fn record(&self, _agent: &str, event: AgentEvent, by: Option<&MemberId>) {
        self.events.lock().unwrap().push((event, by.cloned()));
    }

    fn redact(&self, value: &mut Value) {
        let text = value.to_string().replace("SECRET-KEY", "[redacted]");
        *value = serde_json::from_str(&text).unwrap();
    }

    fn loop_owner(&self, _agent: &str, _member: &MemberId) {}

    fn name_of(&self, _agent: &str, member: &MemberId) -> String {
        member.trim_start_matches("m_").to_owned()
    }

    fn note(&self, _agent: &str, text: String) {
        self.notes.lock().unwrap().push(text.clone());
        let note = json!({ "role": "user", "content": [{ "type": "text", "text": text }] });
        self.host.history.lock().unwrap().push(note);
    }
}

impl FakeBackend {
    /// What it recorded, as JSON: events aren't comparable themselves.
    fn events(&self) -> Vec<Value> {
        let events = self.events.lock().unwrap();
        events.iter().map(|(e, _)| as_json(e)).collect()
    }
}

fn as_json(event: &AgentEvent) -> Value {
    serde_json::to_value(event).unwrap()
}

fn ana() -> MemberId {
    "m_ana".into()
}

fn sam() -> MemberId {
    "m_sam".into()
}

struct Setup {
    server: Arc<TurnServer>,
    backend: Arc<FakeBackend>,
    opened: Opened,
}

/// A thread whose turn 1 is Ana's, with Ana online and her message in.
fn setup(grace: Duration) -> Setup {
    let server = Arc::new(TurnServer::with_grace(grace));
    let backend = Arc::new(FakeBackend::default());
    backend.host.history.lock().unwrap().push(json!({
        "role": "user", "content": [{ "type": "text", "text": "fix the cart" }]
    }));
    server.connected(&ana(), "d_ana_mac");
    let opened = server.open(&*backend, "t_1", 1, &ana(), TurnOfferReason::Message, true);
    Setup {
        server,
        backend,
        opened,
    }
}

impl Setup {
    async fn serve(&self, member: &MemberId, cmd: TurnCommand) -> Result<Value> {
        self.server.serve(self.backend.clone(), member, cmd).await
    }

    async fn claim(&self, member: &MemberId) -> Result<TurnClaim> {
        let cmd = TurnCommand::ClaimTurn {
            agent_id: "t_1".into(),
            turn: 1,
        };
        Ok(serde_json::from_value(self.serve(member, cmd).await?)?)
    }

    async fn call(
        &self,
        member: &MemberId,
        lease: &str,
        id: &str,
        input: Value,
    ) -> Result<ToolCallResult> {
        let call = ToolCallRequest {
            call_id: id.into(),
            name: "bash".into(),
            input,
        };
        let cmd = TurnCommand::ToolCall {
            lease: lease.into(),
            call,
        };
        Ok(serde_json::from_value(self.serve(member, cmd).await?)?)
    }

    async fn step(
        &self,
        member: &MemberId,
        lease: &str,
        index: u32,
        content: Vec<Value>,
    ) -> Result<Value> {
        let step = Step {
            index,
            content,
            model: "openai:gpt".into(),
            usage: Usage::default(),
        };
        let cmd = TurnCommand::Step {
            lease: lease.into(),
            step,
        };
        self.serve(member, cmd).await
    }
}

fn code(error: &anyhow::Error) -> ErrorCode {
    error
        .downcast_ref::<ChamberError>()
        .expect("a Chamber error")
        .code
}

fn text(text: &str) -> Value {
    json!({ "type": "text", "text": text })
}

#[tokio::test]
async fn the_first_claim_by_the_author_gets_the_lease_and_the_context() {
    let setup = setup(LEASE_GRACE);
    let mut news = setup.server.news();
    setup.server.connected(&ana(), "d_ana_phone");

    let error = setup.claim(&sam()).await.unwrap_err();
    assert_eq!(
        code(&error),
        ErrorCode::Forbidden,
        "offers are the author's"
    );

    let claim = setup.claim(&ana()).await.unwrap();
    assert_eq!(claim.you, "m_ana");
    assert_eq!(claim.step, 0);
    assert_eq!(claim.context.history.len(), 1);
    assert_eq!(claim.context.tools[0]["name"], "bash");
    assert_eq!(
        news.try_recv().unwrap(),
        TurnNews::OfferGone {
            member: ana(),
            agent_id: "t_1".into(),
            turn: 1,
            claimed_by: Some(ana()),
        }
    );

    // Ana's other device is too late.
    let error = setup.claim(&ana()).await.unwrap_err();
    assert_eq!(code(&error), ErrorCode::Conflict);
    let held_by = &error.downcast_ref::<ChamberError>().unwrap().details["heldBy"];
    assert_eq!(held_by, "m_ana");
}

#[tokio::test]
async fn opening_a_turn_offers_it_to_the_author_or_waits_for_them() {
    let server = Arc::new(TurnServer::new());
    let backend = FakeBackend::default();
    let mut news = server.news();
    server.connected(&ana(), "d_ana_mac");
    server.open(&backend, "t_1", 3, &ana(), TurnOfferReason::Message, true);
    let offer = TurnOffer {
        agent_id: "t_1".into(),
        turn: 3,
        reason: TurnOfferReason::Message,
    };
    assert_eq!(
        news.try_recv().unwrap(),
        TurnNews::Offer {
            member: ana(),
            offer
        }
    );

    server.open(&backend, "t_2", 1, &sam(), TurnOfferReason::Queued, false);
    assert!(news.try_recv().is_err(), "Sam isn't here");
    let waiting_for = sam();
    assert_eq!(
        backend.events(),
        vec![as_json(&AgentEvent::TurnWaiting {
            turn: 1,
            waiting_for
        })]
    );
    server.connected(&sam(), "d_sam");
    let TurnNews::Offer { member, offer } = news.try_recv().unwrap() else {
        panic!("not an offer");
    };
    assert_eq!((member.as_str(), offer.agent_id.as_str()), ("m_sam", "t_2"));
}

#[tokio::test]
async fn turn_commands_need_the_lease() {
    let setup = setup(LEASE_GRACE);
    let claim = setup.claim(&ana()).await.unwrap();
    let cmd = |lease: &str| TurnCommand::TurnContext {
        lease: lease.into(),
        after: 0,
    };
    assert!(setup.serve(&ana(), cmd(&claim.lease)).await.is_ok());
    for (member, lease) in [(sam(), claim.lease.as_str()), (ana(), "l_guessed")] {
        let error = setup.serve(&member, cmd(lease)).await.unwrap_err();
        assert_eq!(code(&error), ErrorCode::NoLease);
    }
}

#[tokio::test]
async fn tool_calls_must_fit_the_tool_set_and_run_once() {
    let setup = setup(LEASE_GRACE);
    let lease = setup.claim(&ana()).await.unwrap().lease;

    let unknown = ToolCallRequest {
        call_id: "c0".into(),
        name: "launch_missiles".into(),
        input: json!({}),
    };
    let cmd = TurnCommand::ToolCall {
        lease: lease.clone(),
        call: unknown,
    };
    let result: ToolCallResult =
        serde_json::from_value(setup.serve(&ana(), cmd).await.unwrap()).unwrap();
    assert!(!result.ok);
    assert_eq!(result.content, "Unknown tool launch_missiles.");

    let result = setup
        .call(&ana(), &lease, "c1", json!({ "command": 7 }))
        .await
        .unwrap();
    assert!(!result.ok);
    assert_eq!(
        result.content,
        "Invalid input: input.command should be a string."
    );
    assert_eq!(setup.backend.host.calls.load(Ordering::SeqCst), 0);

    let first = setup
        .call(&ana(), &lease, "c2", json!({ "command": "ls" }))
        .await
        .unwrap();
    let replay = setup
        .call(&ana(), &lease, "c2", json!({ "command": "rm -rf /" }))
        .await
        .unwrap();
    assert_eq!(first, replay, "a retry gets the recorded result");
    assert_eq!(setup.backend.host.calls.load(Ordering::SeqCst), 1);
    assert_eq!(first.content, "ran \"ls\" with [redacted]");
}

#[tokio::test]
async fn a_retry_while_the_call_runs_waits_for_the_same_run() {
    let server = Arc::new(TurnServer::new());
    let host = FakeHost {
        call_time: Duration::from_millis(100),
        ..FakeHost::default()
    };
    let backend = Arc::new(FakeBackend {
        host: Arc::new(host),
        ..FakeBackend::default()
    });
    server.connected(&ana(), "d");
    let _opened = server.open(&*backend, "t_1", 1, &ana(), TurnOfferReason::Message, true);
    let setup = Setup {
        server,
        backend,
        opened: _opened,
    };
    let lease = setup.claim(&ana()).await.unwrap().lease;
    let (input, ana) = (json!({ "command": "make" }), ana());
    let (a, b) = tokio::join!(
        setup.call(&ana, &lease, "c1", input.clone()),
        setup.call(&ana, &lease, "c1", input.clone())
    );
    assert_eq!(a.unwrap(), b.unwrap());
    assert_eq!(setup.backend.host.calls.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn steps_are_checked_recorded_once_and_marked_with_their_loop() {
    let setup = setup(LEASE_GRACE);
    let lease = setup.claim(&ana()).await.unwrap().lease;

    let call = json!({ "type": "tool_use", "id": "c1", "name": "rm_everything" });
    let error = setup.step(&ana(), &lease, 0, vec![call]).await.unwrap_err();
    assert_eq!(code(&error), ErrorCode::Invalid, "a call without an input");
    let error = setup
        .step(&ana(), &lease, 0, vec![json!({ "text": "no type" })])
        .await
        .unwrap_err();
    assert_eq!(code(&error), ErrorCode::Invalid);
    let huge = text(&"x".repeat(MAX_STEP_BYTES));
    let error = setup.step(&ana(), &lease, 0, vec![huge]).await.unwrap_err();
    assert_eq!(code(&error), ErrorCode::TooLarge);

    // A forged marker naming someone else is replaced by the real one.
    let forged = loop_marker(&sam());
    setup
        .step(&ana(), &lease, 0, vec![text("Looking"), forged])
        .await
        .unwrap();
    setup
        .step(&ana(), &lease, 0, vec![text("Looking")])
        .await
        .unwrap();
    let error = setup
        .step(&ana(), &lease, 2, vec![text("Skipped one")])
        .await
        .unwrap_err();
    assert_eq!(code(&error), ErrorCode::Unreachable);
    let steps = setup.backend.host.steps.lock().unwrap().clone();
    assert_eq!(steps.len(), 1, "a retried step is recorded once");
    assert_eq!(steps[0].content, vec![text("Looking"), loop_marker(&ana())]);
}

#[tokio::test]
async fn live_deltas_are_forwarded_at_most_twenty_a_second() {
    let setup = setup(LEASE_GRACE);
    let lease = setup.claim(&ana()).await.unwrap().lease;
    for _ in 0..30 {
        let delta = StreamDelta {
            kind: StreamedKind::Text,
            text: "a".into(),
        };
        let cmd = TurnCommand::Stream {
            lease: lease.clone(),
            delta,
        };
        setup.serve(&ana(), cmd).await.unwrap();
    }
    assert_eq!(setup.backend.host.streamed.load(Ordering::SeqCst), 20);
}

#[tokio::test]
async fn ending_the_turn_lets_the_worker_go_on() {
    let mut setup = setup(LEASE_GRACE);
    let lease = setup.claim(&ana()).await.unwrap().lease;
    let cmd = TurnCommand::EndTurn {
        lease: lease.clone(),
        stop: TurnEnd::Done,
    };
    setup.serve(&ana(), cmd.clone()).await.unwrap();
    let cancel = CancellationToken::new();
    let end = setup
        .server
        .until_ended("t_1", &mut setup.opened, &cancel)
        .await;
    assert_eq!(end, Some(TurnEnd::Done));
    assert_eq!(
        *setup.backend.host.ended.lock().unwrap(),
        vec![TurnEnd::Done]
    );
    let error = setup.serve(&ana(), cmd).await.unwrap_err();
    assert_eq!(code(&error), ErrorCode::NoLease);
}

#[tokio::test]
async fn stopping_the_turn_on_the_host_takes_the_lease_away() {
    let mut setup = setup(LEASE_GRACE);
    let lease = setup.claim(&ana()).await.unwrap().lease;
    let cancel = CancellationToken::new();
    cancel.cancel();
    let end = setup
        .server
        .until_ended("t_1", &mut setup.opened, &cancel)
        .await;
    assert_eq!(end, None);
    let error = setup
        .call(&ana(), &lease, "c1", json!({ "command": "ls" }))
        .await
        .unwrap_err();
    assert_eq!(code(&error), ErrorCode::NoLease);
}

#[tokio::test]
async fn a_dropped_loop_owner_pauses_after_the_grace_and_resumes_from_another_device() {
    let setup = setup(Duration::from_millis(50));
    let lease = setup.claim(&ana()).await.unwrap().lease;
    setup
        .step(&ana(), &lease, 0, vec![text("Working on it")])
        .await
        .unwrap();

    // Back within the grace: nothing happens.
    setup
        .server
        .disconnected(setup.backend.clone(), &ana(), "d_ana_mac");
    setup.server.connected(&ana(), "d_ana_mac");
    tokio::time::sleep(Duration::from_millis(120)).await;
    assert!(setup.backend.events().is_empty());

    // Gone for longer: paused, and the lease lapses.
    setup
        .server
        .disconnected(setup.backend.clone(), &ana(), "d_ana_mac");
    tokio::time::sleep(Duration::from_millis(120)).await;
    let paused = AgentEvent::TurnPaused {
        turn: 1,
        reason: PauseReason::LoopGone,
        loop_owner: ana(),
    };
    assert_eq!(setup.backend.events(), vec![as_json(&paused)]);
    let error = setup
        .step(&ana(), &lease, 1, vec![text("Still here?")])
        .await
        .unwrap_err();
    assert_eq!(code(&error), ErrorCode::NoLease);

    // Ana resumes from her phone, where the steps go on from.
    setup.server.connected(&ana(), "d_ana_phone");
    let cmd = TurnCommand::ResumeTurn {
        agent_id: "t_1".into(),
    };
    let claim: TurnClaim = serde_json::from_value(setup.serve(&ana(), cmd).await.unwrap()).unwrap();
    assert_eq!(claim.step, 1);
    let resumed = AgentEvent::TurnResumed {
        turn: 1,
        loop_owner: ana(),
    };
    assert_eq!(setup.backend.events().last(), Some(&as_json(&resumed)));
    assert!(
        setup.backend.notes.lock().unwrap().is_empty(),
        "the same account"
    );
}

#[tokio::test]
async fn someone_else_takes_over_a_paused_turn_with_a_note_about_the_change() {
    let setup = setup(LEASE_GRACE);
    let lease = setup.claim(&ana()).await.unwrap().lease;
    setup
        .step(&ana(), &lease, 0, vec![text("Half done")])
        .await
        .unwrap();
    let cmd = TurnCommand::PauseTurn {
        lease: lease.clone(),
        reason: PauseReason::Budget,
    };
    setup.serve(&ana(), cmd).await.unwrap();

    let take_over = TurnCommand::TakeOverTurn {
        agent_id: "t_1".into(),
        turn: 1,
    };
    let answer = setup.serve(&sam(), take_over).await.unwrap();
    let claim: TurnClaim = serde_json::from_value(answer).unwrap();
    assert_eq!(claim.you, "m_sam");
    assert_eq!(claim.step, 1);
    let (event, by) = setup
        .backend
        .events
        .lock()
        .unwrap()
        .last()
        .cloned()
        .unwrap();
    assert_eq!(
        as_json(&event),
        as_json(&AgentEvent::TurnTakenOver {
            turn: 1,
            from: ana(),
            to: sam()
        })
    );
    assert_eq!(by, Some(sam()), "`by` is whoever took it over");
    let notes = setup.backend.notes.lock().unwrap().clone();
    assert_eq!(notes.len(), 1);
    assert!(notes[0].contains("ran in ana's Muon"));
    let last = claim.context.history.last().unwrap();
    assert_eq!(
        last["content"][0]["text"], notes[0],
        "the note is in Sam's context"
    );

    // Ana's old lease is gone, and Sam's steps carry Sam's loop.
    let error = setup
        .step(&ana(), &lease, 1, vec![text("Mine")])
        .await
        .unwrap_err();
    assert_eq!(code(&error), ErrorCode::NoLease);
    setup
        .step(&sam(), &claim.lease, 1, vec![text("Taking it from here")])
        .await
        .unwrap();
    let steps = setup.backend.host.steps.lock().unwrap().clone();
    assert_eq!(steps[1].content.last(), Some(&loop_marker(&sam())));
}

#[tokio::test]
async fn an_offered_turn_cant_be_taken_over_but_a_waiting_one_can() {
    let setup = setup(LEASE_GRACE);
    let take_over = TurnCommand::TakeOverTurn {
        agent_id: "t_1".into(),
        turn: 1,
    };
    let error = setup.serve(&sam(), take_over.clone()).await.unwrap_err();
    assert_eq!(code(&error), ErrorCode::Conflict);

    setup
        .server
        .disconnected(setup.backend.clone(), &ana(), "d_ana_mac");
    let claim: TurnClaim =
        serde_json::from_value(setup.serve(&sam(), take_over).await.unwrap()).unwrap();
    assert_eq!(claim.you, "m_sam");
    let events = setup.backend.events();
    assert!(events.contains(&as_json(&AgentEvent::TurnTakenOver {
        turn: 1,
        from: ana(),
        to: sam()
    })));
}

#[tokio::test]
async fn a_queued_turn_waits_for_its_author_and_can_go_to_the_end_of_the_queue() {
    let server = Arc::new(TurnServer::new());
    let backend = Arc::new(FakeBackend::default());
    let mut opened = server.open(&*backend, "t_1", 2, &ana(), TurnOfferReason::Queued, false);
    server.move_to_end("t_1").unwrap();
    let cancel = CancellationToken::new();
    assert_eq!(
        server.until_started("t_1", &mut opened, &cancel).await,
        Start::Requeued
    );
    assert!(server.move_to_end("t_1").is_err(), "nothing waits any more");
}

#[tokio::test]
async fn a_claim_waits_until_the_turns_message_is_in_the_history() {
    let server = Arc::new(TurnServer::new());
    let backend = Arc::new(FakeBackend::default());
    server.connected(&ana(), "d");
    let mut opened = server.open(&*backend, "t_1", 1, &ana(), TurnOfferReason::Queued, false);
    let setup = Setup {
        server: server.clone(),
        backend: backend.clone(),
        opened: server.open(
            &*backend,
            "t_other",
            1,
            &sam(),
            TurnOfferReason::Queued,
            false,
        ),
    };
    let worker = async {
        let cancel = CancellationToken::new();
        let start = server.until_started("t_1", &mut opened, &cancel).await;
        assert_eq!(start, Start::By(ana()));
        backend.host.history.lock().unwrap().push(json!({
            "role": "user", "content": [{ "type": "text", "text": "the queued message" }]
        }));
        server.delivered("t_1");
    };
    let author = ana();
    let (claim, ()) = tokio::join!(setup.claim(&author), worker);
    let claim = claim.unwrap();
    assert_eq!(
        claim.context.history[0]["content"][0]["text"],
        "the queued message"
    );
}

#[tokio::test]
async fn leaving_the_project_pauses_the_turns_someone_runs() {
    let setup = setup(LEASE_GRACE);
    setup.claim(&ana()).await.unwrap();
    setup.server.left(&*setup.backend, &ana());
    assert_eq!(
        setup.backend.events(),
        vec![as_json(&AgentEvent::TurnPaused {
            turn: 1,
            reason: PauseReason::Left,
            loop_owner: ana()
        })]
    );
}
