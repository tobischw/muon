//! A thread whose model call meets a broken network, through the real
//! Anthropic translator and a local fake API: a reply that breaks off is
//! requested again and recorded once, and a turn that failed runs again on
//! "Retry" without a new message.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use super::{Recorder, bundled_extensions, is_idle};
use crate::engine::{Engine, NewThread};
use crate::protocol::{AgentEvent, AgentOptions, AgentStatus, Effort, PermissionMode};
use crate::provider::fake_api::{
    FakeApi, Reply, anthropic_definition, anthropic_error, anthropic_reply, anthropic_sse,
    anthropic_start,
};

/// An engine whose Anthropic provider is `api`, with a thread working on "Fix the bug".
/// The folders come back too, since they must outlive the engine.
async fn thread_against(
    api: &FakeApi,
    recorder: &Arc<Recorder>,
) -> (Engine, String, [tempfile::TempDir; 2]) {
    let repo = tempfile::tempdir().unwrap();
    let home = tempfile::tempdir().unwrap();
    std::fs::write(
        home.path().join("settings.json"),
        r#"{ "threads.useWorktrees": false, "context.projectContext": false }"#,
    )
    .unwrap();
    std::fs::create_dir_all(home.path().join("providers")).unwrap();
    std::fs::write(
        home.path().join("providers/anthropic.json"),
        anthropic_definition(&api.base_url()),
    )
    .unwrap();
    let engine = Engine::open(
        home.path().to_path_buf(),
        bundled_extensions(),
        recorder.clone(),
    )
    .unwrap();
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
        .create_thread(NewThread::new(&project.id, "Fix the bug", options))
        .await
        .unwrap();
    (engine, thread, [repo, home])
}

/// Answers the thread's own requests (they offer tools) with `main`, called
/// with how many came before; side calls such as titles get a short reply.
fn route(
    main: impl Fn(usize) -> Reply + Send + Sync + 'static,
) -> impl Fn(&str) -> Reply + Send + Sync + 'static {
    let seen = AtomicUsize::new(0);
    move |body: &str| {
        if body.contains("\"read_file\"") {
            main(seen.fetch_add(1, Ordering::SeqCst))
        } else {
            Reply::Stream(anthropic_reply("Bug fix"))
        }
    }
}

/// Wait for the thread's turn to be closed (its end recorded).
async fn turn_closed(engine: &Engine, thread: &str) {
    let agent = engine.inner.agent(thread).unwrap();
    while agent.conversation.lock().await.turn_ends.is_empty() {
        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
    }
}

async fn history(engine: &Engine, thread: &str) -> Vec<serde_json::Value> {
    let agent = engine.inner.agent(thread).unwrap();
    agent.conversation.lock().await.messages.clone()
}

#[tokio::test(flavor = "multi_thread")]
async fn a_reply_that_breaks_off_is_asked_again_and_kept_once() {
    let api = FakeApi::start(route(|n| match n {
        0 => Reply::BreakAfter(anthropic_sse(&anthropic_start(&["Looking ", "at it"]))),
        _ => Reply::Stream(anthropic_reply("Fixed it.")),
    }))
    .await;
    let recorder = Arc::new(Recorder::default());
    let (engine, thread, _dirs) = thread_against(&api, &recorder).await;
    recorder
        .wait_for("thread idle", |e| is_idle(e, &thread))
        .await;

    let messages = history(&engine, &thread).await;
    let replies: Vec<_> = messages
        .iter()
        .filter(|m| m["role"] == "assistant")
        .collect();
    assert_eq!(replies.len(), 1, "{messages:#?}");
    assert_eq!(replies[0]["content"][0]["text"], "Fixed it.");

    let events = recorder.events();
    let discarded = events
        .iter()
        .find_map(|e| match &e.event {
            AgentEvent::StepRestarted { discarded, .. } if e.agent_id == thread => {
                Some(discarded.clone())
            }
            _ => None,
        })
        .expect("a restart marker");
    let length: u32 = discarded.iter().map(|p| p.length).sum();
    assert_eq!(length as usize, "Looking at it".len());
    assert!(
        events
            .iter()
            .any(|e| matches!(e.event, AgentEvent::Retrying { offline: false, .. }))
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn retry_runs_a_failed_turn_again_without_a_new_message() {
    let invalid = anthropic_error("invalid_request_error", "Try again later").to_string();
    let api = FakeApi::start(route(move |n| match n {
        0 => Reply::Status(400, invalid.clone(), vec![]),
        _ => Reply::Stream(anthropic_reply("Fixed it.")),
    }))
    .await;
    let recorder = Arc::new(Recorder::default());
    let (engine, thread, _dirs) = thread_against(&api, &recorder).await;
    let failed = |e: &crate::protocol::Envelope| {
        e.agent_id == thread
            && matches!(
                e.event,
                AgentEvent::Status {
                    status: AgentStatus::Failed,
                    ..
                }
            )
    };
    recorder.wait_for("the turn failed", failed).await;
    // The turn is closed and saved before the thread takes anything new.
    turn_closed(&engine, &thread).await;

    engine.retry_turn(&thread).await.unwrap();
    recorder
        .wait_for("thread idle", |e| is_idle(e, &thread))
        .await;
    // The status goes idle just before the turn is closed.
    turn_closed(&engine, &thread).await;

    let messages = history(&engine, &thread).await;
    assert_eq!(messages.len(), 2, "{messages:#?}");
    assert_eq!(messages[1]["content"][0]["text"], "Fixed it.");
    let agent = engine.inner.agent(&thread).unwrap();
    assert_eq!(
        agent.conversation.lock().await.turn_ends,
        [2],
        "still turn 1"
    );
    let user_messages = recorder
        .events()
        .iter()
        .filter(|e| matches!(e.event, AgentEvent::UserMessage { .. }))
        .count();
    assert_eq!(user_messages, 1, "nothing was retyped");

    let error = engine.retry_turn(&thread).await.unwrap_err();
    assert!(error.to_string().contains("no failed step"), "{error}");
}
