//! "Interrupt now" on a message sent while the agent works: the current turn
//! stops, that message runs next (attachments and all), and the rest stay
//! queued in order after it.

use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use serde_json::{Value, json};
use tokio_util::sync::CancellationToken;

use super::{Recorder, bundled_extensions, is_idle, reply, tool_use, use_model};
use crate::engine::{Engine, NewMessage, NewThread};
use crate::protocol::{
    AgentEvent, AgentOptions, AgentStatus, AttachmentUpload, Effort, Envelope, MessageMode,
    PermissionMode,
};
use crate::provider::{
    ModelRequest, ModelResponse, Provider, ProviderError, StopReason, StreamEvent,
};

const PIXEL_PNG: &str =
    "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAIAAACQd1PeAAAADElEQVR4nGP4z8AAAAMBAQDJ/pLvAAAAAElFTkSuQmCC";

/// A message starting with "Slow" runs a long command first; everything
/// else is answered at once. Records each request's newest user message.
#[derive(Default)]
struct Model {
    requests: Mutex<Vec<Value>>,
}

impl Model {
    /// The text the user said last in each request, in order.
    fn heard(&self) -> Vec<String> {
        let requests = self.requests.lock().unwrap();
        requests.iter().filter_map(said).collect()
    }
}

/// The last text block of the last user message, if any.
fn said(user_message: &Value) -> Option<String> {
    let blocks = user_message["content"].as_array()?;
    let text = blocks.iter().rev().find(|b| b["type"] == "text")?;
    Some(text["text"].as_str()?.to_owned())
}

#[async_trait]
impl Provider for Model {
    async fn stream(
        &self,
        request: &ModelRequest,
        _on_event: &mut (dyn FnMut(StreamEvent) + Send),
        _cancel: &CancellationToken,
    ) -> Result<ModelResponse, ProviderError> {
        let last = request.messages.last().cloned().unwrap_or_default();
        let step = {
            let mut requests = self.requests.lock().unwrap();
            requests.push(last.clone());
            requests.len()
        };
        if said(&last).is_some_and(|text| text.starts_with("Slow")) {
            let call = tool_use(
                &format!("sleep-{step}"),
                "bash",
                json!({"command": "sleep 30"}),
            );
            return Ok(reply(vec![call], StopReason::ToolUse));
        }
        Ok(reply(
            vec![json!({"type": "text", "text": "Done."})],
            StopReason::EndTurn,
        ))
    }
}

struct Setup {
    _repo: tempfile::TempDir,
    _home: tempfile::TempDir,
    engine: Engine,
    recorder: Arc<Recorder>,
    model: Arc<Model>,
    thread: String,
}

/// A thread whose first turn is running a long command.
async fn busy_thread() -> Setup {
    let repo = tempfile::tempdir().unwrap();
    let home = tempfile::tempdir().unwrap();
    std::fs::write(
        home.path().join("settings.json"),
        r#"{ "threads.useWorktrees": false, "context.projectContext": false }"#,
    )
    .unwrap();
    let recorder = Arc::new(Recorder::default());
    let engine = Engine::open(
        home.path().to_path_buf(),
        bundled_extensions(),
        recorder.clone(),
    )
    .unwrap();
    let model = Arc::new(Model::default());
    use_model(&engine, model.clone());
    let project = engine
        .add_project(repo.path().to_str().unwrap())
        .await
        .unwrap();
    let options = AgentOptions {
        model: "test".into(),
        effort: Effort::Low,
        mode: PermissionMode::FullAuto,
    };
    let thread = engine
        .create_thread(NewThread::new(&project.id, "Slow start", options))
        .await
        .unwrap();
    recorder
        .wait_for("the command running", |e| started(e, "sleep-1"))
        .await;
    Setup {
        _repo: repo,
        _home: home,
        engine,
        recorder,
        model,
        thread,
    }
}

impl Setup {
    /// Send `text` while the agent works; returns its pending message's id.
    async fn send(&self, message: NewMessage) -> String {
        let text = message.text.clone();
        self.engine.send_message(&self.thread, message).unwrap();
        let queued = self
            .recorder
            .wait_for(
                &format!("{text:?} queued"),
                |e| matches!(&e.event, AgentEvent::MessageQueued { text: t, .. } if *t == text),
            )
            .await;
        let AgentEvent::MessageQueued { message_id, .. } = queued.event else {
            unreachable!()
        };
        message_id
    }

    /// Wait until the thread is idle after the user message `text`.
    async fn wait_until_done_after(&self, text: &str) {
        let said = self
            .recorder
            .wait_for(
                &format!("{text:?} delivered"),
                |e| matches!(&e.event, AgentEvent::UserMessage { text: t, .. } if t == text),
            )
            .await;
        self.recorder
            .wait_for("the thread idle", |e| {
                e.seq > said.seq && is_idle(e, &self.thread)
            })
            .await;
    }

