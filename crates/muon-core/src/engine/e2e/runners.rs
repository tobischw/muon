//! Threads on runners (docs/remote-runners.md): a runner served over HTTP on
//! localhost with a scripted model, and a desktop hub that mirrors it.

use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use serde_json::{Value, json};
use tokio::sync::Notify;
use tokio_util::sync::CancellationToken;

use super::{Recorder, bundled_extensions, git, reply, tool_use, use_model};
use crate::protocol::{
    AgentEvent, AgentOptions, AgentStatus, Effort, Envelope, PermissionDecision, PermissionMode,
    Project, RunnerState, ScheduleCondition, ScheduleRequest, now_ms,
};
use crate::provider::{
    ModelRequest, ModelResponse, Provider, ProviderError, StopReason, StreamEvent,
};
use crate::runners::transport::{LinkError, Transport};
use crate::runners::{Command, Host, Http, Hub};

const PATIENCE: Duration = Duration::from_secs(30);

/// Writes `notes.txt`, then says it's done.
struct WritesNotes;

/// Runs a command, then waits to be released (or stopped) before finishing.
struct Held {
    release: Arc<Notify>,
}

/// Runs a command that needs approval outside FullAuto, then finishes.
struct Deploys;

fn assistant_turns(request: &ModelRequest) -> usize {
    request
        .messages
        .iter()
        .filter(|m| m["role"] == "assistant")
        .count()
}

fn done(text: &str) -> ModelResponse {
    reply(
        vec![json!({ "type": "text", "text": text })],
        StopReason::EndTurn,
    )
}

#[async_trait]
impl Provider for WritesNotes {
    async fn stream(
        &self,
        request: &ModelRequest,
        _: &mut (dyn FnMut(StreamEvent) + Send),
        _: &CancellationToken,
    ) -> Result<ModelResponse, ProviderError> {
        Ok(match assistant_turns(request) {
            0 => reply(
                vec![tool_use(
                    "w1",
                    "write_file",
                    json!({ "path": "notes.txt", "content": "remote notes\n" }),
                )],
                StopReason::ToolUse,
            ),
            _ => done("Wrote the notes."),
        })
    }
}

#[async_trait]
impl Provider for Held {
    async fn stream(
        &self,
        request: &ModelRequest,
        _: &mut (dyn FnMut(StreamEvent) + Send),
        cancel: &CancellationToken,
    ) -> Result<ModelResponse, ProviderError> {
        if assistant_turns(request) == 0 {
            let call = tool_use("b1", "bash", json!({ "command": "echo started" }));
            return Ok(reply(vec![call], StopReason::ToolUse));
        }
        tokio::select! {
            () = cancel.cancelled() => Err(ProviderError::Cancelled),
            () = self.release.notified() => Ok(done("Finished.")),
        }
    }
}

#[async_trait]
impl Provider for Deploys {
    async fn stream(
        &self,
        request: &ModelRequest,
        _: &mut (dyn FnMut(StreamEvent) + Send),
        _: &CancellationToken,
    ) -> Result<ModelResponse, ProviderError> {
        Ok(match assistant_turns(request) {
            0 => reply(
                vec![tool_use(
                    "b1",
                    "bash",
                    json!({ "command": "touch deployed.txt" }),
                )],
                StopReason::ToolUse,
            ),
            _ => done("Deployed."),
        })
    }
}

struct Setup {
    repo: tempfile::TempDir,
    desktop_home: tempfile::TempDir,
    _runner_home: tempfile::TempDir,
    host: Arc<Host>,
    url: String,
    client_id: String,
    hub: Hub,
    recorder: Arc<Recorder>,
    project: Project,
    runner: String,
}

const QUIET: &str = r#"{ "context.projectContext": false }"#;

