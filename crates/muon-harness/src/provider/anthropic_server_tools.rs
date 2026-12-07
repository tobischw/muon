//! Claude's server tools (web search, web fetch) in the Anthropic stream and
//! in the history.
//!
//! Their blocks (`server_tool_use`, `web_search_tool_result`, code execution
//! results from dynamic filtering) and the citations on text blocks carry
//! encrypted content that only the provider that wrote them can read back.
//! The assembler marks a reply holding them with a state block tagged with
//! the provider's id; requests to any other provider drop them, as other
//! providers' state is dropped.

use serde_json::{Value, json};

use super::content::{STATE_BLOCK, state_block};
use super::server_tools::{WEB_FETCH, WEB_SEARCH, is_server_block};
use super::{ServerToolEvent, StreamEvent};
use crate::protocol::WebSource;

/// The state block that says which provider a reply's server-tool blocks
/// came from.
pub(super) fn owner_marker(provider_id: &str) -> Value {
    state_block(provider_id, json!({ "serverTools": true }))
}

fn owned_by(blocks: &[Value], provider_id: &str) -> bool {
    blocks.iter().any(|b| {
        b["type"] == STATE_BLOCK
            && b["provider"] == provider_id
            && b["state"]["serverTools"] == true
    })
}

fn has_citations(block: &Value) -> bool {
    block["type"] == "text" && block.get("citations").is_some()
}

/// Whether `blocks` (one message's content) hold server-tool blocks or
/// citations that `provider_id` didn't write.
pub(super) fn has_foreign(blocks: &[Value], provider_id: &str) -> bool {
    blocks
        .iter()
        .any(|b| is_server_block(b) || has_citations(b))
        && !owned_by(blocks, provider_id)
}

/// Drops server-tool blocks and citations from a message's content.
pub(super) fn strip(blocks: &mut Vec<Value>) {
    blocks.retain(|b| !is_server_block(b));
    for block in blocks.iter_mut().filter(|b| has_citations(b)) {
        if let Some(block) = block.as_object_mut() {
            block.remove("citations");
        }
    }
}

/// A finished `server_tool_use` block, as the transcript shows it: the
/// query of a search or the URL of a fetch. Other server tools (the code
/// that dynamic filtering runs) aren't shown.
pub(super) fn started(block: &Value) -> Option<StreamEvent> {
    let (name, key) = match block["name"].as_str()? {
        "web_search" => (WEB_SEARCH, "query"),
        "web_fetch" => (WEB_FETCH, "url"),
        _ => return None,
    };
    Some(StreamEvent::ServerTool(ServerToolEvent::Started {
        id: block["id"].as_str()?.to_owned(),
        name,
        input: block["input"][key].as_str().unwrap_or_default().to_owned(),
    }))
}

/// A search's or fetch's result block, which arrives whole.
pub(super) fn finished(block: &Value) -> Option<StreamEvent> {
    let content = &block["content"];
    let (name, sources) = match block["type"].as_str()? {
        "web_search_tool_result" => (
            WEB_SEARCH,
            content
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|result| source(&result["url"], &result["title"]))
                .collect(),
        ),
        "web_fetch_tool_result" => (
            WEB_FETCH,
            source(&content["url"], &content["content"]["title"])
                .into_iter()
                .collect(),
        ),
        _ => return None,
    };
    Some(StreamEvent::ServerTool(ServerToolEvent::Finished {
        id: block["tool_use_id"].as_str()?.to_owned(),
        name,
        sources,
        error: content["error_code"].as_str().map(str::to_owned),
    }))
}

/// The pages a finished text block cites (web search citations name them).
pub(super) fn cited(citations: &[Value]) -> Option<StreamEvent> {
    let mut sources: Vec<WebSource> = Vec::new();
    for source in citations
        .iter()
        .filter_map(|c| source(&c["url"], &c["title"]))
    {
        if !sources.iter().any(|s| s.url == source.url) {
            sources.push(source);
        }
    }
    (!sources.is_empty()).then_some(StreamEvent::ServerTool(ServerToolEvent::Cited(sources)))
}

fn source(url: &Value, title: &Value) -> Option<WebSource> {
    Some(WebSource {
        url: url.as_str().filter(|u| !u.is_empty())?.to_owned(),
        title: title.as_str().filter(|t| !t.is_empty()).map(str::to_owned),
    })
}

/// A reply with a web search and a cited answer, as the Messages API streams
/// it, for tests here and in the engine.
#[cfg(test)]
pub(crate) fn sample_stream(query: &str) -> Vec<Value> {
    vec![
        json!({"type":"message_start","message":{"usage":{"input_tokens":50}}}),
        json!({"type":"content_block_start","index":0,"content_block":{"type":"text","text":""}}),
        json!({"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"Let me look that up."}}),
        json!({"type":"content_block_stop","index":0}),
        json!({"type":"content_block_start","index":1,"content_block":{"type":"server_tool_use","id":"srvtoolu_1","name":"web_search"}}),
        json!({"type":"content_block_delta","index":1,"delta":{"type":"input_json_delta","partial_json":format!("{{\"query\":\"{query}\"}}")}}),
        json!({"type":"content_block_stop","index":1}),
        json!({"type":"content_block_start","index":2,"content_block":{"type":"web_search_tool_result","tool_use_id":"srvtoolu_1","content":[
            {"type":"web_search_result","url":"https://doc.rust-lang.org/edition-guide/","title":"The Rust Edition Guide","encrypted_content":"ENC1","page_age":"2026"},
            {"type":"web_search_result","url":"https://blog.rust-lang.org/","title":"Rust Blog","encrypted_content":"ENC2"}
        ]}}),
        json!({"type":"content_block_stop","index":2}),
        json!({"type":"content_block_start","index":3,"content_block":{"type":"text","text":""}}),
        json!({"type":"content_block_delta","index":3,"delta":{"type":"text_delta","text":"Rust 2027 is the next edition."}}),
        json!({"type":"content_block_delta","index":3,"delta":{"type":"citations_delta","citation":{
            "type":"web_search_result_location","url":"https://doc.rust-lang.org/edition-guide/",
            "title":"The Rust Edition Guide","encrypted_index":"IDX1","cited_text":"Rust 2027"}}}),
        json!({"type":"content_block_stop","index":3}),
        json!({"type":"message_delta","delta":{"stop_reason":"end_turn"},"usage":{"output_tokens":20,"server_tool_use":{"web_search_requests":1}}}),
    ]
}
