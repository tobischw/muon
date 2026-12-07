//! Getting finished work merged: a thread's branch is compared with the
//! project's after each turn and when the project's branch moves, conflicts
//! are predicted without touching the user's checkout, Update brings new
//! commits into the thread's worktree, and finished threads merge on their
//! own only when the user chose that.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use async_trait::async_trait;
use serde_json::{Value, json};
use tokio_util::sync::CancellationToken;

use super::{Recorder, bundled_extensions, git, reply, tool_use, use_model};
use crate::engine::{Engine, NewMessage, NewThread};
use crate::protocol::{
    AgentEvent, AgentId, AgentOptions, Effort, MergeState, MessageMode, PermissionMode, Project,
};
use crate::provider::{
    ModelRequest, ModelResponse, Provider, ProviderError, StopReason, StreamEvent,
};

/// Makes one tool call at the start of each turn, the next from its list,
/// then says it's done.
struct Turns(Mutex<Vec<Value>>);

impl Turns {
    fn new(calls: Vec<Value>) -> Arc<Self> {
        Arc::new(Self(Mutex::new(calls)))
    }
}

#[async_trait]
impl Provider for Turns {
    async fn stream(
        &self,
        request: &ModelRequest,
        on_event: &mut (dyn FnMut(StreamEvent) + Send),
        _cancel: &CancellationToken,
    ) -> Result<ModelResponse, ProviderError> {
        let last = request.messages.last().cloned().unwrap_or_default();
        let answered_a_call = last["content"]
            .as_array()
            .is_some_and(|blocks| blocks.iter().any(|b| b["type"] == "tool_result"));
        if !answered_a_call {
            let mut calls = self.0.lock().unwrap();
            if !calls.is_empty() {
                return Ok(reply(vec![calls.remove(0)], StopReason::ToolUse));
            }
        }
        on_event(StreamEvent::TextDelta("Done. It's ready to merge.".into()));
        Ok(reply(
            vec![json!({"type": "text", "text": "Done. It's ready to merge."})],
            StopReason::EndTurn,
        ))
    }
}

fn write(path: &str, content: &str) -> Value {
    tool_use(
        &format!("w-{path}"),
        "write_file",
        json!({ "path": path, "content": content }),
    )
}

fn bash(command: &str) -> Value {
    tool_use("b1", "bash", json!({ "command": command }))
}

struct Setup {
    _dirs: (tempfile::TempDir, tempfile::TempDir),
    repo: PathBuf,
    recorder: Arc<Recorder>,
    engine: Engine,
    project: Project,
}

/// A repository on `main` with one commit, and an engine with `settings`
/// whose threads make `calls`, one per turn.
async fn setup(settings: Value, calls: Vec<Value>) -> Setup {
    let repo_dir = tempfile::tempdir().unwrap();
    let home = tempfile::tempdir().unwrap();
    let repo = repo_dir.path().to_path_buf();
    git(&repo, &["init", "-q", "-b", "main"]).await;
    git(&repo, &["config", "user.email", "t@example.com"]).await;
    git(&repo, &["config", "user.name", "t"]).await;
    std::fs::write(repo.join("README.md"), "hello\n").unwrap();
    git(&repo, &["add", "-A"]).await;
    git(&repo, &["commit", "-qm", "init"]).await;

    let mut all = json!({ "context.projectContext": false });
    all.as_object_mut()
        .unwrap()
        .extend(settings.as_object().unwrap().clone());
    std::fs::write(home.path().join("settings.json"), all.to_string()).unwrap();
    let recorder = Arc::new(Recorder::default());
    let engine = Engine::open(
        home.path().to_path_buf(),
        bundled_extensions(),
        recorder.clone(),
    )
    .unwrap();
    use_model(&engine, Turns::new(calls));
    let project = engine.add_project(repo.to_str().unwrap()).await.unwrap();
    Setup {
        _dirs: (repo_dir, home),
        repo,
        recorder,
        engine,
        project,
    }
}

impl Setup {
    async fn thread(&self) -> AgentId {
        let options = AgentOptions {
            model: "test".into(),
            effort: Effort::Low,
            mode: PermissionMode::FullAuto,
        };
        self.engine
            .create_thread(NewThread::new(&self.project.id, "Add a feature", options))
            .await
            .unwrap()
    }

    /// The first `MergeChecked` for `thread` that `matches`, however many came before it.
    async fn merge_state(&self, thread: &str, matches: impl Fn(&MergeState) -> bool) -> MergeState {
        let found = self
            .recorder
            .wait_for("a merge state", |e| {
                e.agent_id == thread
                    && matches!(&e.event, AgentEvent::MergeChecked { state: Some(s) } if matches(s))
            })
            .await;
        match found.event {
            AgentEvent::MergeChecked { state: Some(state) } => state,
            _ => unreachable!(),
        }
    }

