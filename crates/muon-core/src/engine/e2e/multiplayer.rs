//! Shared projects in the engine (docs/multiplayer/plan.md §3, WP3).
//!
//! First, that the seam between the loop and the project changes nothing
//! for people who never share: a single-member thread's model requests are
//! byte-identical to a recorded snapshot, and the loop runs against any
//! [`TurnHost`].

use std::path::Path;
use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use serde_json::{Value, json};
use tokio_util::sync::CancellationToken;

use super::{Recorder, SkipsTitles, bundled_extensions, is_idle, tool_use, wait_for_turns};
use crate::engine::turns::{
    LocalTurnHost, PauseReason, Step, StreamDelta, ToolCallRequest, ToolCallResult, TurnContext,
    TurnEnd, TurnHost,
};
use crate::engine::{Engine, NewMessage, NewThread, compaction};
use crate::protocol::{
    AgentEvent, AgentOptions, Effort, MessageMode, PermissionDecision, PermissionMode, Usage,
};
use crate::provider::{
    ModelRequest, ModelResponse, Provider, ProviderError, StopReason, StreamEvent,
};

const SNAPSHOT: &str = "src/engine/e2e/snapshots/single_member_requests.txt";

/// Every model request a scripted run sends, rendered whole. A system
/// prompt or tool list equal to the previous request's is written once.
#[derive(Default)]
struct Requests {
    rendered: Mutex<Vec<String>>,
    /// The system prompts and tool lists written so far.
    seen: Mutex<(Vec<String>, Vec<String>)>,
}

impl Requests {
    fn record(&self, request: &ModelRequest) {
        let tools = serde_json::to_string_pretty(&request.tools).unwrap();
        let mut seen = self.seen.lock().unwrap();
        let system = written_as(&mut seen.0, &request.system);
        let tool_list = written_as(&mut seen.1, &tools);
        let mut out = String::new();
        out.push_str(&format!("model: {}\n", request.model));
        out.push_str(&format!("effort: {:?}\n", request.effort));
        out.push_str(&format!(
            "compact_at_tokens: {:?}\n",
            request.compact_at_tokens
        ));
        out.push_str(&format!(
            "clear_tool_outputs: {:?}\n",
            request.clear_tool_outputs
        ));
        out.push_str(&format!("long_cache: {}\n", request.long_cache));
        out.push_str(&format!("cache_key: {:?}\n", request.cache_key));
        out.push_str(&format!("max_tokens: {:?}\n", request.max_tokens));
        out.push_str(&format!("server_tools: {:?}\n", request.server_tools));
        out.push_str(&format!("system: {system}\n"));
        out.push_str(&format!("tools: {tool_list}\n"));
        let messages = serde_json::to_string_pretty(&request.messages).unwrap();
        out.push_str(&format!("messages:\n{messages}\n"));
        self.rendered.lock().unwrap().push(out);
    }

    /// Everything recorded, with the run's temporary paths and random ids
    /// replaced so the text is the same on every run.
    fn normalized(&self, dirs: &[&Path]) -> String {
        let mut text = String::new();
        for (n, request) in self.rendered.lock().unwrap().iter().enumerate() {
            text.push_str(&format!("===== request {n}\n{request}"));
        }
        for dir in dirs {
            let canonical = dir.canonicalize().unwrap();
            for path in [canonical.as_path(), *dir] {
                text = text.replace(path.to_str().unwrap(), "<tmp>");
            }
        }
        let ids = regex::Regex::new(r"\b([a-z])_[0-9a-f]{12}\b").unwrap();
        without_own_skills(&ids.replace_all(&text, "${1}_<id>"))
    }
}

/// `text` in full the first time, and its number after that.
fn written_as(seen: &mut Vec<String>, text: &str) -> String {
    match seen.iter().position(|s| s == text) {
        Some(n) => format!("#{n}"),
        None => {
            seen.push(text.to_owned());
            format!("#{}\n{text}", seen.len() - 1)
        }
    }
}

/// `text` without the skills of whoever runs the test (`~/.claude/skills`
/// is read from the real home), so the snapshot is the same on every machine.
fn without_own_skills(text: &str) -> String {
    let empty = tempfile::tempdir().unwrap();
    let own = crate::skills::discover(empty.path(), empty.path(), &[]);
    text.lines()
        .filter(|line| {
            let trimmed = line.trim();
            !own.iter().any(|skill| {
                trimmed.starts_with(&format!("- {}: ", skill.name))
                    || trimmed.trim_end_matches(',') == format!("\"{}\"", skill.name)
            })
        })
        .map(|line| format!("{line}\n"))
        .collect()
}

