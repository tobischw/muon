//! The `anthropic-messages` translator: Claude via the Messages API (raw
//! HTTP + SSE; there is no official Rust SDK). The canonical history is
//! already in this format, so requests send it nearly as is.

use std::borrow::Cow;
use std::collections::HashMap;

use reqwest::Method;
use serde_json::{Value, json};
use tokio_util::sync::CancellationToken;

use super::content::{self, STATE_BLOCK};
use super::definition::ModelDef;
use super::http::{Endpoint, StreamDecoder};
use super::sse::SseMessage;
use super::{ModelRequest, ModelResponse, ProviderError, StopReason, StreamEvent};
use crate::protocol::Usage;

pub(super) const API_VERSION: &str = "2026-10-21";
const FALLBACK_BETA: &str = "server-side-fallback-2026-07-01";
const COMPACTION_BETA: &str = "compact-2026-01-12";
/// What a compaction summary must keep. Losing plans and failed approaches
/// is what makes long sessions go wrong, so they're named explicitly.
const COMPACTION_INSTRUCTIONS: &str = "Summarize this conversation so the work can continue from the summary alone. \
Keep: the user's goals and constraints, in their words; the current plan and what remains; decisions made and why; \
approaches that failed and why; files created or changed and their current state; commands that build, test or run \
the project; open questions and anything the user asked to remember. Be specific: paths, names, numbers, error \
messages. Wrap the summary in <summary></summary> tags. Do not call any tools while writing this summary; respond \
with text only.";
const MAX_TOKENS: u32 = 64_000;

pub(super) async fn stream(
    endpoint: &Endpoint,
    request: &ModelRequest,
    on_event: &mut (dyn FnMut(StreamEvent) + Send),
    cancel: &CancellationToken,
) -> Result<ModelResponse, ProviderError> {
    let model = endpoint.model(&request.model);
    let messages = for_anthropic(&request.messages);
    let body = request_body(&model, request, &messages);
    let mut http = endpoint
        .request(Method::POST, "messages")
        .await?
        .header("anthropic-version", API_VERSION)
        .json(&body);
    let betas = betas(&body);
    if !betas.is_empty() {
        http = http.header("anthropic-beta", betas.join(","));
    }
    endpoint
        .stream(http, Assembler::default, on_event, cancel)
        .await
}

pub(super) fn request_body(model: &ModelDef, request: &ModelRequest, messages: &[Value]) -> Value {
    let cache_control = if request.long_cache {
        json!({ "type": "ephemeral", "ttl": "1h" })
    } else {
        json!({ "type": "ephemeral" })
    };
    let max_tokens = request
        .output_limit(Some(
            model
                .max_output_tokens
                .map_or(MAX_TOKENS, |m| m.min(MAX_TOKENS)),
        ))
        .unwrap_or(MAX_TOKENS);
    let mut body = json!({
        "model": model.id,
        "max_tokens": max_tokens,
        "stream": true,
        // Cached on its own so it stays cached across compactions.
        "system": [{ "type": "text", "text": request.system, "cache_control": cache_control }],
        "messages": messages,
        "tools": request.tools,
        // Automatic prompt caching of the conversation prefix.
        "cache_control": cache_control,
    });
    // Older models reject adaptive thinking and effort; the model list says
    // which models take them.
    if model.reasoning {
        body["thinking"] = json!({ "type": "adaptive", "display": "summarized" });
        body["output_config"] = json!({ "effort": model.effort(request.effort) });
    }
    if model.fallbacks {
        body["fallbacks"] = json!("default");
    }
    if let (Some(tokens), true) = (request.compact_at_tokens, model.compaction) {
        body["context_management"] = json!({
            "edits": [{
                "type": "compact_20260112",
                "trigger": { "type": "input_tokens", "value": tokens },
                "instructions": COMPACTION_INSTRUCTIONS,
            }]
        });
    }
    body
}

/// Beta headers a request body needs.
pub(super) fn betas(body: &Value) -> Vec<&'static str> {
    let mut betas = Vec::new();
    if body.get("fallbacks").is_some() {
        betas.push(FALLBACK_BETA);
    }
    if body.get("context_management").is_some() {
        betas.push(COMPACTION_BETA);
    }
    betas
}

