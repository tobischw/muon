//! Getting finished work merged: a thread's branch is compared with the
//! project's after each turn and when the project's branch moves, conflicts
//! are predicted without touching the user's checkout, and Merge and Update
//! go through the thread's agent. On Merge the agent does the whole job, the
//! merge into the user's checkout included (with their hooks), and Muon
//! records it once the turn ends; the git commands that needs in the
//! checkout run without asking during that turn only.

use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use async_trait::async_trait;
use serde_json::{Value, json};
use tokio::sync::Semaphore;
use tokio_util::sync::CancellationToken;

use super::{Recorder, bundled_extensions, git, is_idle, reply, tool_use, use_model};
use crate::chamber::{ChamberError, ErrorCode, Roster, RosterChange};
use crate::engine::agent::Agent;
use crate::engine::{Engine, NewMessage, NewThread, as_actor};
use crate::preferences::keys;
use crate::protocol::{
    AgentEvent, AgentId, AgentOptions, AgentStatus, Effort, Envelope, MemberInfo, MergeDropped,
    MergeOutcome, MergeRequestEnd, MergeState, MessageMode, PermissionMode, Project, ProjectPolicy,
    Role,
};
use crate::provider::{
    ModelRequest, ModelResponse, Provider, ProviderError, StopReason, StreamEvent,
};

const READY: &str = "Merged into main.";

/// Stands for the git commands a merge request names for the checkout:
/// the scripted agent runs each, as written, but the abort.
const FOLLOW: &str = "follow the request";

/// Plays a script, a turn at a time: each entry is a tool call, a list of
/// them, or [`FOLLOW`]. A turn makes its calls one step each, then replies
/// `reply`. With a gate, every step waits for a permit, so a test decides
/// when turns move on.
struct Turns {
    turns: Mutex<VecDeque<Value>>,
    /// What's left of the current turn.
    current: Mutex<VecDeque<Value>>,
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
        let mut current = self.current.lock().unwrap();
        if starts_turn(&last) {
            let next = self.turns.lock().unwrap().pop_front();
            *current = next
                .map(|turn| calls(&turn, &text_of(&last)))
                .unwrap_or_default();
        }
        if let Some(call) = current.pop_front() {
            return Ok(reply(vec![call], StopReason::ToolUse));
        }
        on_event(StreamEvent::TextDelta(self.reply.clone()));
        Ok(reply(
            vec![json!({"type": "text", "text": self.reply})],
            StopReason::EndTurn,
        ))
    }
}

/// Whether `message` is someone's message, which starts a turn, rather than
/// tool results (and Muon's notes) for the next step. After a stopped turn,
/// results for its unanswered calls share a message with the next one.
fn starts_turn(message: &Value) -> bool {
    let Value::Array(blocks) = &message["content"] else {
        return true;
    };
    let someones = |b: &Value| {
        let text = b["text"].as_str().unwrap_or_default();
        b["type"] == "text"
            && (!text.starts_with("[Muon]") || text.starts_with("[Muon] A message from"))
    };
    !blocks.iter().any(|b| b["type"] == "tool_result") || blocks.iter().any(someones)
}

/// A turn's calls: `turn` itself, each of a list, or the request's commands.
fn calls(turn: &Value, message: &str) -> VecDeque<Value> {
    match turn {
        Value::Array(each) => each.iter().flat_map(|t| calls(t, message)).collect(),
        Value::String(follow) if follow == FOLLOW => checkout_commands(message)
            .into_iter()
            .enumerate()
            .map(|(i, command)| tool_use(&format!("c{i}"), "bash", json!({ "command": command })))
            .collect(),
        call => VecDeque::from([call.clone()]),
    }
}

/// The git commands for the checkout a message names in backticks, but the abort.
fn checkout_commands(message: &str) -> Vec<String> {
    let quoted = message.split('`').skip(1).step_by(2);
    quoted
        .filter(|c| c.starts_with("git -C ") && !c.ends_with("merge --abort"))
        .map(str::to_owned)
        .collect()
}

