//! Where a new thread works, and saying so when it can't have a worktree.

use std::sync::Arc;

use super::{ContextModel, Recorder, bundled_extensions, git, use_model};
use crate::engine::{Engine, NewThread};
use crate::protocol::{AgentEvent, AgentOptions, Effort, PermissionMode};

fn options() -> AgentOptions {
    AgentOptions {
        model: "test".into(),
        effort: Effort::Low,
        mode: PermissionMode::FullAuto,
    }
}

async fn open(home: &std::path::Path) -> (Engine, Arc<Recorder>) {
    std::fs::write(
        home.join("settings.json"),
        r#"{ "context.projectContext": false }"#,
    )
    .unwrap();
    let recorder = Arc::new(Recorder::default());
    let engine = Engine::open(home.to_path_buf(), bundled_extensions(), recorder.clone()).unwrap();
    use_model(&engine, Arc::new(ContextModel::default()));
    (engine, recorder)
}

#[tokio::test(flavor = "multi_thread")]
async fn a_repository_without_commits_says_why_the_thread_works_in_place() {
    let repo = tempfile::tempdir().unwrap();
    let home = tempfile::tempdir().unwrap();
    git(repo.path(), &["init", "-q", "-b", "main"]).await;
    let (engine, recorder) = open(home.path()).await;
    let project = engine
        .add_project(repo.path().to_str().unwrap())
        .await
        .unwrap();

    let thread = engine
        .create_thread(NewThread::new(&project.id, "Start", options()))
        .await
        .unwrap();
    let notice = recorder
        .wait_for("the in-place notice", |e| {
            e.agent_id == thread && matches!(e.event, AgentEvent::Notice { .. })
        })
        .await;
    let AgentEvent::Notice { message } = notice.event else {
        unreachable!()
    };
    assert!(message.starts_with("No commits yet"), "{message}");
    let info = engine.inner.agent(&thread).unwrap().info.clone();
    assert_eq!(info.branch, None);
    assert_eq!(info.cwd, project.path);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_folder_that_became_a_repository_gets_worktrees() {
    let repo = tempfile::tempdir().unwrap();
    let home = tempfile::tempdir().unwrap();
    let (engine, recorder) = open(home.path()).await;
    let project = engine
        .add_project(repo.path().to_str().unwrap())
        .await
        .unwrap();
    assert!(!project.is_git);

    let in_place = engine
        .create_thread(NewThread::new(&project.id, "Before git", options()))
        .await
        .unwrap();
    recorder
        .wait_for("the not-git notice", |e| {
            e.agent_id == in_place
                && matches!(&e.event, AgentEvent::Notice { message } if message.starts_with("Not a git repository"))
        })
        .await;

    git(repo.path(), &["init", "-q", "-b", "main"]).await;
    git(repo.path(), &["config", "user.email", "t@example.com"]).await;
    git(repo.path(), &["config", "user.name", "t"]).await;
    git(
        repo.path(),
        &["commit", "-q", "--allow-empty", "-m", "init"],
    )
    .await;
    let thread = engine
        .create_thread(NewThread::new(&project.id, "After git", options()))
        .await
        .unwrap();
    let info = engine.inner.agent(&thread).unwrap().info.clone();
    assert!(info.branch.is_some_and(|b| b.starts_with("muon/")));
    assert!(
        engine.projects()[0].is_git,
        "the project knows it's a repository now"
    );
}
