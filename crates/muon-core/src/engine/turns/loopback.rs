//! A client's remote turn against a host in the same process: the
//! [`RemoteTurnHost`] on one side, the [`TurnServer`] on the other, joined
//! by a link that sends every command through JSON as the wire would. A
//! small loop stands in for the agent loop, so the protocol is tested
//! end to end without either engine.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use anyhow::{Result, anyhow};
use async_trait::async_trait;
use bytes::Bytes;
use serde_json::{Value, json};

use super::provider_state::loop_marker;
use super::remote::{Checks, Paused, RemoteTurnHost, Retry};
use super::serve::{Backend, TurnServer};
use super::*;
use crate::protocol::{AgentEvent, MemberId};

/// The host's side of the project: its history, and a tool that prints a secret.
#[derive(Default)]
struct Project {
    history: Mutex<Vec<Value>>,
    tool_runs: AtomicUsize,
}

#[async_trait]
impl TurnHost for Project {
    async fn context(&self, after: Option<u64>) -> Result<TurnContext> {
        let history = self.history.lock().unwrap().clone();
        let from = (after.unwrap_or(0) as usize).min(history.len());
        Ok(TurnContext {
            system: "You are Muon, working in /host/home/project".into(),
            tools: vec![json!({ "name": "bash", "input_schema": { "type": "object" } })],
            history: history[from..].to_vec(),
            at: history.len() as u64,
        })
    }

    async fn tool_call(&self, call: ToolCallRequest) -> Result<ToolCallResult> {
        self.tool_runs.fetch_add(1, Ordering::SeqCst);
        let content = json!(format!(
            "ANTHROPIC_API_KEY=sk-host-secret ({})",
            call.input["command"]
        ));
        let result = json!({
            "type": "tool_result", "tool_use_id": call.call_id, "content": content.clone()
        });
        self.history
            .lock()
            .unwrap()
            .push(json!({ "role": "user", "content": [result] }));
        Ok(ToolCallResult {
            ok: true,
            content,
            summary: "exit 0".into(),
        })
    }

    async fn step(&self, step: Step) -> Result<()> {
        let message = json!({ "role": "assistant", "content": step.content });
        self.history.lock().unwrap().push(message);
        Ok(())
    }

    fn stream(&self, _delta: StreamDelta) {}

    async fn pause(&self, _reason: PauseReason) -> Result<()> {
        Ok(())
    }

    async fn end(&self, _end: TurnEnd) -> Result<()> {
        Ok(())
    }
}

#[derive(Default)]
struct HostEngine {
    project: Arc<Project>,
    events: Mutex<Vec<Value>>,
}

impl Backend for HostEngine {
    fn turn_host(&self, _agent: &str) -> Result<Arc<dyn TurnHost>> {
        Ok(self.project.clone())
    }

    fn record(&self, _agent: &str, event: AgentEvent, _by: Option<&MemberId>) {
        self.events
            .lock()
            .unwrap()
            .push(serde_json::to_value(event).unwrap());
    }

    fn redact(&self, value: &mut Value) {
        let text = value.to_string().replace("sk-host-secret", "[redacted]");
        *value = serde_json::from_str(&text).unwrap();
    }

    fn loop_owner(&self, _agent: &str, _member: &MemberId) {}

    fn name_of(&self, _agent: &str, member: &MemberId) -> String {
        member.trim_start_matches("m_").to_owned()
    }

    fn note(&self, _agent: &str, text: String) {
        let note = json!({ "role": "user", "content": [{ "type": "text", "text": text }] });
        self.project.history.lock().unwrap().push(note);
    }
}

/// `member`'s connection to the host, through JSON. While `down` is above
/// zero, that many calls fail as if the connection dropped.
struct Link {
    server: Arc<TurnServer>,
    host: Arc<HostEngine>,
    member: MemberId,
    down: AtomicUsize,
    sent: Mutex<Vec<String>>,
}

impl Link {
    fn new(server: &Arc<TurnServer>, host: &Arc<HostEngine>, member: &str) -> Arc<Self> {
        Arc::new(Self {
            server: server.clone(),
            host: host.clone(),
            member: member.into(),
            down: AtomicUsize::new(0),
            sent: Mutex::default(),
        })
    }
}

#[async_trait]
impl TurnLink for Link {
    async fn call(&self, cmd: TurnCommand) -> Result<Value> {
        let wire = serde_json::to_string(&cmd)?;
        self.sent.lock().unwrap().push(wire.clone());
        if self
            .down
            .fetch_update(Ordering::SeqCst, Ordering::SeqCst, |n| n.checked_sub(1))
            .is_ok()
        {
            return Err(anyhow!("connection reset"));
        }
        let cmd = serde_json::from_str(&wire)?;
        let answer = self
            .server
            .serve(self.host.clone(), &self.member, cmd)
            .await?;
        Ok(serde_json::from_str(&answer.to_string())?)
    }

