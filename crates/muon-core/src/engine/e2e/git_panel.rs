//! The Git panel end to end: a project's branches name the threads working
//! on them, a thread's work is shared under a chosen name without touching
//! the user's checkout, and a thread can start from any branch.

use std::path::Path;

use super::*;
use crate::protocol::{CreateBranch, CreateBranchOutcome, GitBranchKind};

fn options() -> AgentOptions {
    AgentOptions {
        model: "test".into(),
        effort: Effort::Low,
        mode: PermissionMode::FullAuto,
    }
}

async fn output(dir: &Path, args: &[&str]) -> String {
    let out = tokio::process::Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(args)
        .output()
        .await
        .unwrap();
    assert!(out.status.success(), "git {args:?}");
    String::from_utf8(out.stdout).unwrap().trim().to_owned()
}

#[tokio::test(flavor = "multi_thread")]
async fn branches_name_their_threads_and_threads_share_and_start_from_branches() {
    let dir = tempfile::tempdir().unwrap();
    let home = tempfile::tempdir().unwrap();
    let origin = dir.path().join("origin.git");
    let repo = dir.path().join("repo");
    git(
        dir.path(),
        &["init", "-q", "--bare", "-b", "main", "origin.git"],
    )
    .await;
    git(dir.path(), &["clone", "-q", "origin.git", "repo"]).await;
    git(&repo, &["config", "user.email", "t@example.com"]).await;
    git(&repo, &["config", "user.name", "t"]).await;
    std::fs::write(repo.join("README.md"), "hello\n").unwrap();
    git(&repo, &["add", "-A"]).await;
    git(&repo, &["commit", "-qm", "init"]).await;
    git(&repo, &["push", "-q", "origin", "main"]).await;
    git(&repo, &["checkout", "-qb", "feature"]).await;
    std::fs::write(repo.join("feature.txt"), "f\n").unwrap();
    git(&repo, &["add", "-A"]).await;
    git(&repo, &["commit", "-qm", "Feature"]).await;
    git(&repo, &["checkout", "-q", "main"]).await;
    std::fs::write(
        home.path().join("settings.json"),
        r#"{ "context.projectContext": false }"#,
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
    let project = engine.add_project(repo.to_str().unwrap()).await.unwrap();

    let thread = engine
        .create_thread(NewThread::new(&project.id, "Fix the login", options()))
        .await
        .unwrap();
    let branch = engine
        .inner
        .agent(&thread)
        .unwrap()
        .info
        .branch
        .clone()
        .unwrap();

    let listed = engine.git_branches(&project.id).await.unwrap();
    assert_eq!(listed.default_branch.as_deref(), Some("main"));
    assert_eq!(listed.checkout.branch.as_deref(), Some("main"));
    let row = listed.branches.iter().find(|b| b.name == branch).unwrap();
    assert_eq!(row.kind, GitBranchKind::Thread);
    assert_eq!(row.thread_id.as_deref(), Some(thread.as_str()));
    let feature = listed
        .branches
        .iter()
        .find(|b| b.name == "feature")
        .unwrap();
    assert_eq!(
        (feature.kind, feature.ahead, feature.behind),
        (GitBranchKind::Local, Some(1), Some(0))
    );
    assert_eq!(feature.thread_id, None);

    // Shared under a name: pushed, nothing checked out, no local branch.
    let share = CreateBranch {
        name: "feature/fix-the-login".into(),
        push: true,
        local: false,
        move_existing: false,
    };
    let created = engine.create_branch(&thread, &share).await.unwrap();
    assert!(
        matches!(created, CreateBranchOutcome::Created { .. }),
        "{created:?}"
    );
    assert_eq!(
        output(&origin, &["rev-parse", "feature/fix-the-login"]).await,
        output(&repo, &["rev-parse", &branch]).await
    );
    assert_eq!(
        output(&repo, &["rev-parse", "--abbrev-ref", "HEAD"]).await,
        "main"
    );
    assert!(
        output(&repo, &["branch", "--list", "feature/fix-the-login"])
            .await
            .is_empty(),
        "no local branch"
    );
    assert!(matches!(
        engine.create_branch(&thread, &share).await.unwrap(),
        CreateBranchOutcome::Exists { movable: true, .. }
    ));

    // A thread from a branch starts where it is.
    let from = engine
        .create_thread_from(
            NewThread::new(&project.id, "Build on it", options()),
            "feature",
        )
        .await
        .unwrap();
    let cwd = engine.inner.agent(&from).unwrap().info.cwd.clone();
    assert_eq!(
        output(Path::new(&cwd), &["rev-parse", "HEAD"]).await,
        output(&repo, &["rev-parse", "feature"]).await
    );
    assert!(
        engine
            .create_thread_from(NewThread::new(&project.id, "Nope", options()), "--all")
            .await
            .is_err()
    );
    assert_eq!(
        output(&repo, &["rev-parse", "--abbrev-ref", "HEAD"]).await,
        "main"
    );
}
