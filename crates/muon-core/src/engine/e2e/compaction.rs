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
use crate::engine::{NewMessage, NewThread};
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
        duration_ms: 0,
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
        .create_thread(NewThread::new(&project.id, "Build the parser", options))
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
            AgentEvent::Compacted { summary, .. } => Some(summary),
            _ => None,
        })
        .collect()
}

async fn stored_messages(run: &Run) -> Vec<Value> {
    let agent = run.engine.inner.agent(&run.thread).unwrap();
    agent.conversation.lock().await.messages.clone()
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
    // The user's own words follow the summary as they were.
    let summary = format!(
        "{SUMMARY}\n\n## Latest user messages\nThe user's last messages before this summary, \
         verbatim, oldest first:\n<message>\nBuild the parser\n</message>"
    );
    assert_eq!(visible[0]["content"][0]["content"], summary);
    assert_eq!(visible[0]["content"][1]["id"], "w2");
    assert_eq!(visible[1]["content"][0]["tool_use_id"], "w2");
    let sent = serde_json::to_string(visible).unwrap();
    assert!(!sent.contains("old_state"));

    assert_eq!(compactions(&run), [Some(summary)]);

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
        .send_message(
            &run.thread,
            NewMessage::new("Keep going", MessageMode::Queue),
        )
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
    let summary = messages[0]["content"][0]["text"].as_str().unwrap();
    assert!(
        summary.contains(SUMMARY) && summary.ends_with("<message>\nBuild the parser\n</message>"),
        "{summary}"
    );
    let text = serde_json::to_string(&messages[1..]).unwrap();
    for gone in ["\"compaction\"", "muon_provider_state", "Build the parser"] {
        assert!(!text.contains(gone), "{gone} isn't sent to Claude");
    }
    assert!(text.contains("Keep going"));
    // Claude compacts on the server: no second client summary.
    assert_eq!(run.model.summary_requests.lock().unwrap().len(), 1);
}

/// Answers at once, reporting a fixed prompt size; summaries get `SUMMARY`.
struct SteadyPrompt {
    prompt: u64,
    summaries: Mutex<usize>,
}

#[async_trait]
impl Provider for SteadyPrompt {
    async fn stream(
        &self,
        request: &ModelRequest,
        _on_event: &mut (dyn FnMut(StreamEvent) + Send),
        _cancel: &CancellationToken,
    ) -> Result<ModelResponse, ProviderError> {
        if request.system == compaction::SYSTEM {
            *self.summaries.lock().unwrap() += 1;
            let summary = json!({ "type": "text", "text": SUMMARY });
            return Ok(response(vec![summary], StopReason::EndTurn, 100));
        }
        let text = json!({ "type": "text", "text": "Ok." });
        Ok(response(vec![text], StopReason::EndTurn, self.prompt))
    }
}

async fn open_engine(settings: Value, provider: Arc<dyn Provider>, window: u64) -> Run2 {
    let repo = tempfile::tempdir().unwrap();
    let home = tempfile::tempdir().unwrap();
    std::fs::write(home.path().join("settings.json"), settings.to_string()).unwrap();
    std::fs::create_dir_all(home.path().join("providers")).unwrap();
    let mut file: Value = serde_json::from_str(&provider_file("openai-chat")).unwrap();
    file["modelHints"][0]["contextWindow"] = json!(window);
    std::fs::write(
        home.path().join("providers/scripted.json"),
        file.to_string(),
    )
    .unwrap();
    let recorder = Arc::new(Recorder::default());
    let engine = Engine::open(
        home.path().to_path_buf(),
        bundled_extensions(),
        recorder.clone(),
    )
    .unwrap();
    {
        let mut providers = engine.inner.providers.write().unwrap();
        *providers = Arc::new(providers.with_provider("scripted", Arc::new(SkipsTitles(provider))));
    }
    let project = engine
        .add_project(repo.path().to_str().unwrap())
        .await
        .unwrap();
    Run2 {
        engine,
        recorder,
        project: project.id,
        _dirs: (repo, home),
    }
}

struct Run2 {
    engine: Engine,
    recorder: Arc<Recorder>,
    project: String,
    _dirs: (tempfile::TempDir, tempfile::TempDir),
}

impl Run2 {
    async fn thread(&self, text: &str) -> String {
        let options = AgentOptions {
            model: THREAD_MODEL.into(),
            effort: Effort::High,
            mode: PermissionMode::FullAuto,
        };
        let thread = self
            .engine
            .create_thread(NewThread::new(&self.project, text, options))
            .await
            .unwrap();
        self.idle_turns(&thread, 1).await;
        thread
    }

