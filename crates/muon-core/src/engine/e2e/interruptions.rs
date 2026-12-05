//! A thread cut off mid-turn when Muon closes: the next launch says so once
//! in its transcript, and Resume (or a new message) carries on from there.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use async_trait::async_trait;
use serde_json::json;
use tokio_util::sync::CancellationToken;

use super::{Recorder, bundled_extensions, is_idle, reply, tool_use, use_model};
use crate::engine::{Engine, NewMessage, NewThread};
use crate::protocol::{
    AgentEvent, AgentKind, AgentOptions, AgentStatus, Effort, Envelope, MessageMode, PermissionMode,
};
use crate::provider::{
    ModelRequest, ModelResponse, Provider, ProviderError, StopReason, StreamEvent,
};

/// Before the restart (`stall`), "Build it" writes a file, then starts a
/// subagent that never answers. Everything else is answered at once.
#[derive(Default)]
struct Model {
    stall: bool,
    thread_requests: Mutex<Vec<String>>,
}

#[async_trait]
impl Provider for Model {
    async fn stream(
        &self,
        request: &ModelRequest,
        _on_event: &mut (dyn FnMut(StreamEvent) + Send),
        _cancel: &CancellationToken,
    ) -> Result<ModelResponse, ProviderError> {
        let done = || {
            reply(
                vec![json!({"type": "text", "text": "Done."})],
                StopReason::EndTurn,
            )
        };
        if request.system.starts_with("You are a Muon subagent") {
            if self.stall {
                std::future::pending::<()>().await;
            }
            return Ok(done());
        }
        let messages = serde_json::to_string(&request.messages).unwrap();
        self.thread_requests.lock().unwrap().push(messages.clone());
        let answered = request
            .messages
            .iter()
            .filter(|m| m["role"] == "assistant")
            .count();
        if !self.stall || !messages.contains("Build it") {
            return Ok(done());
        }
        Ok(match answered {
            0 => reply(
                vec![tool_use(
                    "w1",
                    "write_file",
                    json!({"path": "notes.txt", "content": "started\n"}),
                )],
                StopReason::ToolUse,
            ),
            _ => reply(
                vec![tool_use(
                    "t1",
                    "task",
                    json!({"description": "Map the API", "prompt": "map the api"}),
                )],
                StopReason::ToolUse,
            ),
        })
    }
}

fn open(home: &std::path::Path, recorder: &Arc<Recorder>, model: &Arc<Model>) -> Engine {
    let engine = Engine::open(home.to_path_buf(), bundled_extensions(), recorder.clone()).unwrap();
    use_model(&engine, model.clone());
    engine
}

/// A project in `repo`, and a thread in it started with `prompt`.
async fn start(engine: &Engine, repo: &std::path::Path, prompt: &str) -> String {
    let project = engine.add_project(repo.to_str().unwrap()).await.unwrap();
    let options = AgentOptions {
        model: "test".into(),
        effort: Effort::Low,
        mode: PermissionMode::FullAuto,
    };
    engine
        .create_thread(NewThread::new(&project.id, prompt, options))
        .await
        .unwrap()
}

fn home() -> tempfile::TempDir {
    let home = tempfile::tempdir().unwrap();
    std::fs::write(
        home.path().join("settings.json"),
        r#"{ "threads.useWorktrees": false, "context.projectContext": false }"#,
    )
    .unwrap();
    home
}

/// Start "Build it" and wait until its subagent hangs mid-turn; Muon then
/// closes (cleanly with `quit`, otherwise as if it crashed).
async fn cut_off_mid_turn(home: &std::path::Path, repo: &std::path::Path, quit: bool) -> String {
    let recorder = Arc::new(Recorder::default());
    let model = Arc::new(Model {
        stall: true,
        ..Model::default()
    });
    let engine = open(home, &recorder, &model);
    let thread = start(&engine, repo, "Build it").await;
    let sub = recorder
        .wait_for("subagent", |e| {
            matches!(&e.event, AgentEvent::Spawned { agent } if agent.kind == AgentKind::Subagent)
        })
        .await
        .agent_id;
    recorder
        .wait_for("subagent thinking", |e| {
            e.agent_id == sub
                && matches!(
                    e.event,
                    AgentEvent::Status {
                        status: AgentStatus::Thinking,
                        ..
                    }
                )
        })
        .await;
    if quit {
        engine.shutdown();
    }
    // The hung turn stays behind in this runtime; it never writes again.
    drop(engine);
    thread
}

/// The interruption notices in `engine`'s history. Read from the history, not
/// a recorder: delivery to sinks is asynchronous, recording isn't.
fn interruptions(engine: &Engine) -> Vec<(String, String)> {
    engine
        .snapshot()
        .iter()
        .filter_map(|e| match &e.event {
            AgentEvent::TurnInterrupted { message } => Some((e.agent_id.clone(), message.clone())),
            _ => None,
        })
        .collect()
}

