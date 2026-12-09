//! Major changes update the project's context document: merges queue one
//! incremental update (several close together make one), running threads
//! hear about it at their next step, and turning it off stops all of it.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use async_trait::async_trait;
use serde_json::{Value, json};
use tokio::sync::Notify;
use tokio_util::sync::CancellationToken;

use super::{Recorder, bundled_extensions, git, is_idle, reply, tool_use, use_model};
use crate::engine::Engine;
use crate::engine::NewThread;
use crate::engine::context_refresh::Timing;
use crate::protocol::{
    AgentEvent, AgentKind, AgentOptions, Effort, Envelope, PermissionMode, Project,
};
use crate::provider::{
    ModelRequest, ModelResponse, Provider, ProviderError, StopReason, StreamEvent,
};

const BUILT: &str = "## What this is\nA demo repo.\n\n## Commands\n- `make test`";
const UPDATED: &str = "## What this is\nA demo repo with a web app.\n\n## Commands\n- `make test`\n- `pnpm dev` in `web/`";
const SUMMARY: &str = "Added a web app in `web/`";

/// Context agents build or update the document; a thread asked to go slow
/// waits at its first step until `gate` opens, then reads a file and ends.
#[derive(Default)]
struct RefreshModel {
    /// Each context agent's first message.
    context_requests: Mutex<Vec<String>>,
    /// The slow thread's requests, to see the notes it got.
    slow_requests: Mutex<Vec<Vec<Value>>>,
    entered: Notify,
    gate: Notify,
}

fn first_text(request: &ModelRequest) -> String {
    let content = &request.messages[0]["content"];
    content
        .as_str()
        .map(str::to_owned)
        .unwrap_or_else(|| content[0]["text"].as_str().unwrap_or_default().to_owned())
}

fn text_reply(text: &str) -> ModelResponse {
    reply(
        vec![json!({"type": "text", "text": text})],
        StopReason::EndTurn,
    )
}

#[async_trait]
impl Provider for RefreshModel {
    async fn stream(
        &self,
        request: &ModelRequest,
        _on_event: &mut (dyn FnMut(StreamEvent) + Send),
        _cancel: &CancellationToken,
    ) -> Result<ModelResponse, ProviderError> {
        let first = first_text(request);
        if request
            .system
            .starts_with("You are Muon's project context agent")
        {
            self.context_requests.lock().unwrap().push(first.clone());
            return Ok(if first.starts_with("Update") {
                text_reply(&format!("{UPDATED}\n\n<changes>\n- {SUMMARY}\n</changes>"))
            } else {
                text_reply(BUILT)
            });
        }
        if !first.contains("slow") {
            return Ok(text_reply("ok"));
        }
        self.slow_requests
            .lock()
            .unwrap()
            .push(request.messages.clone());
        let stepped = request.messages.iter().any(|m| m["role"] == "assistant");
        if stepped {
            return Ok(text_reply("done"));
        }
        self.entered.notify_one();
        self.gate.notified().await;
        Ok(reply(
            vec![tool_use("g1", "glob", json!({"pattern": "*.md"}))],
            StopReason::ToolUse,
        ))
    }
}

struct Setup {
    _repo: tempfile::TempDir,
    home: tempfile::TempDir,
    engine: Engine,
    recorder: Arc<Recorder>,
    model: Arc<RefreshModel>,
    project: Project,
}

impl Setup {
    /// A git project with its document built (from the project's first commit),
    /// running with `settings` and quick debouncing.
    async fn new(settings: Value) -> Self {
        let repo = tempfile::tempdir().unwrap();
        let home = tempfile::tempdir().unwrap();
        git(repo.path(), &["init", "-q", "-b", "main"]).await;
        git(repo.path(), &["config", "user.email", "t@example.com"]).await;
        git(repo.path(), &["config", "user.name", "t"]).await;
        std::fs::write(repo.path().join("README.md"), "hello\n").unwrap();
        git(repo.path(), &["add", "-A"]).await;
        git(repo.path(), &["commit", "-qm", "init"]).await;
        // Added without a build, whatever API key the machine has; built below instead.
        write_settings(home.path(), json!({ "context.buildAutomatically": false }));
        let recorder = Arc::new(Recorder::default());
        let engine = Engine::open(
            home.path().to_path_buf(),
            bundled_extensions(),
            recorder.clone(),
        )
        .unwrap();
        let model = Arc::new(RefreshModel::default());
        use_model(&engine, model.clone());
        engine.inner.context_refresh.set_timing(Timing {
            quiet: Duration::from_millis(400),
            max_wait: Duration::from_secs(3),
        });
        let project = engine
            .add_project(repo.path().to_str().unwrap())
            .await
            .unwrap();
        write_settings(home.path(), settings);

        let builder = engine.rebuild_project_context(&project.id).await.unwrap();
        recorder
            .wait_for("context built", |e| is_idle(e, &builder))
            .await;
        let built = engine.project_context(&project.id).unwrap();
        assert_eq!(built.text, BUILT);
        let head = crate::git::head(repo.path()).await.unwrap();
        assert_eq!(
            built.base_sha.as_deref(),
            Some(head.as_str()),
            "the base is recorded"
        );
        Self {
            _repo: repo,
            home,
            engine,
            recorder,
            model,
            project,
        }
    }

