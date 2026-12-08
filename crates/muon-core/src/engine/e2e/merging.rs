//! Getting finished work merged: a thread's branch is compared with the
//! project's after each turn and when the project's branch moves, conflicts
//! are predicted without touching the user's checkout, and Merge and Update
//! go through the thread's agent. Merge asks the agent to get the branch
//! ready, then Muon merges it itself once that turn ends cleanly, with the
//! user's hooks; anything else leaves the checkout as it was.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use async_trait::async_trait;
use serde_json::{Value, json};
use tokio::sync::Semaphore;
use tokio_util::sync::CancellationToken;

use super::{Recorder, bundled_extensions, git, is_idle, reply, tool_use, use_model};
use crate::chamber::{ChamberError, ErrorCode, Roster, RosterChange};
use crate::engine::{Engine, NewMessage, NewThread, as_actor};
use crate::preferences::keys;
use crate::protocol::{
    AgentEvent, AgentId, AgentOptions, Effort, Envelope, MemberInfo, MergeDropped, MergeOutcome,
    MergeRequestEnd, MergeState, MessageMode, PermissionMode, Project, ProjectPolicy, Role,
};
use crate::provider::{
    ModelRequest, ModelResponse, Provider, ProviderError, StopReason, StreamEvent,
};

const READY: &str = "Done. It's ready to merge.";

/// Makes one tool call at the start of each turn, the next from its list,
/// then replies `reply`. With a gate, every step waits for a permit, so a
/// test decides when turns move on.
struct Turns {
    calls: Mutex<Vec<Value>>,
    reply: String,
    gate: Option<Arc<Semaphore>>,
}