    async fn blob(&self, id: u32) -> Result<Bytes> {
        Err(anyhow!("no blob {id}"))
    }

    fn stream(&self, _lease: &str, _delta: StreamDelta) {}
}

/// What the stand-in model was shown each time it was called.
#[derive(Default)]
struct Model {
    seen: Mutex<Vec<TurnContext>>,
}

/// The agent loop's part, reduced: ask for the context, "call the model"
/// (a script of replies), record the step, run its tool calls, repeat.
async fn run_loop(host: &dyn TurnHost, model: &Model, replies: Vec<Vec<Value>>) -> Result<()> {
    for (index, content) in replies.into_iter().enumerate() {
        let context = host.context(None).await?;
        model.seen.lock().unwrap().push(context);
        let calls: Vec<ToolCallRequest> = content
            .iter()
            .filter(|b| b["type"] == "tool_use")
            .map(|b| ToolCallRequest {
                call_id: b["id"].as_str().unwrap().into(),
                name: b["name"].as_str().unwrap().into(),
                input: b["input"].clone(),
            })
            .collect();
        let step = Step {
            index: index as u32,
            content,
            model: "anthropic:claude".into(),
            usage: crate::protocol::Usage::default(),
        };
        host.step(step).await?;
        for call in calls {
            host.tool_call(call).await?;
        }
    }
    host.end(TurnEnd::Done).await
}

fn bash(id: &str, command: &str) -> Value {
    json!({ "type": "tool_use", "id": id, "name": "bash", "input": { "command": command } })
}

fn thinking(signature: &str) -> Value {
    json!({ "type": "thinking", "thinking": "Let me look", "signature": signature })
}

fn text(text: &str) -> Value {
    json!({ "type": "text", "text": text })
}

struct Hosted {
    server: Arc<TurnServer>,
    host: Arc<HostEngine>,
    opened: serve::Opened,
}

/// A host whose thread `t_1` has Ana's message in and offers her the turn.
fn hosted() -> Hosted {
    let server = Arc::new(TurnServer::with_grace(Duration::from_millis(50)));
    let host = Arc::new(HostEngine::default());
    host.project.history.lock().unwrap().push(json!({
        "role": "user", "content": [{ "type": "text", "text": "make the tests pass" }]
    }));
    server.connected(&"m_ana".into(), "d_ana");
    let opened = server.open(
        &*host,
        "t_1",
        1,
        &"m_ana".into(),
        TurnOfferReason::Message,
        true,
    );
    Hosted {
        server,
        host,
        opened,
    }
}

fn claim() -> TurnCommand {
    TurnCommand::ClaimTurn {
        agent_id: "t_1".into(),
        turn: 1,
    }
}

fn quick() -> Retry {
    Retry {
        hold: Duration::from_secs(2),
        first: Duration::from_millis(5),
        longest: Duration::from_millis(20),
    }
}

#[tokio::test]
async fn a_members_turn_runs_in_their_muon_with_tools_on_the_host() {
    let mut hosted = hosted();
    let link = Link::new(&hosted.server, &hosted.host, "m_ana");
    let remote = RemoteTurnHost::claim(link.clone(), claim(), Checks::none(), quick())
        .await
        .unwrap();
    let model = Model::default();
    let replies = vec![
        vec![thinking("ana-sig"), bash("c1", "cargo test")],
        vec![text("All green.")],
    ];
    run_loop(&remote, &model, replies).await.unwrap();

    let cancel = tokio_util::sync::CancellationToken::new();
    let end = hosted
        .server
        .until_ended("t_1", &mut hosted.opened, &cancel)
        .await;
    assert_eq!(end, Some(TurnEnd::Done));
    assert_eq!(hosted.host.project.tool_runs.load(Ordering::SeqCst), 1);

    // The host's history holds both steps, each marked as Ana's.
    let history = hosted.host.project.history.lock().unwrap().clone();
    let steps: Vec<&Value> = history
        .iter()
        .filter(|m| m["role"] == "assistant")
        .collect();
    assert_eq!(steps.len(), 2);
    assert!(steps.iter().all(|s| {
        s["content"]
            .as_array()
            .unwrap()
            .contains(&loop_marker(&"m_ana".into()))
    }));

    // The model never saw the host's secret, and Ana keeps her own thinking.
    let seen = serde_json::to_string(&*model.seen.lock().unwrap()).unwrap();
    assert!(!seen.contains("sk-host-secret"));
    assert!(seen.contains("[redacted]"));
    assert!(seen.contains("ana-sig"));
    let sent = link.sent.lock().unwrap().join("\n");
    assert!(!sent.contains("sk-"), "nothing about keys goes to the host");
}