fn reply(content: Vec<Value>, stop_reason: StopReason, input_tokens: u64) -> ModelResponse {
    ModelResponse {
        content,
        stop_reason,
        usage: Usage {
            input_tokens,
            output_tokens: 10,
            ..Usage::default()
        },
        invalid_tool_inputs: Default::default(),
        rate_limits: Vec::new(),
    }
}

/// A thread that reads, writes and delegates in parallel, runs a command
/// that needs approval (steered meanwhile), answers, and then gets a second
/// message. Its subagent reports at once.
struct Toolsmith(Arc<Requests>);

#[async_trait]
impl Provider for Toolsmith {
    async fn stream(
        &self,
        request: &ModelRequest,
        _on_event: &mut (dyn FnMut(StreamEvent) + Send),
        _cancel: &CancellationToken,
    ) -> Result<ModelResponse, ProviderError> {
        self.0.record(request);
        if request.system.starts_with("You are a Muon subagent") {
            let report = json!({ "type": "text", "text": "The API has two routes." });
            return Ok(reply(vec![report], StopReason::EndTurn, 100));
        }
        let steps = request
            .messages
            .iter()
            .filter(|m| m["role"] == "assistant")
            .count();
        Ok(match steps {
            0 => reply(
                vec![
                    json!({ "type": "text", "text": "Starting." }),
                    tool_use("r1", "read_file", json!({ "path": "README.md" })),
                    tool_use(
                        "t1",
                        "task",
                        json!({ "description": "Map the API", "prompt": "map api" }),
                    ),
                    tool_use(
                        "w1",
                        "write_file",
                        json!({ "path": "notes.txt", "content": "notes\n" }),
                    ),
                ],
                StopReason::ToolUse,
                1_000,
            ),
            1 => reply(
                vec![tool_use(
                    "b1",
                    "bash",
                    json!({ "command": "touch deployed.txt" }),
                )],
                StopReason::ToolUse,
                1_200,
            ),
            2 => reply(
                vec![json!({ "type": "text", "text": "All done." })],
                StopReason::EndTurn,
                1_400,
            ),
            _ => reply(
                vec![json!({ "type": "text", "text": "You're welcome." })],
                StopReason::EndTurn,
                1_500,
            ),
        })
    }
}

async fn open_engine(home: &Path, settings: Value) -> (Engine, Arc<Recorder>) {
    std::fs::write(home.join("settings.json"), settings.to_string()).unwrap();
    let recorder = Arc::new(Recorder::default());
    let engine = Engine::open(home.to_path_buf(), bundled_extensions(), recorder.clone()).unwrap();
    (engine, recorder)
}

async fn run_toolsmith(requests: Arc<Requests>) -> String {
    let repo = tempfile::tempdir().unwrap();
    let home = tempfile::tempdir().unwrap();
    std::fs::write(repo.path().join("README.md"), "hello\n").unwrap();
    let settings = json!({ "context.projectContext": false, "threads.useWorktrees": false });
    let (engine, recorder) = open_engine(home.path(), settings).await;
    super::use_model(&engine, Arc::new(Toolsmith(requests.clone())));
    let project = engine
        .add_project(repo.path().to_str().unwrap())
        .await
        .unwrap();
    let options = AgentOptions {
        model: "test".into(),
        effort: Effort::Low,
        mode: PermissionMode::AutoEdit,
    };
    let thread = engine
        .create_thread(NewThread::new(&project.id, "Build the feature", options))
        .await
        .unwrap();

    // `touch` isn't read-only, so it asks; a steering message arrives meanwhile.
    let asked = recorder
        .wait_for("permission request", |e| {
            matches!(e.event, AgentEvent::PermissionRequested { .. })
        })
        .await;
    let AgentEvent::PermissionRequested { request } = asked.event else {
        unreachable!()
    };
    engine
        .send_message(
            &thread,
            NewMessage::new("also update the docs", MessageMode::Steer),
        )
        .unwrap();
    recorder
        .wait_for("message pending", |e| {
            e.agent_id == thread && matches!(e.event, AgentEvent::MessageQueued { .. })
        })
        .await;
    engine
        .resolve_permission(&request.id, PermissionDecision::AllowOnce)
        .unwrap();
    wait_for_turns(&recorder, &thread, 1).await;

    engine
        .send_message(&thread, NewMessage::new("thanks", MessageMode::Queue))
        .unwrap();
    wait_for_turns(&recorder, &thread, 2).await;
    engine.shutdown();
    requests.normalized(&[repo.path(), home.path()])
}