    async fn idle_turns(&self, thread: &str, turns: usize) {
        for _ in 0..500 {
            let idle = self
                .recorder
                .events()
                .iter()
                .filter(|e| is_idle(e, thread))
                .count();
            if idle >= turns {
                return;
            }
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
        panic!("thread never finished turn {turns}");
    }

    fn reasons(&self, thread: &str) -> Vec<Option<crate::protocol::CompactionReason>> {
        self.recorder
            .events()
            .into_iter()
            .filter(|e| e.agent_id == thread)
            .filter_map(|e| match e.event {
                AgentEvent::Compacted { reason, .. } => Some(reason),
                _ => None,
            })
            .collect()
    }
}

/// A thread whose prompt sits at 11k of a 20k window (threshold 16k,
/// turn start 13.6k, soft 9.6k) gets a second message, after `idle`.
async fn second_message_after(
    idle: Option<std::time::Duration>,
    smart: bool,
) -> (Run2, String, usize) {
    let settings = json!({
        "context.projectContext": false,
        "threads.useWorktrees": false,
        "context.smartCompaction": smart,
    });
    let model = Arc::new(SteadyPrompt {
        prompt: 11_000,
        summaries: Mutex::new(0),
    });
    let run = open_engine(settings, model.clone(), 20_000).await;
    let thread = run.thread("Start").await;
    if let Some(idle) = idle {
        let agent = run.engine.inner.agent(&thread).unwrap();
        agent
            .context
            .lock()
            .expect("context lock")
            .pretend_idle(idle);
    }
    run.engine
        .send_message(&thread, NewMessage::new("Continue", MessageMode::Queue))
        .unwrap();
    run.idle_turns(&thread, 2).await;
    let summaries = *model.summaries.lock().unwrap();
    (run, thread, summaries)
}

#[tokio::test(flavor = "multi_thread")]
async fn a_pause_longer_than_the_cache_compacts_early() {
    use crate::protocol::CompactionReason;
    let ten_minutes = std::time::Duration::from_secs(600);
    let (run, thread, summaries) = second_message_after(Some(ten_minutes), true).await;
    assert_eq!(summaries, 1);
    assert_eq!(run.reasons(&thread), [Some(CompactionReason::Idle)]);

    // A short pause: the cache is warm and the prompt is below the turn-start mark.
    let (run, thread, summaries) =
        second_message_after(Some(std::time::Duration::from_secs(30)), true).await;
    assert_eq!((summaries, run.reasons(&thread).len()), (0, 0));
}

#[tokio::test(flavor = "multi_thread")]
async fn with_smart_compaction_off_only_the_threshold_compacts() {
    let ten_minutes = std::time::Duration::from_secs(600);
    let (run, thread, summaries) = second_message_after(Some(ten_minutes), false).await;
    assert_eq!((summaries, run.reasons(&thread).len()), (0, 0));
    // The meter still reports the context.
    let context = run
        .recorder
        .events()
        .into_iter()
        .filter(|e| e.agent_id == thread)
        .filter_map(|e| match e.event {
            AgentEvent::ContextUsed { context } => Some(context),
            _ => None,
        })
        .next_back()
        .expect("context reported");
    assert_eq!(context.context_window, Some(20_000));
    assert_eq!(context.compact_at, 16_000);
    assert!(context.prompt_tokens >= 11_000);
}

/// Reads a big file twice, then answers.
#[derive(Default)]
struct RereadsAFile {
    requests: Mutex<Vec<Vec<Value>>>,
    summaries: Mutex<usize>,
}

#[async_trait]
impl Provider for RereadsAFile {
    async fn stream(
        &self,
        request: &ModelRequest,
        _on_event: &mut (dyn FnMut(StreamEvent) + Send),
        _cancel: &CancellationToken,
    ) -> Result<ModelResponse, ProviderError> {
        if request.system == compaction::SYSTEM {
            *self.summaries.lock().unwrap() += 1;
            let summary = json!({ "type": "text", "text": SUMMARY });
            return Ok(response(vec![summary], StopReason::EndTurn, 100));
        }
        let mut requests = self.requests.lock().unwrap();
        requests.push(request.messages.clone());
        let read = |id: &str| tool_use(id, "read_file", json!({ "path": "big.txt" }));
        Ok(match requests.len() {
            1 => response(vec![read("r1")], StopReason::ToolUse, 1_000),
            2 => response(vec![read("r2")], StopReason::ToolUse, 20_000),
            _ => response(
                vec![json!({ "type": "text", "text": "Done." })],
                StopReason::EndTurn,
                0,
            ),
        })
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_superseded_read_is_cleared_instead_of_summarizing() {
    let settings = json!({
        "context.projectContext": false,
        "threads.useWorktrees": false,
        "agent.efficientReads": false,
    });
    let model = Arc::new(RereadsAFile::default());
    // Threshold 32k: the second read pushes the prompt past it mid-turn.
    let run = open_engine(settings, model.clone(), 40_000).await;
    let repo = run.engine.projects()[0].path.clone();
    let line = format!("{}\n", "x".repeat(59));
    std::fs::write(
        std::path::Path::new(&repo).join("big.txt"),
        line.repeat(800),
    )
    .unwrap();
    let thread = run.thread("Read it").await;

    assert_eq!(*model.summaries.lock().unwrap(), 0, "clearing was enough");
    let events = run.recorder.events();
    let cleared = events
        .iter()
        .filter(|e| e.agent_id == thread)
        .find_map(|e| match &e.event {
            AgentEvent::Compacted {
                summary: None,
                cleared_outputs,
                saved_tokens,
                ..
            } => Some((*cleared_outputs, *saved_tokens)),
            _ => None,
        })
        .expect("a clearing was announced");
    assert_eq!(cleared.0, 1);
    assert!(cleared.1.unwrap() > 10_000);

    // The request after it extends the one before, with the batch recorded at its end.
    let requests = model.requests.lock().unwrap().clone();
    assert_eq!(requests.len(), 3);
    assert_eq!(requests[2][..3], requests[1][..]);
    let marker = requests[2][4]["content"]
        .as_array()
        .unwrap()
        .iter()
        .find(|b| b["type"] == crate::provider::CLEARED_BLOCK)
        .expect("the clearing is recorded");
    assert_eq!(marker["tool_use_ids"], json!(["r1"]));
    // Storage keeps the full output.
    let stored = stored_history(&run, &thread).await;
    assert!(stored[2]["content"][0]["content"].as_str().unwrap().len() > 40_000);
}

async fn stored_history(run: &Run2, thread: &str) -> Vec<Value> {
    let agent = run.engine.inner.agent(thread).unwrap();
    agent.conversation.lock().await.messages.clone()
}