#[tokio::test]
async fn a_dropped_connection_is_retried_and_runs_nothing_twice() {
    let hosted = hosted();
    let link = Link::new(&hosted.server, &hosted.host, "m_ana");
    let remote = RemoteTurnHost::claim(link.clone(), claim(), Checks::none(), quick())
        .await
        .unwrap();
    let call = ToolCallRequest {
        call_id: "c1".into(),
        name: "bash".into(),
        input: json!({ "command": "make" }),
    };
    remote
        .step(Step {
            index: 0,
            content: vec![bash("c1", "make")],
            model: "anthropic:claude".into(),
            usage: crate::protocol::Usage::default(),
        })
        .await
        .unwrap();
    remote.tool_call(call.clone()).await.unwrap();
    // The answer to a retry got lost twice; the third try gets the recorded result.
    link.down.store(2, Ordering::SeqCst);
    let again = remote.tool_call(call).await.unwrap();
    assert!(again.ok);
    assert_eq!(hosted.host.project.tool_runs.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn a_turn_paused_at_anas_limit_continues_on_sams_account() {
    let hosted = hosted();
    let ana = Link::new(&hosted.server, &hosted.host, "m_ana");
    let limit_reached = Arc::new(AtomicUsize::new(0));
    let reached = limit_reached.clone();
    let checks = Checks {
        budget_reached: Box::new(move || reached.load(Ordering::SeqCst) > 0),
        window: None,
    };
    let remote = RemoteTurnHost::claim(ana.clone(), claim(), checks, quick())
        .await
        .unwrap();
    let model = Model::default();
    run_loop_steps(
        &remote,
        &model,
        vec![vec![thinking("ana-sig"), bash("c1", "ls")]],
    )
    .await;

    // Ana's limit is reached before her next model call: the turn pauses.
    limit_reached.store(1, Ordering::SeqCst);
    let error = remote.context(None).await.unwrap_err();
    assert_eq!(
        error.downcast_ref::<Paused>(),
        Some(&Paused(PauseReason::Budget))
    );
    let events = hosted.host.events.lock().unwrap().clone();
    assert_eq!(events.last().unwrap()["type"], "turnPaused");
    assert_eq!(events.last().unwrap()["reason"], "budget");

    // Sam takes it over on his account. His model sees the note about the
    // change, Ana's text, and not her signed thinking.
    let sam = Link::new(&hosted.server, &hosted.host, "m_sam");
    let take_over = TurnCommand::TakeOverTurn {
        agent_id: "t_1".into(),
        turn: 1,
    };
    let remote = RemoteTurnHost::claim(sam, take_over, Checks::none(), quick())
        .await
        .unwrap();
    let sams_model = Model::default();
    run_loop_steps(
        &remote,
        &sams_model,
        vec![vec![text("Done, on Sam's account.")]],
    )
    .await;
    let seen = serde_json::to_string(&sams_model.seen.lock().unwrap()[0]).unwrap();
    assert!(!seen.contains("ana-sig"));
    assert!(seen.contains("The previous turn ran in ana's Muon"));
    let history = hosted.host.project.history.lock().unwrap().clone();
    let last = history.last().unwrap();
    assert!(
        last["content"]
            .as_array()
            .unwrap()
            .contains(&loop_marker(&"m_sam".into()))
    );
    // Sam's step went on from Ana's: index 1.
    assert_eq!(
        history.iter().filter(|m| m["role"] == "assistant").count(),
        2
    );
}

/// [`run_loop`] without ending the turn.
async fn run_loop_steps(host: &RemoteTurnHost, model: &Model, replies: Vec<Vec<Value>>) {
    for (index, content) in replies.into_iter().enumerate() {
        let context = host.context(None).await.unwrap();
        model.seen.lock().unwrap().push(context);
        let calls: Vec<Value> = content
            .iter()
            .filter(|b| b["type"] == "tool_use")
            .cloned()
            .collect();
        let step = Step {
            index: index as u32,
            content,
            model: "anthropic:claude".into(),
            usage: crate::protocol::Usage::default(),
        };
        host.step(step).await.unwrap();
        for call in calls {
            let call = ToolCallRequest {
                call_id: call["id"].as_str().unwrap().into(),
                name: call["name"].as_str().unwrap().into(),
                input: call["input"].clone(),
            };
            host.tool_call(call).await.unwrap();
        }
    }
}