/// All the text of a message, whether a string or blocks.
fn text_of(message: &Value) -> String {
    match &message["content"] {
        Value::String(text) => text.clone(),
        Value::Array(blocks) => blocks
            .iter()
            .filter_map(|b| b["text"].as_str())
            .collect::<Vec<_>>()
            .join("\n"),
        _ => String::new(),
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

/// A turn that makes no calls.
fn nothing() -> Value {
    json!([])
}

/// The agent's resolving of conflicts in README.md with `main`, in its worktree.
const RESOLVE: &str =
    "git merge main; printf 'both\\n' > README.md && git add -A && git commit -qm 'Merge main'";

/// From the worktree: its branch, the checkout it was made from, and the
/// merge into it the way the request words it.
const MERGE: &str = "b=$(git branch --show-current); c=$(git rev-parse --git-common-dir)/..; \
                     git -C \"$c\" merge --no-ff -m \"Merge $b\" \"$b\"";

/// [`MERGE`], aborted when it conflicts.
const MERGE_OR_ABORT: &str = "b=$(git branch --show-current); c=$(git rev-parse --git-common-dir)/..; \
     git -C \"$c\" merge --no-ff -m \"Merge $b\" \"$b\" || git -C \"$c\" merge --abort";

/// [`MERGE`], only when the checkout has no uncommitted changes of the user's.
const CHECKED_MERGE: &str = "b=$(git branch --show-current); c=$(git rev-parse --git-common-dir)/..; \
     test -z \"$(git -C \"$c\" status --porcelain --untracked-files=no)\" && \
     git -C \"$c\" merge --no-ff -m \"Merge $b\" \"$b\"";

/// What `Setup::with` runs threads on.
struct Script {
    settings: Value,
    turns: Vec<Value>,
    reply: &'static str,
    gated: bool,
    mode: PermissionMode,
}

impl Script {
    fn new(turns: Vec<Value>) -> Self {
        Self {
            settings: json!({}),
            turns,
            reply: READY,
            gated: false,
            mode: PermissionMode::FullAuto,
        }
    }

    fn settings(self, settings: Value) -> Self {
        Self { settings, ..self }
    }

    fn reply(self, reply: &'static str) -> Self {
        Self { reply, ..self }
    }

    fn mode(self, mode: PermissionMode) -> Self {
        Self { mode, ..self }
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
    mode: PermissionMode,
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
        turns: Mutex::new(script.turns.iter().cloned().collect()),
        current: Mutex::default(),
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
            mode: script.mode,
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
            mode: self.mode,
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

    fn agent(&self, thread: &str) -> Arc<Agent> {
        self.engine.inner.agent(thread).unwrap()
    }

    /// `git -C <checkout> <args>`, as the merge request words it.
    fn in_checkout(&self, args: &str) -> String {
        format!("git -C {} {args}", self.project.path)
    }

    /// The merge into the checkout the request asks `thread`'s agent for.
    fn merge_command(&self, thread: &str) -> String {
        let branch = self.agent(thread).info.branch.clone().unwrap();
        self.in_checkout(&format!("merge --no-ff -m \"Merge {branch}\" {branch}"))
    }

    fn asked_permission(&self, thread: &str) -> bool {
        let events = self.recorder.events();
        events.iter().any(|e| {
            e.agent_id == thread && matches!(e.event, AgentEvent::PermissionRequested { .. })
        })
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
async fn merge_asks_the_agent_to_merge_and_muon_records_it_once() {
    let s = Setup::new(vec![
        write("README.md", "thread\n"),
        json!([bash(RESOLVE), FOLLOW]),
    ])
    .await;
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

    // Merge asks the agent, as a message from the user naming the branch and the checkout.
    let outcome = s.engine.merge(&thread).await.unwrap();
    assert_eq!(outcome, MergeOutcome::Asked);
    assert_eq!(s.requested(&thread, 1).await, [None]);
    let head = merged(s.request_end(&thread, 1).await);
    let asked = &s.messages(&thread)[1];
    assert!(
        asked.starts_with("Merge this branch into `main` yourself. The user clicked Merge"),
        "{asked}"
    );
    assert!(asked.contains(&s.merge_command(&thread)), "{asked}");

    // The agent resolved the conflict on its branch, then merged that into
    // the checkout, once, with the user's hooks; Muon recorded it.
    assert_eq!(output(&s.repo, &["rev-parse", "HEAD"]).await, head);
    assert_eq!(output(&s.repo, &["show", "HEAD:README.md"]).await, "both");
    let branch = s.agent(&thread).info.branch.clone().unwrap();
    let subject = output(&s.repo, &["log", "-1", "--format=%s"]).await;
    assert_eq!(subject, format!("Merge {branch}"), "the way Muon merges");
    assert_eq!(s.merges_into_checkout(), 1);
    let (_, status, merging) = checkout(&s.repo).await;
    assert!(status.is_empty() && !merging, "{status}");
    assert!(s.notices(&thread).contains(&"Merged into main".to_owned()));
    s.merge_state(&thread, |m| m.ahead == 0 && m.behind == 0)
        .await;
    settle().await;
    assert_eq!(request_ends(&s.recorder.events(), &thread).len(), 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_merge_into_the_checkout_that_conflicts_is_aborted_and_can_be_asked_again() {
    let s = Setup::with(
        Script::new(vec![
            write("README.md", "thread\n"),
            bash(MERGE_OR_ABORT),
            json!([bash(RESOLVE), FOLLOW]),
        ])
        .reply("Not ready: merging into main conflicts in README.md"),
    )
    .await;
    let thread = s.thread().await;
    s.merge_state(&thread, |m| m.ahead == 1).await;
    s.commit_on_main("README.md", "main\n").await;
    let before = checkout(&s.repo).await;

    s.engine.merge(&thread).await.unwrap();
    let end = s.request_end(&thread, 1).await;
    let not_ready = MergeRequestEnd::Left {
        not_ready: Some("merging into main conflicts in README.md".into()),
        error: None,
    };
    assert_eq!(end, not_ready);
    assert_eq!(
        checkout(&s.repo).await,
        before,
        "aborted: not left half-merged"
    );
    assert_eq!(s.merges_into_checkout(), 0);
    let state = s.merge_state(&thread, |m| m.behind == 1).await;
    assert_eq!(state.conflicts, Some(1), "what the bar shows");

    // Ask again: it resolves on its branch and merges. A merged branch is
    // merged, whatever the reply says.
    s.engine.merge(&thread).await.unwrap();
    merged(s.request_end(&thread, 2).await);
    assert_eq!(output(&s.repo, &["show", "HEAD:README.md"]).await, "both");
}

#[tokio::test(flavor = "multi_thread")]
async fn the_agent_leaves_the_users_uncommitted_changes_alone() {
    let s = Setup::with(
        Script::new(vec![write("feature.txt", "new\n"), bash(CHECKED_MERGE)])
            .reply("Not ready: your checkout has uncommitted changes to README.md"),
    )
    .await;
    let thread = s.thread().await;
    s.merge_state(&thread, |m| m.ahead == 1).await;
    // The user is in the middle of something in their checkout.
    std::fs::write(s.repo.join("README.md"), "mine, not saved\n").unwrap();
    let before = checkout(&s.repo).await;

    s.engine.merge(&thread).await.unwrap();
    let end = s.request_end(&thread, 1).await;
    let refused = MergeRequestEnd::Left {
        not_ready: Some("your checkout has uncommitted changes to README.md".into()),
        error: None,
    };
    assert_eq!(end, refused);
    assert_eq!(checkout(&s.repo).await, before);
    let theirs = std::fs::read_to_string(s.repo.join("README.md")).unwrap();
    assert_eq!(theirs, "mine, not saved\n");
    assert_eq!(s.merges_into_checkout(), 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_turn_that_doesnt_merge_says_so() {
    let s = Setup::new(vec![write("feature.txt", "new\n"), nothing()]).await;
    let thread = s.thread().await;
    s.merge_state(&thread, |m| m.ahead == 1).await;
    let before = checkout(&s.repo).await;
    s.engine.merge(&thread).await.unwrap();
    let not_merged = MergeRequestEnd::Left {
        not_ready: None,
        error: Some("The agent didn't merge it into main".into()),
    };
    assert_eq!(s.request_end(&thread, 1).await, not_merged);
    assert_eq!(checkout(&s.repo).await, before);
    assert!(s.notices(&thread).iter().all(|n| !n.starts_with("Merged")));
}

#[tokio::test(flavor = "multi_thread")]
async fn uncommitted_work_is_committed_by_the_agent_then_merged() {
    let s = Setup::with(
        Script::new(vec![
            write("feature.txt", "new\n"),
            json!([
                bash("git add -A && git commit -qm 'Add the feature'"),
                bash(MERGE)
            ]),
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
async fn uncommitted_changes_left_at_the_end_keep_it_unmerged() {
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
async fn the_checkout_commands_run_without_asking_only_for_the_merge() {
    let s = Setup::with(
        Script::new(vec![write("feature.txt", "new\n"), FOLLOW.into()])
            .mode(PermissionMode::AutoEdit),
    )
    .await;
    let thread = s.thread().await;
    s.merge_state(&thread, |m| m.ahead == 1).await;
    s.idle(&thread, 1).await;
    let agent = s.agent(&thread);
    let merge = s.merge_command(&thread);
    assert!(!s.engine.inner.merge_allows(&agent, &merge), "not asked to");

    // In "Ask before commands", each git command the request names for the
    // checkout runs as written, without a prompt.
    s.engine.merge(&thread).await.unwrap();
    let head = merged(s.request_end(&thread, 1).await);
    assert_eq!(output(&s.repo, &["rev-parse", "HEAD"]).await, head);
    assert!(!s.asked_permission(&thread));

    // Only those, and only while the merge is pending.
    assert!(!s.engine.inner.merge_allows(&agent, &merge));
}

#[tokio::test(flavor = "multi_thread")]
async fn the_grant_covers_the_named_commands_of_a_started_request_only() {
    let s = Setup::with(Script::new(vec![write("feature.txt", "new\n")]).gated()).await;
    let thread = s.thread().await;
    s.release(2);
    s.merge_state(&thread, |m| m.ahead == 1).await;
    s.idle(&thread, 1).await;
    let agent = s.agent(&thread);
    let merge = s.merge_command(&thread);

    // Waiting behind another turn, the request grants nothing yet.
    s.send(&thread, "One more thing", MessageMode::Queue);
    s.engine.merge(&thread).await.unwrap();
    assert!(!s.engine.inner.merge_allows(&agent, &merge));
    s.release(1);
    s.recorder
        .wait_until("the request's turn", |events| {
            let delivered = events.iter().filter(|e| {
                e.agent_id == thread && matches!(e.event, AgentEvent::MessageDelivered { .. })
            });
            (delivered.count() == 1).then_some(())
        })
        .await;
    for command in [
        merge.clone(),
        s.in_checkout("branch --show-current"),
        s.in_checkout("status --porcelain --untracked-files=no"),
        s.in_checkout("merge --abort"),
        s.in_checkout("rev-parse HEAD"),
    ] {
        assert!(s.engine.inner.merge_allows(&agent, &command), "{command}");
    }
    for command in [
        s.in_checkout("merge --no-ff main"),
        s.in_checkout("reset --hard"),
        s.in_checkout("push --force"),
        format!("{merge} && rm -rf ~"),
        format!("{merge} --force"),
    ] {
        assert!(!s.engine.inner.merge_allows(&agent, &command), "{command}");
    }
    s.engine.cancel_merge(&thread).unwrap();
    assert!(!s.engine.inner.merge_allows(&agent, &merge));
}

#[tokio::test(flavor = "multi_thread")]
async fn cancelling_or_a_message_drops_the_pending_merge() {
    let s = Setup::with(Script::new(vec![write("feature.txt", "new\n")]).gated()).await;
    let thread = s.thread().await;
    s.release(2);
    s.merge_state(&thread, |m| m.ahead == 1).await;
    s.idle(&thread, 1).await;
    let before = checkout(&s.repo).await;
    let cancelled = MergeRequestEnd::Dropped {
        reason: MergeDropped::Cancelled,
    };

    // Cancel while the agent works on it stops that turn: its job was the merge.
    s.engine.merge(&thread).await.unwrap();
    // A second click while it's pending changes nothing.
    assert_eq!(s.engine.merge(&thread).await.unwrap(), MergeOutcome::Asked);
    s.requested(&thread, 1).await;
    s.engine.cancel_merge(&thread).unwrap();
    assert_eq!(s.request_end(&thread, 1).await, cancelled);
    stopped(&s, &thread, 1).await;

    // The user writes before the request's turn ends.
    s.engine.merge(&thread).await.unwrap();
    s.send(&thread, "Also rename the file", MessageMode::Queue);
    let overtaken = MergeRequestEnd::Dropped {
        reason: MergeDropped::NewMessage,
    };
    assert_eq!(s.request_end(&thread, 2).await, overtaken);
    s.release(2);
    s.idle(&thread, 3).await;

    // Waiting behind another turn, Cancel withdraws the request itself and
    // leaves that turn running. The turn before it is held at its first
    // step, so the request is certainly still queued when Cancel lands.
    s.send(&thread, "One more thing", MessageMode::Queue);
    s.engine.merge(&thread).await.unwrap();
    let queued = s
        .recorder
        .wait_until("the request queued", |events| {
            events.iter().rev().find_map(|e| match &e.event {
                AgentEvent::MessageQueued {
                    message_id, text, ..
                } if e.agent_id == thread && text.starts_with("Merge this branch") => {
                    Some(message_id.clone())
                }
                _ => None,
            })
        })
        .await;
    s.engine.cancel_merge(&thread).unwrap();
    assert_eq!(s.request_end(&thread, 3).await, cancelled);
    s.recorder
        .wait_for("the request withdrawn", |e| {
            e.agent_id == thread
                && matches!(&e.event, AgentEvent::MessageCancelled { message_id } if *message_id == queued)
        })
        .await;
    s.release(1);
    s.idle(&thread, 4).await;
    settle().await;
    let messages = s.messages(&thread);
    assert_eq!(
        messages.len(),
        5,
        "the last request never ran: {messages:?}"
    );

    assert_eq!(request_ends(&s.recorder.events(), &thread).len(), 3);
    assert_eq!(s.requests(&thread).len(), 3, "one per click but the repeat");
    assert_eq!(checkout(&s.repo).await, before);
    assert_eq!(s.merges_into_checkout(), 0);
}

/// Until `thread` has been stopped `n` times.
async fn stopped(s: &Setup, thread: &str, n: usize) {
    s.recorder
        .wait_until("the turn stopped", |events| {
            let stops = events.iter().filter(|e| {
                e.agent_id == thread
                    && matches!(
                        e.event,
                        AgentEvent::Status {
                            status: AgentStatus::Cancelled,
                            ..
                        }
                    )
            });
            (stops.count() >= n).then_some(())
        })
        .await;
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

/// Muon closed with `thread`'s merge pending, after its turn ended.
fn pending_at_quit(s: &Setup, thread: &str) {
    let requested = AgentEvent::MergeRequested {
        target: "main".into(),
        by: None,
    };
    s.agent(thread).emit(&s.engine.inner.emitter, requested);
}

#[tokio::test(flavor = "multi_thread")]
async fn after_a_restart_a_merge_the_agent_made_is_recorded_once() {
    let s = Setup::new(vec![write("feature.txt", "new\n")]).await;
    let thread = s.thread().await;
    s.merge_state(&thread, |m| m.ahead == 1).await;
    s.idle(&thread, 1).await;
    pending_at_quit(&s, &thread);
    // The agent had merged into the checkout.
    let branch = s.agent(&thread).info.branch.clone().unwrap();
    let message = format!("Merge {branch}");
    git(
        &s.repo,
        &["merge", "--no-ff", "-q", "-m", &message, &branch],
    )
    .await;
    let head = output(&s.repo, &["rev-parse", "HEAD"]).await;

    let s = s.restart(Script::new(Vec::new()));
    assert_eq!(merged(s.request_end(&thread, 1).await), head);
    s.recorder
        .wait_for("the notice", |e| {
            e.agent_id == thread
                && matches!(&e.event, AgentEvent::Notice { message } if message == "Merged into main")
        })
        .await;

    // Once only: another restart finds nothing pending.
    let s = s.restart(Script::new(Vec::new()));
    settle().await;
    assert!(request_ends(&s.recorder.events(), &thread).is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn after_a_restart_an_unmerged_request_says_so() {
    let s = Setup::new(vec![write("feature.txt", "new\n")]).await;
    let thread = s.thread().await;
    s.merge_state(&thread, |m| m.ahead == 1).await;
    s.idle(&thread, 1).await;
    let before = checkout(&s.repo).await;
    pending_at_quit(&s, &thread);

    let s = s.restart(Script::new(Vec::new()));
    let not_merged = MergeRequestEnd::Left {
        not_ready: None,
        error: Some("The agent didn't merge it into main".into()),
    };
    assert_eq!(s.request_end(&thread, 1).await, not_merged);
    assert_eq!(
        checkout(&s.repo).await,
        before,
        "Muon never merges it itself"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn after_a_restart_a_merge_whose_turn_was_cut_off_is_dropped() {
    let s = Setup::with(Script::new(vec![write("feature.txt", "new\n")]).gated()).await;
    let thread = s.thread().await;
    s.release(2);
    s.merge_state(&thread, |m| m.ahead == 1).await;
    s.idle(&thread, 1).await;
    let before = checkout(&s.repo).await;
    // Muon quits while the agent works on the merge.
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
    let s = Setup::new(vec![write("feature.txt", "new\n"), bash(MERGE)]).await;
    let thread = s.thread().await;
    let state = s.merge_state(&thread, |m| m.ahead == 1).await;
    let agent = s.agent(&thread);
    let branch = agent.info.branch.clone().unwrap();

    // Automatic cleanup moves it to Done and removes its (clean) worktree folder.
    assert_eq!(s.engine.inner.archive_idle(Duration::ZERO).await, 1);
    assert!(!agent.cwd().exists());
    assert_eq!(output(&s.repo, &["rev-parse", &branch]).await, state.head);
    let still = s.engine.inner.check_merge(&agent).await.unwrap();
    assert_eq!((still.ahead, still.uncommitted), (1, false));

    // Merge reopens it for the agent, which merges it.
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
    let s = Setup::with(
        Script::new(vec![
            write("feature.txt", "new\n"),
            FOLLOW.into(),
            FOLLOW.into(),
        ])
        .gated(),
    )
    .await;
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
    // before the agent starts: its git commands in the checkout ask again.
    merge_as(APPROVER).await.unwrap();
    assert_eq!(s.requested(&thread, 1).await, [Some(APPROVER.to_owned())]);
    let demoted = RosterChange::RoleChanged {
        member: APPROVER.into(),
        role: Role::Collaborator,
    };
    s.engine.update_roster(project, demoted).unwrap();
    s.release(1);
    s.recorder
        .wait_for("a prompt", |e| {
            e.agent_id == thread && matches!(e.event, AgentEvent::PermissionRequested { .. })
        })
        .await;
    as_actor(Some(OWNER.into()), async { s.engine.cancel_merge(&thread) })
        .await
        .unwrap();
    s.request_end(&thread, 1).await;
    assert_eq!(checkout(&s.repo).await, before);

    // The owner is an approver and up: their agent merges, in the floor's
    // "Ask before commands" mode, without a prompt for the checkout.
    merge_as(OWNER).await.unwrap();
    s.release(5);
    merged(s.request_end(&thread, 2).await);
    assert_eq!(output(&s.repo, &["show", "HEAD:feature.txt"]).await, "new");
    assert_eq!(s.merges_into_checkout(), 1);
    let prompts = s.recorder.events().into_iter().filter(|e| {
        e.agent_id == thread && matches!(e.event, AgentEvent::PermissionRequested { .. })
    });
    assert_eq!(prompts.count(), 1, "only the demoted approver's");
}