/// A thread on a model without server-side compaction that passes its
/// window, so Muon summarizes with the fast model.
struct Compacting(Arc<Requests>);

#[async_trait]
impl Provider for Compacting {
    async fn stream(
        &self,
        request: &ModelRequest,
        _on_event: &mut (dyn FnMut(StreamEvent) + Send),
        _cancel: &CancellationToken,
    ) -> Result<ModelResponse, ProviderError> {
        self.0.record(request);
        if request.system == compaction::SYSTEM {
            let summary = json!({ "type": "text", "text": "<summary>A parser.</summary>" });
            return Ok(reply(vec![summary], StopReason::EndTurn, 1_000));
        }
        let steps = request
            .messages
            .iter()
            .filter(|m| m["role"] == "assistant")
            .count();
        Ok(match steps {
            0 => reply(
                vec![tool_use(
                    "w1",
                    "write_file",
                    json!({ "path": "notes.txt", "content": "x".repeat(20_000) }),
                )],
                StopReason::ToolUse,
                1_000,
            ),
            1 => reply(
                vec![tool_use(
                    "w2",
                    "write_file",
                    json!({ "path": "notes.txt", "content": "v2" }),
                )],
                StopReason::ToolUse,
                17_000,
            ),
            _ => reply(
                vec![json!({ "type": "text", "text": "Done." })],
                StopReason::EndTurn,
                0,
            ),
        })
    }
}

async fn run_compacting(requests: Arc<Requests>) -> String {
    let repo = tempfile::tempdir().unwrap();
    let home = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(home.path().join("providers")).unwrap();
    let provider = json!({
        "id": "scripted", "name": "Scripted", "api": "openai-responses",
        "baseUrl": "http://localhost:1", "auth": null,
        "modelList": "none", "models": ["big", "small"],
        "tiers": { "frontier": ["big"], "fast": ["small"] },
        "modelHints": [{ "match": "*", "contextWindow": 20_000 }],
    });
    std::fs::write(
        home.path().join("providers/scripted.json"),
        provider.to_string(),
    )
    .unwrap();
    let settings = json!({
        "context.projectContext": false,
        "threads.useWorktrees": false,
        "agent.smartModels": true,
    });
    let (engine, recorder) = open_engine(home.path(), settings).await;
    {
        let model: Arc<dyn Provider> = Arc::new(Compacting(requests.clone()));
        let mut providers = engine.inner.providers.write().unwrap();
        *providers = Arc::new(providers.with_provider("scripted", Arc::new(SkipsTitles(model))));
    }
    let project = engine
        .add_project(repo.path().to_str().unwrap())
        .await
        .unwrap();
    let options = AgentOptions {
        model: "scripted:big".into(),
        effort: Effort::High,
        mode: PermissionMode::FullAuto,
    };
    let thread = engine
        .create_thread(NewThread::new(&project.id, "Build the parser", options))
        .await
        .unwrap();
    recorder
        .wait_for("thread idle", |e| is_idle(e, &thread))
        .await;
    engine.shutdown();
    requests.normalized(&[repo.path(), home.path()])
}

/// The seam changes nothing for one person: every request of a run that
/// touches tools, approvals, steering, a subagent and compaction is
/// byte-identical to the snapshot taken before the seam existed. Run with
/// `MUON_UPDATE_SNAPSHOTS=1` to record it again, only for an intended change.
#[tokio::test(flavor = "multi_thread")]
async fn a_single_member_threads_requests_are_unchanged() {
    let mut text = run_toolsmith(Arc::default()).await;
    text.push_str("\n#################### compaction\n");
    text.push_str(&run_compacting(Arc::default()).await);

    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join(SNAPSHOT);
    if std::env::var_os("MUON_UPDATE_SNAPSHOTS").is_some() {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, &text).unwrap();
        return;
    }
    let expected = std::fs::read_to_string(&path).expect("the snapshot is recorded");
    if text != expected {
        let actual = path.with_extension("actual.txt");
        std::fs::write(&actual, &text).unwrap();
        panic!(
            "model requests changed; compare {} with {}",
            path.display(),
            actual.display()
        );
    }
}

