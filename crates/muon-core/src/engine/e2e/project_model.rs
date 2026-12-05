//! A project's default model: set from a thread's model change, it is saved
//! with the project and new agents the engine starts there use it.

use std::sync::Arc;

use super::{ContextModel, Recorder, bundled_extensions, is_idle, use_model};
use crate::engine::Engine;
use crate::protocol::AgentEvent;

const PROJECT_MODEL: &str = "anthropic:claude-project-test";

#[tokio::test(flavor = "multi_thread")]
async fn new_agents_in_a_project_use_its_default_model() {
    let repo = tempfile::tempdir().unwrap();
    let home = tempfile::tempdir().unwrap();
    std::fs::write(
        home.path().join("settings.json"),
        r#"{ "threads.useWorktrees": false }"#,
    )
    .unwrap();
    // The project's model is used only while its provider has a key.
    std::fs::write(
        home.path().join("config.json"),
        r#"{ "apiKeys": { "anthropic": "test" } }"#,
    )
    .unwrap();
    let recorder = Arc::new(Recorder::default());
    let engine = Engine::open(
        home.path().to_path_buf(),
        bundled_extensions(),
        recorder.clone(),
    )
    .unwrap();
    use_model(&engine, Arc::new(ContextModel::default()));
    let project = engine
        .add_project(repo.path().to_str().unwrap())
        .await
        .unwrap();

    let set = engine
        .set_project_model(&project.id, Some(PROJECT_MODEL.into()))
        .unwrap();
    assert_eq!(set.default_model.as_deref(), Some(PROJECT_MODEL));
    let saved = std::fs::read_to_string(home.path().join("projects.json")).unwrap();
    assert!(saved.contains(PROJECT_MODEL), "saved with the project");

    let builder = engine.rebuild_project_context(&project.id).await.unwrap();
    let spawned = recorder
        .wait_for("context agent spawned", |e| {
            e.agent_id == builder && matches!(e.event, AgentEvent::Spawned { .. })
        })
        .await;
    let AgentEvent::Spawned { agent } = spawned.event else {
        unreachable!()
    };
    assert_eq!(agent.options.model, PROJECT_MODEL);
    recorder
        .wait_for("context agent idle", |e| is_idle(e, &builder))
        .await;

    let cleared = engine.set_project_model(&project.id, None).unwrap();
    assert_eq!(cleared.default_model, None);
    assert_eq!(engine.projects()[0].default_model, None);
}
