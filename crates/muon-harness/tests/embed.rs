//! The harness embedded the way an app other than Muon would use it: a model API of its own
//! (scripted here), a project in a temporary folder that runs the read-only tools, and an agent
//! that records what the loop tells it. Only the public API, without the `testing` feature.

use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use anyhow::Result;
use async_trait::async_trait;
use muon_harness::compaction::ContextState;
use muon_harness::processes::{Owner, Processes, Scope};
use muon_harness::provider::{
    ContributedProvider, ModelRequest, ModelResponse, Provider, ProviderError, Registry,
    ServerToolEvent, ServerToolRequest, Sources, StopReason, StreamEvent,
};
use muon_harness::tools::{Roots, ToolContext, ToolSet, shell_env};
use muon_harness::turns::{
    Step, StreamDelta, ToolCallRequest, ToolCallResult, TurnContext, TurnEnd, append_step,
};
use muon_harness::{LoopAgent, LoopSettings, TurnHost, run_loop};
use muon_protocol::{
    AgentEvent, AgentOptions, AgentStatus, Effort, PauseReason, PermissionMode, RateLimit, Task,
    Usage,
};
use serde_json::{Value, json};
use tokio_util::sync::CancellationToken;

/// A model API that answers each request with the next reply of a script.
struct Scripted {
    replies: Mutex<Vec<Vec<Value>>>,
}

#[async_trait]
impl Provider for Scripted {
    async fn stream(
        &self,
        _request: &ModelRequest,
        on_event: &mut (dyn FnMut(StreamEvent) + Send),
        _cancel: &CancellationToken,
    ) -> Result<ModelResponse, ProviderError> {
        let content = self.replies.lock().unwrap().remove(0);
        for block in content.iter().filter(|b| b["type"] == "text") {
            on_event(StreamEvent::TextDelta(
                block["text"].as_str().unwrap().into(),
            ));
        }
        let calls = content.iter().any(|b| b["type"] == "tool_use");
        Ok(ModelResponse {
            content,
            stop_reason: if calls {
                StopReason::ToolUse
            } else {
                StopReason::EndTurn
            },
            usage: Usage::default(),
            invalid_tool_inputs: Default::default(),
            rate_limits: Vec::new(),
            duration_ms: 0,
        })
    }
}

/// A project in a folder: its history in memory, the read-only tools, and what happened, in order.
struct Project {
    tools: ToolSet,
    context: ToolContext,
    history: Mutex<Vec<Value>>,
    log: Mutex<Vec<String>>,
}

impl Project {
    fn new(dir: &Path, message: &str) -> Self {
        let roots = Roots {
            cwd: dir.to_path_buf(),
            artifacts: dir.join(".artifacts"),
        };
        let processes = Scope {
            processes: Processes::new(Arc::new(())),
            owner: Owner {
                agent: "agent".into(),
                thread: "agent".into(),
                call: None,
            },
            cwd: roots.cwd.clone(),
            env: shell_env(&roots),
            log_dir: dir.join(".processes"),
        };
        let context = ToolContext {
            roots,
            cancel: CancellationToken::new(),
            command_timeout: Duration::from_secs(30),
            processes,
            reads: None,
        };
        Self {
            tools: ToolSet::read_only(),
            context,
            history: Mutex::new(vec![json!({ "role": "user", "content": message })]),
            log: Mutex::default(),
        }
    }

    fn log(&self, line: String) {
        self.log.lock().unwrap().push(line);
    }
}

#[async_trait]
impl TurnHost for Project {
    async fn context(&self, after: Option<u64>) -> Result<TurnContext> {
        let history = self.history.lock().unwrap();
        let from = after.map_or(0, |at| at as usize);
        Ok(TurnContext {
            system: "You answer questions about the files in the project.".into(),
            tools: self.tools.definitions(false),
            history: history[from..].to_vec(),
            at: history.len() as u64,
        })
    }

    async fn tool_call(&self, call: ToolCallRequest) -> Result<ToolCallResult> {
        let tool = self.tools.get(&call.name).expect("a read-only tool");
        let output = tool.run(call.input, &self.context).await;
        self.log(format!("tool_result {}", output.content.trim()));
        let result = json!({
            "type": "tool_result",
            "tool_use_id": call.call_id,
            "content": output.content,
            "is_error": !output.ok,
        });
        let message = json!({ "role": "user", "content": [result] });
        self.history.lock().unwrap().push(message);
        Ok(ToolCallResult {
            ok: output.ok,
            content: json!(output.content),
            summary: output.summary,
        })
    }