/// A host that notes what the loop asks of it and leaves the work to this
/// engine's own.
struct Watching {
    local: LocalTurnHost,
    asked: Mutex<Vec<String>>,
}

impl Watching {
    fn note(&self, what: impl Into<String>) {
        self.asked.lock().unwrap().push(what.into());
    }
}

#[async_trait]
impl TurnHost for Watching {
    async fn context(&self, after: Option<u64>) -> anyhow::Result<TurnContext> {
        self.note(format!("context {after:?}"));
        self.local.context(after).await
    }
    async fn tool_call(&self, call: ToolCallRequest) -> anyhow::Result<ToolCallResult> {
        self.note(format!("tool_call {}", call.name));
        self.local.tool_call(call).await
    }
    async fn step(&self, step: Step) -> anyhow::Result<()> {
        self.note(format!("step {}", step.index));
        self.local.step(step).await
    }
    fn stream(&self, delta: StreamDelta) {
        self.local.stream(delta)
    }
    async fn pause(&self, reason: PauseReason) -> anyhow::Result<()> {
        self.local.pause(reason).await
    }
    async fn end(&self, end: TurnEnd) -> anyhow::Result<()> {
        self.note(format!("end {end:?}"));
        self.local.end(end).await
    }
    async fn goes_on(&self, cut_off: bool) -> anyhow::Result<bool> {
        self.local.goes_on(cut_off).await
    }
}

/// Reads a file, then answers.
struct Reader;

#[async_trait]
impl Provider for Reader {
    async fn stream(
        &self,
        request: &ModelRequest,
        _on_event: &mut (dyn FnMut(StreamEvent) + Send),
        _cancel: &CancellationToken,
    ) -> Result<ModelResponse, ProviderError> {
        let last = request.messages.last().unwrap();
        Ok(match last["content"][0]["type"].as_str() {
            Some("tool_result") => reply(
                vec![json!({ "type": "text", "text": "It says hello." })],
                StopReason::EndTurn,
                10,
            ),
            _ => reply(
                vec![tool_use("r1", "read_file", json!({ "path": "README.md" }))],
                StopReason::ToolUse,
                10,
            ),
        })
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_turn_runs_against_any_turn_host() {
    let repo = tempfile::tempdir().unwrap();
    let home = tempfile::tempdir().unwrap();
    std::fs::write(repo.path().join("README.md"), "hello\n").unwrap();
    let settings = json!({ "context.projectContext": false, "threads.useWorktrees": false });
    let (engine, recorder) = open_engine(home.path(), settings).await;
    super::use_model(&engine, Arc::new(Reader));
    let project = engine
        .add_project(repo.path().to_str().unwrap())
        .await
        .unwrap();
    let options = AgentOptions {
        model: "test".into(),
        effort: Effort::Low,
        mode: PermissionMode::AutoEdit,
    };
    let thread = engine
        .create_thread(NewThread::new(
            &project.id,
            "What's in the README?",
            options,
        ))
        .await
        .unwrap();
    wait_for_turns(&recorder, &thread, 1).await;

    let agent = engine.inner.agent(&thread).unwrap();
    agent.conversation.lock().await.push_user_text("And again?");
    let host = Arc::new(Watching {
        local: LocalTurnHost::new(&engine.inner, &agent, agent.turn_token()),
        asked: Mutex::default(),
    });
    engine.run_turn_with(&thread, host.clone()).await.unwrap();

    let asked = host.asked.lock().unwrap().clone();
    assert_eq!(
        asked,
        [
            "context None",
            "step 0",
            "tool_call read_file",
            "context Some(6)",
            "step 1",
            "end Done",
        ]
    );
    // The host recorded the call's result and the answer.
    let messages = agent.conversation.lock().await.messages.clone();
    assert_eq!(messages.len(), 8);
    assert_eq!(messages[6]["content"][0]["tool_use_id"], "r1");
    assert_eq!(messages[7]["content"][0]["text"], "It says hello.");
    engine.shutdown();
}