    /// The user commits on their own checkout.
    async fn commit_on_main(&self, file: &str, content: &str) {
        std::fs::write(self.repo.join(file), content).unwrap();
        git(&self.repo, &["commit", "-qam", "On main"]).await;
    }

    /// Look at the project's checkout now instead of waiting for the watch.
    async fn look(&self) {
        self.engine.inner.check_merges_if_moved(&self.project).await;
    }

    fn notices(&self, thread: &str) -> Vec<String> {
        self.recorder
            .events()
            .into_iter()
            .filter(|e| e.agent_id == thread)
            .filter_map(|e| match e.event {
                AgentEvent::Notice { message } => Some(message),
                _ => None,
            })
            .collect()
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
    String::from_utf8_lossy(&out.stdout).trim().to_owned()
}

/// The user's checkout: its commit, and whether anything in it is uncommitted or mid-merge.
async fn checkout(repo: &Path) -> (String, String, bool) {
    let merging = repo.join(".git").join("MERGE_HEAD").exists();
    (
        output(repo, &["rev-parse", "HEAD"]).await,
        output(repo, &["status", "--porcelain"]).await,
        merging,
    )
}

#[tokio::test(flavor = "multi_thread")]
async fn finished_work_is_counted_brought_up_to_date_and_merged() {
    let s = setup(json!({}), vec![write("feature.txt", "new\n")]).await;
    let thread = s.thread().await;

    // The turn's leftovers were committed: one commit not on main.
    let state = s.merge_state(&thread, |m| m.ahead > 0).await;
    assert_eq!(
        (state.target.as_str(), state.ahead, state.behind),
        ("main", 1, 0)
    );
    assert_eq!((state.uncommitted, state.conflicts), (false, Some(0)));

    // Main moves on: the thread is a commit behind, still mergeable.
    s.commit_on_main("README.md", "hello again\n").await;
    let moved = checkout(&s.repo).await;
    s.look().await;
    let behind = s.merge_state(&thread, |m| m.behind == 1).await;
    assert_eq!((behind.ahead, behind.conflicts), (1, Some(0)));
    assert_eq!(
        checkout(&s.repo).await,
        moved,
        "comparing never touches the checkout"
    );

    // Update brings main in, in the thread's own worktree, and tells the agent.
    s.engine.update_thread(&thread).await.unwrap();
    let updated = s
        .merge_state(&thread, |m| m.behind == 0 && m.head != behind.head)
        .await;
    // Its own commit; the merge commit doesn't count as work.
    assert_eq!((updated.ahead, updated.conflicts), (1, Some(0)));
    assert_eq!(checkout(&s.repo).await, moved);
    assert!(
        s.notices(&thread)
            .contains(&"Brought in 1 new commit from main".to_owned())
    );
    assert!(s.recorder.events().iter().any(|e| e.agent_id == thread
        && matches!(&e.event, AgentEvent::NoteLeft { note } if note.contains("from `main`"))));

    // Its changes are its own, not what it brought in from main.
    let changed: Vec<String> = s
        .engine
        .changes(&thread)
        .await
        .unwrap()
        .into_iter()
        .map(|f| f.path)
        .collect();
    assert_eq!(changed, ["feature.txt"]);

    s.engine.merge(&thread).await.unwrap();
    s.merge_state(&thread, |m| m.ahead == 0 && m.behind == 0)
        .await;
    // The thread's transcript says so.
    s.recorder
        .wait_for("the merge's notice", |e| {
            e.agent_id == thread
                && matches!(&e.event, AgentEvent::Notice { message } if message == "Merged into main")
        })
        .await;
    assert_eq!(output(&s.repo, &["show", "HEAD:feature.txt"]).await, "new");
    assert!(
        s.engine.changes(&thread).await.unwrap().is_empty(),
        "nothing left to merge"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn conflicts_are_predicted_without_touching_the_checkout_and_the_agent_resolves_them() {
    let resolve =
        "git merge main; printf 'both\\n' > README.md && git add -A && git commit -qm 'Merge main'";
    let s = setup(
        json!({}),
        vec![write("README.md", "thread\n"), bash(resolve)],
    )
    .await;
    let thread = s.thread().await;
    s.merge_state(&thread, |m| m.ahead == 1).await;

    s.commit_on_main("README.md", "main\n").await;
    let before = checkout(&s.repo).await;
    s.look().await;
    let state = s.merge_state(&thread, |m| m.behind == 1).await;
    assert_eq!(state.conflicts, Some(1));
    assert_eq!(checkout(&s.repo).await, before);
    assert!(!before.2, "no merge in progress");

    // Neither Update nor Merge goes ahead, and both leave everything as it was.
    let worktree = PathBuf::from(&s.engine.inner.agent(&thread).unwrap().info.cwd);
    let thread_head = output(&worktree, &["rev-parse", "HEAD"]).await;
    let error = s.engine.update_thread(&thread).await.unwrap_err();
    assert!(
        error.to_string().contains("conflicts in README.md"),
        "{error:#}"
    );
    assert_eq!(output(&worktree, &["rev-parse", "HEAD"]).await, thread_head);
    assert!(
        output(&worktree, &["status", "--porcelain"])
            .await
            .is_empty()
    );
    let error = s.engine.merge(&thread).await.unwrap_err();
    assert!(error.to_string().contains("conflicts"), "{error:#}");
    assert_eq!(checkout(&s.repo).await, before);

    // "Ask the agent to fix": it merges main into its own branch.
    let ask = NewMessage::new(
        "Merge `main` into your branch and resolve the conflicts.",
        MessageMode::Steer,
    );
    s.engine.send_message(&thread, ask).unwrap();
    let resolved = s
        .merge_state(&thread, |m| m.behind == 0 && m.head != state.head)
        .await;
    assert_eq!((resolved.ahead, resolved.conflicts), (1, Some(0)));
    assert_eq!(
        checkout(&s.repo).await,
        before,
        "the agent left the checkout alone"
    );

    s.engine.merge(&thread).await.unwrap();
    assert_eq!(output(&s.repo, &["show", "HEAD:README.md"]).await, "both");
}

#[tokio::test(flavor = "multi_thread")]
async fn uncommitted_work_is_committed_then_merged() {
    let s = setup(
        json!({ "threads.autoCommit": false }),
        vec![write("feature.txt", "new\n")],
    )
    .await;
    let thread = s.thread().await;
    let state = s.merge_state(&thread, |m| m.uncommitted).await;
    assert_eq!((state.ahead, state.behind), (0, 0));

    let error = s.engine.merge(&thread).await.unwrap_err();
    assert!(
        error.to_string().contains("Commit the thread's changes"),
        "{error:#}"
    );

    // "Commit and merge".
    s.engine.commit(&thread, "Add the feature").await.unwrap();
    s.merge_state(&thread, |m| m.ahead == 1 && !m.uncommitted)
        .await;
    s.engine.merge(&thread).await.unwrap();
    assert_eq!(output(&s.repo, &["show", "HEAD:feature.txt"]).await, "new");
}

#[tokio::test(flavor = "multi_thread")]
async fn finished_threads_merge_on_their_own_only_when_the_user_chose_that() {
    let s = setup(
        json!({ "threads.whenFinished": "merge" }),
        vec![write("feature.txt", "new\n"), write("more.txt", "more\n")],
    )
    .await;
    let thread = s.thread().await;
    s.merge_state(&thread, |m| m.ahead == 1).await;
    s.recorder
        .wait_for(
            "the merge's notice",
            |e| matches!(&e.event, AgentEvent::Notice { message } if message == "Merged into main"),
        )
        .await;
    s.merge_state(&thread, |m| m.ahead == 0).await;
    assert_eq!(output(&s.repo, &["show", "HEAD:feature.txt"]).await, "new");

    // Back to asking: the next turn's work waits for the user.
    s.engine
        .set_preference("threads.whenFinished", Some(json!("ask")))
        .unwrap();
    let main = checkout(&s.repo).await;
    let more = NewMessage::new("One more thing", MessageMode::Steer);
    s.engine.send_message(&thread, more).unwrap();
    s.recorder
        .wait_for("the second turn's merge state", |e| {
            e.agent_id == thread
                && matches!(&e.event, AgentEvent::MergeChecked { state: Some(m) } if m.ahead == 1 && m.head != main.0)
        })
        .await;
    // The merge would follow the comparison straight away; give it the chance.
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(checkout(&s.repo).await, main);
    let merged = s
        .notices(&thread)
        .iter()
        .filter(|n| n.starts_with("Merged"))
        .count();
    assert_eq!(merged, 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn cleanup_keeps_unmerged_work_which_can_still_be_merged_from_done() {
    let s = setup(json!({}), vec![write("feature.txt", "new\n")]).await;
    let thread = s.thread().await;
    let state = s.merge_state(&thread, |m| m.ahead == 1).await;
    let agent = s.engine.inner.agent(&thread).unwrap();
    let branch = agent.info.branch.clone().unwrap();

    // Automatic cleanup moves it to Done and removes its (clean) worktree folder.
    assert_eq!(s.engine.inner.archive_idle(Duration::ZERO).await, 1);
    assert!(!agent.cwd().exists());
    assert_eq!(output(&s.repo, &["rev-parse", &branch]).await, state.head);
    let still = s.engine.inner.check_merge(&agent).await.unwrap();
    assert_eq!((still.ahead, still.uncommitted), (1, false));

    s.engine.merge(&thread).await.unwrap();
    assert_eq!(output(&s.repo, &["show", "HEAD:feature.txt"]).await, "new");
    s.merge_state(&thread, |m| m.ahead == 0).await;
}