    async fn thread(&self, prompt: &str) -> String {
        let options = AgentOptions {
            model: "test".into(),
            effort: Effort::Low,
            mode: PermissionMode::FullAuto,
        };
        self.engine
            .create_thread(NewThread::new(&self.project.id, prompt, options))
            .await
            .unwrap()
    }

    /// A thread that adds `<folder>/package.json` on its branch, ready to merge.
    async fn thread_with_web_app(&self, folder: &str) -> (String, String) {
        let thread = self.thread(&format!("Add {folder}")).await;
        // The turn's checkpoint is its last git work; committing alongside it would race.
        self.recorder
            .wait_for("turn checkpointed", |e| {
                e.agent_id == thread && matches!(e.event, AgentEvent::Checkpoint { .. })
            })
            .await;
        let (cwd, branch) = self.workspace(&thread);
        std::fs::create_dir_all(cwd.join(folder)).unwrap();
        std::fs::write(cwd.join(folder).join("package.json"), "{}\n").unwrap();
        self.engine.commit(&thread, "Add a web app").await.unwrap();
        (thread, branch)
    }

    /// The thread's agent merges its branch into the project's checkout on
    /// Merge, and Muon records that as the request ends.
    async fn merge(&self, thread: &str) {
        let (_, branch) = self.workspace(thread);
        let repo = Path::new(&self.project.path);
        let message = format!("Merge {branch}");
        git(repo, &["merge", "--no-ff", "-q", "-m", &message, &branch]).await;
        let agent = self.engine.inner.agent(thread).unwrap();
        self.engine.inner.after_thread_merged(&agent, "main").await;
    }

    fn workspace(&self, thread: &str) -> (PathBuf, String) {
        let spawned = self
            .recorder
            .events()
            .into_iter()
            .find_map(|e| match e.event {
                AgentEvent::Spawned { agent } if agent.id == thread => Some(agent),
                _ => None,
            })
            .unwrap();
        (PathBuf::from(spawned.cwd), spawned.branch.unwrap())
    }

    fn updaters(&self) -> Vec<String> {
        context_agents(&self.recorder.events(), true)
    }

    fn context_agents(&self) -> Vec<String> {
        context_agents(&self.recorder.events(), false)
    }
}

fn write_settings(home: &Path, settings: Value) {
    std::fs::write(home.join("settings.json"), settings.to_string()).unwrap();
}

/// Context agents spawned so far; only those updating the document when `updating`.
fn context_agents(events: &[Envelope], updating: bool) -> Vec<String> {
    events
        .iter()
        .filter_map(|e| match &e.event {
            AgentEvent::Spawned { agent }
                if agent.kind == AgentKind::Context && (!updating || agent.updates_context) =>
            {
                Some(agent.id.clone())
            }
            _ => None,
        })
        .collect()
}

#[tokio::test(flavor = "multi_thread")]
async fn a_merge_updates_the_document_from_the_previous_one_and_the_log() {
    let setup = Setup::new(json!({})).await;
    let (thread, branch) = setup.thread_with_web_app("web").await;
    setup.merge(&thread).await;

    let update = setup
        .recorder
        .wait_for(
            "an update",
            |e| matches!(&e.event, AgentEvent::Spawned { agent } if agent.updates_context),
        )
        .await;
    setup
        .recorder
        .wait_for("update done", |e| is_idle(e, &update.agent_id))
        .await;

    let requests = setup.model.context_requests.lock().unwrap().clone();
    assert_eq!(requests.len(), 2, "the build, then one update");
    let request = &requests[1];
    assert!(request.starts_with(&format!(
        "Update the context document for this project after merging `{branch}`."
    )));
    assert!(request.contains(&format!("<previous_context>\n{BUILT}\n</previous_context>")));
    assert!(
        request.contains(&format!("Merge {branch}")),
        "the log: {request}"
    );
    assert!(request.contains("web/package.json"), "the diff: {request}");

    let context = setup.engine.project_context(&setup.project.id).unwrap();
    assert_eq!(context.text, UPDATED);
    assert_eq!(context.reason, Some(format!("merging `{branch}`")));
    assert_eq!(context.agent_id.as_deref(), Some(update.agent_id.as_str()));
    let head = crate::git::head(Path::new(&setup.project.path))
        .await
        .unwrap();
    assert_eq!(context.base_sha, Some(head));

    tokio::time::sleep(Duration::from_millis(600)).await;
    assert_eq!(setup.updaters().len(), 1);
    // The merged thread made the change, so it isn't told about it.
    assert!(!setup.engine.inner.notes.waiting().contains_key(&thread));
}