/// The history without other providers' state blocks, and with tool call
/// ids other APIs chose made valid here (`[a-zA-Z0-9_-]`). A summary Muon
/// wrote itself (the API didn't, so it wouldn't take it) becomes a user
/// message that replaces everything before it. Borrowed when nothing needs
/// changing, which is always the case for Claude-only threads.
pub(crate) fn for_anthropic(messages: &[Value]) -> Cow<'_, [Value]> {
    match after_client_summary(messages) {
        Some(summarized) => Cow::Owned(without_foreign(&summarized).into_owned()),
        None => without_foreign(messages),
    }
}

/// The history from Muon's last compaction marker on, starting with its
/// summary as a user message; `None` without a marker.
fn after_client_summary(messages: &[Value]) -> Option<Vec<Value>> {
    let blocks_of = |m: &Value| m["content"].as_array().cloned().unwrap_or_default();
    let index = messages
        .iter()
        .rposition(|m| blocks_of(m).iter().any(content::is_client_compaction))?;
    let blocks = blocks_of(&messages[index]);
    let at = blocks.iter().rposition(content::is_client_compaction)?;
    let summary = blocks[at]["content"].as_str().unwrap_or_default();
    let summary = json!({ "type": "text", "text": content::summary_text(summary) });
    let rest: Vec<Value> = blocks[at + 1..].to_vec();
    let mut out = Vec::new();
    let mut after = messages[index + 1..].iter().cloned();
    if !rest.is_empty() {
        out.push(json!({ "role": "user", "content": [summary] }));
        out.push(json!({ "role": "assistant", "content": rest }));
    } else {
        // The kept tail starts with a user message: the summary leads it,
        // keeping roles alternating.
        match after.next() {
            Some(next) if next["role"] == "user" => {
                let mut content = vec![summary];
                content.extend(blocks_of(&next));
                if let Some(text) = next["content"].as_str() {
                    content.push(json!({ "type": "text", "text": text }));
                }
                out.push(json!({ "role": "user", "content": content }));
            }
            next => {
                out.push(json!({ "role": "user", "content": [summary] }));
                out.extend(next);
            }
        }
    }
    out.extend(after);
    Some(out)
}

fn without_foreign(messages: &[Value]) -> Cow<'_, [Value]> {
    let blocks = || {
        messages
            .iter()
            .filter_map(|m| m["content"].as_array())
            .flatten()
    };
    let foreign =
        blocks().any(|b| b["type"] == STATE_BLOCK || tool_id(b).and_then(replacement_id).is_some());
    if !foreign {
        return Cow::Borrowed(messages);
    }
    let messages = messages
        .iter()
        .filter_map(|message| {
            let mut message = message.clone();
            if let Some(blocks) = message["content"].as_array_mut() {
                blocks.retain(|b| b["type"] != STATE_BLOCK);
                if blocks.is_empty() {
                    return None;
                }
                for block in blocks {
                    let key = if block["type"] == "tool_use" {
                        "id"
                    } else {
                        "tool_use_id"
                    };
                    if let Some(fixed) = tool_id(block).and_then(replacement_id) {
                        block[key] = json!(fixed);
                    }
                }
            }
            Some(message)
        })
        .collect();
    Cow::Owned(messages)
}

fn tool_id(block: &Value) -> Option<&str> {
    match block["type"].as_str()? {
        "tool_use" => block["id"].as_str(),
        "tool_result" => block["tool_use_id"].as_str(),
        _ => None,
    }
}

/// `None` if `id` is valid here, or a valid replacement.
pub(super) fn replacement_id(id: &str) -> Option<String> {
    let ok = |c: char| c.is_ascii_alphanumeric() || c == '_' || c == '-';
    if !id.is_empty() && id.chars().all(ok) {
        return None;
    }
    let fixed: String = id.chars().map(|c| if ok(c) { c } else { '_' }).collect();
    Some(format!("toolu_{fixed}"))
}

/// Rebuilds the assistant message from stream events.
#[derive(Default)]
pub(super) struct Assembler {
    blocks: Vec<PartialBlock>,
    stop_reason: Option<String>,
    usage: Usage,
    /// Whether any output reached the UI; such attempts cannot be retried cleanly.
    emitted: bool,
}

#[derive(Default)]
struct PartialBlock {
    block: Value,
    text: String,
    thinking: String,
    signature: String,
    input_json: String,
    /// A compaction summary arrives whole, in a single delta (may be null).
    compaction: Option<Value>,
}