/// A user's repository (`main`, plus a `feature` branch of their own), a
/// runner on a random localhost port answering with `model`, and a desktop
/// paired with it.
async fn setup(model: Arc<dyn Provider>) -> Setup {
    let repo = tempfile::tempdir().unwrap();
    git(repo.path(), &["init", "-q", "-b", "main"]).await;
    git(repo.path(), &["config", "user.email", "t@example.com"]).await;
    git(repo.path(), &["config", "user.name", "t"]).await;
    std::fs::write(repo.path().join("README.md"), "hello\n").unwrap();
    git(repo.path(), &["add", "-A"]).await;
    git(repo.path(), &["commit", "-qm", "init"]).await;
    git(repo.path(), &["branch", "feature"]).await;

    let runner_home = tempfile::tempdir().unwrap();
    std::fs::write(runner_home.path().join("settings.json"), QUIET).unwrap();
    let host = Host::open(runner_home.path().to_path_buf(), bundled_extensions()).unwrap();
    use_model(host.engine(), model);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(host.clone().serve(listener));
    let (client, token) = host.clients().pair("Test desktop").unwrap();

    let desktop_home = tempfile::tempdir().unwrap();
    std::fs::write(desktop_home.path().join("settings.json"), QUIET).unwrap();
    let recorder = Arc::new(Recorder::default());
    let hub = Hub::open(
        desktop_home.path().to_path_buf(),
        bundled_extensions(),
        recorder.clone(),
    )
    .unwrap();
    let project = hub
        .local()
        .add_project(repo.path().to_str().unwrap())
        .await
        .unwrap();
    // The runner's copy commits checkpoints, so it needs an identity.
    let copy = runner_home.path().join("repos").join(&project.id);
    std::fs::create_dir_all(&copy).unwrap();
    git(&copy, &["init", "-q"]).await;
    git(&copy, &["config", "user.email", "runner@example.com"]).await;
    git(&copy, &["config", "user.name", "runner"]).await;

    let runner = hub.add_runner("Build box", &url, &token).await.unwrap().id;
    wait_until("the runner to connect", || {
        hub.runner_status(&runner).unwrap().state == RunnerState::Connected
    })
    .await;
    Setup {
        repo,
        desktop_home,
        _runner_home: runner_home,
        host,
        url,
        client_id: client.id,
        hub,
        recorder,
        project,
        runner,
    }
}