#[tokio::test(flavor = "multi_thread")]
async fn merges_close_together_make_one_update() {
    let setup = Setup::new(json!({})).await;
    let (first, first_branch) = setup.thread_with_web_app("web").await;
    let (second, second_branch) = setup.thread_with_web_app("docs-site").await;
    // Close together is within the quiet period, which two merges on a busy
    // machine can outlast. A running context agent holds changes back just
    // the same, so one counts as running until both are waiting.
    let (refresh, project) = (&setup.engine.inner.context_refresh, &setup.project.id);
    refresh.build_started(project);
    setup.merge(&first).await;
    setup.merge(&second).await;
    let deadline = tokio::time::Instant::now() + super::PATIENCE;
    while refresh.waiting(project) < 2 {
        assert!(
            tokio::time::Instant::now() < deadline,
            "the merges never queued"
        );
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    setup.engine.inner.context_run_finished(project);

    let update = setup
        .recorder
        .wait_for(
            "an update",
            |e| matches!(&e.event, AgentEvent::Spawned { agent } if agent.updates_context),
        )
        .await;
    setup
        .recorder
        .wait_for("update done", |e| is_idle(e, &update.agent_id))
        .await;
    tokio::time::sleep(Duration::from_millis(800)).await;

    assert_eq!(setup.updaters(), vec![update.agent_id]);
    // Either order: the two merges are checked concurrently.
    let reason = setup
        .engine
        .project_context(&setup.project.id)
        .unwrap()
        .reason
        .unwrap();
    assert!(
        reason == format!("merging `{first_branch}` and `{second_branch}`")
            || reason == format!("merging `{second_branch}` and `{first_branch}`"),
        "{reason}"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_running_thread_hears_about_the_update_at_its_next_step() {
    let setup = Setup::new(json!({})).await;
    let (merged, branch) = setup.thread_with_web_app("web").await;
    let slow = setup.thread("Take it slow").await;
    setup.model.entered.notified().await;

    setup.merge(&merged).await;
    let update = setup
        .recorder
        .wait_for(
            "an update",
            |e| matches!(&e.event, AgentEvent::Spawned { agent } if agent.updates_context),
        )
        .await;
    setup
        .recorder
        .wait_for("update done", |e| is_idle(e, &update.agent_id))
        .await;
    // The note waits for the slow thread's next step, which starts now.
    setup.model.gate.notify_one();
    setup
        .recorder
        .wait_for("slow thread done", |e| is_idle(e, &slow))
        .await;

    let requests = setup.model.slow_requests.lock().unwrap().clone();
    assert_eq!(requests.len(), 2);
    let next_step = serde_json::to_string(&requests[1]).unwrap();
    let expected =
        format!("[Muon] Project context was updated after merging `{branch}`.\\n- {SUMMARY}");
    assert!(next_step.contains(&expected), "{next_step}");
    let first_step = serde_json::to_string(&requests[0]).unwrap();
    assert!(!first_step.contains("[Muon] Project context"));
}

#[tokio::test(flavor = "multi_thread")]
async fn turned_off_nothing_runs_and_no_one_is_told() {
    let setup = Setup::new(json!({ "context.autoRefresh": false })).await;
    let (first, _) = setup.thread_with_web_app("web").await;
    let idle = setup.thread("Something else").await;
    setup
        .recorder
        .wait_for("other thread idle", |e| is_idle(e, &idle))
        .await;
    setup.merge(&first).await;
    tokio::time::sleep(Duration::from_millis(1200)).await;

    assert_eq!(setup.context_agents().len(), 1, "only the build");
    assert_eq!(setup.model.context_requests.lock().unwrap().len(), 1);
    assert_eq!(
        setup
            .engine
            .project_context(&setup.project.id)
            .unwrap()
            .text,
        BUILT
    );
    assert!(setup.engine.inner.notes.waiting().is_empty());

    // Building automatically off turns updates off too.
    write_settings(
        setup.home.path(),
        json!({ "context.buildAutomatically": false, "context.autoRefresh": true }),
    );
    let (second, _) = setup.thread_with_web_app("docs-site").await;
    setup.merge(&second).await;
    tokio::time::sleep(Duration::from_millis(1200)).await;
    assert_eq!(setup.context_agents().len(), 1);
    assert!(setup.engine.inner.notes.waiting().is_empty());
}