    async fn step(&self, step: Step) -> Result<()> {
        for block in &step.content {
            match block["type"].as_str() {
                Some("tool_use") => self.log(format!("tool_use {}", block["name"])),
                Some("text") => self.log(format!("text {}", block["text"])),
                _ => {}
            }
        }
        append_step(&mut self.history.lock().unwrap(), step.content);
        Ok(())
    }

    fn stream(&self, _delta: StreamDelta) {}

    async fn pause(&self, _reason: PauseReason) -> Result<()> {
        Ok(())
    }

    async fn end(&self, end: TurnEnd) -> Result<()> {
        self.log(format!("end {end:?}"));
        Ok(())
    }
}

/// An agent that keeps every status and event the loop reports.
struct Recorder {
    providers: Arc<Registry>,
    context: Mutex<ContextState>,
    statuses: Mutex<Vec<AgentStatus>>,
    events: Mutex<Vec<AgentEvent>>,
}

impl LoopAgent for Recorder {
    fn id(&self) -> &str {
        "agent"
    }

    fn options(&self) -> AgentOptions {
        AgentOptions {
            model: "scripted:model".into(),
            effort: Effort::Low,
            mode: PermissionMode::FullAuto,
        }
    }

    fn providers(&self) -> Arc<Registry> {
        self.providers.clone()
    }

    fn settings(&self) -> LoopSettings {
        LoopSettings {
            cache_duration: "5m".into(),
            compact_at_tokens: 100_000,
            smart_compaction: true,
            smart_models: false,
            show_reasoning: false,
        }
    }

    fn server_tools(&self) -> Vec<ServerToolRequest> {
        Vec::new()
    }

    fn context(&self) -> &Mutex<ContextState> {
        &self.context
    }

    fn tasks(&self) -> Vec<Task> {
        Vec::new()
    }

    fn forget_reads(&self) {}

    fn set_status(&self, status: AgentStatus, _activity: Option<String>) {
        self.statuses.lock().unwrap().push(status);
    }

    fn emit(&self, event: AgentEvent) {
        self.events.lock().unwrap().push(event);
    }

    fn server_tool(&self, _event: ServerToolEvent) {}

    fn provider_replied(&self, _provider: &str, _rate_limits: &[RateLimit]) {}

    fn model_call(&self, _model: &str, _duration_ms: u64, _usage: &Usage, _error: Option<&str>) {
    }
}

/// The model's API, from a provider file an extension would contribute, served by `provider`.
fn registry(provider: Scripted) -> Registry {
    let definition = json!({
        "id": "scripted",
        "name": "Scripted",
        "api": "openai-chat",
        "baseUrl": "http://127.0.0.1:9/v1",
        "auth": null,
        "modelList": "none",
        "models": ["model"],
    });
    let keys = Default::default();
    let user_dir = tempfile::tempdir().unwrap();
    let registry = Registry::load(&Sources {
        contributed: &[ContributedProvider {
            extension_id: "acme.scripted".into(),
            bundled: false,
            path: "scripted.json".into(),
            json: definition.to_string(),
        }],
        user_dir: user_dir.path(),
        keys: &keys,
        commands: &Default::default(),
        cached_models: &|_: &str| None,
    });
    registry.with_provider("scripted", Arc::new(provider))
}

#[tokio::test]
async fn an_embedder_runs_a_turn_with_its_own_model_and_project() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("notes.txt"), "The launch is on Tuesday.\n").unwrap();
    let model = Scripted {
        replies: Mutex::new(vec![
            vec![json!({
                "type": "tool_use",
                "id": "call_1",
                "name": "read_file",
                "input": { "path": "notes.txt" },
            })],
            vec![json!({ "type": "text", "text": "The launch is on Tuesday." })],
        ]),
    };
    let agent = Recorder {
        providers: Arc::new(registry(model)),
        context: Mutex::default(),
        statuses: Mutex::default(),
        events: Mutex::default(),
    };
    let project = Project::new(dir.path(), "When is the launch?");

    let ran = run_loop(&agent, &project, &CancellationToken::new()).await;

    assert!(ran.is_ok(), "{:?}", ran.err().map(|e| e.reason()));
    let log = project.log.lock().unwrap().clone();
    assert_eq!(log.len(), 4, "{log:?}");
    assert_eq!(log[0], "tool_use \"read_file\"");
    assert!(
        log[1].starts_with("tool_result") && log[1].contains("The launch is on Tuesday."),
        "{log:?}"
    );
    assert_eq!(log[2], "text \"The launch is on Tuesday.\"");
    assert_eq!(log[3], "end Done");
    assert!(
        agent
            .statuses
            .lock()
            .unwrap()
            .contains(&AgentStatus::Thinking)
    );
    let history = project.history.lock().unwrap();
    assert_eq!(
        history.len(),
        4,
        "the question, the call, its result, the answer"
    );
}