impl StreamDecoder for Assembler {
    fn handle(
        &mut self,
        message: &SseMessage,
        on_event: &mut (dyn FnMut(StreamEvent) + Send),
    ) -> Result<(), String> {
        let Ok(data) = serde_json::from_str::<Value>(&message.data) else {
            return Ok(());
        };
        match data["type"].as_str().unwrap_or(&message.event) {
            "message_start" => read_usage(&data["message"]["usage"], &mut self.usage),
            "content_block_start" => {
                let index = data["index"].as_u64().unwrap_or(0) as usize;
                let block = data["content_block"].clone();
                if block["type"] == "tool_use" {
                    let name = block["name"].as_str().unwrap_or_default().to_owned();
                    on_event(StreamEvent::ToolInputStarted { name });
                }
                if self.blocks.len() <= index {
                    self.blocks.resize_with(index + 1, PartialBlock::default);
                }
                self.blocks[index].block = block;
            }
            "content_block_delta" => {
                let index = data["index"].as_u64().unwrap_or(0) as usize;
                let Some(partial) = self.blocks.get_mut(index) else {
                    return Ok(());
                };
                let delta = &data["delta"];
                let text = |key: &str| delta[key].as_str().unwrap_or_default().to_owned();
                match delta["type"].as_str().unwrap_or_default() {
                    "text_delta" => {
                        let t = text("text");
                        partial.text.push_str(&t);
                        self.emitted = true;
                        on_event(StreamEvent::TextDelta(t));
                    }
                    "thinking_delta" => {
                        let t = text("thinking");
                        partial.thinking.push_str(&t);
                        self.emitted = true;
                        on_event(StreamEvent::ThinkingDelta(t));
                    }
                    "signature_delta" => partial.signature.push_str(&text("signature")),
                    "input_json_delta" => partial.input_json.push_str(&text("partial_json")),
                    "compaction_delta" => partial.compaction = Some(delta["content"].clone()),
                    _ => {}
                }
            }
            "message_delta" => {
                if let Some(reason) = data["delta"]["stop_reason"].as_str() {
                    self.stop_reason = Some(reason.to_owned());
                }
                read_usage(&data["usage"], &mut self.usage);
            }
            "error" => {
                let message = data["error"]["message"].as_str().unwrap_or("unknown");
                return Err(format!("Anthropic API error: {message}"));
            }
            _ => {}
        }
        Ok(())
    }

    fn emitted(&self) -> bool {
        self.emitted
    }

    fn finish(self) -> Result<ModelResponse, String> {
        let Some(stop_reason) = self.stop_reason else {
            return Err("The stream ended early".into());
        };
        let mut invalid_tool_inputs = HashMap::new();
        let content = self
            .blocks
            .into_iter()
            .filter(|p| !p.block.is_null())
            .map(|p| finalize_block(p, &mut invalid_tool_inputs))
            .collect();
        Ok(ModelResponse {
            content,
            stop_reason: StopReason::parse(&stop_reason),
            usage: self.usage,
            invalid_tool_inputs,
            rate_limits: Vec::new(),
        })
    }
}

fn finalize_block(partial: PartialBlock, invalid: &mut HashMap<String, String>) -> Value {
    let mut block = partial.block;
    match block["type"].as_str().unwrap_or_default() {
        "text" => block["text"] = json!(partial.text),
        "compaction" => {
            if let Some(summary) = partial.compaction {
                block["content"] = summary;
            }
        }
        "thinking" => {
            block["thinking"] = json!(partial.thinking);
            if !partial.signature.is_empty() {
                block["signature"] = json!(partial.signature);
            }
        }
        "tool_use" | "server_tool_use" if !partial.input_json.trim().is_empty() => {
            match serde_json::from_str::<Value>(&partial.input_json) {
                Ok(input) if input.is_object() => block["input"] = input,
                _ => {
                    block["input"] = json!({});
                    let id = block["id"].as_str().unwrap_or_default().to_owned();
                    invalid.insert(id, partial.input_json);
                }
            }
        }
        _ => {}
    }
    block
}