async fn wait_until(what: &str, mut done: impl FnMut() -> bool) {
    let deadline = tokio::time::Instant::now() + PATIENCE;
    while !done() {
        assert!(
            tokio::time::Instant::now() < deadline,
            "timed out waiting for {what}"
        );
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

fn options(mode: PermissionMode) -> AgentOptions {
    AgentOptions {
        model: "test".into(),
        effort: Effort::Low,
        mode,
    }
}

impl Setup {
    async fn start_remote(&self, prompt: &str, mode: PermissionMode) -> String {
        let command = Command::CreateThread {
            project_id: self.project.id.clone(),
            prompt: prompt.into(),
            options: options(mode),
            attachments: Vec::new(),
            share_with: Vec::new(),
            focus_file: None,
            base: None,
        };
        let id = self.hub.call_on(Some(&self.runner), command).await.unwrap();
        id.as_str().unwrap().to_owned()
    }

    async fn wait_for(&self, what: &str, found: impl Fn(&Envelope) -> bool) -> Envelope {
        wait_for_in(&self.recorder, what, found).await
    }

    async fn wait_idle(&self, thread: &str) {
        self.wait_for("the thread to be idle", |e| {
            is_status(e, thread, AgentStatus::Idle)
        })
        .await;
    }

    /// The thread as the runner has it and as the desktop shows it agree.
    async fn wait_in_step(&self, hub: &Hub, thread: &str) {
        let runner = self.host.engine().clone();
        wait_until("the desktop to match the runner", || {
            transcript(&runner.snapshot(), thread) == transcript(&hub.snapshot().events, thread)
        })
        .await;
    }

    async fn git_out(&self, args: &[&str]) -> String {
        git_output(self.repo.path(), args).await
    }
}

async fn wait_for_in(
    recorder: &Recorder,
    what: &str,
    found: impl Fn(&Envelope) -> bool,
) -> Envelope {
    let deadline = tokio::time::Instant::now() + PATIENCE;
    loop {
        if let Some(e) = recorder.events().into_iter().find(|e| found(e)) {
            return e;
        }
        assert!(
            tokio::time::Instant::now() < deadline,
            "timed out waiting for {what}"
        );
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

fn is_status(e: &Envelope, agent: &str, status: AgentStatus) -> bool {
    e.agent_id == agent && matches!(&e.event, AgentEvent::Status { status: s, .. } if *s == status)
}

/// A thread's events as (agent, event), without seqs, and without the
/// runner the hub adds to `spawned`.
fn transcript(events: &[Envelope], thread: &str) -> Vec<(String, Value)> {
    let mut agents = std::collections::HashSet::new();
    events
        .iter()
        .filter(|e| {
            if let AgentEvent::Spawned { agent } = &e.event
                && agent.root_id == thread
            {
                agents.insert(agent.id.clone());
            }
            agents.contains(&e.agent_id)
        })
        .map(|e| {
            let mut event = serde_json::to_value(&e.event).unwrap();
            if let Some(agent) = event.get_mut("agent").and_then(Value::as_object_mut) {
                agent.remove("runner");
            }
            (e.agent_id.clone(), event)
        })
        .collect()
}

async fn git_output(dir: &Path, args: &[&str]) -> String {
    let out = tokio::process::Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(args)
        .output()
        .await
        .unwrap();
    String::from_utf8_lossy(&out.stdout).trim().to_owned()
}

#[tokio::test(flavor = "multi_thread")]
async fn a_remote_thread_shows_up_with_local_seqs_and_replays_the_same() {
    let setup = setup(Arc::new(WritesNotes)).await;
    let thread = setup
        .start_remote("Write notes", PermissionMode::FullAuto)
        .await;
    setup.wait_idle(&thread).await;

    let spawned = setup
        .wait_for("spawned", |e| {
            e.agent_id == thread && matches!(e.event, AgentEvent::Spawned { .. })
        })
        .await;
    let AgentEvent::Spawned { agent } = spawned.event else {
        unreachable!()
    };
    assert_eq!(agent.runner.as_deref(), Some(setup.runner.as_str()));
    // Nothing of it runs here.
    assert!(setup.hub.local().hosted_threads().is_empty());

    setup.wait_in_step(&setup.hub, &thread).await;
    let seqs: Vec<u64> = setup.recorder.events().iter().map(|e| e.seq).collect();
    assert!(seqs.windows(2).all(|w| w[0] < w[1]), "local seqs only grow");

    // After a restart the mirror rebuilds the same transcript, offline or not.
    let before = transcript(&setup.hub.snapshot().events, &thread);
    setup.hub.shutdown();
    let reopened = Hub::open(
        setup.desktop_home.path().to_path_buf(),
        bundled_extensions(),
        Arc::new(Recorder::default()),
    )
    .unwrap();
    assert_eq!(transcript(&reopened.snapshot().events, &thread), before);
    reopened.shutdown();
}

#[tokio::test(flavor = "multi_thread")]
async fn a_dropped_connection_resumes_without_gaps_or_repeats() {
    let release = Arc::new(Notify::new());
    let setup = setup(Arc::new(Held {
        release: release.clone(),
    }))
    .await;
    let thread = setup.start_remote("Run it", PermissionMode::FullAuto).await;
    setup
        .wait_for("the command to finish", |e| {
            e.agent_id == thread && matches!(e.event, AgentEvent::ToolFinished { .. })
        })
        .await;

    setup.host.disconnect(None);
    wait_until("the hub to notice", || {
        setup.hub.runner_status(&setup.runner).unwrap().state != RunnerState::Connected
    })
    .await;
    // The runner works on while the desktop is away.
    release.notify_one();
    setup.wait_idle(&thread).await;
    setup.wait_in_step(&setup.hub, &thread).await;
    assert_eq!(
        setup.hub.runner_status(&setup.runner).unwrap().state,
        RunnerState::Connected
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_closed_desktop_catches_up_on_launch() {
    let release = Arc::new(Notify::new());
    let setup = setup(Arc::new(Held {
        release: release.clone(),
    }))
    .await;
    let thread = setup.start_remote("Run it", PermissionMode::FullAuto).await;
    setup
        .wait_for("the command to finish", |e| {
            e.agent_id == thread && matches!(e.event, AgentEvent::ToolFinished { .. })
        })
        .await;
    setup.hub.shutdown();

    release.notify_one();
    let runner = setup.host.engine().clone();
    wait_until("the runner to finish", || {
        runner
            .snapshot()
            .iter()
            .any(|e| is_status(e, &thread, AgentStatus::Idle))
    })
    .await;

    let recorder = Arc::new(Recorder::default());
    let reopened = Hub::open(
        setup.desktop_home.path().to_path_buf(),
        bundled_extensions(),
        recorder.clone(),
    )
    .unwrap();
    wait_for_in(&recorder, "the finished turn", |e| {
        is_status(e, &thread, AgentStatus::Idle)
    })
    .await;
    setup.wait_in_step(&reopened, &thread).await;
    reopened.shutdown();
}

#[tokio::test(flavor = "multi_thread")]
async fn a_permission_answered_on_the_desktop_unblocks_the_runner() {
    let setup = setup(Arc::new(Deploys)).await;
    let thread = setup.start_remote("Deploy", PermissionMode::AutoEdit).await;
    let asked = setup
        .wait_for("the permission request", |e| {
            matches!(e.event, AgentEvent::PermissionRequested { .. })
        })
        .await;
    let AgentEvent::PermissionRequested { request } = asked.event else {
        unreachable!()
    };
    let answer = |decision| Command::ResolvePermission {
        request_id: request.id.clone(),
        decision,
    };
    setup
        .hub
        .call(answer(PermissionDecision::AllowOnce))
        .await
        .unwrap();
    setup.wait_idle(&thread).await;
    // A second answer, as from another client, finds it already settled.
    let late = setup.hub.call(answer(PermissionDecision::Deny)).await;
    assert!(late.unwrap_err().to_string().contains("no longer pending"));
    let resolved = setup
        .wait_for("the resolution", |e| {
            matches!(e.event, AgentEvent::PermissionResolved { .. })
        })
        .await;
    assert!(matches!(
        resolved.event,
        AgentEvent::PermissionResolved {
            decision: PermissionDecision::AllowOnce,
            ..
        }
    ));
}

#[tokio::test(flavor = "multi_thread")]
async fn stopping_a_remote_thread_stops_it_on_the_runner() {
    let setup = setup(Arc::new(Held {
        release: Arc::new(Notify::new()),
    }))
    .await;
    let thread = setup.start_remote("Run it", PermissionMode::FullAuto).await;
    setup
        .wait_for("the command to finish", |e| {
            e.agent_id == thread && matches!(e.event, AgentEvent::ToolFinished { .. })
        })
        .await;
    setup
        .hub
        .call(Command::Cancel {
            agent_id: thread.clone(),
        })
        .await
        .unwrap();
    setup
        .wait_for("the thread to stop", |e| {
            is_status(e, &thread, AgentStatus::Cancelled)
        })
        .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_remote_threads_code_comes_home_under_muon_refs_only() {
    let setup = setup(Arc::new(WritesNotes)).await;
    let main = setup.git_out(&["rev-parse", "main"]).await;
    let feature = setup.git_out(&["rev-parse", "feature"]).await;
    let thread = setup
        .start_remote("Write notes", PermissionMode::FullAuto)
        .await;
    setup.wait_idle(&thread).await;

    let checkpoint = format!("refs/muon/{thread}/1");
    let repo = setup.repo.path().to_path_buf();
    let mut synced = false;
    for _ in 0..1500 {
        if !git_output(&repo, &["for-each-ref", &checkpoint])
            .await
            .is_empty()
        {
            synced = true;
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert!(synced, "the checkpoint came home");
    let notes = setup
        .git_out(&["show", &format!("{checkpoint}:notes.txt")])
        .await;
    assert_eq!(notes, "remote notes");

    let branch = setup
        .hub
        .snapshot()
        .events
        .iter()
        .find_map(|e| match &e.event {
            AgentEvent::Spawned { agent } if agent.id == thread => agent.branch.clone(),
            _ => None,
        })
        .unwrap();
    let local_tip = setup
        .git_out(&["rev-parse", &format!("refs/heads/{branch}")])
        .await;
    assert!(!local_tip.is_empty(), "the branch came home");

    // The user's branches and checkout are as they were.
    assert_eq!(setup.git_out(&["rev-parse", "main"]).await, main);
    assert_eq!(setup.git_out(&["rev-parse", "feature"]).await, feature);
    assert_eq!(
        setup.git_out(&["symbolic-ref", "HEAD"]).await,
        "refs/heads/main"
    );
    assert!(!setup.repo.path().join("notes.txt").exists());
    let refs = setup
        .git_out(&["for-each-ref", "--format=%(refname)"])
        .await;
    for name in refs.lines() {
        let ours = name.starts_with("refs/muon/") || name.starts_with("refs/heads/muon/");
        assert!(
            ours || name == "refs/heads/main" || name == "refs/heads/feature",
            "{name}"
        );
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_wrong_or_revoked_token_is_refused() {
    let setup = setup(Arc::new(WritesNotes)).await;
    let refused = setup
        .hub
        .add_runner("Imposter", &setup.url, "not-the-token")
        .await;
    assert!(refused.unwrap_err().to_string().contains("refused"));
    let probe = Http::new(&setup.url, "not-the-token")
        .unwrap()
        .hello()
        .await;
    assert!(matches!(
        probe.unwrap_err().downcast_ref(),
        Some(LinkError::Refused)
    ));

    setup.host.clients().revoke(&setup.client_id).unwrap();
    setup.host.disconnect(Some(&setup.client_id));
    wait_until("the hub to be refused", || {
        setup.hub.runner_status(&setup.runner).unwrap().state == RunnerState::AuthFailed
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn deleting_a_remote_thread_deletes_it_there_and_here() {
    let setup = setup(Arc::new(WritesNotes)).await;
    let thread = setup
        .start_remote("Write notes", PermissionMode::FullAuto)
        .await;
    setup.wait_idle(&thread).await;
    let checkpoint = format!("refs/muon/{thread}/");
    let repo = setup.repo.path().to_path_buf();
    wait_until_async(|| {
        let (repo, checkpoint) = (repo.clone(), checkpoint.clone());
        async move {
            !git_output(&repo, &["for-each-ref", &checkpoint])
                .await
                .is_empty()
        }
    })
    .await;

    setup
        .hub
        .call(Command::Delete {
            agent_id: thread.clone(),
        })
        .await
        .unwrap();
    let deleted = setup
        .wait_for("the deletion", |e| {
            e.agent_id == thread && matches!(e.event, AgentEvent::Deleted)
        })
        .await;
    // The runner says who deleted it: this desktop's client.
    assert_eq!(deleted.by.as_deref(), Some(setup.client_id.as_str()));
    assert!(setup.host.engine().hosted_threads().is_empty());
    assert!(
        setup
            .hub
            .snapshot()
            .events
            .iter()
            .all(|e| e.agent_id != thread)
    );
    let mirrored = setup
        .desktop_home
        .path()
        .join("runners")
        .join(&setup.runner)
        .join("threads")
        .join(&thread);
    assert!(!mirrored.exists());
    wait_until_async(|| {
        let (repo, checkpoint) = (repo.clone(), checkpoint.clone());
        async move {
            git_output(&repo, &["for-each-ref", &checkpoint])
                .await
                .is_empty()
        }
    })
    .await;
}

async fn wait_until_async<F, Fut>(mut done: F)
where
    F: FnMut() -> Fut,
    Fut: std::future::Future<Output = bool>,
{
    let deadline = tokio::time::Instant::now() + PATIENCE;
    while !done().await {
        assert!(tokio::time::Instant::now() < deadline, "timed out");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_scheduled_thread_on_a_runner_fires_there() {
    let setup = setup(Arc::new(WritesNotes)).await;
    let request = ScheduleRequest {
        prompt: "Write notes".into(),
        trigger: vec![ScheduleCondition::At {
            time: now_ms() + 300,
        }],
        title: Some("Later".into()),
        options: options(PermissionMode::FullAuto),
    };
    let command = Command::ScheduleThread {
        project_id: setup.project.id.clone(),
        request,
        base: None,
    };
    let thread = setup
        .hub
        .call_on(Some(&setup.runner), command)
        .await
        .unwrap();
    let thread = thread.as_str().unwrap().to_owned();
    setup
        .wait_for("the schedule to fire", |e| {
            e.agent_id == thread && matches!(e.event, AgentEvent::ScheduleFired { .. })
        })
        .await;
    setup.wait_idle(&thread).await;
    assert_eq!(setup.host.engine().hosted_threads().len(), 1);
    assert!(setup.hub.local().hosted_threads().is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn local_threads_take_the_same_path_through_the_hub() {
    let setup = setup(Arc::new(WritesNotes)).await;
    use_model(setup.hub.local(), Arc::new(WritesNotes));
    let command = Command::CreateThread {
        project_id: setup.project.id.clone(),
        prompt: "Write notes here".into(),
        options: options(PermissionMode::FullAuto),
        attachments: Vec::new(),
        share_with: Vec::new(),
        focus_file: None,
        base: None,
    };
    // No target: the default, this computer.
    let thread = setup.hub.call(command).await.unwrap();
    let thread = thread.as_str().unwrap().to_owned();
    setup.wait_idle(&thread).await;
    let spawned = setup
        .wait_for("spawned", |e| {
            e.agent_id == thread && matches!(e.event, AgentEvent::Spawned { .. })
        })
        .await;
    let AgentEvent::Spawned { agent } = spawned.event else {
        unreachable!()
    };
    assert_eq!(agent.runner, None);
    assert!(setup.host.engine().hosted_threads().is_empty());
    let changes = setup
        .hub
        .call(Command::Changes {
            agent_id: thread.clone(),
        })
        .await
        .unwrap();
    assert!(changes.to_string().contains("notes.txt"));
}
