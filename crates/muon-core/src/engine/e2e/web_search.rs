//! Web search through the model provider. The bundled Web research
//! extension turns on `webSearch`, so a thread's requests ask for it with
//! the extension's limit. Claude's search streams through the real
//! Anthropic assembler: a paused turn that is resumed with nothing after the
//! paused reply, then the results and a cited answer. The transcript shows
//! a search row with its pages as links and the citation, and the encrypted
//! blocks go back unchanged with the next message. On a provider without web
//! search, the agent is told so, and so is the user.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use async_trait::async_trait;
use serde_json::{Value, json};
use tokio_util::sync::CancellationToken;

use super::{Recorder, SkipsTitles, bundled_extensions, is_idle, reply, use_model};
use crate::engine::{Engine, NewMessage, NewThread};
use crate::protocol::{AgentEvent, AgentOptions, Effort, MessageMode, PermissionMode, WebSource};
use crate::provider::{
    ModelRequest, ModelResponse, Provider, ProviderError, ServerToolRequest, StopReason,
    StreamEvent, assemble_anthropic, for_anthropic,
};

const QUERY: &str = "next rust edition";

/// What each request carried: its messages and the provider tools it asked for.
type Sent = (Vec<Value>, Vec<ServerToolRequest>);

#[derive(Default)]
struct SearchingModel {
    sent: Mutex<Vec<Sent>>,
}

#[async_trait]
impl Provider for SearchingModel {
    async fn stream(
        &self,
        request: &ModelRequest,
        on_event: &mut (dyn FnMut(StreamEvent) + Send),
        _cancel: &CancellationToken,
    ) -> Result<ModelResponse, ProviderError> {
        let call = {
            let mut sent = self.sent.lock().unwrap();
            sent.push((request.messages.clone(), request.server_tools.clone()));
            sent.len()
        };
        let stream = match call {
            // The search starts; the server pauses the turn.
            1 => vec![
                json!({"type":"content_block_start","index":0,"content_block":{"type":"server_tool_use","id":"srvtoolu_1","name":"web_search"}}),
                json!({"type":"content_block_delta","index":0,"delta":{"type":"input_json_delta","partial_json":format!("{{\"query\":\"{QUERY}\"}}")}}),
                json!({"type":"content_block_stop","index":0}),
                json!({"type":"message_delta","delta":{"stop_reason":"pause_turn"},"usage":{"output_tokens":5}}),
            ],
            // Resumed: the results, then a cited answer.
            2 => vec![
                json!({"type":"content_block_start","index":0,"content_block":{"type":"web_search_tool_result","tool_use_id":"srvtoolu_1","content":[
                    {"type":"web_search_result","url":"https://blog.rust-lang.org/","title":"Rust Blog","encrypted_content":"ENC"}]}}),
                json!({"type":"content_block_stop","index":0}),
                json!({"type":"content_block_start","index":1,"content_block":{"type":"text","text":""}}),
                json!({"type":"content_block_delta","index":1,"delta":{"type":"text_delta","text":"Rust 2027 is next."}}),
                json!({"type":"content_block_delta","index":1,"delta":{"type":"citations_delta","citation":{
                    "type":"web_search_result_location","url":"https://blog.rust-lang.org/","title":"Rust Blog",
                    "encrypted_index":"IDX","cited_text":"Rust 2027"}}}),
                json!({"type":"content_block_stop","index":1}),
                json!({"type":"message_delta","delta":{"stop_reason":"end_turn"},"usage":{"output_tokens":9}}),
            ],
            _ => {
                return Ok(reply(
                    vec![json!({"type": "text", "text": "You're welcome."})],
                    StopReason::EndTurn,
                ));
            }
        };
        Ok(assemble_anthropic("anthropic", stream, on_event))
    }
}