async fn turn_ends(engine: &Engine, thread: &str) -> Vec<usize> {
    let agent = engine.inner.agent(thread).unwrap();
    agent.conversation.lock().await.turn_ends.clone()
}

/// Wait for `thread`'s turn to go idle and its end to be recorded.
async fn finished(engine: &Engine, recorder: &Recorder, thread: &str, turns: usize) {
    recorder
        .wait_for("thread idle", |e| is_idle(e, thread))
        .await;
    for _ in 0..500 {
        if turn_ends(engine, thread).await.len() == turns {
            return;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("turn {turns} was never closed");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_cut_off_turn_is_announced_once_and_resumes() {
    let repo = tempfile::tempdir().unwrap();
    let home = home();

    // A thread that finished stays as it was.
    let recorder = Arc::new(Recorder::default());
    let engine = open(home.path(), &recorder, &Arc::new(Model::default()));
    let idle = start(&engine, repo.path(), "Say hi").await;
    finished(&engine, &recorder, &idle, 1).await;
    engine.shutdown();
    drop(engine);
    let thread = cut_off_mid_turn(home.path(), repo.path(), false).await;

    let recorder = Arc::new(Recorder::default());
    let reopened = open(home.path(), &recorder, &Arc::new(Model::default()));
    assert_eq!(
        interruptions(&reopened),
        [(
            thread.clone(),
            "Interrupted when Muon closed unexpectedly".to_owned()
        )],
        "only the cut-off thread, once; its subagent is covered by it"
    );
    drop(reopened);

    // Launching again doesn't announce it again; the one notice stays.
    let recorder = Arc::new(Recorder::default());
    let model = Arc::new(Model::default());
    let engine = open(home.path(), &recorder, &model);
    assert_eq!(interruptions(&engine).len(), 1);

    engine.resume_turn(&thread).await.unwrap();
    finished(&engine, &recorder, &thread, 1).await;
    let request = model.thread_requests.lock().unwrap()[0].clone();
    assert_eq!(
        request
            .matches("The app closed during your previous turn")
            .count(),
        1,
        "{request}"
    );
    assert!(
        request.contains("- Map the API (did not finish)"),
        "the unsaved subagent call is named: {request}"
    );
    // Still turn 1: the request, its saved round, the note, and the answer.
    assert_eq!(turn_ends(&engine, &thread).await, [4]);
    let typed = recorder
        .events()
        .iter()
        .any(|e| matches!(e.event, AgentEvent::UserMessage { .. }));
    assert!(!typed, "nothing was typed");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_new_message_resumes_a_thread_cut_off_by_a_quit() {
    let repo = tempfile::tempdir().unwrap();
    let home = home();
    let thread = cut_off_mid_turn(home.path(), repo.path(), true).await;

    let recorder = Arc::new(Recorder::default());
    let model = Arc::new(Model::default());
    let engine = open(home.path(), &recorder, &model);
    assert_eq!(
        interruptions(&engine),
        [(thread.clone(), "Interrupted when Muon quit".to_owned())]
    );

    engine
        .send_message(&thread, NewMessage::new("Keep going", MessageMode::Queue))
        .unwrap();
    finished(&engine, &recorder, &thread, 2).await;
    let request = model.thread_requests.lock().unwrap()[0].clone();
    assert_eq!(
        request
            .matches("The app closed during your previous turn")
            .count(),
        1
    );
    assert!(request.contains("Keep going"));
    assert!(
        recorder
            .events()
            .iter()
            .any(|e| matches!(e.event, AgentEvent::UserMessage { turn: 2, .. }))
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn resuming_an_answered_thread_asks_it_to_continue() {
    let repo = tempfile::tempdir().unwrap();
    let home = home();
    let recorder = Arc::new(Recorder::default());
    let model = Arc::new(Model::default());
    let engine = open(home.path(), &recorder, &model);
    let thread = start(&engine, repo.path(), "Say hi").await;
    finished(&engine, &recorder, &thread, 1).await;
    let idle_count = |events: &[Envelope]| events.iter().filter(|e| is_idle(e, &thread)).count();
    let before = idle_count(&recorder.events());

    engine.resume_turn(&thread).await.unwrap();
    for _ in 0..500 {
        if idle_count(&recorder.events()) > before {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    let requests = model.thread_requests.lock().unwrap().clone();
    assert_eq!(requests.len(), 2);
    assert!(requests[1].contains("continue where you left off"));
    assert!(!requests[1].contains("The app closed"));
}
