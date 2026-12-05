//! Client-side compaction: a thread on a model without server-side
//! compaction passes the threshold, its earlier turns are summarized by the
//! provider's fast model, and the next request starts from the summary.
//! Storage keeps everything; a failed summary falls back to trimming; and
//! the thread can then switch to Claude.

use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use serde_json::{Value, json};
use tokio_util::sync::CancellationToken;

use super::{Recorder, SkipsTitles, bundled_extensions, is_idle, tool_use};
use crate::engine::{Engine, compaction};
use crate::protocol::{AgentEvent, AgentOptions, Effort, MessageMode, PermissionMode, Usage};
use crate::provider::{
    ListedModel, ModelRequest, ModelResponse, Provider, ProviderError, StopReason, StreamEvent,
    for_anthropic, visible_start,
};

const THREAD_MODEL: &str = "scripted:big";
/// 80% of the 20k-token window the provider file gives: 16k tokens.
const PROMPT_REPORTED_AFTER_ROUND_TWO: u64 = 17_000;
const SUMMARY: &str = "The user wants a parser; notes.txt was written twice.";

/// A provider whose models have a small context window, a fast tier, and
/// prices, speaking `api`.
fn provider_file(api: &str) -> String {
    json!({
        "id": "scripted", "name": "Scripted", "api": api,
        "baseUrl": "http://localhost:1", "auth": null,
        "modelList": "none", "models": ["big", "small"],
        "tiers": { "frontier": ["big"], "fast": ["small"] },
        "modelHints": [
            { "match": "*", "contextWindow": 20_000 },
            { "match": "big", "pricing": { "input": 10, "output": 50 } },
            { "match": "small", "pricing": { "input": 1, "output": 5 } },
        ],
    })
    .to_string()
}