fn read_usage(value: &Value, usage: &mut Usage) {
    let read = |key: &str| value[key].as_u64();
    // With compaction, top-level counts exclude the compaction pass; the
    // per-iteration entries add up to the full bill.
    let (input, output) = match value["iterations"].as_array() {
        Some(iterations) => {
            let sum = |key: &str| Some(iterations.iter().filter_map(|i| i[key].as_u64()).sum());
            (sum("input_tokens"), sum("output_tokens"))
        }
        None => (read("input_tokens"), read("output_tokens")),
    };
    if let Some(n) = input {
        usage.input_tokens = n;
    }
    if let Some(n) = output {
        usage.output_tokens = n;
    }
    if let Some(n) = read("cache_read_input_tokens") {
        usage.cache_read_tokens = n;
    }
    if let Some(n) = read("cache_creation_input_tokens") {
        usage.cache_write_tokens = n;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn message(data: Value) -> SseMessage {
        SseMessage {
            event: data["type"].as_str().unwrap().into(),
            data: data.to_string(),
        }
    }

    #[test]
    fn assembles_text_thinking_and_tool_use() {
        let mut assembler = Assembler::default();
        let mut deltas = Vec::new();
        let mut on_event = |e: StreamEvent| {
            if let StreamEvent::TextDelta(t) = e {
                deltas.push(t)
            }
        };
        let events = [
            json!({"type":"message_start","message":{"usage":{"input_tokens":10}}}),
            json!({"type":"content_block_start","index":0,"content_block":{"type":"thinking","thinking":""}}),
            json!({"type":"content_block_delta","index":0,"delta":{"type":"thinking_delta","thinking":"hmm"}}),
            json!({"type":"content_block_delta","index":0,"delta":{"type":"signature_delta","signature":"sig"}}),
            json!({"type":"content_block_start","index":1,"content_block":{"type":"text","text":""}}),
            json!({"type":"content_block_delta","index":1,"delta":{"type":"text_delta","text":"Hi"}}),
            json!({"type":"content_block_start","index":2,"content_block":{"type":"tool_use","id":"t1","name":"read_file","input":{}}}),
            json!({"type":"content_block_delta","index":2,"delta":{"type":"input_json_delta","partial_json":"{\"path\":"}}),
            json!({"type":"content_block_delta","index":2,"delta":{"type":"input_json_delta","partial_json":"\"a.rs\"}"}}),
            json!({"type":"message_delta","delta":{"stop_reason":"tool_use"},"usage":{"output_tokens":5}}),
        ];
        for event in events {
            assembler.handle(&message(event), &mut on_event).unwrap();
        }
        let response = assembler.finish().unwrap();
        assert_eq!(deltas, vec!["Hi"]);
        assert_eq!(response.stop_reason, StopReason::ToolUse);
        assert_eq!(response.content[0]["signature"], "sig");
        assert_eq!(response.content[1]["text"], "Hi");
        assert_eq!(response.content[2]["input"]["path"], "a.rs");
        assert_eq!(response.usage.input_tokens, 10);
        assert_eq!(response.usage.output_tokens, 5);
    }

    #[test]
    fn keeps_streamed_compaction_summaries_and_iteration_usage() {
        let mut assembler = Assembler::default();
        let mut on_event = |_: StreamEvent| {};
        for event in [
            json!({"type":"content_block_start","index":0,"content_block":{"type":"compaction","content":null}}),
            json!({"type":"content_block_delta","index":0,"delta":{"type":"compaction_delta","content":"<summary>plan</summary>"}}),
            json!({"type":"content_block_start","index":1,"content_block":{"type":"text","text":""}}),
            json!({"type":"content_block_delta","index":1,"delta":{"type":"text_delta","text":"ok"}}),
            json!({"type":"message_delta","delta":{"stop_reason":"end_turn"},"usage":{"input_tokens":5,"output_tokens":2,
                "iterations":[{"type":"compaction","input_tokens":100,"output_tokens":10},{"type":"message","input_tokens":5,"output_tokens":2}]}}),
        ] {
            assembler.handle(&message(event), &mut on_event).unwrap();
        }
        let response = assembler.finish().unwrap();
        assert_eq!(response.content[0]["content"], "<summary>plan</summary>");
        assert_eq!(
            (response.usage.input_tokens, response.usage.output_tokens),
            (105, 12)
        );
    }

    fn request(long_cache: bool) -> ModelRequest {
        ModelRequest {
            model: "claude-opus-5-5".into(),
            system: "sys".into(),
            messages: vec![],
            tools: vec![],
            effort: crate::protocol::Effort::High,
            compact_at_tokens: Some(100_000),
            long_cache,
            cache_key: None,
            max_tokens: None,
        }
    }

    /// As the Anthropic model list reports a current model, plus the file's hints.
    fn known_model(id: &str) -> ModelDef {
        let current = !id.starts_with("claude-3");
        super::super::definition::builtin("anthropic").describe(&super::super::ListedModel {
            id: id.into(),
            reasoning: Some(current),
            compaction: Some(current),
            ..Default::default()
        })
    }

    #[test]
    fn long_cache_sets_a_one_hour_ttl_on_every_breakpoint() {
        let model = known_model("claude-opus-5-5");
        let long = request_body(&model, &request(true), &[]);
        assert_eq!(long["cache_control"]["ttl"], "1h");
        assert_eq!(long["system"][0]["cache_control"]["ttl"], "1h");
        let short = request_body(&model, &request(false), &[]);
        assert!(short["cache_control"].get("ttl").is_none());
    }

    #[test]
    fn only_capable_models_get_thinking_effort_fallbacks_and_compaction() {
        let known = request_body(&known_model("claude-opus-5-5"), &request(false), &[]);
        assert_eq!(known["output_config"]["effort"], "high");
        assert_eq!(known["thinking"]["type"], "adaptive");
        assert_eq!(betas(&known), [FALLBACK_BETA, COMPACTION_BETA]);
        let haiku = request_body(&known_model("claude-haiku-5-5"), &request(false), &[]);
        assert!(haiku.get("fallbacks").is_none());

        let unknown = request_body(&known_model("claude-3-opus"), &request(false), &[]);
        assert_eq!(unknown["model"], "claude-3-opus");
        for key in [
            "thinking",
            "output_config",
            "fallbacks",
            "context_management",
        ] {
            assert!(unknown.get(key).is_none(), "{key}");
        }
    }

    #[test]
    fn strips_other_providers_state_and_fixes_foreign_tool_ids() {
        let own = vec![json!({"role": "user", "content": "hi"})];
        assert!(matches!(for_anthropic(&own), Cow::Borrowed(_)));

        let history = vec![
            json!({"role": "user", "content": "hi"}),
            json!({"role": "assistant", "content": [
                {"type": "muon_provider_state", "provider": "openai", "state": {"items": []}},
                {"type": "tool_use", "id": "call/1", "name": "x", "input": {}},
            ]}),
            json!({"role": "assistant", "content": [
                {"type": "muon_provider_state", "provider": "gemini", "state": {}},
            ]}),
            json!({"role": "user", "content": [{"type": "tool_result", "tool_use_id": "call/1", "content": "ok"}]}),
        ];
        let cleaned = for_anthropic(&history);
        assert_eq!(cleaned.len(), 3, "a message left empty is dropped");
        assert_eq!(
            cleaned[1]["content"],
            json!([{"type": "tool_use", "id": "toolu_call_1", "name": "x", "input": {}}])
        );
        assert_eq!(cleaned[2]["content"][0]["tool_use_id"], "toolu_call_1");
    }

    #[test]
    fn a_client_summary_replaces_what_came_before() {
        let history = content::client_compacted_history("openai");
        let sent = for_anthropic(&history);
        let roles: Vec<&str> = sent.iter().map(|m| m["role"].as_str().unwrap()).collect();
        assert_eq!(roles, ["user", "assistant", "user"]);
        assert_eq!(sent[0]["content"][1]["text"], "Now fix it");
        let body = request_body(&known_model("claude-opus-5-5"), &request(false), &sent);
        content::assert_summary_and_tail(&body);
        assert!(!body.to_string().contains("\"origin\""), "no Muon-only fields");

        // A marker followed by assistant blocks (a kept tail that starts mid-turn).
        let history = vec![
            json!({"role": "user", "content": "old"}),
            json!({"role": "assistant", "content": [
                content::client_compaction("S"),
                {"type": "tool_use", "id": "t1", "name": "x", "input": {}},
            ]}),
            json!({"role": "user", "content": [{"type": "tool_result", "tool_use_id": "t1", "content": "ok"}]}),
        ];
        let sent = for_anthropic(&history);
        let roles: Vec<&str> = sent.iter().map(|m| m["role"].as_str().unwrap()).collect();
        assert_eq!(roles, ["user", "assistant", "user"]);
        assert_eq!(sent[1]["content"][0]["id"], "t1");
    }

    #[test]
    fn flags_invalid_tool_json() {
        let mut assembler = Assembler::default();
        let mut on_event = |_: StreamEvent| {};
        for event in [
            json!({"type":"content_block_start","index":0,"content_block":{"type":"tool_use","id":"t1","name":"x","input":{}}}),
            json!({"type":"content_block_delta","index":0,"delta":{"type":"input_json_delta","partial_json":"{\"a\": \"b"}}),
            json!({"type":"message_delta","delta":{"stop_reason":"max_tokens"}}),
        ] {
            assembler.handle(&message(event), &mut on_event).unwrap();
        }
        let response = assembler.finish().unwrap();
        assert_eq!(response.content[0]["input"], json!({}));
        assert_eq!(response.invalid_tool_inputs["t1"], "{\"a\": \"b");
    }
}