async fn wait_idle(recorder: &Recorder, thread: &str, times: usize) {
    for _ in 0..500 {
        let idle = recorder
            .events()
            .iter()
            .filter(|e| is_idle(e, thread))
            .count();
        if idle >= times {
            return;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("the thread didn't become idle {times} times");
}

#[tokio::test(flavor = "multi_thread")]
async fn claude_searches_the_web_cites_and_keeps_the_results() {
    let repo = tempfile::tempdir().unwrap();
    let home = tempfile::tempdir().unwrap();
    let settings = json!({ "context.projectContext": false, "threads.useWorktrees": false });
    std::fs::write(home.path().join("settings.json"), settings.to_string()).unwrap();
    let recorder = Arc::new(Recorder::default());
    let engine = Engine::open(
        home.path().to_path_buf(),
        bundled_extensions(),
        recorder.clone(),
    )
    .unwrap();
    let model = Arc::new(SearchingModel::default());
    use_model(&engine, model.clone());
    {
        let mut providers = engine.inner.providers.write().unwrap();
        let skipping_titles = Arc::new(SkipsTitles(model.clone()));
        *providers = Arc::new(providers.with_provider("openrouter", skipping_titles));
    }

    let project = engine
        .add_project(repo.path().to_str().unwrap())
        .await
        .unwrap();
    let options = AgentOptions {
        model: "anthropic:claude-opus-5-5".into(),
        effort: Effort::High,
        mode: PermissionMode::FullAuto,
    };
    let thread = engine
        .create_thread(NewThread::new(
            &project.id,
            "What's the next Rust edition?",
            options,
        ))
        .await
        .unwrap();
    wait_idle(&recorder, &thread, 1).await;

    let sent = model.sent.lock().unwrap().clone();
    assert_eq!(sent.len(), 2, "the paused turn was resumed once");
    let (first, tools) = &sent[0];
    let names: Vec<&str> = tools.iter().map(|t| t.name.as_str()).collect();
    assert_eq!(names, ["webSearch", "webFetch"]);
    assert_eq!(tools[0].max_uses, Some(5), "the extension's default limit");
    assert!(
        !first
            .iter()
            .flat_map(|m| m["content"].as_array())
            .flatten()
            .any(|b| {
                b["text"]
                    .as_str()
                    .is_some_and(|t| t.starts_with("[Web search]"))
            }),
        "Claude has web search: nothing to tell"
    );
    let (resumed, _) = &sent[1];
    let last = resumed.last().unwrap();
    assert_eq!(
        last["role"], "assistant",
        "nothing follows the paused reply"
    );
    assert!(
        last["content"]
            .as_array()
            .unwrap()
            .iter()
            .any(|b| b["type"] == "server_tool_use")
    );

    // The transcript: a search row with its pages, then the cited answer.
    let events: Vec<AgentEvent> = recorder
        .events()
        .into_iter()
        .filter(|e| e.agent_id == thread)
        .map(|e| e.event)
        .collect();
    let started = events.iter().find_map(|e| match e {
        AgentEvent::ToolStarted { call } if call.name == "web_search" => Some(call),
        _ => None,
    });
    assert_eq!(started.unwrap().title, format!("Searched: {QUERY}"));
    let finished = events.iter().find_map(|e| match e {
        AgentEvent::ToolFinished { result } if result.call_id == "srvtoolu_1" => Some(result),
        _ => None,
    });
    let finished = finished.unwrap();
    assert_eq!(finished.summary, "1 result");
    let blog = WebSource {
        url: "https://blog.rust-lang.org/".into(),
        title: Some("Rust Blog".into()),
    };
    assert_eq!(finished.links, std::slice::from_ref(&blog));
    let answer = events
        .iter()
        .position(|e| matches!(e, AgentEvent::TextDelta { text } if text == "Rust 2027 is next."))
        .unwrap();
    assert!(matches!(&events[answer + 1], AgentEvent::Cited { sources } if sources == &[blog]));

    // The next message sends the search blocks back unchanged.
    engine
        .send_message(&thread, NewMessage::new("Thanks", MessageMode::Queue))
        .unwrap();
    wait_idle(&recorder, &thread, 2).await;
    let (history, _) = model.sent.lock().unwrap()[2].clone();
    let to_claude = for_anthropic(&history);
    let blocks: Vec<&Value> = to_claude
        .iter()
        .filter(|m| m["role"] == "assistant")
        .flat_map(|m| m["content"].as_array().unwrap())
        .collect();
    assert!(blocks.iter().all(|b| b["type"] != "muon_provider_state"));
    assert!(
        blocks
            .iter()
            .any(|b| b["content"][0]["encrypted_content"] == "ENC")
    );
    assert!(
        blocks
            .iter()
            .any(|b| b["citations"][0]["encrypted_index"] == "IDX")
    );

    // On OpenRouter there's no web search: the agent and the user are told.
    let options = AgentOptions {
        model: "openrouter:anthropic/claude-opus-5-5".into(),
        effort: Effort::High,
        mode: PermissionMode::FullAuto,
    };
    engine.configure(&thread, options).await.unwrap();
    engine
        .send_message(
            &thread,
            NewMessage::new("Anything newer?", MessageMode::Queue),
        )
        .unwrap();
    wait_idle(&recorder, &thread, 3).await;
    let (history, _) = model.sent.lock().unwrap()[3].clone();
    let note = "[Web search] Web search isn't available with OpenRouter.";
    let last = &history.last().unwrap()["content"];
    assert!(
        last.as_array().unwrap().iter().any(|b| b["text"] == note),
        "{last}"
    );
    assert!(recorder.events().iter().any(|e| matches!(&e.event,
        AgentEvent::Notice { message } if message == "Web search isn't available with OpenRouter.")));
    let detail = engine.extension_detail("muon.web-research", None).unwrap();
    assert!(
        detail
            .summary
            .runtime_problems
            .iter()
            .any(|p| p.message.contains("OpenRouter"))
    );
}