fn response(content: Vec<Value>, stop_reason: StopReason, input_tokens: u64) -> ModelResponse {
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

/// Two tool rounds (the first one big, the second reporting a prompt past
/// the threshold), then an answer. Summary requests get `SUMMARY`, or fail.
#[derive(Default)]
struct ScriptedThread {
    summaries_fail: bool,
    /// The model of each summary request, and its prompt.
    summary_requests: Mutex<Vec<(String, String)>>,
    /// The history of each of the thread's own requests.
    requests: Mutex<Vec<Vec<Value>>>,
}

#[async_trait]
impl Provider for ScriptedThread {
    async fn stream(
        &self,
        request: &ModelRequest,
        _on_event: &mut (dyn FnMut(StreamEvent) + Send),
        _cancel: &CancellationToken,
    ) -> Result<ModelResponse, ProviderError> {
        if request.system == compaction::SYSTEM {
            let prompt = request.messages[0]["content"][0]["text"]
                .as_str()
                .unwrap_or_default()
                .to_owned();
            self.summary_requests
                .lock()
                .unwrap()
                .push((request.model.clone(), prompt));
            if self.summaries_fail {
                return Err(ProviderError::Api("overloaded".into()));
            }
            let summary =
                json!({ "type": "text", "text": format!("<summary>{SUMMARY}</summary>") });
            return Ok(response(vec![summary], StopReason::EndTurn, 1_000));
        }
        let mut requests = self.requests.lock().unwrap();
        requests.push(request.messages.clone());
        Ok(match requests.len() {
            1 => response(
                vec![
                    json!({ "type": "muon_provider_state", "provider": "scripted", "state": { "old_state": 1 } }),
                    tool_use(
                        "w1",
                        "write_file",
                        json!({ "path": "notes.txt", "content": "x".repeat(20_000) }),
                    ),
                ],
                StopReason::ToolUse,
                1_000,
            ),
            2 => response(
                vec![tool_use(
                    "w2",
                    "write_file",
                    json!({ "path": "notes.txt", "content": "v2" }),
                )],
                StopReason::ToolUse,
                PROMPT_REPORTED_AFTER_ROUND_TWO,
            ),
            _ => response(
                vec![json!({ "type": "text", "text": "Done." })],
                StopReason::EndTurn,
                0,
            ),
        })
    }
}

/// Checks each Claude request after the switch, as the Anthropic translator
/// would send it.
#[derive(Default)]
struct ClaudeAfterSwitch {
    sent: Mutex<Vec<Vec<Value>>>,
}

#[async_trait]
impl Provider for ClaudeAfterSwitch {
    async fn stream(
        &self,
        request: &ModelRequest,
        _on_event: &mut (dyn FnMut(StreamEvent) + Send),
        _cancel: &CancellationToken,
    ) -> Result<ModelResponse, ProviderError> {
        self.sent
            .lock()
            .unwrap()
            .push(for_anthropic(&request.messages).into_owned());
        Ok(response(
            vec![json!({ "type": "text", "text": "Continuing." })],
            StopReason::EndTurn,
            0,
        ))
    }
}

struct Run {
    engine: Engine,
    recorder: Arc<Recorder>,
    model: Arc<ScriptedThread>,
    thread: String,
    _dirs: (tempfile::TempDir, tempfile::TempDir),
}

async fn run_thread(api: &str, summaries_fail: bool) -> Run {
    let repo = tempfile::tempdir().unwrap();
    let home = tempfile::tempdir().unwrap();
    let settings = json!({
        "context.projectContext": false,
        "threads.useWorktrees": false,
        "agent.smartModels": true,
    });
    std::fs::write(home.path().join("settings.json"), settings.to_string()).unwrap();
    std::fs::create_dir_all(home.path().join("providers")).unwrap();
    std::fs::write(
        home.path().join("providers/scripted.json"),
        provider_file(api),
    )
    .unwrap();
    let recorder = Arc::new(Recorder::default());
    let engine = Engine::open(
        home.path().to_path_buf(),
        bundled_extensions(),
        recorder.clone(),
    )
    .unwrap();
    let model = Arc::new(ScriptedThread {
        summaries_fail,
        ..ScriptedThread::default()
    });
    {
        let mut providers = engine.inner.providers.write().unwrap();
        let scripted: Arc<dyn Provider> = Arc::new(SkipsTitles(model.clone() as Arc<dyn Provider>));
        *providers = Arc::new(providers.with_provider("scripted", scripted));
    }
    let project = engine
        .add_project(repo.path().to_str().unwrap())
        .await
        .unwrap();
    let options = AgentOptions {
        model: THREAD_MODEL.into(),
        effort: Effort::High,
        mode: PermissionMode::FullAuto,
    };
    let thread = engine
        .create_thread(&project.id, "Build the parser", options)
        .await
        .unwrap();
    recorder
        .wait_for("thread idle", |e| is_idle(e, &thread))
        .await;
    Run {
        engine,
        recorder,
        model,
        thread,
        _dirs: (repo, home),
    }
}

fn compactions(run: &Run) -> Vec<Option<String>> {
    run.recorder
        .events()
        .into_iter()
        .filter(|e| e.agent_id == run.thread)
        .filter_map(|e| match e.event {
            AgentEvent::Compacted { summary } => Some(summary),
            _ => None,
        })
        .collect()
}

async fn stored_messages(run: &Run) -> Vec<Value> {
    let agent = run.engine.inner.agent(&run.thread).unwrap();
    let messages = agent.conversation.lock().await.messages.clone();
    messages
}

async fn compacts_with_the_fast_model(api: &str) -> Run {
    let run = run_thread(api, false).await;

    // One summary, by the fast model, of the turns before the last round.
    let summaries = run.model.summary_requests.lock().unwrap().clone();
    assert_eq!(summaries.len(), 1, "{api}: one compaction");
    let (model, prompt) = &summaries[0];
    assert_eq!(model, "small");
    assert!(prompt.contains("Build the parser") && prompt.contains("Called write_file"));
    assert!(
        !prompt.contains("old_state"),
        "provider state isn't summarized"
    );
    assert!(
        !prompt.contains("\"v2\""),
        "the kept round isn't summarized"
    );

    // The request after it holds only the summary and the kept round.
    let requests = run.model.requests.lock().unwrap().clone();
    assert_eq!(requests.len(), 3);
    let last = &requests[2];
    let visible = &last[visible_start(last)..];
    assert_eq!(visible.len(), 2, "{visible:#?}");
    assert_eq!(visible[0]["content"][0]["content"], SUMMARY);
    assert_eq!(visible[0]["content"][1]["id"], "w2");
    assert_eq!(visible[1]["content"][0]["tool_use_id"], "w2");
    let sent = serde_json::to_string(visible).unwrap();
    assert!(!sent.contains("Build the parser") && !sent.contains("old_state"));

    assert_eq!(compactions(&run), [Some(SUMMARY.to_owned())]);

    // Storage still has everything, the marker and kept round appended.
    let stored = stored_messages(&run).await;
    assert_eq!(stored.len(), 8);
    assert_eq!(stored[0]["content"][0]["text"], "Build the parser");
    assert_eq!(stored[1]["content"][0]["type"], "muon_provider_state");
    assert_eq!(stored[3]["content"][0]["id"], "w2");
    assert_eq!(stored[6], stored[4], "the kept result, copied as it was");

    // The summary's tokens count at the fast model's price (a tenth of big's).
    let usage = run
        .recorder
        .events()
        .into_iter()
        .filter(|e| e.agent_id == run.thread)
        .filter_map(|e| match e.event {
            AgentEvent::Usage { usage } => Some(usage),
            _ => None,
        })
        .next_back()
        .unwrap();
    assert_eq!(usage.input_tokens, 1_000 + 17_000 + 100);
    run
}

#[tokio::test(flavor = "multi_thread")]
async fn an_openai_style_thread_compacts_with_the_fast_model() {
    compacts_with_the_fast_model("openai-responses").await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_gemini_style_thread_compacts_with_the_fast_model() {
    compacts_with_the_fast_model("gemini").await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_failed_summary_falls_back_to_trimming() {
    let run = run_thread("openai-chat", true).await;
    let models: Vec<String> = run
        .model
        .summary_requests
        .lock()
        .unwrap()
        .iter()
        .map(|(model, _)| model.clone())
        .collect();
    assert_eq!(
        models,
        ["small", "big"],
        "retried once, on the thread's model"
    );

    let events = run.recorder.events();
    assert!(events.iter().any(|e| matches!(&e.event,
        AgentEvent::Notice { message } if message.contains("Couldn't summarize"))));
    let compactions = compactions(&run);
    let [Some(notice)] = compactions.as_slice() else {
        panic!("one compaction with a notice: {compactions:?}");
    };
    assert!(notice.contains("dropped") && notice.contains("- Build the parser"));

    // The thread carried on from the notice and the kept round.
    let requests = run.model.requests.lock().unwrap().clone();
    assert_eq!(requests.len(), 3);
    let last = &requests[2];
    assert_eq!(last[visible_start(last)]["content"][0]["content"], *notice);
    assert_eq!(stored_messages(&run).await.len(), 8);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_compacted_thread_can_switch_to_claude() {
    let run = compacts_with_the_fast_model("openai-responses").await;
    let claude = Arc::new(ClaudeAfterSwitch::default());
    {
        let mut providers = run.engine.inner.providers.write().unwrap();
        let listed = vec![ListedModel {
            id: "claude-opus-5-5".into(),
            compaction: Some(true),
            ..ListedModel::default()
        }];
        let with_claude = providers.with_models("anthropic", listed);
        let claude: Arc<dyn Provider> = Arc::new(SkipsTitles(claude.clone() as Arc<dyn Provider>));
        *providers = Arc::new(with_claude.with_provider("anthropic", claude));
    }
    let options = AgentOptions {
        model: "anthropic:claude-opus-5-5".into(),
        effort: Effort::High,
        mode: PermissionMode::FullAuto,
    };
    run.engine.configure(&run.thread, options).await.unwrap();
    run.engine
        .send_message(&run.thread, "Keep going", MessageMode::Queue)
        .unwrap();
    for _ in 0..500 {
        if !claude.sent.lock().unwrap().is_empty() {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
    }

    let sent = claude.sent.lock().unwrap().clone();
    assert_eq!(sent.len(), 1, "Claude answered");
    let messages = &sent[0];
    let roles: Vec<&str> = messages
        .iter()
        .map(|m| m["role"].as_str().unwrap())
        .collect();
    assert_eq!(roles, ["user", "assistant", "user", "assistant", "user"]);
    assert!(
        messages[0]["content"][0]["text"]
            .as_str()
            .unwrap()
            .ends_with(SUMMARY)
    );
    let text = serde_json::to_string(messages).unwrap();
    for gone in ["\"compaction\"", "muon_provider_state", "Build the parser"] {
        assert!(!text.contains(gone), "{gone} isn't sent to Claude");
    }
    assert!(text.contains("Keep going"));
    // Claude compacts on the server: no second client summary.
    assert_eq!(run.model.summary_requests.lock().unwrap().len(), 1);
}
