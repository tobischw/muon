//! Getting finished work merged: a thread's branch is compared with the
//! project's after each turn and when the project's branch moves, conflicts
//! are predicted without touching the user's checkout, Update brings new
//! commits into the thread's worktree, nothing merges without the user's
//! click, and conflicts go to the thread's agent once per state of the
//! project's branch.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use async_trait::async_trait;
use serde_json::{Value, json};
use tokio_util::sync::CancellationToken;

use super::{Recorder, bundled_extensions, git, reply, tool_use, use_model};
use crate::engine::{Engine, NewMessage, NewThread};
use crate::preferences::keys;
use crate::protocol::{
    AgentEvent, AgentId, AgentOptions, Effort, Envelope, MergeOutcome, MergeState, MessageMode,
    PermissionMode, Project,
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

    /// The user sends the thread another message, starting a turn.
    fn send(&self, thread: &str, text: &str) {
        let message = NewMessage::new(text, MessageMode::Steer);
        self.engine.send_message(thread, message).unwrap();
    }

    /// How many times Muon asked the thread's agent to resolve conflicts.
    fn conflict_requests(&self, thread: &str) -> usize {
        let events = self.recorder.events();
        let lines = events
            .iter()
            .filter(|e| e.agent_id == thread)
            .filter(|e| matches!(e.event, AgentEvent::ConflictsSentToAgent { .. }))
            .count();
        // Each request says so in the thread, then reaches the agent as a turn.
        let turns = requests_reaching(&events, thread);
        assert!(turns <= lines, "{turns} requests, {lines} lines");
        lines
    }

    /// Until `n` requests to resolve conflicts reached the agent, each as a turn of its own.
    async fn wait_for_requests(&self, thread: &str, n: usize) {
        let what = format!("{n} conflict requests to reach the agent");
        self.recorder
            .wait_until(&what, |events| {
                (requests_reaching(events, thread) >= n).then_some(())
            })
            .await;
    }

    fn worktree(&self, thread: &str) -> PathBuf {
        PathBuf::from(&self.engine.inner.agent(thread).unwrap().info.cwd)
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

/// The turns that started with a request to resolve conflicts with `main`.
fn requests_reaching(events: &[Envelope], thread: &str) -> usize {
    events
        .iter()
        .filter(|e| e.agent_id == thread)
        .filter(|e| {
            matches!(&e.event, AgentEvent::UserMessage { text, .. }
                if text.starts_with("Merging this branch into `main` would conflict"))
        })
        .count()
}

/// Long enough for anything a turn's end would set off to have happened.
async fn settle() {
    tokio::time::sleep(Duration::from_millis(400)).await;
}

fn done(outcome: MergeOutcome) -> String {
    match outcome {
        MergeOutcome::Done { head } => head,
        conflicts => panic!("expected it done: {conflicts:?}"),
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
    done(s.engine.update_thread(&thread).await.unwrap());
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

    let merged = done(s.engine.merge(&thread).await.unwrap());
    assert_eq!(output(&s.repo, &["rev-parse", "HEAD"]).await, merged);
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
async fn merge_hands_predicted_conflicts_to_the_agent_without_touching_the_checkout() {
    let resolve =
        "git merge main; printf 'both\\n' > README.md && git add -A && git commit -qm 'Merge main'";
    let s = setup(
        json!({}),
        vec![write("README.md", "thread\n"), bash(resolve)],
    )
    .await;
    let thread = s.thread().await;
    s.merge_state(&thread, |m| m.ahead == 1).await;

    // The user's branch moves while the thread sits finished.
    s.commit_on_main("README.md", "main\n").await;
    let before = checkout(&s.repo).await;
    s.look().await;
    let state = s.merge_state(&thread, |m| m.behind == 1).await;
    assert_eq!((state.conflicts, state.unresolved), (Some(1), false));
    assert_eq!(checkout(&s.repo).await, before);
    assert!(!before.2, "no merge in progress");
    // Noticing isn't asking: that waits for a turn's end or the user's click.
    settle().await;
    assert_eq!(s.conflict_requests(&thread), 0);

    // Merge goes to the agent instead, leaving the checkout as it was.
    let outcome = s.engine.merge(&thread).await.unwrap();
    let expected = MergeOutcome::Conflicts {
        target: "main".into(),
        conflicts: 1,
        asked: true,
    };
    assert_eq!(outcome, expected);
    assert_eq!(checkout(&s.repo).await, before);
    assert!(s.notices(&thread).iter().all(|n| !n.starts_with("Merged")));
    s.recorder
        .wait_for("the thread's line", |e| {
            e.agent_id == thread
                && matches!(&e.event, AgentEvent::ConflictsSentToAgent { message, .. }
                    if message == "Conflicts with main in 1 file: asked the agent to resolve them")
        })
        .await;

    // The agent merges main into its own branch, in its worktree.
    let resolved = s
        .merge_state(&thread, |m| m.behind == 0 && m.head != state.head)
        .await;
    assert_eq!((resolved.ahead, resolved.conflicts), (1, Some(0)));
    assert!(!resolved.unresolved);
    assert_eq!(
        checkout(&s.repo).await,
        before,
        "the agent left the checkout alone"
    );
    settle().await;
    assert_eq!(s.conflict_requests(&thread), 1);

    // Merging is still the user's click.
    done(s.engine.merge(&thread).await.unwrap());
    assert_eq!(output(&s.repo, &["show", "HEAD:README.md"]).await, "both");
}

#[tokio::test(flavor = "multi_thread")]
async fn conflicts_at_the_end_of_a_turn_go_to_the_agent_once_and_its_fix_clears_them() {
    let resolve =
        "git merge main; printf 'both\\n' > README.md && git add -A && git commit -qm 'Merge main'";
    let s = setup(
        json!({}),
        vec![
            write("README.md", "thread\n"),
            write("notes.txt", "notes\n"),
            bash(resolve),
        ],
    )
    .await;
    let thread = s.thread().await;
    s.merge_state(&thread, |m| m.ahead == 1).await;
    s.commit_on_main("README.md", "main\n").await;
    let before = checkout(&s.repo).await;

    // Its next turn ends with conflicts predicted: the agent is asked, once.
    s.send(&thread, "Add some notes");
    s.merge_state(&thread, |m| m.conflicts == Some(1)).await;
    s.wait_for_requests(&thread, 1).await;
    let resolved = s
        .merge_state(&thread, |m| m.ahead == 2 && m.behind == 0)
        .await;
    assert_eq!((resolved.conflicts, resolved.unresolved), (Some(0), false));
    settle().await;
    assert_eq!(s.conflict_requests(&thread), 1);
    assert_eq!(checkout(&s.repo).await, before, "nothing merged on its own");

    done(s.engine.merge(&thread).await.unwrap());
    assert_eq!(output(&s.repo, &["show", "HEAD:README.md"]).await, "both");
}

#[tokio::test(flavor = "multi_thread")]
async fn conflicts_the_agent_cant_resolve_are_reported_and_not_sent_again() {
    // Its try at the conflicts writes something else instead.
    let s = setup(
        json!({}),
        vec![
            write("README.md", "thread\n"),
            write("notes.txt", "notes\n"),
            write("other.txt", "other\n"),
        ],
    )
    .await;
    let thread = s.thread().await;
    s.merge_state(&thread, |m| m.ahead == 1).await;
    s.commit_on_main("README.md", "main\n").await;
    s.send(&thread, "Add some notes");

    let stuck = s.merge_state(&thread, |m| m.unresolved).await;
    assert_eq!(
        (stuck.ahead, stuck.behind, stuck.conflicts),
        (3, 1, Some(1))
    );
    settle().await;
    assert_eq!(
        s.conflict_requests(&thread),
        1,
        "not asked again on its own"
    );

    // Merge or Update about the same conflicts doesn't ask again either.
    let before = checkout(&s.repo).await;
    let outcome = s.engine.merge(&thread).await.unwrap();
    let not_asked = MergeOutcome::Conflicts {
        target: "main".into(),
        conflicts: 1,
        asked: false,
    };
    assert_eq!(outcome, not_asked);
    assert_eq!(s.engine.update_thread(&thread).await.unwrap(), not_asked);
    assert_eq!(checkout(&s.repo).await, before);
    assert_eq!(s.conflict_requests(&thread), 1);

    // The user's branch moves on: new conflicts, which Update hands over once.
    s.commit_on_main("README.md", "main again\n").await;
    let worktree = s.worktree(&thread);
    let thread_head = output(&worktree, &["rev-parse", "HEAD"]).await;
    let outcome = s.engine.update_thread(&thread).await.unwrap();
    assert!(
        matches!(outcome, MergeOutcome::Conflicts { asked: true, .. }),
        "{outcome:?}"
    );
    assert_eq!(output(&worktree, &["rev-parse", "HEAD"]).await, thread_head);
    s.merge_state(&thread, |m| m.behind == 2 && m.unresolved)
        .await;
    settle().await;
    assert_eq!(s.conflict_requests(&thread), 2);

    // "Ask the agent to fix" always asks.
    s.engine.resolve_conflicts(&thread).await.unwrap();
    s.wait_for_requests(&thread, 3).await;
    settle().await;
    assert_eq!(s.conflict_requests(&thread), 3);
    // Through all of it, the user's checkout has only their own commits.
    let readme = output(&s.repo, &["show", "HEAD:README.md"]).await;
    assert_eq!(readme, "main again");
    assert!(!checkout(&s.repo).await.2, "no merge in progress");
}

#[tokio::test(flavor = "multi_thread")]
async fn with_fixing_conflicts_turned_off_they_wait_for_the_user() {
    let s = setup(
        json!({ "threads.fixConflicts": false }),
        vec![
            write("README.md", "thread\n"),
            write("notes.txt", "notes\n"),
        ],
    )
    .await;
    let thread = s.thread().await;
    s.merge_state(&thread, |m| m.ahead == 1).await;
    s.commit_on_main("README.md", "main\n").await;
    s.send(&thread, "Add some notes");
    let state = s.merge_state(&thread, |m| m.conflicts == Some(1)).await;
    assert!(!state.unresolved);
    settle().await;
    assert_eq!(s.conflict_requests(&thread), 0);

    // Merge and Update say what's in the way, and leave everything as it was.
    let before = checkout(&s.repo).await;
    let worktree = s.worktree(&thread);
    let thread_head = output(&worktree, &["rev-parse", "HEAD"]).await;
    let not_asked = MergeOutcome::Conflicts {
        target: "main".into(),
        conflicts: 1,
        asked: false,
    };
    assert_eq!(s.engine.merge(&thread).await.unwrap(), not_asked);
    assert_eq!(s.engine.update_thread(&thread).await.unwrap(), not_asked);
    assert_eq!(checkout(&s.repo).await, before);
    assert_eq!(output(&worktree, &["rev-parse", "HEAD"]).await, thread_head);
    assert!(
        output(&worktree, &["status", "--porcelain"])
            .await
            .is_empty()
    );
    assert_eq!(s.conflict_requests(&thread), 0);

    // The manual button still works.
    s.engine.resolve_conflicts(&thread).await.unwrap();
    s.wait_for_requests(&thread, 1).await;
    settle().await;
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

    // "Commit and merge": two steps, both the user's.
    s.engine.commit(&thread, "Add the feature").await.unwrap();
    s.merge_state(&thread, |m| m.ahead == 1 && !m.uncommitted)
        .await;
    done(s.engine.merge(&thread).await.unwrap());
    assert_eq!(output(&s.repo, &["show", "HEAD:feature.txt"]).await, "new");
}

#[tokio::test(flavor = "multi_thread")]
async fn nothing_merges_without_a_click_even_with_the_old_automatic_setting() {
    // "Merge automatically" was an option once; a saved choice reads as "Ask to merge".
    let s = setup(
        json!({ "threads.whenFinished": "merge" }),
        vec![write("feature.txt", "new\n"), write("more.txt", "more\n")],
    )
    .await;
    assert_eq!(s.engine.inner.prefs().str(keys::WHEN_FINISHED), "ask");
    let main = checkout(&s.repo).await;
    let thread = s.thread().await;
    s.merge_state(&thread, |m| m.ahead == 1).await;
    s.send(&thread, "One more thing");
    s.merge_state(&thread, |m| m.ahead == 2).await;
    settle().await;
    assert_eq!(checkout(&s.repo).await, main);
    assert!(s.notices(&thread).iter().all(|n| !n.starts_with("Merged")));

    // The user's click merges.
    done(s.engine.merge(&thread).await.unwrap());
    assert_eq!(output(&s.repo, &["show", "HEAD:more.txt"]).await, "more");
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

    done(s.engine.merge(&thread).await.unwrap());
    assert_eq!(output(&s.repo, &["show", "HEAD:feature.txt"]).await, "new");
    s.merge_state(&thread, |m| m.ahead == 0).await;
}