#[async_trait]
impl Provider for Turns {
    async fn stream(
        &self,
        request: &ModelRequest,
        on_event: &mut (dyn FnMut(StreamEvent) + Send),
        cancel: &CancellationToken,
    ) -> Result<ModelResponse, ProviderError> {
        if let Some(gate) = &self.gate {
            tokio::select! {
                permit = gate.acquire() => permit.unwrap().forget(),
                () = cancel.cancelled() => return Err(ProviderError::Cancelled),
            }
        }
        let last = request.messages.last().cloned().unwrap_or_default();
        let answered_a_call = last["content"]
            .as_array()
            .is_some_and(|blocks| blocks.iter().any(|b| b["type"] == "tool_result"));
        if !answered_a_call {
            let mut calls = self.calls.lock().unwrap();
            if !calls.is_empty() {
                return Ok(reply(vec![calls.remove(0)], StopReason::ToolUse));
            }
        }
        on_event(StreamEvent::TextDelta(self.reply.clone()));
        Ok(reply(
            vec![json!({"type": "text", "text": self.reply})],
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

/// The agent's answer to a merge request with conflicts in README.md.
const RESOLVE: &str =
    "git merge main; printf 'both\\n' > README.md && git add -A && git commit -qm 'Merge main'";

/// What `Setup::with` runs threads on.
struct Script {
    settings: Value,
    calls: Vec<Value>,
    reply: &'static str,
    gated: bool,
}

impl Script {
    fn new(calls: Vec<Value>) -> Self {
        Self {
            settings: json!({}),
            calls,
            reply: READY,
            gated: false,
        }
    }

    fn settings(self, settings: Value) -> Self {
        Self { settings, ..self }
    }

    fn reply(self, reply: &'static str) -> Self {
        Self { reply, ..self }
    }

    /// Each model step waits for [`Setup::release`].
    fn gated(self) -> Self {
        Self {
            gated: true,
            ..self
        }
    }
}

struct Setup {
    _repo_dir: tempfile::TempDir,
    home: tempfile::TempDir,
    repo: PathBuf,
    recorder: Arc<Recorder>,
    engine: Engine,
    project: Project,
    gate: Arc<Semaphore>,
}

/// A repository on `main` with one commit, and a hook that logs each merge
/// into it.
async fn repo() -> tempfile::TempDir {
    let repo_dir = tempfile::tempdir().unwrap();
    let repo = repo_dir.path();
    git(repo, &["init", "-q", "-b", "main"]).await;
    git(repo, &["config", "user.email", "t@example.com"]).await;
    git(repo, &["config", "user.name", "t"]).await;
    std::fs::write(repo.join("README.md"), "hello\n").unwrap();
    git(repo, &["add", "-A"]).await;
    git(repo, &["commit", "-qm", "init"]).await;
    // Worktrees share hooks, so it says where each merge happened.
    let hook = repo.join(".git/hooks/post-merge");
    let script = "#!/bin/sh\npwd -P >> \"$(git rev-parse --git-common-dir)/merges.log\"\n";
    std::fs::write(&hook, script).unwrap();
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(&hook, std::fs::Permissions::from_mode(0o755)).unwrap();
    repo_dir
}

fn open(home: &Path, recorder: Arc<Recorder>, script: &Script, gate: &Arc<Semaphore>) -> Engine {
    let engine = Engine::open(home.to_path_buf(), bundled_extensions(), recorder).unwrap();
    let turns = Turns {
        calls: Mutex::new(script.calls.clone()),
        reply: script.reply.to_owned(),
        gate: script.gated.then(|| gate.clone()),
    };
    use_model(&engine, Arc::new(turns));
    engine
}

impl Setup {
    async fn with(script: Script) -> Self {
        let repo_dir = repo().await;
        let home = tempfile::tempdir().unwrap();
        let repo = repo_dir.path().to_path_buf();
        let mut all = json!({ "context.projectContext": false });
        all.as_object_mut()
            .unwrap()
            .extend(script.settings.as_object().unwrap().clone());
        std::fs::write(home.path().join("settings.json"), all.to_string()).unwrap();
        let recorder = Arc::new(Recorder::default());
        let gate = Arc::new(Semaphore::new(0));
        let engine = open(home.path(), recorder.clone(), &script, &gate);
        let project = engine.add_project(repo.to_str().unwrap()).await.unwrap();
        Setup {
            _repo_dir: repo_dir,
            home,
            repo,
            recorder,
            engine,
            project,
            gate,
        }
    }

    async fn new(calls: Vec<Value>) -> Self {
        Self::with(Script::new(calls)).await
    }

    /// Muon quits and opens again on the same folders, with a fresh model.
    fn restart(self, script: Script) -> Self {
        self.engine.shutdown();
        let recorder = Arc::new(Recorder::default());
        let gate = Arc::new(Semaphore::new(0));
        let engine = open(self.home.path(), recorder.clone(), &script, &gate);
        Setup {
            recorder,
            engine,
            gate,
            ..self
        }
    }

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

    /// Lets gated model steps go: one per tool call, one per reply.
    fn release(&self, steps: usize) {
        self.gate.add_permits(steps);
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

    /// How the `n`th merge request of `thread` ended (from 1), once it has.
    async fn request_end(&self, thread: &str, n: usize) -> MergeRequestEnd {
        let what = format!("merge request {n} to end");
        self.recorder
            .wait_until(&what, |events| {
                request_ends(events, thread).into_iter().nth(n - 1)
            })
            .await
    }

    /// Who clicked each merge request of `thread` so far.
    fn requests(&self, thread: &str) -> Vec<Option<String>> {
        requests(&self.recorder.events(), thread)
    }

    /// Once `thread` has `n` merge requests: who clicked each.
    async fn requested(&self, thread: &str, n: usize) -> Vec<Option<String>> {
        let what = format!("{n} merge requests");
        self.recorder
            .wait_until(&what, |events| {
                let made = requests(events, thread);
                (made.len() >= n).then_some(made)
            })
            .await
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

    /// The user sends the thread another message.
    fn send(&self, thread: &str, text: &str, mode: MessageMode) {
        let message = NewMessage::new(text, mode);
        self.engine.send_message(thread, message).unwrap();
    }

    /// What the user's messages to `thread` said, Muon's requests included.
    fn messages(&self, thread: &str) -> Vec<String> {
        let events = self.recorder.events();
        let thread = events.iter().filter(|e| e.agent_id == thread);
        thread
            .filter_map(|e| match &e.event {
                AgentEvent::UserMessage { text, .. } => Some(text.clone()),
                _ => None,
            })
            .collect()
    }

    async fn idle(&self, thread: &str, turns: usize) {
        let what = format!("{turns} turns of {thread} to end");
        self.recorder
            .wait_until(&what, |events| {
                let ended = events.iter().filter(|e| is_idle(e, thread));
                (ended.count() >= turns).then_some(())
            })
            .await;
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

    /// The merges the user's hooks saw in their own checkout.
    fn merges_into_checkout(&self) -> usize {
        let log = std::fs::read_to_string(self.repo.join(".git/merges.log")).unwrap_or_default();
        let repo = std::fs::canonicalize(&self.repo).unwrap();
        log.lines().filter(|l| Path::new(l) == repo).count()
    }
}

fn requests(events: &[Envelope], thread: &str) -> Vec<Option<String>> {
    events
        .iter()
        .filter(|e| e.agent_id == thread)
        .filter_map(|e| match &e.event {
            AgentEvent::MergeRequested { by, .. } => Some(by.clone()),
            _ => None,
        })
        .collect()
}

fn request_ends(events: &[Envelope], thread: &str) -> Vec<MergeRequestEnd> {
    events
        .iter()
        .filter(|e| e.agent_id == thread)
        .filter_map(|e| match &e.event {
            AgentEvent::MergeRequestEnded { end } => Some(end.clone()),
            _ => None,
        })
        .collect()
}

/// Long enough for anything a turn's end would set off to have happened.
async fn settle() {
    tokio::time::sleep(Duration::from_millis(400)).await;
}

fn merged(end: MergeRequestEnd) -> String {
    match end {
        MergeRequestEnd::Merged { head } => head,
        other => panic!("expected it merged: {other:?}"),
    }
}

fn done(outcome: MergeOutcome) -> String {
    match outcome {
        MergeOutcome::Done { head } => head,
        other => panic!("expected it done: {other:?}"),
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
async fn merge_asks_the_agent_to_resolve_conflicts_then_muon_merges_once_with_hooks() {
    let s = Setup::new(vec![write("README.md", "thread\n"), bash(RESOLVE)]).await;
    let thread = s.thread().await;
    s.merge_state(&thread, |m| m.ahead == 1).await;

    // The user's branch moves while the thread sits finished: a conflict.
    s.commit_on_main("README.md", "main\n").await;
    let before = checkout(&s.repo).await;
    s.look().await;
    let state = s.merge_state(&thread, |m| m.behind == 1).await;
    assert_eq!(state.conflicts, Some(1));
    assert_eq!(
        checkout(&s.repo).await,
        before,
        "comparing never touches it"
    );

    // Merge asks the agent, as a message from the user naming the branch.
    let outcome = s.engine.merge(&thread).await.unwrap();
    assert_eq!(outcome, MergeOutcome::Asked);
    assert_eq!(s.requested(&thread, 1).await, [None]);
    let head = merged(s.request_end(&thread, 1).await);
    let asked = s.messages(&thread);
    assert_eq!(asked.len(), 2);
    assert!(
        asked[1].starts_with("Get this ready to merge into `main`: commit any uncommitted work"),
        "{}",
        asked[1]
    );
    assert!(asked[1].contains("Don't touch the project's own checkout"));

    // The agent merged main into its branch in its worktree; Muon merged
    // that into the checkout, once, with the user's hooks.
    assert_eq!(output(&s.repo, &["rev-parse", "HEAD"]).await, head);
    assert_eq!(output(&s.repo, &["show", "HEAD:README.md"]).await, "both");
    assert_eq!(s.merges_into_checkout(), 1);
    let (_, status, merging) = checkout(&s.repo).await;
    assert!(status.is_empty() && !merging, "{status}");
    assert!(s.notices(&thread).contains(&"Merged into main".to_owned()));
    s.merge_state(&thread, |m| m.ahead == 0 && m.behind == 0)
        .await;
    settle().await;
    assert_eq!(request_ends(&s.recorder.events(), &thread).len(), 1);
    assert_eq!(s.merges_into_checkout(), 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_turn_that_leaves_conflicts_merges_nothing_and_says_so() {
    // Its try writes something else instead.
    let s = Setup::new(vec![
        write("README.md", "thread\n"),
        write("notes.txt", "notes\n"),
    ])
    .await;
    let thread = s.thread().await;
    s.merge_state(&thread, |m| m.ahead == 1).await;
    s.commit_on_main("README.md", "main\n").await;
    let before = checkout(&s.repo).await;

    assert_eq!(s.engine.merge(&thread).await.unwrap(), MergeOutcome::Asked);
    let end = s.request_end(&thread, 1).await;
    let nothing_said = MergeRequestEnd::Left {
        not_ready: None,
        error: None,
    };
    assert_eq!(end, nothing_said);
    let state = s.merge_state(&thread, |m| m.ahead == 2).await;
    assert_eq!(state.conflicts, Some(1), "what's in the way");
    assert_eq!(checkout(&s.repo).await, before);
    assert_eq!(s.merges_into_checkout(), 0);

    // "Merge anyway" isn't offered with conflicts, and refuses them.
    let refused = s.engine.merge_now(&thread).await.unwrap_err();
    assert_eq!(refused.to_string(), "Conflicts with main in 1 file");
    assert_eq!(checkout(&s.repo).await, before);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_branch_the_agent_says_isnt_ready_waits_for_merge_anyway() {
    let s = Setup::with(
        Script::new(vec![write("feature.txt", "new\n"), bash("true")])
            .reply("Merged main in.\n\nNot ready: the auth tests fail."),
    )
    .await;
    let thread = s.thread().await;
    s.merge_state(&thread, |m| m.ahead == 1).await;
    let before = checkout(&s.repo).await;

    s.engine.merge(&thread).await.unwrap();
    let end = s.request_end(&thread, 1).await;
    let not_ready = MergeRequestEnd::Left {
        not_ready: Some("the auth tests fail.".into()),
        error: None,
    };
    assert_eq!(end, not_ready);
    assert_eq!(checkout(&s.repo).await, before);

    // The user merges anyway: Muon's own merge, with their hooks.
    let head = done(s.engine.merge_now(&thread).await.unwrap());
    assert_eq!(output(&s.repo, &["rev-parse", "HEAD"]).await, head);
    assert_eq!(output(&s.repo, &["show", "HEAD:feature.txt"]).await, "new");
    assert_eq!(s.merges_into_checkout(), 1);
    // Nothing left: neither kind of merge has anything to do.
    let nothing = s.engine.merge(&thread).await.unwrap_err();
    assert_eq!(nothing.to_string(), "Everything in this thread is on main");
    assert!(s.engine.merge_now(&thread).await.is_err());
}

#[tokio::test(flavor = "multi_thread")]
async fn uncommitted_work_is_committed_by_the_agent_then_merged() {
    let s = Setup::with(
        Script::new(vec![
            write("feature.txt", "new\n"),
            bash("git add -A && git commit -qm 'Add the feature'"),
        ])
        .settings(json!({ "threads.autoCommit": false })),
    )
    .await;
    let thread = s.thread().await;
    let state = s.merge_state(&thread, |m| m.uncommitted).await;
    assert_eq!((state.ahead, state.behind), (0, 0));

    // "Commit and merge" is the same request: the agent commits.
    s.engine.merge(&thread).await.unwrap();
    merged(s.request_end(&thread, 1).await);
    assert_eq!(output(&s.repo, &["show", "HEAD:feature.txt"]).await, "new");
    let log = output(&s.repo, &["log", "--format=%s", "-3"]).await;
    assert!(log.contains("Add the feature"), "{log}");
}

#[tokio::test(flavor = "multi_thread")]
async fn uncommitted_changes_left_at_the_end_keep_it_from_merging() {
    let s = Setup::with(
        Script::new(vec![
            write("feature.txt", "new\n"),
            bash("git add -A && git commit -qm 'Add the feature' && echo wip > wip.txt"),
        ])
        .settings(json!({ "threads.autoCommit": false })),
    )
    .await;
    let thread = s.thread().await;
    s.merge_state(&thread, |m| m.uncommitted).await;
    let before = checkout(&s.repo).await;
    s.engine.merge(&thread).await.unwrap();
    assert!(matches!(
        s.request_end(&thread, 1).await,
        MergeRequestEnd::Left { .. }
    ));
    let state = s.merge_state(&thread, |m| m.ahead == 1).await;
    assert!(state.uncommitted);
    assert_eq!(checkout(&s.repo).await, before);
}

#[tokio::test(flavor = "multi_thread")]
async fn cancelling_or_a_message_drops_the_pending_merge() {
    let s = Setup::with(Script::new(vec![write("feature.txt", "new\n")]).gated()).await;
    let thread = s.thread().await;
    s.release(2);
    s.merge_state(&thread, |m| m.ahead == 1).await;
    s.idle(&thread, 1).await;
    let before = checkout(&s.repo).await;

    // Cancel while the agent prepares it: its turn goes on, nothing merges.
    s.engine.merge(&thread).await.unwrap();
    // A second click while it's pending changes nothing.
    assert_eq!(s.engine.merge(&thread).await.unwrap(), MergeOutcome::Asked);
    s.requested(&thread, 1).await;
    s.engine.cancel_merge(&thread).unwrap();
    let cancelled = MergeRequestEnd::Dropped {
        reason: MergeDropped::Cancelled,
    };
    assert_eq!(s.request_end(&thread, 1).await, cancelled);
    s.release(1);
    s.idle(&thread, 2).await;

    // The user writes before the request's turn ends.
    s.engine.merge(&thread).await.unwrap();
    s.send(&thread, "Also rename the file", MessageMode::Queue);
    let overtaken = MergeRequestEnd::Dropped {
        reason: MergeDropped::NewMessage,
    };
    assert_eq!(s.request_end(&thread, 2).await, overtaken);
    s.release(2);
    s.idle(&thread, 4).await;

    // Waiting behind another turn, Cancel withdraws the request itself.
    s.send(&thread, "One more thing", MessageMode::Queue);
    s.engine.merge(&thread).await.unwrap();
    s.engine.cancel_merge(&thread).unwrap();
    assert_eq!(s.request_end(&thread, 3).await, cancelled);
    s.recorder
        .wait_for("the request withdrawn", |e| {
            e.agent_id == thread && matches!(e.event, AgentEvent::MessageCancelled { .. })
        })
        .await;
    s.release(1);
    s.idle(&thread, 5).await;
    settle().await;
    assert_eq!(s.messages(&thread).len(), 5, "the last request never ran");

    assert_eq!(request_ends(&s.recorder.events(), &thread).len(), 3);
    assert_eq!(s.requests(&thread).len(), 3, "one per click but the repeat");
    assert_eq!(checkout(&s.repo).await, before);
    assert_eq!(s.merges_into_checkout(), 0);
    assert!(s.notices(&thread).iter().all(|n| !n.starts_with("Merged")));
}

#[tokio::test(flavor = "multi_thread")]
async fn stopping_the_agent_drops_the_pending_merge() {
    let s = Setup::with(Script::new(vec![write("feature.txt", "new\n")]).gated()).await;
    let thread = s.thread().await;
    s.release(2);
    s.merge_state(&thread, |m| m.ahead == 1).await;
    s.idle(&thread, 1).await;

    s.engine.merge(&thread).await.unwrap();
    s.engine.cancel(&thread).unwrap();
    let stopped = MergeRequestEnd::Dropped {
        reason: MergeDropped::Stopped,
    };
    assert_eq!(s.request_end(&thread, 1).await, stopped);
    assert_eq!(s.merges_into_checkout(), 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn after_a_restart_a_pending_merge_is_checked_once_and_merged_only_if_clean() {
    let s = Setup::new(vec![write("feature.txt", "new\n")]).await;
    let thread = s.thread().await;
    s.merge_state(&thread, |m| m.ahead == 1).await;
    s.idle(&thread, 1).await;
    // Muon closed after the request's turn ended, before it merged.
    let agent = s.engine.inner.agent(&thread).unwrap();
    let requested = AgentEvent::MergeRequested {
        target: "main".into(),
        by: None,
    };
    agent.emit(&s.engine.inner.emitter, requested);
    drop(agent);

    let s = s.restart(Script::new(Vec::new()));
    let head = merged(s.request_end(&thread, 1).await);
    assert_eq!(output(&s.repo, &["rev-parse", "HEAD"]).await, head);
    assert_eq!(s.merges_into_checkout(), 1);

    // Once only: another restart finds nothing pending.
    let s = s.restart(Script::new(Vec::new()));
    settle().await;
    assert!(request_ends(&s.recorder.events(), &thread).is_empty());
    assert_eq!(s.merges_into_checkout(), 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn after_a_restart_a_pending_merge_that_isnt_clean_stays_unmerged() {
    let s = Setup::new(vec![write("README.md", "thread\n")]).await;
    let thread = s.thread().await;
    s.merge_state(&thread, |m| m.ahead == 1).await;
    s.idle(&thread, 1).await;
    s.commit_on_main("README.md", "main\n").await;
    let before = checkout(&s.repo).await;
    let agent = s.engine.inner.agent(&thread).unwrap();
    let requested = AgentEvent::MergeRequested {
        target: "main".into(),
        by: None,
    };
    agent.emit(&s.engine.inner.emitter, requested);
    drop(agent);

    let s = s.restart(Script::new(Vec::new()));
    assert!(matches!(
        s.request_end(&thread, 1).await,
        MergeRequestEnd::Left { .. }
    ));
    assert_eq!(checkout(&s.repo).await, before);
    assert_eq!(s.merges_into_checkout(), 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn after_a_restart_a_merge_whose_turn_was_cut_off_is_dropped() {
    let s = Setup::with(Script::new(vec![write("feature.txt", "new\n")]).gated()).await;
    let thread = s.thread().await;
    s.release(2);
    s.merge_state(&thread, |m| m.ahead == 1).await;
    s.idle(&thread, 1).await;
    let before = checkout(&s.repo).await;
    // Muon quits while the agent prepares the merge.
    s.engine.merge(&thread).await.unwrap();
    s.recorder
        .wait_until("the request's turn to start", |events| {
            let thread = events.iter().filter(|e| e.agent_id == thread);
            let mut after =
                thread.skip_while(|e| !matches!(e.event, AgentEvent::MergeRequested { .. }));
            after
                .any(|e| matches!(e.event, AgentEvent::Status { status, .. } if status.is_active()))
                .then_some(())
        })
        .await;

    let s = s.restart(Script::new(Vec::new()));
    let stopped = MergeRequestEnd::Dropped {
        reason: MergeDropped::Stopped,
    };
    assert_eq!(s.request_end(&thread, 1).await, stopped);
    assert_eq!(checkout(&s.repo).await, before);
}

#[tokio::test(flavor = "multi_thread")]
async fn update_asks_the_agent_to_bring_the_branch_in() {
    let s = Setup::new(vec![
        write("feature.txt", "new\n"),
        bash("git merge --no-edit main"),
    ])
    .await;
    let thread = s.thread().await;
    s.merge_state(&thread, |m| m.ahead == 1).await;
    s.commit_on_main("README.md", "hello again\n").await;
    let moved = checkout(&s.repo).await;
    s.look().await;
    let behind = s.merge_state(&thread, |m| m.behind == 1).await;

    assert_eq!(
        s.engine.update_thread(&thread).await.unwrap(),
        MergeOutcome::Asked
    );
    let updated = s
        .merge_state(&thread, |m| m.behind == 0 && m.head != behind.head)
        .await;
    let asked = s.messages(&thread);
    assert!(
        asked[1].starts_with("Bring in `main`'s new commits: merge `main` into your branch"),
        "{}",
        asked[1]
    );
    // Its own commit; the merge commit doesn't count as work.
    assert_eq!((updated.ahead, updated.conflicts), (1, Some(0)));
    assert_eq!(checkout(&s.repo).await, moved, "the checkout isn't touched");
    assert!(
        s.requests(&thread).is_empty(),
        "nothing merges after an update"
    );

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

    // Nothing new on main: nothing to ask.
    let head = done(s.engine.update_thread(&thread).await.unwrap());
    assert_eq!(head, updated.head);
    assert_eq!(s.messages(&thread).len(), 2);
}

#[tokio::test(flavor = "multi_thread")]
async fn update_by_rebasing_says_so() {
    let s = Setup::with(
        Script::new(vec![write("feature.txt", "new\n"), bash("git rebase main")])
            .settings(json!({ "threads.updateWith": "rebase" })),
    )
    .await;
    let thread = s.thread().await;
    s.merge_state(&thread, |m| m.ahead == 1).await;
    s.commit_on_main("README.md", "hello again\n").await;
    s.look().await;
    let behind = s.merge_state(&thread, |m| m.behind == 1).await;
    s.engine.update_thread(&thread).await.unwrap();
    s.merge_state(&thread, |m| m.behind == 0 && m.head != behind.head)
        .await;
    assert!(s.messages(&thread)[1].contains("rebase your branch onto `main`"));
}

#[tokio::test(flavor = "multi_thread")]
async fn nothing_merges_without_a_click_even_with_the_old_automatic_setting() {
    // "Merge automatically" was an option once; a saved choice reads as "Ask to merge".
    let s = Setup::with(
        Script::new(vec![
            write("feature.txt", "new\n"),
            write("more.txt", "more\n"),
        ])
        .settings(json!({ "threads.whenFinished": "merge", "threads.fixConflicts": false })),
    )
    .await;
    assert_eq!(s.engine.inner.prefs().str(keys::WHEN_FINISHED), "ask");
    let main = checkout(&s.repo).await;
    let thread = s.thread().await;
    s.merge_state(&thread, |m| m.ahead == 1).await;
    s.send(&thread, "One more thing", MessageMode::Steer);
    s.merge_state(&thread, |m| m.ahead == 2).await;
    settle().await;
    assert_eq!(checkout(&s.repo).await, main);
    assert!(s.notices(&thread).iter().all(|n| !n.starts_with("Merged")));
    assert!(s.requests(&thread).is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn cleanup_keeps_unmerged_work_which_can_still_be_merged_from_done() {
    let s = Setup::new(vec![write("feature.txt", "new\n")]).await;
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

    // Merge reopens it for the agent, which gets it ready; then Muon merges.
    s.engine.merge(&thread).await.unwrap();
    merged(s.request_end(&thread, 1).await);
    assert_eq!(output(&s.repo, &["show", "HEAD:feature.txt"]).await, "new");
    assert!(agent.cwd().exists());
}

const OWNER: &str = "m_tobi";
const COLLABORATOR: &str = "m_ana";
const APPROVER: &str = "m_sam";

fn member(id: &str, role: Role) -> MemberInfo {
    MemberInfo {
        id: id.into(),
        label: id.into(),
        name: id.into(),
        color: 0,
        role,
        avatar: None,
    }
}

fn is_forbidden(error: &anyhow::Error) -> bool {
    error
        .downcast_ref::<ChamberError>()
        .is_some_and(|e| e.code == ErrorCode::Forbidden)
}

#[tokio::test(flavor = "multi_thread")]
async fn in_a_shared_project_only_an_approvers_click_merges() {
    let s = Setup::with(Script::new(vec![write("feature.txt", "new\n")]).gated()).await;
    let roster = Roster {
        owner: OWNER.into(),
        members: vec![
            member(OWNER, Role::Owner),
            member(COLLABORATOR, Role::Collaborator),
            member(APPROVER, Role::Approver),
        ],
    };
    let project = &s.project.id;
    s.engine
        .share_project(project, roster, ProjectPolicy::default())
        .unwrap();
    let thread = s.thread().await;
    s.release(2);
    s.merge_state(&thread, |m| m.ahead == 1).await;
    s.idle(&thread, 1).await;
    let before = checkout(&s.repo).await;
    let merge_as = |member: &str| as_actor(Some(member.to_owned()), s.engine.merge(&thread));

    // A collaborator can't, and nothing is asked.
    let refused = merge_as(COLLABORATOR).await.unwrap_err();
    assert!(is_forbidden(&refused), "{refused:#}");
    let refused = as_actor(Some(COLLABORATOR.into()), s.engine.update_thread(&thread)).await;
    assert!(is_forbidden(&refused.unwrap_err()));
    assert!(s.requests(&thread).is_empty());

    // An approver's click is recorded with the request. They lose the role
    // before the turn ends: the agent's done, but nothing merges.
    merge_as(APPROVER).await.unwrap();
    assert_eq!(s.requested(&thread, 1).await, [Some(APPROVER.to_owned())]);
    let demoted = RosterChange::RoleChanged {
        member: APPROVER.into(),
        role: Role::Collaborator,
    };
    s.engine.update_roster(project, demoted).unwrap();
    s.release(1);
    let end = s.request_end(&thread, 1).await;
    let not_theirs = MergeRequestEnd::Left {
        not_ready: None,
        error: Some("Only approvers can merge here".into()),
    };
    assert_eq!(end, not_theirs);
    assert_eq!(checkout(&s.repo).await, before);

    // The owner is an approver and up: their click merges.
    merge_as(OWNER).await.unwrap();
    s.release(1);
    merged(s.request_end(&thread, 2).await);
    assert_eq!(output(&s.repo, &["show", "HEAD:feature.txt"]).await, "new");
    assert_eq!(s.merges_into_checkout(), 1);
}
