//! End-to-end engine test with a scripted model: a thread delegates to two
//! parallel subagents, edits a file, runs a command that needs approval, and
//! is then forked. Uses a real git repository and worktrees.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use async_trait::async_trait;
use serde_json::{Value, json};
use tokio_util::sync::CancellationToken;

use super::{Engine, NewMessage, NewThread};
use crate::engine::EventSink;
use crate::protocol::{
    AgentEvent, AgentKind, AgentOptions, AgentStatus, Effort, Envelope, Outcome,
    PermissionDecision, PermissionMode, Usage,
};
use crate::provider::{
    ModelRequest, ModelResponse, Provider, ProviderError, StopReason, StreamEvent,
};

mod api_errors;
mod avatars;
mod chamber;
mod chamber_security;
mod command_descriptions;
mod commands;
mod compaction;
mod context_refresh;
mod default_effort;
mod deletion;
mod efficient_reads;
mod extensions;
mod external;
mod file_focus;
mod file_watch;
mod git_panel;
mod hooks;
mod host_controls;
mod hostile_host;
mod hostile_runner;
mod interrupt_now;
mod interruptions;
mod keep_awake;
mod key_commands;
mod layouts;
mod managed;
mod mcp;
mod mcp_add;
mod memory;
mod merging;
mod model_calls;
mod model_profiles;
mod multiplayer;
mod network_retries;
mod next_steps;
mod notes;
mod old_logs;
mod personal;
mod presence;
mod processes;
mod project_model;
mod provider_limits;
mod recurring;
mod relay;
mod remote_turns;
mod runners;
mod schedule;
mod shared_context;
mod shared_folders;
mod shared_layouts;
mod skills;
mod sharing_setup;
mod sso;
mod stop_reasons;
mod strangers;
mod team_directory;
mod smart_models;
mod teams;
mod terminals;
mod tool_safety;
mod turn_timing;
mod unattended;
mod web_search;
mod widget_pins;
mod workspaces;

/// The extensions the app ships, the built-in providers among them.
fn bundled_extensions() -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../src-tauri/resources/extensions")
}

/// Answer every model with `model` (test threads use bare ids, which go to
/// Anthropic). Thread title calls get an empty answer, so `model` sees only
/// the agents' own requests; title tests use [`use_model_with_titles`].
fn use_model(engine: &Engine, model: Arc<dyn Provider>) {
    use_model_with_titles(engine, Arc::new(SkipsTitles(model)));
}

fn use_model_with_titles(engine: &Engine, model: Arc<dyn Provider>) {
    let mut providers = engine.inner.providers.write().unwrap();
    *providers = Arc::new(providers.with_provider("anthropic", model));
}

/// Answers the side calls (thread titles, auto-grouping into folders, new projects' folder names,
/// next steps) with nothing, which keeps the fallback title and leaves threads where they are;
/// passes the rest on. They're on by default, so scripted models would otherwise see them.
struct SkipsTitles(Arc<dyn Provider>);

#[async_trait]
impl Provider for SkipsTitles {
    async fn stream(
        &self,
        request: &ModelRequest,
        on_event: &mut (dyn FnMut(StreamEvent) + Send),
        cancel: &CancellationToken,
    ) -> Result<ModelResponse, ProviderError> {
        if request.system == super::titles::SYSTEM
            || request.system == super::auto_group::SYSTEM
            || request.system == super::new_project::NAME_SYSTEM
            || request.system == super::next_steps::SYSTEM
        {
            return Ok(ModelResponse {
                content: Vec::new(),
                stop_reason: StopReason::EndTurn,
                usage: Usage::default(),
                invalid_tool_inputs: Default::default(),
                rate_limits: Vec::new(),
                duration_ms: 0,
            });
        }
        self.0.stream(request, on_event, cancel).await
    }

    async fn balance(&self) -> Result<Option<crate::protocol::Balance>, ProviderError> {
        self.0.balance().await
    }

    fn rejected_block(
        &self,
        request: &ModelRequest,
        error: &str,
    ) -> Option<crate::provider::RejectedBlock> {
        self.0.rejected_block(request, error)
    }
}

/// How long a test waits for something before it fails. Runs do real work in
/// a debug build (git, child processes, image codecs), which a busy machine
/// (a workspace run beside other builds) slows down tenfold; a wait returns as
/// soon as what it waits for is there, so this only bounds a hang.
const PATIENCE: Duration = Duration::from_secs(20);

#[derive(Default)]
struct Recorder(Mutex<Vec<Envelope>>);

impl EventSink for Recorder {
    fn emit(&self, envelope: &Envelope) {
        self.0.lock().unwrap().push(envelope.clone());
    }
}

impl Recorder {
    fn events(&self) -> Vec<Envelope> {
        self.0.lock().unwrap().clone()
    }

    /// The first event that matches `predicate`, once there is one.
    async fn wait_for(&self, what: &str, predicate: impl Fn(&Envelope) -> bool) -> Envelope {
        self.wait_until(what, |events| events.iter().find(|e| predicate(e)).cloned())
            .await
    }