    /// The user messages of the thread's transcript, with their turns.
    fn transcript(&self) -> Vec<(u32, String)> {
        self.events()
            .into_iter()
            .filter_map(|e| match e.event {
                AgentEvent::UserMessage { turn, text, .. } => Some((turn, text)),
                _ => None,
            })
            .collect()
    }

    fn events(&self) -> Vec<Envelope> {
        let events = self.recorder.events().into_iter();
        events.filter(|e| e.agent_id == self.thread).collect()
    }

    fn stopped(&self) -> usize {
        let events = self.events().into_iter();
        events
            .filter(|e| {
                matches!(
                    e.event,
                    AgentEvent::Status {
                        status: AgentStatus::Cancelled,
                        ..
                    }
                )
            })
            .count()
    }
}

fn started(e: &Envelope, call_id: &str) -> bool {
    matches!(&e.event, AgentEvent::ToolStarted { call } if call.id == call_id)
}

fn finished(e: &Envelope, call_id: &str) -> bool {
    matches!(&e.event, AgentEvent::ToolFinished { result } if result.call_id == call_id)
}

#[tokio::test(flavor = "multi_thread")]
async fn interrupting_runs_the_message_now_and_the_rest_after_it() {
    let setup = busy_thread().await;
    setup.send(NewMessage::new("A", MessageMode::Queue)).await;
    let b = setup.send(NewMessage::new("B", MessageMode::Queue)).await;

    setup.engine.interrupt_with(&setup.thread, &b).unwrap();
    setup.wait_until_done_after("A").await;

    // The command was cancelled, not waited out, and the turn shows as stopped.
    let cancelled = setup.events().into_iter().find(|e| finished(e, "sleep-1"));
    assert!(cancelled.is_some());
    assert_eq!(setup.stopped(), 1);
    assert_eq!(
        setup.transcript(),
        [(1, "Slow start".into()), (2, "B".into()), (3, "A".into())]
    );
    assert_eq!(setup.model.heard(), ["Slow start", "B", "A"]);
    // Interrupting with a delivered message once the thread is idle fails plainly.
    let late = setup.engine.interrupt_with(&setup.thread, &b).unwrap_err();
    assert_eq!(late.to_string(), "This thread isn't working");
}

#[tokio::test(flavor = "multi_thread")]
async fn interrupting_with_a_steering_message_starts_a_turn_with_it() {
    let setup = busy_thread().await;
    setup.send(NewMessage::new("A", MessageMode::Queue)).await;
    let steer = setup
        .send(NewMessage::new("Use tabs", MessageMode::Steer))
        .await;

    setup.engine.interrupt_with(&setup.thread, &steer).unwrap();
    setup.wait_until_done_after("A").await;

    assert_eq!(setup.stopped(), 1);
    assert_eq!(
        setup.transcript(),
        [
            (1, "Slow start".into()),
            (2, "Use tabs".into()),
            (3, "A".into())
        ]
    );
    assert_eq!(setup.model.heard(), ["Slow start", "Use tabs", "A"]);
}

#[tokio::test(flavor = "multi_thread")]
async fn an_interrupting_message_keeps_its_attachments() {
    let setup = busy_thread().await;
    let image = AttachmentUpload {
        name: "logo.png".into(),
        data: PIXEL_PNG.into(),
        model_image: Some(PIXEL_PNG.into()),
    };
    let message = NewMessage {
        attachments: vec![image],
        ..NewMessage::new("Match this", MessageMode::Queue)
    };
    let id = setup.send(message).await;

    setup.engine.interrupt_with(&setup.thread, &id).unwrap();
    setup.wait_until_done_after("Match this").await;

    let requests = setup.model.requests.lock().unwrap().clone();
    let blocks = requests[1]["content"].as_array().unwrap();
    let image = blocks.iter().find(|b| b["type"] == "image").unwrap();
    assert_eq!(image["source"]["data"], PIXEL_PNG);
    assert_eq!(said(&requests[1]).as_deref(), Some("Match this"));
    let attached = setup.events().into_iter().any(|e| {
        matches!(&e.event, AgentEvent::UserMessage { text, attachments, .. }
            if text == "Match this" && attachments.len() == 1)
    });
    assert!(attached, "the transcript shows the attachment");
}

#[tokio::test(flavor = "multi_thread")]
async fn interrupting_with_a_delivered_message_fails_and_changes_nothing() {
    let setup = busy_thread().await;
    let slow = setup
        .send(NewMessage::new("Slow second", MessageMode::Queue))
        .await;
    setup.engine.interrupt_with(&setup.thread, &slow).unwrap();
    // Its turn starts its own long command.
    setup
        .recorder
        .wait_for("the second command running", |e| started(e, "sleep-2"))
        .await;

    let again = setup
        .engine
        .interrupt_with(&setup.thread, &slow)
        .unwrap_err();
    assert_eq!(again.to_string(), "That message was already delivered");
    tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    let events = setup.events();
    assert!(
        !events.iter().any(|e| finished(e, "sleep-2")),
        "still running"
    );
    assert_eq!(setup.stopped(), 1, "only the first turn was stopped");

    setup.engine.cancel(&setup.thread).unwrap();
}
