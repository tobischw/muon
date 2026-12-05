//! Notes left for an agent outlive a restart.

use std::sync::Arc;
use std::time::Duration;

use super::{ChatModel, Recorder, bundled_extensions, is_idle, use_model};
use crate::engine::{Engine, NewMessage, NewThread};
use crate::protocol::{
    AgentEvent, AgentKind, AgentOptions, Effort, MessageMode, Outcome, PermissionMode,
};

fn open(home: &std::path::Path, recorder: Arc<Recorder>, model: Arc<ChatModel>) -> Engine {
    let engine = Engine::open(home.to_path_buf(), bundled_extensions(), recorder).unwrap();
    use_model(&engine, model);
    engine
}

#[tokio::test(flavor = "multi_thread")]
async fn a_note_from_a_direct_chat_survives_a_restart() {
    let repo = tempfile::tempdir().unwrap();
    let home = tempfile::tempdir().unwrap();
    std::fs::write(
        home.path().join("settings.json"),
        r#"{ "threads.useWorktrees": false, "context.projectContext": false }"#,
    )
    .unwrap();
    let recorder = Arc::new(Recorder::default());
    let engine = open(
        home.path(),
        recorder.clone(),
        Arc::new(ChatModel::default()),
    );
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
        .create_thread(NewThread::new(&project.id, "Research the docs", options))
        .await
        .unwrap();
    let sub = recorder
        .wait_for("subagent", |e| {
            matches!(&e.event, AgentEvent::Spawned { agent } if agent.kind == AgentKind::Subagent)
        })
        .await
        .agent_id;
    recorder
        .wait_for("thread idle", |e| is_idle(e, &thread))
        .await;
    engine
        .send_message(&sub, NewMessage::new("What about v2?", MessageMode::Steer))
        .unwrap();
    // Its second run ends after the note for its parent is left.
    let finished_twice = || {
        let events = recorder.events();
        let runs = events.iter().filter(|e| {
            e.agent_id == sub
                && matches!(
                    e.event,
                    AgentEvent::Finished {
                        outcome: Outcome::Done { .. }
                    }
                )
        });
        runs.count() == 2
    };
    for _ in 0..500 {
        if finished_twice() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert!(finished_twice(), "the direct chat finished");

    // Muon closes before the parent's next step.
    engine.shutdown();
    drop(engine);
    let model = Arc::new(ChatModel::default());
    let reopened = open(home.path(), Arc::new(Recorder::default()), model.clone());
    reopened
        .send_message(&thread, NewMessage::new("Wrap up", MessageMode::Steer))
        .unwrap();
    for _ in 0..500 {
        if !model.thread_requests.lock().unwrap().is_empty() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    let request = model.thread_requests.lock().unwrap()[0].clone();
    assert!(request.contains("The user talked directly with your subagent"));
    assert!(request.contains("What about v2?"));
    assert!(reopened.inner.notes.waiting().is_empty(), "read once");
}