    /// What `found` makes of the events so far, once it makes something.
    async fn wait_until<T>(&self, what: &str, found: impl Fn(&[Envelope]) -> Option<T>) -> T {
        let deadline = tokio::time::Instant::now() + PATIENCE;
        loop {
            let events = self.events();
            if let Some(found) = found(&events) {
                return found;
            }
            assert!(
                tokio::time::Instant::now() < deadline,
                "timed out waiting for {what}: {events:#?}"
            );
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    }
}

/// Replies by looking at where the conversation is.
struct ScriptedModel;

fn tool_use(id: &str, name: &str, input: Value) -> Value {
    json!({ "type": "tool_use", "id": id, "name": name, "input": input })
}

fn reply(content: Vec<Value>, stop_reason: StopReason) -> ModelResponse {
    ModelResponse {
        content,
        stop_reason,
        usage: Usage {
            output_tokens: 10,
            ..Usage::default()
        },
        invalid_tool_inputs: Default::default(),
        rate_limits: Vec::new(),
        duration_ms: 0,
    }
}

#[async_trait]
impl Provider for ScriptedModel {
    async fn stream(
        &self,
        request: &ModelRequest,
        on_event: &mut (dyn FnMut(StreamEvent) + Send),
        _cancel: &CancellationToken,
    ) -> Result<ModelResponse, ProviderError> {
        if request.system.starts_with("You are a Muon subagent") {
            let task = request.messages[0]["content"][0]["text"]
                .as_str()
                .unwrap_or_default();
            return Ok(reply(
                vec![json!({"type": "text", "text": format!("Report for: {task}")})],
                StopReason::EndTurn,
            ));
        }
        let assistant_turns = request
            .messages
            .iter()
            .filter(|m| m["role"] == "assistant")
            .count();
        Ok(match assistant_turns {
            0 => reply(
                vec![
                    tool_use(
                        "t1",
                        "task",
                        json!({"description": "Map the API", "prompt": "map api"}),
                    ),
                    tool_use(
                        "t2",
                        "task",
                        json!({"description": "Find the tests", "prompt": "find tests"}),
                    ),
                    tool_use(
                        "w1",
                        "write_file",
                        json!({"path": "src/feature.txt", "content": "new feature\n"}),
                    ),
                    tool_use(
                        "w2",
                        "write_file",
                        json!({"path": "artifact:plan.md", "content": "# Plan\n"}),
                    ),
                ],
                StopReason::ToolUse,
            ),
            1 => reply(
                vec![tool_use(
                    "b1",
                    "bash",
                    json!({"command": "touch deployed.txt"}),
                )],
                StopReason::ToolUse,
            ),
            _ => {
                on_event(StreamEvent::TextDelta("All done.".into()));
                reply(
                    vec![json!({"type": "text", "text": "All done."})],
                    StopReason::EndTurn,
                )
            }
        })
    }
}

async fn git(dir: &std::path::Path, args: &[&str]) {
    let status = tokio::process::Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(args)
        .status()
        .await
        .unwrap();
    assert!(status.success(), "git {args:?}");
}

#[tokio::test(flavor = "multi_thread")]
async fn thread_delegates_edits_asks_and_forks() {
    let repo = tempfile::tempdir().unwrap();
    let home = tempfile::tempdir().unwrap();
    git(repo.path(), &["init", "-q", "-b", "main"]).await;
    git(repo.path(), &["config", "user.email", "t@example.com"]).await;
    git(repo.path(), &["config", "user.name", "t"]).await;
    std::fs::write(repo.path().join("README.md"), "hello\n").unwrap();
    git(repo.path(), &["add", "-A"]).await;
    git(repo.path(), &["commit", "-qm", "init"]).await;

    // Keep this run independent of any API key on the machine: no context agent.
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
    use_model(&engine, Arc::new(ScriptedModel));

    let project = engine
        .add_project(repo.path().to_str().unwrap())
        .await
        .unwrap();
    assert!(project.is_git);
    let options = AgentOptions {
        model: "test".into(),
        effort: Effort::Low,
        mode: PermissionMode::AutoEdit,
    };
    let thread = engine
        .create_thread(NewThread::new(&project.id, "Build the feature", options))
        .await
        .unwrap();

    // `touch` is not read-only, so AutoEdit asks first.
    let request = recorder
        .wait_for("permission request", |e| {
            matches!(e.event, AgentEvent::PermissionRequested { .. })
        })
        .await;
    let AgentEvent::PermissionRequested { request } = request.event else {
        unreachable!()
    };
    assert_eq!(request.suggested_rule.as_deref(), Some("touch *"));
    engine
        .resolve_permission(&request.id, PermissionDecision::AllowOnce)
        .unwrap();

    recorder
        .wait_for("thread idle", |e| {
            e.agent_id == thread
                && matches!(
                    e.event,
                    AgentEvent::Status {
                        status: AgentStatus::Idle,
                        ..
                    }
                )
        })
        .await;
    let checkpoint = recorder
        .wait_for("checkpoint", |e| {
            matches!(e.event, AgentEvent::Checkpoint { turn: 1, .. })
        })
        .await;
    let events = recorder.events();

    // Two subagents, parented to the thread, each finished with a report.
    let subagents: Vec<_> = events
        .iter()
        .filter_map(|e| match &e.event {
            AgentEvent::Spawned { agent } if agent.kind == AgentKind::Subagent => {
                Some(agent.clone())
            }
            _ => None,
        })
        .collect();
    assert_eq!(subagents.len(), 2);
    assert!(
        subagents
            .iter()
            .all(|s| s.parent_id.as_deref() == Some(thread.as_str()) && s.root_id == thread)
    );
    for sub in &subagents {
        assert!(events.iter().any(|e| e.agent_id == sub.id
            && matches!(&e.event, AgentEvent::Finished { outcome: Outcome::Done { summary } } if summary.starts_with("Report for"))));
    }
    // The parent's tool calls link to the subagents they started.
    let linked: Vec<_> = events
        .iter()
        .filter_map(|e| match &e.event {
            AgentEvent::ToolStarted { call } if call.name == "task" => call.child_agent_id.clone(),
            _ => None,
        })
        .collect();
    assert_eq!(linked.len(), 2);

    // Work happened in the thread's worktree, not the user's checkout.
    let spawned = events.iter().find_map(|e| match &e.event {
        AgentEvent::Spawned { agent } if agent.id == thread => Some(agent.clone()),
        _ => None,
    });
    let info = spawned.unwrap();
    assert!(
        info.branch
            .as_deref()
            .unwrap()
            .starts_with("muon/build-the-feature-")
    );
    let worktree = std::path::Path::new(&info.cwd);
    assert!(worktree.join("src/feature.txt").exists());
    assert!(worktree.join("deployed.txt").exists());
    assert!(!repo.path().join("src/feature.txt").exists());

    let mut changed: Vec<String> = engine
        .changes(&thread)
        .await
        .unwrap()
        .into_iter()
        .map(|f| f.path)
        .collect();
    changed.sort();
    assert_eq!(changed, vec!["deployed.txt", "src/feature.txt"]);
    // Leftover work was committed on the thread's branch, leaving the worktree clean.
    let branch_head = crate::git::head(worktree).await.unwrap();
    let base = crate::git::head(repo.path()).await.unwrap();
    assert_ne!(branch_head, base);
    assert!(crate::git::is_clean(worktree).await.unwrap());
    // Artifacts live with the thread, outside the worktree and its changes.
    let artifacts = engine.list_artifacts(&thread).await.unwrap();
    assert_eq!(
        artifacts
            .iter()
            .map(|a| a.path.as_str())
            .collect::<Vec<_>>(),
        vec!["artifact:plan.md"]
    );
    assert_eq!(
        engine.read_file(&thread, "artifact:plan.md").await.unwrap(),
        "# Plan\n"
    );
    assert!(!worktree.join("plan.md").exists());
    // Finished subagents are forgotten, yet code queries still accept their id
    // and resolve to its thread, and stopping one is a harmless no-op.
    let still_registered = |id: &str| engine.inner.agents.lock().unwrap().contains_key(id);
    assert!(subagents.iter().all(|s| !still_registered(&s.id)));
    assert_eq!(engine.changes(&subagents[0].id).await.unwrap().len(), 2);
    engine.cancel(&subagents[0].id).unwrap();
    assert!(engine.cancel("a_unknown").is_err());

    // Forking at turn 1 starts a new worktree from that checkpoint.
    let AgentEvent::Checkpoint { sha, .. } = checkpoint.event else {
        unreachable!()
    };
    assert_eq!(sha.len(), 40);
    let fork = engine.fork(&thread, 1).await.unwrap();
    let fork_info = recorder
        .wait_for("fork spawned", |e| {
            e.agent_id == fork && matches!(e.event, AgentEvent::Spawned { .. })
        })
        .await;
    let AgentEvent::Spawned { agent: fork_info } = fork_info.event else {
        unreachable!()
    };
    assert_eq!(fork_info.kind, AgentKind::Fork);
    assert_eq!(fork_info.parent_id.as_deref(), Some(thread.as_str()));
    assert!(
        std::path::Path::new(&fork_info.cwd)
            .join("src/feature.txt")
            .exists()
    );
    assert_ne!(fork_info.cwd, info.cwd);
    assert_eq!(
        engine.list_artifacts(&fork).await.unwrap().len(),
        1,
        "forks keep their parent's artifacts"
    );

    // Everything is persisted: a fresh engine replays the same events.
    engine.shutdown();
    let reopened = Engine::open(
        home.path().to_path_buf(),
        bundled_extensions(),
        Arc::new(Recorder::default()),
    )
    .unwrap();
    let replayed = reopened.snapshot();
    assert!(
        replayed
            .iter()
            .any(|e| e.agent_id == fork && matches!(e.event, AgentEvent::Spawned { .. }))
    );
    assert_eq!(reopened.projects().len(), 1);
}

/// Answers context agents with a fixed document and records every system prompt.
#[derive(Default)]
struct ContextModel {
    systems: Mutex<Vec<String>>,
}

const DOCUMENT: &str = "## What this is\nA demo repo.\n\n## Commands\n- `make test`";

#[async_trait]
impl Provider for ContextModel {
    async fn stream(
        &self,
        request: &ModelRequest,
        _on_event: &mut (dyn FnMut(StreamEvent) + Send),
        _cancel: &CancellationToken,
    ) -> Result<ModelResponse, ProviderError> {
        self.systems.lock().unwrap().push(request.system.clone());
        let tool_names: Vec<&str> = request
            .tools
            .iter()
            .filter_map(|t| t["name"].as_str())
            .collect();
        let text = if request
            .system
            .starts_with("You are Muon's project context agent")
        {
            // Suggesting a layout changes nothing until the user applies it.
            assert_eq!(
                tool_names,
                vec!["read_file", "glob", "grep", "suggest_layout"],
                "context agents are read-only"
            );
            DOCUMENT.to_owned()
        } else {
            "ok".to_owned()
        };
        Ok(reply(
            vec![json!({"type": "text", "text": text})],
            StopReason::EndTurn,
        ))
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn context_agent_builds_the_document_threads_start_with() {
    let repo = tempfile::tempdir().unwrap();
    let home = tempfile::tempdir().unwrap();
    std::fs::write(
        home.path().join("settings.json"),
        r#"{ "threads.useWorktrees": false }"#,
    )
    .unwrap();
    let recorder = Arc::new(Recorder::default());
    let engine = Engine::open(
        home.path().to_path_buf(),
        bundled_extensions(),
        recorder.clone(),
    )
    .unwrap();
    let model = Arc::new(ContextModel::default());
    use_model(&engine, model.clone());

    let project = engine
        .add_project(repo.path().to_str().unwrap())
        .await
        .unwrap();
    let builder = engine.rebuild_project_context(&project.id).await.unwrap();
    recorder
        .wait_for("context agent idle", |e| {
            e.agent_id == builder
                && matches!(
                    e.event,
                    AgentEvent::Status {
                        status: AgentStatus::Idle,
                        ..
                    }
                )
        })
        .await;
    let context = engine.project_context(&project.id).unwrap();
    assert_eq!(context.text, DOCUMENT);
    assert_eq!(context.agent_id.as_deref(), Some(builder.as_str()));

    let options = AgentOptions {
        model: "test".into(),
        effort: Effort::Low,
        mode: PermissionMode::FullAuto,
    };
    let thread = engine
        .create_thread(NewThread::new(&project.id, "Add a feature", options))
        .await
        .unwrap();
    recorder
        .wait_for("thread idle", |e| {
            e.agent_id == thread
                && matches!(
                    e.event,
                    AgentEvent::Status {
                        status: AgentStatus::Idle,
                        ..
                    }
                )
        })
        .await;
    let systems = model.systems.lock().unwrap();
    let thread_prompt = systems.last().unwrap();
    assert!(thread_prompt.contains(&format!(
        "<project_context>\n{DOCUMENT}\n</project_context>"
    )));
}

#[tokio::test(flavor = "multi_thread")]
async fn project_from_a_prompt_gets_a_folder_a_thread_and_context() {
    let home = tempfile::tempdir().unwrap();
    let projects = tempfile::tempdir().unwrap();
    let settings = serde_json::json!({ "projects.root": projects.path() }).to_string();
    std::fs::write(home.path().join("settings.json"), settings).unwrap();
    let recorder = Arc::new(Recorder::default());
    let engine = Engine::open(
        home.path().to_path_buf(),
        bundled_extensions(),
        recorder.clone(),
    )
    .unwrap();
    use_model(&engine, Arc::new(ContextModel::default()));

    let options = AgentOptions {
        model: "test".into(),
        effort: Effort::Low,
        mode: PermissionMode::FullAuto,
    };
    let created = engine
        .create_project(
            "Build a habit tracker\nwith streaks",
            options,
            None,
            &[],
            &[],
        )
        .await
        .unwrap();

    let folder = std::path::Path::new(&created.project.path);
    assert!(folder.ends_with("habit-tracker"), "{}", folder.display());
    assert!(created.project.is_git);
    let seed = engine.project_context(&created.project.id).unwrap();
    assert!(
        seed.text
            .contains("> Build a habit tracker\n> with streaks")
    );

    let spawned = recorder
        .wait_for("thread spawned", |e| {
            e.agent_id == created.thread_id && matches!(e.event, AgentEvent::Spawned { .. })
        })
        .await;
    let AgentEvent::Spawned { agent } = spawned.event else {
        unreachable!()
    };
    assert_eq!(
        std::path::Path::new(&agent.cwd),
        folder,
        "the first thread works in the new folder"
    );
    assert_eq!(agent.branch.as_deref(), Some("main"));

    // Once the first turn ends, a context agent rebuilds the document from the code.
    let builder = recorder
        .wait_for("context agent", |e| matches!(&e.event, AgentEvent::Spawned { agent } if agent.kind == AgentKind::Context))
        .await;
    recorder
        .wait_for("context agent idle", |e| {
            e.agent_id == builder.agent_id
                && matches!(
                    e.event,
                    AgentEvent::Status {
                        status: AgentStatus::Idle,
                        ..
                    }
                )
        })
        .await;
    assert_eq!(
        engine.project_context(&created.project.id).unwrap().text,
        DOCUMENT
    );
}

/// Delegates whenever it's allowed to, then reports.
struct AlwaysDelegates;

#[async_trait]
impl Provider for AlwaysDelegates {
    async fn stream(
        &self,
        request: &ModelRequest,
        _on_event: &mut (dyn FnMut(StreamEvent) + Send),
        _cancel: &CancellationToken,
    ) -> Result<ModelResponse, ProviderError> {
        let can_delegate = request.tools.iter().any(|t| t["name"] == "task");
        let delegated = request.messages.iter().any(|m| m["role"] == "assistant");
        Ok(if can_delegate && !delegated {
            reply(
                vec![tool_use(
                    "d1",
                    "task",
                    json!({"description": "Go deeper", "prompt": "split this up"}),
                )],
                StopReason::ToolUse,
            )
        } else {
            reply(
                vec![json!({"type": "text", "text": "done"})],
                StopReason::EndTurn,
            )
        })
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn subagents_nest_up_to_the_depth_limit() {
    let repo = tempfile::tempdir().unwrap();
    let home = tempfile::tempdir().unwrap();
    std::fs::write(
        home.path().join("settings.json"),
        r#"{ "threads.useWorktrees": false, "context.projectContext": false }"#,
    )
    .unwrap();
    let recorder = Arc::new(Recorder::default());
    let engine = Engine::open(
        home.path().to_path_buf(),
        bundled_extensions(),
        recorder.clone(),
    )
    .unwrap();
    use_model(&engine, Arc::new(AlwaysDelegates));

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
        .create_thread(NewThread::new(&project.id, "Do a big job", options))
        .await
        .unwrap();
    recorder
        .wait_for("thread idle", |e| {
            e.agent_id == thread
                && matches!(
                    e.event,
                    AgentEvent::Status {
                        status: AgentStatus::Idle,
                        ..
                    }
                )
        })
        .await;

    let subagents: Vec<_> = recorder
        .events()
        .into_iter()
        .filter_map(|e| match e.event {
            AgentEvent::Spawned { agent } if agent.kind == AgentKind::Subagent => Some(agent),
            _ => None,
        })
        .collect();
    assert_eq!(
        subagents.len(),
        super::delegate::MAX_DEPTH,
        "one subagent per level, then it stops"
    );
    let mut parent = thread.clone();
    for sub in &subagents {
        assert_eq!(
            sub.parent_id.as_deref(),
            Some(parent.as_str()),
            "each level is started by the one above"
        );
        assert_eq!(sub.root_id, thread);
        parent = sub.id.clone();
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn done_threads_free_their_worktree_and_come_back() {
    let repo = tempfile::tempdir().unwrap();
    let home = tempfile::tempdir().unwrap();
    git(repo.path(), &["init", "-q", "-b", "main"]).await;
    git(repo.path(), &["config", "user.email", "t@example.com"]).await;
    git(repo.path(), &["config", "user.name", "t"]).await;
    git(
        repo.path(),
        &["commit", "-q", "--allow-empty", "-m", "init"],
    )
    .await;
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
        .create_thread(NewThread::new(&project.id, "Tidy up", options))
        .await
        .unwrap();
    let idle = |n: usize| {
        let recorder = recorder.clone();
        let thread = thread.clone();
        async move {
            for _ in 0..500 {
                let count = recorder
                    .events()
                    .iter()
                    .filter(|e| {
                        e.agent_id == thread
                            && matches!(
                                e.event,
                                AgentEvent::Status {
                                    status: AgentStatus::Idle,
                                    ..
                                }
                            )
                    })
                    .count();
                if count >= n {
                    return;
                }
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
            panic!("thread never went idle {n} times");
        }
    };
    idle(1).await;
    let worktree = std::path::PathBuf::from(&engine.inner.agent(&thread).unwrap().info.cwd);
    let branch = engine
        .inner
        .agent(&thread)
        .unwrap()
        .info
        .branch
        .clone()
        .unwrap();
    assert!(worktree.exists());

    // Done: the folder goes away, the branch stays.
    engine.archive_thread(&thread, true).await.unwrap();
    assert!(!worktree.exists());
    git(repo.path(), &["rev-parse", "--verify", &branch]).await;

    // A message reopens it and brings the folder back.
    engine
        .send_message(
            &thread,
            NewMessage::new("One more thing", crate::protocol::MessageMode::Steer),
        )
        .unwrap();
    idle(2).await;
    assert!(worktree.exists());
    let reopened = recorder.events().iter().any(|e| {
        e.agent_id == thread
            && matches!(
                e.event,
                AgentEvent::Archived {
                    archived: false,
                    automatic: false
                }
            )
    });
    assert!(reopened);

    // Idle threads move to Done on their own.
    assert_eq!(engine.inner.archive_idle(Duration::ZERO).await, 1);
    let automatic = recorder.events().iter().any(|e| {
        e.agent_id == thread
            && matches!(
                e.event,
                AgentEvent::Archived {
                    archived: true,
                    automatic: true
                }
            )
    });
    assert!(automatic);
}

#[tokio::test(flavor = "multi_thread")]
async fn context_isnt_built_automatically_when_turned_off() {
    let home = tempfile::tempdir().unwrap();
    let projects = tempfile::tempdir().unwrap();
    let settings = serde_json::json!({ "projects.root": projects.path(), "context.buildAutomatically": false });
    std::fs::write(home.path().join("settings.json"), settings.to_string()).unwrap();
    let recorder = Arc::new(Recorder::default());
    let engine = Engine::open(
        home.path().to_path_buf(),
        bundled_extensions(),
        recorder.clone(),
    )
    .unwrap();
    use_model(&engine, Arc::new(ContextModel::default()));

    let options = AgentOptions {
        model: "test".into(),
        effort: Effort::Low,
        mode: PermissionMode::FullAuto,
    };
    let created = engine
        .create_project("Build a tiny CLI", options, None, &[], &[])
        .await
        .unwrap();
    recorder
        .wait_for("thread idle", |e| {
            e.agent_id == created.thread_id
                && matches!(
                    e.event,
                    AgentEvent::Status {
                        status: AgentStatus::Idle,
                        ..
                    }
                )
        })
        .await;
    tokio::time::sleep(Duration::from_millis(100)).await;

    let context_agents = recorder
        .events()
        .iter()
        .filter(|e| matches!(&e.event, AgentEvent::Spawned { agent } if agent.kind == AgentKind::Context))
        .count();
    assert_eq!(context_agents, 0);
    // The seed from the prompt is still there for agents to read.
    assert!(
        engine
            .project_context(&created.project.id)
            .unwrap()
            .text
            .contains("Build a tiny CLI")
    );
}

/// A subagent that fails once; its parent lists subagents and resumes it.
#[derive(Default)]
struct ResumingModel {
    subagent_calls: Mutex<usize>,
}

#[async_trait]
impl Provider for ResumingModel {
    async fn stream(
        &self,
        request: &ModelRequest,
        _on_event: &mut (dyn FnMut(StreamEvent) + Send),
        _cancel: &CancellationToken,
    ) -> Result<ModelResponse, ProviderError> {
        if request.system.starts_with("You are a Muon subagent") {
            let mut calls = self.subagent_calls.lock().unwrap();
            *calls += 1;
            if *calls == 1 {
                return Err(ProviderError::Api("overloaded".into()));
            }
            return Ok(reply(
                vec![json!({"type": "text", "text": "Mapped the API."})],
                StopReason::EndTurn,
            ));
        }
        let history = serde_json::to_string(&request.messages).unwrap();
        let failed_id = history
            .split("Subagent ")
            .nth(1)
            .and_then(|rest| rest.split_whitespace().next())
            .map(str::to_owned);
        Ok(
            match request
                .messages
                .iter()
                .filter(|m| m["role"] == "assistant")
                .count()
            {
                0 => reply(
                    vec![tool_use(
                        "n1",
                        "task",
                        json!({"description": "Map the API", "prompt": "map it"}),
                    )],
                    StopReason::ToolUse,
                ),
                1 => reply(
                    vec![tool_use("l1", "list_subagents", json!({}))],
                    StopReason::ToolUse,
                ),
                2 => reply(
                    vec![tool_use(
                        "r1",
                        "task",
                        json!({"resume": failed_id.unwrap(), "prompt": "try again"}),
                    )],
                    StopReason::ToolUse,
                ),
                _ => reply(
                    vec![json!({"type": "text", "text": "All done."})],
                    StopReason::EndTurn,
                ),
            },
        )
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_failed_subagent_is_resumed_not_replaced() {
    let repo = tempfile::tempdir().unwrap();
    let home = tempfile::tempdir().unwrap();
    std::fs::write(
        home.path().join("settings.json"),
        r#"{ "threads.useWorktrees": false, "context.projectContext": false }"#,
    )
    .unwrap();
    let recorder = Arc::new(Recorder::default());
    let engine = Engine::open(
        home.path().to_path_buf(),
        bundled_extensions(),
        recorder.clone(),
    )
    .unwrap();
    use_model(&engine, Arc::new(ResumingModel::default()));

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
        .create_thread(NewThread::new(
            &project.id,
            "Map the API with help",
            options,
        ))
        .await
        .unwrap();
    recorder
        .wait_for("thread idle", |e| {
            e.agent_id == thread
                && matches!(
                    e.event,
                    AgentEvent::Status {
                        status: AgentStatus::Idle,
                        ..
                    }
                )
        })
        .await;
    let events = recorder.events();

    let spawned: Vec<_> = events
        .iter()
        .filter_map(|e| match &e.event {
            AgentEvent::Spawned { agent } if agent.kind == AgentKind::Subagent => {
                Some(agent.id.clone())
            }
            _ => None,
        })
        .collect();
    assert_eq!(
        spawned.len(),
        1,
        "resuming must not start a second subagent"
    );
    let sub = &spawned[0];

    let listed = events.iter().find_map(|e| match &e.event {
        AgentEvent::ToolFinished { result } if result.call_id == "l1" => {
            Some(result.output.clone())
        }
        _ => None,
    });
    assert!(
        listed
            .unwrap()
            .contains(&format!("{sub} · Map the API · failed"))
    );

    let turns: Vec<u32> = events
        .iter()
        .filter_map(|e| match &e.event {
            AgentEvent::UserMessage { turn, .. } if &e.agent_id == sub => Some(*turn),
            _ => None,
        })
        .collect();
    assert_eq!(
        turns,
        vec![1, 2],
        "the resumed subagent continues its own conversation"
    );
    let resumed = events.iter().find_map(|e| match &e.event {
        AgentEvent::ToolFinished { result } if result.call_id == "r1" => Some(result.clone()),
        _ => None,
    });
    let resumed = resumed.unwrap();
    assert!(resumed.ok && resumed.output.contains("Mapped the API."));
}

/// Asks the user once, then reports what they chose.
struct AskingModel;

#[async_trait]
impl Provider for AskingModel {
    async fn stream(
        &self,
        request: &ModelRequest,
        _on_event: &mut (dyn FnMut(StreamEvent) + Send),
        _cancel: &CancellationToken,
    ) -> Result<ModelResponse, ProviderError> {
        Ok(
            if request.messages.iter().any(|m| m["role"] == "assistant") {
                reply(
                    vec![json!({"type": "text", "text": "Using Postgres."})],
                    StopReason::EndTurn,
                )
            } else {
                let question = json!({"questions": [{
                    "question": "Which database?",
                    "options": [{"label": "Postgres (recommended)"}, {"label": "SQLite"}]
                }]});
                reply(
                    vec![tool_use("q1", "ask_user", question)],
                    StopReason::ToolUse,
                )
            },
        )
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn agents_wait_for_answers_to_their_questions() {
    let repo = tempfile::tempdir().unwrap();
    let home = tempfile::tempdir().unwrap();
    std::fs::write(
        home.path().join("settings.json"),
        r#"{ "threads.useWorktrees": false, "context.projectContext": false }"#,
    )
    .unwrap();
    let recorder = Arc::new(Recorder::default());
    let engine = Engine::open(
        home.path().to_path_buf(),
        bundled_extensions(),
        recorder.clone(),
    )
    .unwrap();
    use_model(&engine, Arc::new(AskingModel));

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
        .create_thread(NewThread::new(&project.id, "Set up storage", options))
        .await
        .unwrap();

    let asked = recorder
        .wait_for("question", |e| {
            matches!(e.event, AgentEvent::QuestionAsked { .. })
        })
        .await;
    let AgentEvent::QuestionAsked { request } = asked.event else {
        unreachable!()
    };
    assert_eq!(request.questions[0].options.len(), 2);
    recorder
        .wait_for("waiting", |e| {
            e.agent_id == thread
                && matches!(
                    e.event,
                    AgentEvent::Status {
                        status: AgentStatus::Waiting,
                        ..
                    }
                )
        })
        .await;

    let answer = crate::protocol::QuestionAnswer {
        question: "Which database?".into(),
        selected: vec!["Postgres (recommended)".into()],
        other: None,
    };
    engine
        .answer_question(&request.id, Some(vec![answer]))
        .unwrap();
    recorder
        .wait_for("thread idle", |e| {
            e.agent_id == thread
                && matches!(
                    e.event,
                    AgentEvent::Status {
                        status: AgentStatus::Idle,
                        ..
                    }
                )
        })
        .await;
    let result = recorder.events().into_iter().find_map(|e| match e.event {
        AgentEvent::ToolFinished { result } if result.call_id == "q1" => Some(result),
        _ => None,
    });
    assert!(
        result
            .unwrap()
            .output
            .contains("Which database?\n→ Postgres (recommended)")
    );
    assert!(
        engine.answer_question(&request.id, None).is_err(),
        "answered questions can't be answered again"
    );
}

/// The thread delegates once; the subagent answers anything it's told.
#[derive(Default)]
struct ChatModel {
    thread_requests: Mutex<Vec<String>>,
}

#[async_trait]
impl Provider for ChatModel {
    async fn stream(
        &self,
        request: &ModelRequest,
        _on_event: &mut (dyn FnMut(StreamEvent) + Send),
        _cancel: &CancellationToken,
    ) -> Result<ModelResponse, ProviderError> {
        if request.system.starts_with("You are a Muon subagent") {
            let asked = request
                .messages
                .iter()
                .filter(|m| m["role"] == "user")
                .count();
            return Ok(reply(
                vec![json!({"type": "text", "text": format!("Subagent reply {asked}")})],
                StopReason::EndTurn,
            ));
        }
        self.thread_requests
            .lock()
            .unwrap()
            .push(serde_json::to_string(&request.messages).unwrap());
        Ok(
            if request
                .messages
                .iter()
                .filter(|m| m["role"] == "assistant")
                .count()
                == 0
            {
                reply(
                    vec![tool_use(
                        "t1",
                        "task",
                        json!({"description": "Check the docs", "prompt": "check"}),
                    )],
                    StopReason::ToolUse,
                )
            } else {
                reply(
                    vec![json!({"type": "text", "text": "ok"})],
                    StopReason::EndTurn,
                )
            },
        )
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn chatting_with_a_finished_subagent_tells_its_parent() {
    let repo = tempfile::tempdir().unwrap();
    let home = tempfile::tempdir().unwrap();
    std::fs::write(
        home.path().join("settings.json"),
        r#"{ "threads.useWorktrees": false, "context.projectContext": false }"#,
    )
    .unwrap();
    let recorder = Arc::new(Recorder::default());
    let engine = Engine::open(
        home.path().to_path_buf(),
        bundled_extensions(),
        recorder.clone(),
    )
    .unwrap();
    let model = Arc::new(ChatModel::default());
    use_model(&engine, model.clone());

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
        .wait_for("subagent", |e| matches!(&e.event, AgentEvent::Spawned { agent } if agent.kind == AgentKind::Subagent))
        .await
        .agent_id;
    recorder
        .wait_for("thread idle", |e| {
            e.agent_id == thread
                && matches!(
                    e.event,
                    AgentEvent::Status {
                        status: AgentStatus::Idle,
                        ..
                    }
                )
        })
        .await;

    // The subagent has finished: the user talks to it directly.
    engine
        .send_message(
            &sub,
            NewMessage::new(
                "What about the v2 API?",
                crate::protocol::MessageMode::Steer,
            ),
        )
        .unwrap();
    recorder
        .wait_for("second reply", |e| {
            e.agent_id == sub && matches!(&e.event, AgentEvent::Finished { outcome: Outcome::Done { summary } } if summary == "Subagent reply 2")
        })
        .await;

    // The parent hears about it at its next step.
    engine
        .send_message(
            &thread,
            NewMessage::new("Wrap up", crate::protocol::MessageMode::Steer),
        )
        .unwrap();
    for _ in 0..500 {
        if model.thread_requests.lock().unwrap().len() >= 3 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    let last = model
        .thread_requests
        .lock()
        .unwrap()
        .last()
        .unwrap()
        .clone();
    assert!(last.contains("The user talked directly with your subagent"));
    assert!(last.contains("What about the v2 API?"));
    assert!(last.contains("Subagent reply 2"));
}

/// Runs a one-second command on its first step, then answers; records what it was sent.
#[derive(Default)]
struct SlowModel {
    requests: Mutex<Vec<String>>,
}

#[async_trait]
impl Provider for SlowModel {
    async fn stream(
        &self,
        request: &ModelRequest,
        _on_event: &mut (dyn FnMut(StreamEvent) + Send),
        _cancel: &CancellationToken,
    ) -> Result<ModelResponse, ProviderError> {
        self.requests
            .lock()
            .unwrap()
            .push(serde_json::to_string(&request.messages).unwrap());
        Ok(
            if request
                .messages
                .iter()
                .filter(|m| m["role"] == "assistant")
                .count()
                == 0
            {
                reply(
                    vec![tool_use("b1", "bash", json!({"command": "sleep 1"}))],
                    StopReason::ToolUse,
                )
            } else {
                reply(
                    vec![json!({"type": "text", "text": "ok"})],
                    StopReason::EndTurn,
                )
            },
        )
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn messages_sent_mid_turn_steer_queue_or_are_withdrawn() {
    use crate::protocol::MessageMode;
    let repo = tempfile::tempdir().unwrap();
    let home = tempfile::tempdir().unwrap();
    std::fs::write(
        home.path().join("settings.json"),
        r#"{ "threads.useWorktrees": false, "context.projectContext": false }"#,
    )
    .unwrap();
    let recorder = Arc::new(Recorder::default());
    let engine = Engine::open(
        home.path().to_path_buf(),
        bundled_extensions(),
        recorder.clone(),
    )
    .unwrap();
    let model = Arc::new(SlowModel::default());
    use_model(&engine, model.clone());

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
        .create_thread(NewThread::new(&project.id, "Start", options))
        .await
        .unwrap();
    recorder
        .wait_for(
            "command running",
            |e| matches!(&e.event, AgentEvent::ToolStarted { call } if call.id == "b1"),
        )
        .await;

    engine
        .send_message(&thread, NewMessage::new("Use tabs", MessageMode::Steer))
        .unwrap();
    engine
        .send_message(
            &thread,
            NewMessage::new("Then write docs", MessageMode::Queue),
        )
        .unwrap();
    engine
        .send_message(&thread, NewMessage::new("Never mind", MessageMode::Queue))
        .unwrap();
    // Events reach the recorder on a delivery thread; wait for this one rather than reading
    // whatever has arrived so far.
    let queued = recorder
        .wait_for(
            "\"Never mind\" queued",
            |e| matches!(&e.event, AgentEvent::MessageQueued { text, .. } if text == "Never mind"),
        )
        .await;
    let AgentEvent::MessageQueued {
        message_id: withdrawn,
        ..
    } = queued.event
    else {
        unreachable!()
    };
    engine.cancel_queued_message(&thread, &withdrawn).unwrap();
    assert!(
        engine.cancel_queued_message(&thread, &withdrawn).is_err(),
        "can't withdraw twice"
    );

    for _ in 0..800 {
        let idles = recorder
            .events()
            .iter()
            .filter(|e| {
                e.agent_id == thread
                    && matches!(
                        e.event,
                        AgentEvent::Status {
                            status: AgentStatus::Idle,
                            ..
                        }
                    )
            })
            .count();
        if idles >= 2 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }

    let said: Vec<(u32, String)> = recorder
        .events()
        .into_iter()
        .filter(|e| e.agent_id == thread)
        .filter_map(|e| match e.event {
            AgentEvent::UserMessage { turn, text, .. } => Some((turn, text)),
            _ => None,
        })
        .collect();
    assert_eq!(
        said,
        vec![
            (1, "Start".into()),
            (1, "Use tabs".into()),
            (2, "Then write docs".into())
        ],
        "steering joins the running turn, queued messages become the next turn, withdrawn ones never arrive"
    );
    // The steering message reached the model on its very next step, after the command's result.
    let second_request = model.requests.lock().unwrap()[1].clone();
    assert!(second_request.contains("tool_result") && second_request.contains("Use tabs"));
}

#[tokio::test(flavor = "multi_thread")]
async fn deleting_a_thread_removes_its_branch_worktree_and_history() {
    let repo = tempfile::tempdir().unwrap();
    let home = tempfile::tempdir().unwrap();
    git(repo.path(), &["init", "-q", "-b", "main"]).await;
    git(repo.path(), &["config", "user.email", "t@example.com"]).await;
    git(repo.path(), &["config", "user.name", "t"]).await;
    git(
        repo.path(),
        &["commit", "-q", "--allow-empty", "-m", "init"],
    )
    .await;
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
        .create_thread(NewThread::new(&project.id, "Scratch work", options))
        .await
        .unwrap();
    recorder
        .wait_for("thread idle", |e| {
            e.agent_id == thread
                && matches!(
                    e.event,
                    AgentEvent::Status {
                        status: AgentStatus::Idle,
                        ..
                    }
                )
        })
        .await;
    let info = engine.inner.agent(&thread).unwrap().info.clone();
    let worktree = std::path::PathBuf::from(&info.cwd);
    let branch = info.branch.clone().unwrap();
    assert!(worktree.exists());

    engine.delete_thread(&thread).await.unwrap();

    assert!(!worktree.exists());
    let branch_left = tokio::process::Command::new("git")
        .arg("-C")
        .arg(repo.path())
        .args(["rev-parse", "--verify", "--quiet", &branch])
        .status()
        .await
        .unwrap();
    assert!(!branch_left.success(), "the thread's branch is gone");
    let refs = tokio::process::Command::new("git")
        .arg("-C")
        .arg(repo.path())
        .args(["for-each-ref", &format!("refs/muon/{thread}/")])
        .output()
        .await
        .unwrap();
    assert!(refs.stdout.is_empty(), "its checkpoints are gone");
    git(repo.path(), &["rev-parse", "--verify", "main"]).await;
    assert!(!home.path().join("threads").join(&thread).exists());
    assert!(
        recorder
            .events()
            .iter()
            .any(|e| e.agent_id == thread && matches!(e.event, AgentEvent::Deleted))
    );
    assert!(engine.snapshot().iter().all(|e| e.agent_id != thread));

    engine.shutdown();
    let reopened = Engine::open(
        home.path().to_path_buf(),
        bundled_extensions(),
        Arc::new(Recorder::default()),
    )
    .unwrap();
    assert!(reopened.snapshot().iter().all(|e| e.agent_id != thread));
    assert!(reopened.inner.agent(&thread).is_err());
}

#[tokio::test(flavor = "multi_thread")]
async fn building_defaults_reach_agents_unless_turned_off() {
    for enabled in [true, false] {
        let repo = tempfile::tempdir().unwrap();
        let home = tempfile::tempdir().unwrap();
        let settings = serde_json::json!({
            "threads.useWorktrees": false,
            "context.projectContext": false,
            "building.useDefaults": enabled,
        });
        std::fs::write(home.path().join("settings.json"), settings.to_string()).unwrap();
        let recorder = Arc::new(Recorder::default());
        let engine = Engine::open(
            home.path().to_path_buf(),
            bundled_extensions(),
            recorder.clone(),
        )
        .unwrap();
        let model = Arc::new(ContextModel::default());
        use_model(&engine, model.clone());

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
            .create_thread(NewThread::new(
                &project.id,
                "Build me a form for emailing",
                options,
            ))
            .await
            .unwrap();
        recorder
            .wait_for("thread idle", |e| {
                e.agent_id == thread
                    && matches!(
                        e.event,
                        AgentEvent::Status {
                            status: AgentStatus::Idle,
                            ..
                        }
                    )
            })
            .await;

        let system = model.systems.lock().unwrap().last().unwrap().clone();
        assert_eq!(system.contains("<writing_style>"), enabled);
        assert_eq!(
            system.contains("- web-ui: Muon's defaults for building"),
            enabled
        );
        // Building's instruction says when to load it; it leaves with the extension.
        assert_eq!(
            system.contains("first load the `web-ui` skill if it's listed"),
            enabled
        );
        // The user's own skills (~/.claude/skills) may exist too; only `web-ui` depends on the setting.
        let agent = engine.inner.agent(&thread).unwrap();
        let ctx = crate::tools::ToolContext::in_dir(repo.path());
        let loaded = match agent.tools.get("skill") {
            Some(skill) => {
                skill
                    .run(serde_json::json!({ "name": "web-ui" }), &ctx)
                    .await
            }
            None => crate::tools::ToolOutput::error("no skill tool"),
        };
        assert_eq!(loaded.ok, enabled);
        if enabled {
            assert!(loaded.content.contains("shadcn/ui") && loaded.content.contains("Inter"));
        }
    }
}

/// Shows `widget` with `show_widget`, then ends its turn.
struct WidgetModel(Value);

#[async_trait]
impl Provider for WidgetModel {
    async fn stream(
        &self,
        request: &ModelRequest,
        _on_event: &mut (dyn FnMut(StreamEvent) + Send),
        _cancel: &CancellationToken,
    ) -> Result<ModelResponse, ProviderError> {
        Ok(
            if request.messages.iter().any(|m| m["role"] == "assistant") {
                reply(
                    vec![json!({"type": "text", "text": "Done."})],
                    StopReason::EndTurn,
                )
            } else {
                reply(
                    vec![tool_use("s1", "show_widget", self.0.clone())],
                    StopReason::ToolUse,
                )
            },
        )
    }
}

/// A thread in a plain folder whose model shows `widget`; returns once it is idle
/// (or, for a waiting widget, once it waits).
async fn widget_thread(
    widget: Value,
    mode: PermissionMode,
) -> (
    tempfile::TempDir,
    tempfile::TempDir,
    Engine,
    Arc<Recorder>,
    String,
) {
    let repo = tempfile::tempdir().unwrap();
    let home = tempfile::tempdir().unwrap();
    std::fs::write(
        home.path().join("settings.json"),
        r#"{ "threads.useWorktrees": false, "context.projectContext": false }"#,
    )
    .unwrap();
    let recorder = Arc::new(Recorder::default());
    let engine = Engine::open(
        home.path().to_path_buf(),
        bundled_extensions(),
        recorder.clone(),
    )
    .unwrap();
    use_model(&engine, Arc::new(WidgetModel(widget)));
    let project = engine
        .add_project(repo.path().to_str().unwrap())
        .await
        .unwrap();
    let options = AgentOptions {
        model: "test".into(),
        effort: Effort::Low,
        mode,
    };
    let thread = engine
        .create_thread(NewThread::new(&project.id, "Show a widget", options))
        .await
        .unwrap();
    (repo, home, engine, recorder, thread)
}

fn is_idle(e: &Envelope, agent: &str) -> bool {
    e.agent_id == agent
        && matches!(
            e.event,
            AgentEvent::Status {
                status: AgentStatus::Idle,
                ..
            }
        )
}

#[tokio::test(flavor = "multi_thread")]
async fn agents_wait_for_widgets_to_be_submitted() {
    let widget = json!({
        "title": "Particles",
        "wait": true,
        "body": [
            {"type": "slider", "id": "count", "label": "Count", "min": 0, "max": 100, "value": 10},
            {"type": "button", "label": "Apply", "action": {"kind": "submit"}}
        ]
    });
    let (_repo, _home, engine, recorder, thread) =
        widget_thread(widget, PermissionMode::FullAuto).await;

    let shown = recorder
        .wait_for("widget", |e| {
            matches!(e.event, AgentEvent::WidgetShown { .. })
        })
        .await;
    let AgentEvent::WidgetShown { widget } = shown.event else {
        unreachable!()
    };
    assert!(widget.id.starts_with("w_") && widget.waiting && widget.version == 1);
    recorder
        .wait_for("waiting", |e| {
            e.agent_id == thread
                && matches!(&e.event, AgentEvent::Status { status: AgentStatus::Waiting, activity: Some(a) } if a == "Waiting for you: Particles")
        })
        .await;

    let mut values = serde_json::Map::new();
    values.insert("count".into(), json!(42));
    values.insert("injected".into(), json!("dropped"));
    engine.submit_widget(&thread, &widget.id, values).unwrap();
    recorder
        .wait_for("thread idle", |e| is_idle(e, &thread))
        .await;

    let events = recorder.events();
    let result = events
        .iter()
        .find_map(|e| match &e.event {
            AgentEvent::ToolFinished { result } if result.call_id == "s1" => Some(result.clone()),
            _ => None,
        })
        .unwrap();
    assert!(result.ok, "{}", result.output);
    assert!(result.output.contains("\"count\": 42"), "{}", result.output);
    assert!(
        !result.output.contains("injected"),
        "only the widget's inputs are passed on"
    );
    assert!(events.iter().any(|e| matches!(
        &e.event,
        AgentEvent::WidgetSubmitted { widget_id, values } if widget_id == &widget.id && values["count"] == 42
    )));

    // Submitting it again reaches the agent at its next step instead.
    let mut values = serde_json::Map::new();
    values.insert("count".into(), json!(7));
    engine.submit_widget(&thread, &widget.id, values).unwrap();
    let notes = engine
        .inner
        .notes
        .waiting()
        .remove(&thread)
        .unwrap_or_default();
    assert!(
        notes.len() == 1 && notes[0].contains("\"count\": 7"),
        "{notes:?}"
    );
    assert!(
        engine
            .submit_widget(&thread, "w_missing", Default::default())
            .is_err()
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn widget_buttons_run_only_their_own_allowed_commands() {
    let widget = json!({
        "id": "launch",
        "pin": true,
        "body": [{"type": "button", "label": "Build", "action": {"kind": "run", "command": "touch built.txt"}}]
    });
    let (repo, _home, engine, recorder, thread) =
        widget_thread(widget, PermissionMode::FullAuto).await;
    recorder
        .wait_for("thread idle", |e| is_idle(e, &thread))
        .await;
    let result = recorder
        .events()
        .into_iter()
        .find_map(|e| match e.event {
            AgentEvent::ToolFinished { result } if result.call_id == "s1" => Some(result),
            _ => None,
        })
        .unwrap();
    assert_eq!(result.output, "Shown widget launch. Pinned to the thread.");

    engine
        .run_widget_command(&thread, "launch", "touch built.txt")
        .await
        .unwrap();
    // It runs as a background process; how it ended is reported once it has.
    recorder
        .wait_for("the command result", |e| {
            matches!(
                &e.event,
                AgentEvent::WidgetCommandRan { widget_id, command, ok: true, summary }
                    if widget_id == "launch" && command == "touch built.txt" && summary == "exit 0"
            )
        })
        .await;
    assert!(repo.path().join("built.txt").exists());
    let processes = engine.list_processes(Some(&thread));
    assert!(processes[0].background && processes[0].call_id.is_none());

    // Never anything the widget doesn't offer.
    let refused = engine
        .run_widget_command(&thread, "launch", "rm -rf /")
        .await;
    assert!(
        refused
            .unwrap_err()
            .to_string()
            .contains("isn't one of this widget's buttons")
    );
    assert!(
        engine
            .run_widget_command(&thread, "other", "touch built.txt")
            .await
            .is_err()
    );

    // In Ask mode an unapproved command isn't run.
    let options = AgentOptions {
        model: "test".into(),
        effort: Effort::Low,
        mode: PermissionMode::Ask,
    };
    engine.configure(&thread, options).await.unwrap();
    std::fs::remove_file(repo.path().join("built.txt")).unwrap();
    let asked = engine
        .run_widget_command(&thread, "launch", "touch built.txt")
        .await;
    assert!(
        asked
            .unwrap_err()
            .to_string()
            .starts_with("Needs permission")
    );
    assert!(!repo.path().join("built.txt").exists());
}

/// Answers every request at once and keeps each request's messages.
#[derive(Default)]
struct RecordingModel {
    requests: Mutex<Vec<Vec<Value>>>,
}

#[async_trait]
impl Provider for RecordingModel {
    async fn stream(
        &self,
        request: &ModelRequest,
        _on_event: &mut (dyn FnMut(StreamEvent) + Send),
        _cancel: &CancellationToken,
    ) -> Result<ModelResponse, ProviderError> {
        self.requests.lock().unwrap().push(request.messages.clone());
        Ok(reply(
            vec![json!({"type": "text", "text": "Got them."})],
            StopReason::EndTurn,
        ))
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn attached_files_reach_the_model_and_are_saved_as_artifacts() {
    use crate::protocol::{AttachmentKind, AttachmentUpload, MessageMode};
    use base64::Engine as _;
    use base64::engine::general_purpose::STANDARD;

    const PIXEL_PNG: &str = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAIAAACQd1PeAAAADElEQVR4nGP4z8AAAAMBAQDJ/pLvAAAAAElFTkSuQmCC";
    let repo = tempfile::tempdir().unwrap();
    let home = tempfile::tempdir().unwrap();
    std::fs::write(
        home.path().join("settings.json"),
        r#"{ "threads.useWorktrees": false, "context.projectContext": false }"#,
    )
    .unwrap();
    let recorder = Arc::new(Recorder::default());
    let engine = Engine::open(
        home.path().to_path_buf(),
        bundled_extensions(),
        recorder.clone(),
    )
    .unwrap();
    let model = Arc::new(RecordingModel::default());
    use_model(&engine, model.clone());
    let project = engine
        .add_project(repo.path().to_str().unwrap())
        .await
        .unwrap();
    let options = AgentOptions {
        model: "test".into(),
        effort: Effort::Low,
        mode: PermissionMode::FullAuto,
    };

    let image = AttachmentUpload {
        name: "logo.png".into(),
        data: PIXEL_PNG.into(),
        model_image: Some(PIXEL_PNG.into()),
    };
    let notes = AttachmentUpload {
        name: "notes.md".into(),
        data: STANDARD.encode("# Notes\nShip it.\n"),
        model_image: None,
    };
    let thread = engine
        .create_thread(NewThread {
            attachments: vec![image, notes],
            ..NewThread::new(&project.id, "Use these", options)
        })
        .await
        .unwrap();
    recorder
        .wait_for("first turn", |e| is_idle(e, &thread))
        .await;

    // The model sees each file, labelled with where it was saved, before the user's text.
    let first = model.requests.lock().unwrap()[0].clone();
    let blocks = first[0]["content"].as_array().unwrap();
    let types: Vec<&str> = blocks.iter().map(|b| b["type"].as_str().unwrap()).collect();
    assert_eq!(types, ["text", "image", "text", "text"]);
    assert!(
        blocks[0]["text"]
            .as_str()
            .unwrap()
            .contains("artifact:attachments/logo.png")
    );
    assert_eq!(
        blocks[1]["source"],
        json!({ "type": "base64", "media_type": "image/png", "data": PIXEL_PNG })
    );
    let notes_block = blocks[2]["text"].as_str().unwrap();
    assert!(notes_block.contains("artifact:attachments/notes.md"));
    assert!(
        notes_block.contains("```md\n# Notes\nShip it.\n```"),
        "{notes_block}"
    );
    assert_eq!(blocks[3]["text"], "Use these");

    // Saved unchanged, where the agent's tools can reach them.
    let saved = engine
        .inner
        .store
        .artifacts_dir(&thread)
        .join("attachments");
    assert_eq!(
        std::fs::read(saved.join("logo.png")).unwrap(),
        STANDARD.decode(PIXEL_PNG).unwrap()
    );
    assert_eq!(
        std::fs::read_to_string(saved.join("notes.md")).unwrap(),
        "# Notes\nShip it.\n"
    );

    // The event log keeps paths and metadata, never the bytes.
    let attachments = recorder
        .events()
        .into_iter()
        .find_map(|e| match e.event {
            AgentEvent::UserMessage { attachments, .. } if e.agent_id == thread => {
                Some(attachments)
            }
            _ => None,
        })
        .unwrap();
    let summary: Vec<(&str, AttachmentKind)> = attachments
        .iter()
        .map(|a| (a.path.as_str(), a.kind))
        .collect();
    assert_eq!(
        summary,
        [
            ("artifact:attachments/logo.png", AttachmentKind::Image),
            ("artifact:attachments/notes.md", AttachmentKind::Text),
        ]
    );
    let logged = serde_json::to_string(&recorder.events()).unwrap();
    assert!(!logged.contains(PIXEL_PNG));

    // A later message can be files alone: a PDF arrives as a document block.
    let pdf = AttachmentUpload {
        name: "spec.pdf".into(),
        data: STANDARD.encode("%PDF-1.7\n%%EOF\n"),
        model_image: None,
    };
    engine
        .send_message(
            &thread,
            NewMessage {
                attachments: vec![pdf],
                ..NewMessage::new("", MessageMode::Steer)
            },
        )
        .unwrap();
    for _ in 0..500 {
        if model.requests.lock().unwrap().len() >= 2 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    let second = model.requests.lock().unwrap()[1].clone();
    let last = second.last().unwrap()["content"]
        .as_array()
        .unwrap()
        .clone();
    let types: Vec<&str> = last.iter().map(|b| b["type"].as_str().unwrap()).collect();
    assert_eq!(
        types,
        ["text", "document"],
        "no empty text block for a files-only message"
    );
    assert_eq!(last[1]["source"]["media_type"], "application/pdf");
    assert_eq!(last[1]["title"], "spec.pdf");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_new_project_takes_attached_files_with_its_first_message() {
    use crate::protocol::AttachmentUpload;
    use base64::Engine as _;
    use base64::engine::general_purpose::STANDARD;

    const PIXEL_PNG: &str = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAIAAACQd1PeAAAADElEQVR4nGP4z8AAAAMBAQDJ/pLvAAAAAElFTkSuQmCC";
    let home = tempfile::tempdir().unwrap();
    let projects = tempfile::tempdir().unwrap();
    let settings = json!({ "projects.root": projects.path() }).to_string();
    std::fs::write(home.path().join("settings.json"), settings).unwrap();
    let recorder = Arc::new(Recorder::default());
    let engine = Engine::open(
        home.path().to_path_buf(),
        bundled_extensions(),
        recorder.clone(),
    )
    .unwrap();
    let model = Arc::new(RecordingModel::default());
    use_model(&engine, model.clone());
    let options = AgentOptions {
        model: "test".into(),
        effort: Effort::Low,
        mode: PermissionMode::FullAuto,
    };

    // A file that can't be read stops the project before its folder exists.
    let unreadable = AttachmentUpload {
        name: "broken.png".into(),
        data: "not base64!".into(),
        model_image: None,
    };
    let refused = engine
        .create_project("Build this", options.clone(), None, &[], &[unreadable])
        .await
        .unwrap_err()
        .to_string();
    assert!(refused.contains("broken.png couldn't be read"), "{refused}");
    assert!(engine.projects().is_empty());
    assert_eq!(std::fs::read_dir(projects.path()).unwrap().count(), 0);

    let screenshot = AttachmentUpload {
        name: "mockup.png".into(),
        data: PIXEL_PNG.into(),
        model_image: Some(PIXEL_PNG.into()),
    };
    let created = engine
        .create_project("Build this screen", options, None, &[], &[screenshot])
        .await
        .unwrap();
    let thread = created.thread_id;
    recorder
        .wait_for("first turn", |e| is_idle(e, &thread))
        .await;

    // The first request shows the image before the prompt.
    let first = model.requests.lock().unwrap()[0].clone();
    let blocks = first[0]["content"].as_array().unwrap();
    let types: Vec<&str> = blocks.iter().map(|b| b["type"].as_str().unwrap()).collect();
    assert_eq!(types, ["text", "image", "text"]);
    assert!(
        blocks[0]["text"]
            .as_str()
            .unwrap()
            .contains("artifact:attachments/mockup.png")
    );
    assert_eq!(
        blocks[1]["source"],
        json!({ "type": "base64", "media_type": "image/png", "data": PIXEL_PNG })
    );
    assert_eq!(blocks[2]["text"], "Build this screen");

    // Saved with the thread's artifacts, not in the new project's folder.
    let saved = engine
        .inner
        .store
        .artifacts_dir(&thread)
        .join("attachments/mockup.png");
    assert_eq!(
        std::fs::read(saved).unwrap(),
        STANDARD.decode(PIXEL_PNG).unwrap()
    );
    assert!(
        !std::path::Path::new(&created.project.path)
            .join("attachments")
            .exists()
    );
}

/// Plans three tasks and works through them; in its second turn it starts a
/// subagent (which keeps a one-task list) and lists its subagents.
#[derive(Default)]
struct PlanningModel {
    thread_requests: Mutex<Vec<String>>,
}

#[async_trait]
impl Provider for PlanningModel {
    async fn stream(
        &self,
        request: &ModelRequest,
        _on_event: &mut (dyn FnMut(StreamEvent) + Send),
        _cancel: &CancellationToken,
    ) -> Result<ModelResponse, ProviderError> {
        let steps = request
            .messages
            .iter()
            .filter(|m| m["role"] == "assistant")
            .count();
        let text = |text: &str| {
            reply(
                vec![json!({"type": "text", "text": text})],
                StopReason::EndTurn,
            )
        };
        let call = |id: &str, name: &str, input: Value| {
            reply(vec![tool_use(id, name, input)], StopReason::ToolUse)
        };
        if request.system.starts_with("You are a Muon subagent") {
            return Ok(match steps {
                0 => call(
                    "s1",
                    "tasks",
                    json!({"ops": [{"op": "set", "tasks": [{"title": "Look around", "status": "done"}]}]}),
                ),
                _ => text("Looked around."),
            });
        }
        self.thread_requests
            .lock()
            .unwrap()
            .push(serde_json::to_string(&request.messages).unwrap());
        Ok(match steps {
            0 => call(
                "p1",
                "tasks",
                json!({"ops": [{"op": "set", "tasks": [
                    {"title": "Read the code", "status": "in_progress"},
                    {"title": "Write the code"},
                    {"title": "Test it"}
                ]}]}),
            ),
            1 => call(
                "p2",
                "tasks",
                json!({"ops": [
                    {"op": "update", "id": 1, "status": "done", "note": "Two callers"},
                    {"op": "update", "id": "2", "status": "in_progress"}
                ]}),
            ),
            2 => text("Halfway."),
            // Reminded that task 2 is still in progress, it ends the turn anyway.
            3 => text("Still writing it."),
            4 => call(
                "d1",
                "task",
                json!({"description": "Look around", "prompt": "look"}),
            ),
            5 => call("l1", "list_subagents", json!({})),
            _ => text("Done."),
        })
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn agents_plan_tasks_and_hear_about_user_edits() {
    use crate::protocol::{MessageMode, TaskEditor, TaskOp, TaskStatus};

    let repo = tempfile::tempdir().unwrap();
    let home = tempfile::tempdir().unwrap();
    std::fs::write(
        home.path().join("settings.json"),
        r#"{ "threads.useWorktrees": false, "context.projectContext": false }"#,
    )
    .unwrap();
    let recorder = Arc::new(Recorder::default());
    let engine = Engine::open(
        home.path().to_path_buf(),
        bundled_extensions(),
        recorder.clone(),
    )
    .unwrap();
    let model = Arc::new(PlanningModel::default());
    use_model(&engine, model.clone());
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
        .create_thread(NewThread::new(&project.id, "Build it", options))
        .await
        .unwrap();
    recorder
        .wait_for("thread idle", |e| is_idle(e, &thread))
        .await;

    // The plan and each step of it are events, with the calls titled by what moved forward.
    let events = recorder.events();
    let lists: Vec<(Vec<TaskStatus>, TaskEditor)> = events
        .iter()
        .filter_map(|e| match &e.event {
            AgentEvent::TasksChanged { tasks, by } => {
                Some((tasks.iter().map(|t| t.status).collect(), *by))
            }
            _ => None,
        })
        .collect();
    use TaskStatus::{Cancelled, Done, InProgress, Pending};
    assert_eq!(
        lists,
        [
            (vec![InProgress, Pending, Pending], TaskEditor::Agent),
            (vec![Done, InProgress, Pending], TaskEditor::Agent),
        ]
    );
    let titles: Vec<&str> = events
        .iter()
        .filter_map(|e| match &e.event {
            AgentEvent::ToolStarted { call } if call.name == "tasks" => Some(call.title.as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(
        titles,
        [
            "Planned 3 tasks",
            "Done: Read the code · Started: Write the code"
        ]
    );
    let second_result = events
        .iter()
        .find_map(|e| match &e.event {
            AgentEvent::ToolFinished { result } if result.call_id == "p2" => Some(result.clone()),
            _ => None,
        })
        .unwrap();
    assert_eq!(second_result.summary, "1/3");
    assert!(
        second_result
            .output
            .contains("#1 [done] Read the code — note: Two callers")
    );

    // The user edits the list while the thread is idle: no turn starts, and nothing is half-applied.
    let ops: Vec<TaskOp> = serde_json::from_value(json!([
        {"op": "add", "title": "Write docs"},
        {"op": "update", "id": 3, "status": "cancelled"}
    ]))
    .unwrap();
    engine.edit_tasks(&thread, ops).unwrap();
    let bad: Vec<TaskOp> =
        serde_json::from_value(json!([{"op": "add", "title": "X"}, {"op": "remove", "id": 42}]))
            .unwrap();
    assert!(engine.edit_tasks(&thread, bad).is_err());
    let edited = recorder
        .wait_for("user edit", |e| {
            matches!(
                &e.event,
                AgentEvent::TasksChanged {
                    by: TaskEditor::User,
                    ..
                }
            )
        })
        .await;
    let AgentEvent::TasksChanged { tasks, .. } = edited.event else {
        unreachable!()
    };
    assert_eq!(tasks.len(), 4);
    assert_eq!(tasks[2].status, Cancelled);
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert_eq!(
        model.thread_requests.lock().unwrap().len(),
        4,
        "no new turn"
    );
    let reminded = model.thread_requests.lock().unwrap()[3].clone();
    assert!(
        reminded.contains(r#"ending your turn while #2 \"Write the code\" is still in progress"#),
        "{reminded}"
    );

    // It hears about the edit with its next message, and sees its subagent's progress.
    engine
        .send_message(&thread, NewMessage::new("Continue", MessageMode::Steer))
        .unwrap();
    let listed = recorder
        .wait_for(
            "list_subagents",
            |e| matches!(&e.event, AgentEvent::ToolFinished { result } if result.call_id == "l1"),
        )
        .await;
    let AgentEvent::ToolFinished { result } = listed.event else {
        unreachable!()
    };
    assert!(
        result.output.contains("· tasks 1/1 done"),
        "{}",
        result.output
    );
    let next_turn = model.thread_requests.lock().unwrap()[4].clone();
    assert!(
        next_turn.contains(
            r#"The user changed your task list: added task 4 \"Write docs\"; marked task 3 \"Test it\" cancelled."#
        ),
        "{next_turn}"
    );

    // A finished subagent's list can still be edited; it hears about it if it's resumed.
    let sub = recorder
        .wait_for("subagent", |e| matches!(&e.event, AgentEvent::Spawned { agent } if agent.kind == AgentKind::Subagent))
        .await
        .agent_id;
    recorder
        .wait_for("subagent done", |e| {
            e.agent_id == sub && matches!(e.event, AgentEvent::Finished { .. })
        })
        .await;
    let add: Vec<TaskOp> =
        serde_json::from_value(json!([{"op": "add", "title": "Look again"}])).unwrap();
    engine.edit_tasks(&sub, add).unwrap();
    let notes = engine
        .inner
        .notes
        .waiting()
        .remove(&sub)
        .unwrap_or_default();
    assert!(
        notes.len() == 1 && notes[0].contains("added task 2 \"Look again\""),
        "{notes:?}"
    );
}

/// Redraws a diagram twice, then folds the superseded attempts: first with a
/// bad range, then listing its steps, then for real. Records every request.
#[derive(Default)]
struct IteratingModel {
    requests: Mutex<Vec<Vec<Value>>>,
}

#[async_trait]
impl Provider for IteratingModel {
    async fn stream(
        &self,
        request: &ModelRequest,
        _on_event: &mut (dyn FnMut(StreamEvent) + Send),
        _cancel: &CancellationToken,
    ) -> Result<ModelResponse, ProviderError> {
        self.requests.lock().unwrap().push(request.messages.clone());
        let steps = request
            .messages
            .iter()
            .filter(|m| m["role"] == "assistant")
            .count();
        let draw = |id: &str, content: &str| {
            tool_use(
                id,
                "write_file",
                json!({"path": "artifact:flow.mmd", "content": content}),
            )
        };
        let calls = |calls: Vec<Value>| reply(calls, StopReason::ToolUse);
        let collapse = |id: &str, input: Value| calls(vec![tool_use(id, "collapse_steps", input)]);
        Ok(match steps {
            0 => calls(vec![draw("w1", "graph TD; A-->B")]),
            1 => calls(vec![
                draw("w2", "graph LR; A-->B"),
                tool_use("r1", "read_file", json!({"path": "artifact:flow.mmd"})),
            ]),
            2 => calls(vec![draw("w3", "graph LR; A-->B-->C")]),
            3 => collapse(
                "c1",
                json!({"summary": "Tried two layouts", "from_step": 3, "to_step": 9}),
            ),
            4 => collapse("c2", json!({})),
            5 => collapse(
                "c3",
                json!({"summary": "Tried two layouts", "from_step": 1, "to_step": 3}),
            ),
            _ => reply(
                vec![json!({"type": "text", "text": "Here's the flow."})],
                StopReason::EndTurn,
            ),
        })
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn agents_fold_superseded_steps_without_touching_their_history() {
    let repo = tempfile::tempdir().unwrap();
    let home = tempfile::tempdir().unwrap();
    std::fs::write(
        home.path().join("settings.json"),
        r#"{ "threads.useWorktrees": false, "context.projectContext": false }"#,
    )
    .unwrap();
    let recorder = Arc::new(Recorder::default());
    let engine = Engine::open(
        home.path().to_path_buf(),
        bundled_extensions(),
        recorder.clone(),
    )
    .unwrap();
    let model = Arc::new(IteratingModel::default());
    use_model(&engine, model.clone());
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
        .create_thread(NewThread::new(&project.id, "Draw the flow", options))
        .await
        .unwrap();
    recorder
        .wait_for("thread idle", |e| is_idle(e, &thread))
        .await;

    // Only the valid range is published, anchored on the calls' own ids.
    let folds: Vec<(String, String, String)> = recorder
        .events()
        .into_iter()
        .filter_map(|e| match e.event {
            AgentEvent::StepsCollapsed {
                from_call_id,
                to_call_id,
                summary,
            } => Some((from_call_id, to_call_id, summary)),
            _ => None,
        })
        .collect();
    assert_eq!(
        folds,
        [("w1".into(), "r1".into(), "Tried two layouts".into())]
    );

    // The model heard why the bad range failed, and got its steps numbered.
    let requests = model.requests.lock().unwrap().clone();
    let result_of = |id: &str| {
        requests
            .last()
            .unwrap()
            .iter()
            .filter_map(|m| m["content"].as_array())
            .flatten()
            .find(|b| b["type"] == "tool_result" && b["tool_use_id"] == id)
            .cloned()
            .unwrap()
    };
    assert_eq!(result_of("c1")["is_error"], true);
    assert!(
        result_of("c1")["content"]
            .as_str()
            .unwrap()
            .contains("Steps go from 1 to 4")
    );
    let listed = result_of("c2")["content"].as_str().unwrap().to_owned();
    assert!(
        listed.contains("1. Write artifact:flow.mmd")
            && listed.contains("3. Read artifact:flow.mmd")
            && listed.contains("5. collapse steps (failed)"),
        "{listed}"
    );
    assert_eq!(result_of("c3")["is_error"], false);

    // Its history only ever grew: every request starts with the one before it.
    for pair in requests.windows(2) {
        assert_eq!(pair[1][..pair[0].len()], pair[0][..]);
    }

    // The fold is persisted, so it replays after a restart.
    engine.shutdown();
    let reopened = Engine::open(
        home.path().to_path_buf(),
        bundled_extensions(),
        Arc::new(Recorder::default()),
    )
    .unwrap();
    assert!(reopened.snapshot().iter().any(|e| e.agent_id == thread
        && matches!(&e.event, AgentEvent::StepsCollapsed { from_call_id, .. } if from_call_id == "w1")));
}

type Script = dyn Fn(&ModelRequest, usize) -> ModelResponse + Send + Sync;

/// Answers with `script(request, steps so far)`, recording the thread's requests.
struct ScriptedRun {
    script: Box<Script>,
    thread_requests: Mutex<Vec<String>>,
}

impl ScriptedRun {
    fn new(script: impl Fn(&ModelRequest, usize) -> ModelResponse + Send + Sync + 'static) -> Self {
        Self {
            script: Box::new(script),
            thread_requests: Mutex::default(),
        }
    }

    fn requests(&self) -> Vec<String> {
        self.thread_requests.lock().unwrap().clone()
    }
}

#[async_trait]
impl Provider for ScriptedRun {
    async fn stream(
        &self,
        request: &ModelRequest,
        _on_event: &mut (dyn FnMut(StreamEvent) + Send),
        _cancel: &CancellationToken,
    ) -> Result<ModelResponse, ProviderError> {
        if !request.system.starts_with("You are a Muon subagent") {
            self.thread_requests
                .lock()
                .unwrap()
                .push(serde_json::to_string(&request.messages).unwrap());
        }
        let steps = request
            .messages
            .iter()
            .filter(|m| m["role"] == "assistant")
            .count();
        Ok((self.script)(request, steps))
    }
}

/// Runs one thread turn in a plain folder with `model`, until the thread is idle.
/// No title calls, so the model sees only the agents' requests.
async fn run_thread(model: Arc<ScriptedRun>) -> (Vec<Envelope>, String) {
    let repo = tempfile::tempdir().unwrap();
    let home = tempfile::tempdir().unwrap();
    std::fs::write(
        home.path().join("settings.json"),
        r#"{ "threads.useWorktrees": false, "context.projectContext": false, "threads.autoTitle": false }"#,
    )
    .unwrap();
    let recorder = Arc::new(Recorder::default());
    let engine = Engine::open(
        home.path().to_path_buf(),
        bundled_extensions(),
        recorder.clone(),
    )
    .unwrap();
    use_model(&engine, model);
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
        .create_thread(NewThread::new(&project.id, "Build it", options))
        .await
        .unwrap();
    recorder
        .wait_for("thread idle", |e| is_idle(e, &thread))
        .await;
    (recorder.events(), thread)
}

fn say(text: &str) -> ModelResponse {
    reply(
        vec![json!({"type": "text", "text": text})],
        StopReason::EndTurn,
    )
}

fn calling(id: &str, name: &str, input: Value) -> ModelResponse {
    reply(vec![tool_use(id, name, input)], StopReason::ToolUse)
}

fn read_step(step: usize) -> ModelResponse {
    calling(
        &format!("r{step}"),
        "read_file",
        json!({"path": "notes.txt"}),
    )
}

const STEP_REMINDER: &str = "[Muon] You haven't updated your task list";
const TURN_END_REMINDER: &str = "[Muon] You're ending your turn";

#[tokio::test(flavor = "multi_thread")]
async fn agents_are_reminded_to_keep_their_tasks_current() {
    use super::tasks::upkeep::STEPS_BEFORE_REMINDER as N;

    // Plans, then reads for 2N - 1 steps without touching the list, then ends
    // its turn twice with task 1 still in progress.
    let model = Arc::new(ScriptedRun::new(|_, steps| match steps {
        0 => calling(
            "p1",
            "tasks",
            json!({"ops": [{"op": "set", "tasks": [
                {"title": "Write tests", "status": "in_progress"},
                {"title": "Ship it"}
            ]}]}),
        ),
        s if s < 2 * N => read_step(s),
        s if s == 2 * N => say("Done for now."),
        _ => say("Really done."),
    }));
    run_thread(model.clone()).await;
    let requests = model.requests();
    let reminders = |request: &str, what: &str| request.matches(what).count();

    // Reminded once after N calls without a `tasks` call, naming the task in progress...
    assert_eq!(reminders(&requests[N], STEP_REMINDER), 0);
    assert!(
        requests[N + 1].contains(&format!(
            r#"{STEP_REMINDER} in {N} steps; #1 \"Write tests\" is still in progress."#
        )),
        "{}",
        requests[N + 1]
    );
    // ...and not again before another N calls.
    assert_eq!(reminders(&requests[2 * N], STEP_REMINDER), 1);

    // Ending its turn, it's reminded once; ending again, the turn ends.
    assert_eq!(reminders(&requests[2 * N], TURN_END_REMINDER), 0);
    let last = requests.last().unwrap();
    assert_eq!(requests.len(), 2 * N + 2, "one extra step for the reminder");
    assert_eq!(reminders(last, TURN_END_REMINDER), 1);
    assert!(
        last.contains(r#"ending your turn while #1 \"Write tests\" is still in progress"#),
        "{last}"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn no_reminders_without_open_tasks() {
    use super::tasks::upkeep::STEPS_BEFORE_REMINDER as N;

    // A finished plan, then twice N steps, then a turn end: nothing to remind of.
    let model = Arc::new(ScriptedRun::new(|_, steps| match steps {
        0 => calling(
            "p1",
            "tasks",
            json!({"ops": [{"op": "set", "tasks": [
                {"title": "Look", "status": "done"},
                {"title": "Ask", "status": "blocked"}
            ]}]}),
        ),
        s if s <= 2 * N => read_step(s),
        _ => say("Done."),
    }));
    run_thread(model.clone()).await;
    let requests = model.requests();
    assert_eq!(requests.len(), 2 * N + 2);
    assert!(!requests.last().unwrap().contains("[Muon] You"));

    // Nor for an agent that keeps no list at all.
    let model = Arc::new(ScriptedRun::new(|_, steps| match steps {
        s if s < 2 * N => read_step(s),
        _ => say("Done."),
    }));
    run_thread(model.clone()).await;
    assert!(!model.requests().last().unwrap().contains("[Muon] You"));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_subagent_reminded_at_its_end_still_reports_its_reply() {
    // The subagent ends with its report while its task is in progress; reminded,
    // it marks the task done and ends with nothing more to say.
    let model = Arc::new(ScriptedRun::new(|request, steps| {
        if request.system.starts_with("You are a Muon subagent") {
            return match steps {
                0 => calling(
                    "s1",
                    "tasks",
                    json!({"ops": [{"op": "set", "tasks": [{"title": "Find it", "status": "in_progress"}]}]}),
                ),
                1 => say("Found it in src/lib.rs:12."),
                2 => calling(
                    "s2",
                    "tasks",
                    json!({"ops": [{"op": "update", "id": 1, "status": "done"}]}),
                ),
                _ => reply(vec![], StopReason::EndTurn),
            };
        }
        match steps {
            0 => calling(
                "d1",
                "task",
                json!({"description": "Find it", "prompt": "find it"}),
            ),
            _ => say("Done."),
        }
    }));
    let (events, _) = run_thread(model).await;
    let result = events
        .iter()
        .find_map(|e| match &e.event {
            AgentEvent::ToolFinished { result } if result.call_id == "d1" => Some(result.clone()),
            _ => None,
        })
        .unwrap();
    assert!(
        result.output.contains("Found it in src/lib.rs:12."),
        "{}",
        result.output
    );
    let settled = events.iter().any(|e| {
        matches!(&e.event, AgentEvent::TasksChanged { tasks, .. }
            if tasks.len() == 1 && tasks[0].status == crate::protocol::TaskStatus::Done)
    });
    assert!(settled, "the subagent marked its task done");
}

/// Names threads "Mermaid theme for dark mode" and then always keeps it;
/// answers agents with "ok". The first title waits for `release_title` when held.
/// Title calls to the model `retired` fail.
struct TitlingModel {
    title_requests: Mutex<Vec<String>>,
    held: tokio::sync::Semaphore,
}

impl TitlingModel {
    fn new(hold_first_title: bool) -> Self {
        Self {
            title_requests: Mutex::default(),
            held: tokio::sync::Semaphore::new(if hold_first_title { 0 } else { 1000 }),
        }
    }

    fn title_requests(&self) -> Vec<String> {
        self.title_requests.lock().unwrap().clone()
    }
}

#[async_trait]
impl Provider for TitlingModel {
    async fn stream(
        &self,
        request: &ModelRequest,
        _on_event: &mut (dyn FnMut(StreamEvent) + Send),
        _cancel: &CancellationToken,
    ) -> Result<ModelResponse, ProviderError> {
        if request.system != super::titles::SYSTEM {
            return Ok(reply(
                vec![json!({"type": "text", "text": "ok"})],
                StopReason::EndTurn,
            ));
        }
        assert!(request.tools.is_empty() && request.max_tokens.is_some());
        if request.model == "retired" {
            return Err(ProviderError::Api(
                "This model is no longer available".into(),
            ));
        }
        let prompt = request.messages[0]["content"][0]["text"]
            .as_str()
            .unwrap_or_default()
            .to_owned();
        self.title_requests.lock().unwrap().push(prompt.clone());
        let answer = if prompt.starts_with("Name the thread") {
            self.held.acquire().await.unwrap().forget();
            "\"Mermaid theme for dark mode.\""
        } else {
            "KEEP"
        };
        let mut response = reply(
            vec![json!({"type": "text", "text": answer})],
            StopReason::EndTurn,
        );
        response.usage.output_tokens = 5;
        Ok(response)
    }
}

/// An engine on a plain folder whose model is `model`, title calls included.
/// Bind every field: the folders are deleted when dropped.
struct Titling {
    engine: Engine,
    recorder: Arc<Recorder>,
    project: String,
    home: tempfile::TempDir,
    _repo: tempfile::TempDir,
}

async fn titling_engine(model: Arc<TitlingModel>, settings: Value) -> Titling {
    let repo = tempfile::tempdir().unwrap();
    let home = tempfile::tempdir().unwrap();
    // Auto-grouping makes a model call of its own, which would add to the token counts checked here.
    // So do next steps.
    let mut all = json!({ "threads.useWorktrees": false, "context.projectContext": false, "threads.autoGroup": false, "threads.suggestNextSteps": false });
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
    use_model_with_titles(&engine, model);
    let project = engine
        .add_project(repo.path().to_str().unwrap())
        .await
        .unwrap();
    Titling {
        engine,
        recorder,
        project: project.id,
        home,
        _repo: repo,
    }
}

async fn start_titled_thread(engine: &Engine, project: &str) -> String {
    let options = AgentOptions {
        model: "test".into(),
        effort: Effort::Low,
        mode: PermissionMode::FullAuto,
    };
    engine
        .create_thread(NewThread::new(
            project,
            "can you make the mermaid diagrams readable in dark mode? they're black on black",
            options,
        ))
        .await
        .unwrap()
}

/// Wait until `thread` has gone idle `turns` times.
async fn wait_for_turns(recorder: &Recorder, thread: &str, turns: usize) {
    let what = format!("{thread} to finish turn {turns}");
    recorder
        .wait_until(&what, |events| {
            let idle = events.iter().filter(|e| is_idle(e, thread)).count();
            (idle >= turns).then_some(())
        })
        .await;
}

fn titles_of(events: &[Envelope], thread: &str) -> Vec<(String, bool)> {
    events
        .iter()
        .filter(|e| e.agent_id == thread)
        .filter_map(|e| match &e.event {
            AgentEvent::Retitled { title, automatic } => Some((title.clone(), *automatic)),
            _ => None,
        })
        .collect()
}

#[tokio::test(flavor = "multi_thread")]
async fn threads_are_named_from_their_first_message_and_keep_it() {
    let model = Arc::new(TitlingModel::new(false));
    let Titling {
        engine,
        recorder,
        project,
        home,
        _repo,
    } = titling_engine(model.clone(), json!({})).await;
    let thread = start_titled_thread(&engine, &project).await;

    // The fallback from the first line shows until the model's title arrives.
    let spawned = recorder
        .wait_for("spawn", |e| {
            e.agent_id == thread && matches!(e.event, AgentEvent::Spawned { .. })
        })
        .await;
    let AgentEvent::Spawned { agent } = spawned.event else {
        unreachable!()
    };
    assert!(agent.title.starts_with("can you make the mermaid"));
    recorder
        .wait_for("title", |e| {
            e.agent_id == thread && matches!(e.event, AgentEvent::Retitled { .. })
        })
        .await;
    assert_eq!(
        titles_of(&recorder.events(), &thread),
        [("Mermaid theme for dark mode".to_owned(), true)]
    );
    assert!(model.title_requests()[0].contains("black on black"));

    // Turn 2 is reviewed, and the model keeps the title.
    wait_for_turns(&recorder, &thread, 1).await;
    engine
        .send_message(
            &thread,
            NewMessage::new("and the export button", crate::protocol::MessageMode::Queue),
        )
        .unwrap();
    wait_for_turns(&recorder, &thread, 2).await;
    // Two replies of 10 output tokens, two title calls of 5: all on the thread.
    recorder
        .wait_for("title tokens counted", |e| {
            e.agent_id == thread
                && matches!(e.event, AgentEvent::Usage { usage } if usage.output_tokens == 30)
        })
        .await;
    let requests = model.title_requests();
    assert_eq!(requests.len(), 2);
    assert!(requests[1].contains("\"Mermaid theme for dark mode\""));
    assert!(requests[1].contains("and the export button"));
    assert_eq!(titles_of(&recorder.events(), &thread).len(), 1, "kept");

    // Saved with the thread, so a restart shows it.
    engine.shutdown();
    let reopened = Engine::open(
        home.path().to_path_buf(),
        bundled_extensions(),
        Arc::new(Recorder::default()),
    )
    .unwrap();
    assert_eq!(
        reopened.inner.agent(&thread).unwrap().title(),
        "Mermaid theme for dark mode"
    );
    assert_eq!(titles_of(&reopened.snapshot(), &thread).len(), 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_failed_title_model_falls_back_to_the_threads_model() {
    let model = Arc::new(TitlingModel::new(false));
    let Titling {
        engine,
        recorder,
        project,
        home: _home,
        _repo,
    } = titling_engine(
        model.clone(),
        json!({ "threads.titleModel": "anthropic:retired" }),
    )
    .await;
    let thread = start_titled_thread(&engine, &project).await;
    recorder
        .wait_for("title", |e| {
            e.agent_id == thread && matches!(e.event, AgentEvent::Retitled { .. })
        })
        .await;
    assert_eq!(
        titles_of(&recorder.events(), &thread),
        [("Mermaid theme for dark mode".to_owned(), true)]
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_manual_rename_stops_automatic_titles() {
    let model = Arc::new(TitlingModel::new(true));
    let Titling {
        engine,
        recorder,
        project,
        home: _home,
        _repo,
    } = titling_engine(model.clone(), json!({})).await;
    let thread = start_titled_thread(&engine, &project).await;

    // Renamed while the first title is still being written.
    for _ in 0..500 {
        if !model.title_requests().is_empty() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    engine
        .rename_thread(&thread, "  Dark diagrams ")
        .await
        .unwrap();
    model.held.add_permits(1);
    // Replies cost 10 output tokens and title calls 5, so an odd multiple
    // of 5 means the title call has come back.
    recorder
        .wait_for("title tokens counted", |e| {
            e.agent_id == thread
                && matches!(e.event, AgentEvent::Usage { usage } if usage.output_tokens % 10 == 5)
        })
        .await;

    // Turn 2 would be reviewed, but the thread is locked.
    wait_for_turns(&recorder, &thread, 1).await;
    engine
        .send_message(
            &thread,
            NewMessage::new("now the export button", crate::protocol::MessageMode::Queue),
        )
        .unwrap();
    wait_for_turns(&recorder, &thread, 2).await;
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!(model.title_requests().len(), 1, "no review");
    assert_eq!(
        titles_of(&recorder.events(), &thread),
        [("Dark diagrams".to_owned(), false)]
    );
    assert_eq!(
        engine.inner.agent(&thread).unwrap().title(),
        "Dark diagrams"
    );
    let saved = engine.inner.store.threads();
    let record = saved.iter().find(|r| r.info.id == thread).unwrap();
    assert!(record.title_locked && record.info.title == "Dark diagrams");
}

#[tokio::test(flavor = "multi_thread")]
async fn turning_auto_titles_off_means_no_title_calls() {
    // Off from the start: the first line stays the title.
    let model = Arc::new(TitlingModel::new(false));
    let Titling {
        engine,
        recorder,
        project,
        home: _home,
        _repo,
    } = titling_engine(model.clone(), json!({ "threads.autoTitle": false })).await;
    let thread = start_titled_thread(&engine, &project).await;
    wait_for_turns(&recorder, &thread, 1).await;
    engine
        .send_message(
            &thread,
            NewMessage::new("and the export button", crate::protocol::MessageMode::Queue),
        )
        .unwrap();
    wait_for_turns(&recorder, &thread, 2).await;
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert!(model.title_requests().is_empty());
    assert!(titles_of(&recorder.events(), &thread).is_empty());

    // Turned off mid-thread: named once, then never asked again.
    let model = Arc::new(TitlingModel::new(false));
    let Titling {
        engine,
        recorder,
        project,
        home,
        _repo,
    } = titling_engine(model.clone(), json!({})).await;
    let thread = start_titled_thread(&engine, &project).await;
    recorder
        .wait_for("title", |e| {
            e.agent_id == thread && matches!(e.event, AgentEvent::Retitled { .. })
        })
        .await;
    wait_for_turns(&recorder, &thread, 1).await;
    std::fs::write(
        home.path().join("settings.json"),
        r#"{ "threads.useWorktrees": false, "context.projectContext": false, "threads.autoTitle": false }"#,
    )
    .unwrap();
    engine
        .send_message(
            &thread,
            NewMessage::new("and the export button", crate::protocol::MessageMode::Queue),
        )
        .unwrap();
    wait_for_turns(&recorder, &thread, 2).await;
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!(model.title_requests().len(), 1, "no review once off");
}

#[tokio::test(flavor = "multi_thread")]
async fn folders_group_threads_and_survive_a_restart() {
    let repo = tempfile::tempdir().unwrap();
    let home = tempfile::tempdir().unwrap();
    git(repo.path(), &["init", "-q", "-b", "main"]).await;
    git(repo.path(), &["config", "user.email", "t@example.com"]).await;
    git(repo.path(), &["config", "user.name", "t"]).await;
    git(
        repo.path(),
        &["commit", "-q", "--allow-empty", "-m", "init"],
    )
    .await;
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
        .create_thread(NewThread::new(&project.id, "Write docs", options))
        .await
        .unwrap();
    recorder
        .wait_for("thread idle", |e| is_idle(e, &thread))
        .await;

    let docs = engine.create_folder(&project.id, "Docs", None).unwrap();
    let api = engine
        .create_folder(&project.id, "API", Some(&docs.id))
        .unwrap();
    assert!(engine.create_folder(&project.id, "  ", None).is_err());
    assert!(
        engine
            .create_folder(&project.id, "X", Some("nope"))
            .is_err()
    );
    engine
        .rename_folder(&project.id, &docs.id, "Documentation")
        .unwrap();
    assert!(
        engine
            .move_folder(&project.id, &docs.id, Some(&api.id), 0)
            .is_err(),
        "a folder can't go inside its own subfolder"
    );
    assert!(
        engine
            .move_thread_to_folder(&thread, Some("nope"))
            .await
            .is_err()
    );
    engine
        .move_thread_to_folder(&thread, Some(&api.id))
        .await
        .unwrap();

    // Deleting a folder moves its threads up to its parent and keeps them.
    engine.delete_folder(&project.id, &api.id).await.unwrap();
    let folders = engine.folders(&project.id).unwrap();
    assert_eq!(folders.len(), 1);
    assert_eq!(folders[0].name, "Documentation");
    let moves: Vec<Option<String>> = recorder
        .events()
        .into_iter()
        .filter(|e| e.agent_id == thread)
        .filter_map(|e| match e.event {
            AgentEvent::MovedToFolder { folder_id } => Some(folder_id),
            _ => None,
        })
        .collect();
    assert_eq!(moves, [Some(api.id.clone()), Some(docs.id.clone())]);
    assert!(engine.inner.agent(&thread).is_ok());

    engine.shutdown();
    drop(engine);
    let reopened = Engine::open(
        home.path().to_path_buf(),
        bundled_extensions(),
        Arc::new(Recorder::default()),
    )
    .unwrap();
    let agent = reopened.inner.agent(&thread).unwrap();
    assert_eq!(
        agent.conversation.lock().await.folder_id.as_deref(),
        Some(docs.id.as_str())
    );
    assert_eq!(reopened.folders(&project.id).unwrap(), folders);
    // The UI rebuilds the same tree from the replayed log.
    let last_move = reopened
        .snapshot()
        .into_iter()
        .rev()
        .find_map(|e| match e.event {
            AgentEvent::MovedToFolder { folder_id } if e.agent_id == thread => Some(folder_id),
            _ => None,
        });
    assert_eq!(last_move, Some(Some(docs.id)));
}

struct GroupingModel {
    group_requests: Mutex<Vec<String>>,
    batch_reply: String,
    single_reply: String,
}

impl GroupingModel {
    fn new(batch_reply: &str, single_reply: &str) -> Self {
        Self {
            group_requests: Mutex::default(),
            batch_reply: batch_reply.into(),
            single_reply: single_reply.into(),
        }
    }

    fn group_requests(&self) -> Vec<String> {
        self.group_requests.lock().unwrap().clone()
    }
}

#[async_trait]
impl Provider for GroupingModel {
    async fn stream(
        &self,
        request: &ModelRequest,
        _on_event: &mut (dyn FnMut(StreamEvent) + Send),
        _cancel: &CancellationToken,
    ) -> Result<ModelResponse, ProviderError> {
        if request.system != super::auto_group::SYSTEM {
            return Ok(reply(
                vec![json!({"type": "text", "text": "ok"})],
                StopReason::EndTurn,
            ));
        }
        assert!(request.tools.is_empty() && request.max_tokens.is_some());
        let prompt = request.messages[0]["content"][0]["text"]
            .as_str()
            .unwrap_or_default()
            .to_owned();
        self.group_requests.lock().unwrap().push(prompt.clone());
        let answer = if prompt.starts_with("Organize these threads") {
            self.batch_reply.clone()
        } else {
            self.single_reply.clone()
        };
        let mut response = reply(
            vec![json!({"type": "text", "text": answer})],
            StopReason::EndTurn,
        );
        response.usage.output_tokens = 5;
        Ok(response)
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn auto_group_organizes_unlocked_threads_and_reuses_folders() {
    let repo = tempfile::tempdir().unwrap();
    let home = tempfile::tempdir().unwrap();
    std::fs::write(
        home.path().join("settings.json"),
        r#"{ "threads.useWorktrees": false, "context.projectContext": false, "threads.autoTitle": false, "threads.autoGroup": false }"#,
    )
    .unwrap();
    let recorder = Arc::new(Recorder::default());
    let engine = Engine::open(
        home.path().to_path_buf(),
        bundled_extensions(),
        recorder.clone(),
    )
    .unwrap();
    // Thread 1 (newest eligible) gets Tests / Unit; thread 2 gets existing UI (case-insensitive).
    let model = Arc::new(GroupingModel::new(
        r#"{"1": "Tests / Unit", "2": "ui"}"#,
        "Backend",
    ));
    use_model_with_titles(&engine, model.clone());
    let project = engine
        .add_project(repo.path().to_str().unwrap())
        .await
        .unwrap();
    let options = || AgentOptions {
        model: "test".into(),
        effort: Effort::Low,
        mode: PermissionMode::FullAuto,
    };

    let existing_ui = engine.create_folder(&project.id, "UI", None).unwrap();
    let t_ui = engine
        .create_thread(NewThread::new(
            &project.id,
            "Polish sidebar layout",
            options(),
        ))
        .await
        .unwrap();
    wait_for_turns(&recorder, &t_ui, 1).await;
    // Sleep 2ms so created_at ordering is deterministic across platforms.
    tokio::time::sleep(Duration::from_millis(2)).await;
    let t_tests = engine
        .create_thread(NewThread::new(
            &project.id,
            "Add unit tests for parser",
            options(),
        ))
        .await
        .unwrap();
    wait_for_turns(&recorder, &t_tests, 1).await;
    tokio::time::sleep(Duration::from_millis(2)).await;
    let t_manual = engine
        .create_thread(NewThread::new(
            &project.id,
            "Manual placement thread",
            options(),
        ))
        .await
        .unwrap();
    wait_for_turns(&recorder, &t_manual, 1).await;

    // Moving a thread by hand locks its folder so auto-group keeps it there.
    engine
        .move_thread_to_folder(&t_manual, Some(&existing_ui.id))
        .await
        .unwrap();

    let result = engine.auto_group_threads(&project.id).await.unwrap();
    assert_eq!(result.moved, 2);
    assert_eq!(result.folders_created, 2);

    let requests = model.group_requests();
    assert_eq!(requests.len(), 1);
    assert!(requests[0].contains("UI (e.g. Manual placement thread)"));
    assert!(!requests[0].contains("1. Manual placement thread"));

    let folders = engine.folders(&project.id).unwrap();
    let tests_folder = folders
        .iter()
        .find(|f| f.name == "Tests" && f.parent_id.is_none())
        .expect("Tests folder");
    let unit_folder = folders
        .iter()
        .find(|f| f.name == "Unit" && f.parent_id.as_deref() == Some(&tests_folder.id))
        .expect("Unit subfolder");

    assert_eq!(
        engine
            .inner
            .agent(&t_ui)
            .unwrap()
            .conversation
            .lock()
            .await
            .folder_id
            .as_deref(),
        Some(existing_ui.id.as_str())
    );
    assert!(
        !engine
            .inner
            .agent(&t_ui)
            .unwrap()
            .conversation
            .lock()
            .await
            .folder_locked,
        "auto-grouped threads stay unlocked"
    );
    assert_eq!(
        engine
            .inner
            .agent(&t_tests)
            .unwrap()
            .conversation
            .lock()
            .await
            .folder_id
            .as_deref(),
        Some(unit_folder.id.as_str())
    );
    assert!(
        engine
            .inner
            .agent(&t_manual)
            .unwrap()
            .conversation
            .lock()
            .await
            .folder_locked
    );

    // State persists across restart.
    engine.shutdown();
    drop(engine);
    let reopened = Engine::open(
        home.path().to_path_buf(),
        bundled_extensions(),
        Arc::new(Recorder::default()),
    )
    .unwrap();
    assert_eq!(
        reopened
            .inner
            .agent(&t_tests)
            .unwrap()
            .conversation
            .lock()
            .await
            .folder_id
            .as_deref(),
        Some(unit_folder.id.as_str())
    );
    assert!(
        reopened
            .inner
            .agent(&t_manual)
            .unwrap()
            .conversation
            .lock()
            .await
            .folder_locked
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn auto_group_setting_files_new_threads_only_when_enabled() {
    let repo = tempfile::tempdir().unwrap();
    let home = tempfile::tempdir().unwrap();
    std::fs::write(
        home.path().join("settings.json"),
        // Auto-grouping is on by default; these tests turn it on themselves when they want it.
        r#"{ "threads.useWorktrees": false, "context.projectContext": false, "threads.autoTitle": false, "threads.autoGroup": false }"#,
    )
    .unwrap();
    let recorder = Arc::new(Recorder::default());
    let engine = Engine::open(
        home.path().to_path_buf(),
        bundled_extensions(),
        recorder.clone(),
    )
    .unwrap();
    let model = Arc::new(GroupingModel::new("{}", "Backend"));
    use_model_with_titles(&engine, model.clone());
    let project = engine
        .add_project(repo.path().to_str().unwrap())
        .await
        .unwrap();
    let options = || AgentOptions {
        model: "test".into(),
        effort: Effort::Low,
        mode: PermissionMode::FullAuto,
    };

    // Turned off: no auto-group calls happen on a new thread.
    let first = engine
        .create_thread(NewThread::new(
            &project.id,
            "Fix database migrations",
            options(),
        ))
        .await
        .unwrap();
    wait_for_turns(&recorder, &first, 1).await;
    tokio::time::sleep(Duration::from_millis(150)).await;
    assert!(model.group_requests().is_empty());

    // Turn autoGroup on: the next thread is filed automatically.
    engine
        .set_preference("threads.autoGroup", Some(json!(true)))
        .unwrap();
    let second = engine
        .create_thread(NewThread::new(
            &project.id,
            "Add rate limiting to API",
            options(),
        ))
        .await
        .unwrap();
    recorder
        .wait_for("moved to Backend", |e| {
            e.agent_id == second
                && matches!(e.event, AgentEvent::MovedToFolder { folder_id: Some(_) })
        })
        .await;
    let folders = engine.folders(&project.id).unwrap();
    assert_eq!(folders.len(), 1);
    assert_eq!(folders[0].name, "Backend");
    let second_agent = engine.inner.agent(&second).unwrap();
    let conv = second_agent.conversation.lock().await;
    assert_eq!(conv.folder_id.as_deref(), Some(folders[0].id.as_str()));
    assert!(!conv.folder_locked);
}
