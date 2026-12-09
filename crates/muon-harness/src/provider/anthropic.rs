//! The `anthropic-messages` translator: Claude via the Messages API (raw
//! HTTP + SSE; there is no official Rust SDK). The canonical history is
//! already in this format, so requests send it nearly as is.

use std::borrow::Cow;
use std::collections::HashMap;

use reqwest::Method;
use serde_json::{Value, json};
use tokio_util::sync::CancellationToken;

use super::anthropic_server_tools as server_tools;
use super::content::{self, STATE_BLOCK};
use super::definition::ModelDef;
use super::http::{Endpoint, StreamDecoder};
use super::sse::SseMessage;
use super::{
    ModelRequest, ModelResponse, ProviderError, SUMMARY_TEMPLATE, StopReason, StreamEvent,
};
use crate::protocol::Usage;

pub(super) const API_VERSION: &str = "2026-10-21";
const FALLBACK_BETA: &str = "server-side-fallback-2026-07-01";
const COMPACTION_BETA: &str = "compact-2026-01-12";
/// Context editing, for clearing old tool outputs (`clear_tool_uses_20250919`).
const CONTEXT_EDITING_BETA: &str = "context-management-2025-06-27";
const CLEAR_TOOL_USES: &str = "clear_tool_uses_20250919";
/// Progress updates in place of reasoning summaries (`display: "updates"`).
const THINKING_UPDATES_BETA: &str = "thinking-display-updates-2026-08-18";
/// What a server-side compaction summary must keep.
fn compaction_instructions() -> String {
    format!(
        "Summarize this conversation so the work can continue from the summary alone.\n{SUMMARY_TEMPLATE}\n\
         Wrap the summary in <summary></summary> tags. Do not call any tools while writing this \
         summary; respond with text only."
    )
}
/// The output limit of a model whose own maximum isn't known. A known one
/// gets its maximum: a high `max_tokens` costs nothing until it's used, and
/// doesn't count against rate limits.
const DEFAULT_MAX_TOKENS: u32 = 64_000;

pub(super) async fn stream(
    endpoint: &Endpoint,
    request: &ModelRequest,
    on_event: &mut (dyn FnMut(StreamEvent) + Send),
    cancel: &CancellationToken,
) -> Result<ModelResponse, ProviderError> {
    let model = endpoint.model(&request.model);
    let provider_id = endpoint.def.id.as_str();
    let messages = for_provider(&request.messages, provider_id);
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
        .stream(
            http,
            || Assembler::for_provider(provider_id),
            on_event,
            cancel,
        )
        .await
}

pub(super) fn request_body(model: &ModelDef, request: &ModelRequest, messages: &[Value]) -> Value {
    let cache_control = if request.long_cache {
        json!({ "type": "ephemeral", "ttl": "1h" })
    } else {
        json!({ "type": "ephemeral" })
    };
    let model_limit = model.max_output_tokens.unwrap_or(DEFAULT_MAX_TOKENS);
    let max_tokens = request
        .output_limit(Some(model_limit))
        .unwrap_or(model_limit);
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
        // Short progress updates instead of reasoning summaries, unless the
        // user wants the reasoning. Signatures are the same either way, so
        // switching mid-thread keeps preserved thinking valid.
        let display = match model.progress_updates && !request.show_reasoning {
            true => "updates",
            false => "summarized",
        };
        body["thinking"] = json!({ "type": "adaptive", "display": display });
        body["output_config"] = json!({ "effort": model.effort(request.effort) });
    }
    if model.fallbacks {
        body["fallbacks"] = json!("default");
    }
    // Models that compact on the server also take context editing; old
    // tool outputs are cleared first, and summarized only past the threshold.
    let mut edits = Vec::new();
    if let (Some(clear), true) = (&request.clear_tool_outputs, model.compaction) {
        edits.push(json!({
            "type": CLEAR_TOOL_USES,
            "trigger": { "type": "input_tokens", "value": clear.at_tokens },
            "keep": { "type": "tool_uses", "value": clear.keep_recent },
            "clear_at_least": { "type": "input_tokens", "value": clear.at_least_tokens },
            "exclude_tools": clear.keep_tools,
        }));
    }
    if let (Some(tokens), true) = (request.compact_at_tokens, model.compaction) {
        edits.push(json!({
            "type": "compact_20260112",
            "trigger": { "type": "input_tokens", "value": tokens },
            "instructions": compaction_instructions(),
        }));
    }
    if !edits.is_empty() {
        body["context_management"] = json!({ "edits": edits });
    }
    let native = super::server_tools::native(model, &request.server_tools);
    super::server_tools::add_to(&mut body, "tools", native);
    body
}

/// Beta headers a request body needs.
pub(super) fn betas(body: &Value) -> Vec<&'static str> {
    let mut betas = Vec::new();
    if body.get("fallbacks").is_some() {
        betas.push(FALLBACK_BETA);
    }
    let edits = body["context_management"]["edits"].as_array();
    let uses = |kind: &str| edits.is_some_and(|edits| edits.iter().any(|e| e["type"] == kind));
    if uses("compact_20260112") {
        betas.push(COMPACTION_BETA);
    }
    if uses(CLEAR_TOOL_USES) {
        betas.push(CONTEXT_EDITING_BETA);
    }
    if body["thinking"]["display"] == "updates" {
        betas.push(THINKING_UPDATES_BETA);
    }
    betas
}

/// [`for_provider`] for the built-in Anthropic provider.
#[cfg(any(test, feature = "testing"))]
pub fn for_anthropic(messages: &[Value]) -> Cow<'_, [Value]> {
    for_provider(messages, super::definition::DEFAULT_PROVIDER)
}

/// [`for_provider`] for a provider that runs no server tools (Claude on
/// Bedrock): all of them are dropped, since no provider id is empty.
pub(super) fn for_provider_without_server_tools(messages: &[Value]) -> Cow<'_, [Value]> {
    for_provider(messages, "")
}

/// The history as `provider_id` gets it: without state blocks, without
/// server-tool blocks and citations another provider wrote, and with tool
/// call ids other APIs chose made valid here (`[a-zA-Z0-9_-]`). A summary
/// Muon wrote itself (the API didn't, so it wouldn't take it) becomes a
/// user message that replaces everything before it. Borrowed when nothing
/// needs changing, which is the case for most Claude-only threads.
pub(crate) fn for_provider<'a>(messages: &'a [Value], provider_id: &str) -> Cow<'a, [Value]> {
    match after_client_summary(messages) {
        Some(summarized) => Cow::Owned(without_foreign(&summarized, provider_id).into_owned()),
        None => without_foreign(messages, provider_id),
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

fn without_foreign<'a>(messages: &'a [Value], provider_id: &str) -> Cow<'a, [Value]> {
    let blocks = || {
        messages
            .iter()
            .filter_map(|m| m["content"].as_array())
            .flatten()
    };
    // Claude clears old tool outputs on the server, so Muon's own clearing
    // records are dropped like other providers' state.
    let muon_only = |b: &Value| b["type"] == STATE_BLOCK || b["type"] == content::CLEARED_BLOCK;
    let foreign_server_tools = |m: &Value| {
        m["content"]
            .as_array()
            .is_some_and(|blocks| server_tools::has_foreign(blocks, provider_id))
    };
    let foreign = blocks().any(|b| muon_only(b) || tool_id(b).and_then(replacement_id).is_some())
        || messages.iter().any(foreign_server_tools);
    if !foreign {
        return Cow::Borrowed(messages);
    }
    let messages = messages
        .iter()
        .filter_map(|message| {
            let mut message = message.clone();
            let strip_server_tools = foreign_server_tools(&message);
            if let Some(blocks) = message["content"].as_array_mut() {
                if strip_server_tools {
                    server_tools::strip(blocks);
                }
                blocks.retain(|b| !muon_only(b));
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

/// What the Messages API streaming `events` assemble to for `provider_id`,
/// with what reached `on_event`: for engine tests with Claude-shaped replies.
#[cfg(any(test, feature = "testing"))]
pub fn assemble(
    provider_id: &str,
    events: Vec<Value>,
    on_event: &mut (dyn FnMut(StreamEvent) + Send),
) -> ModelResponse {
    let mut assembler = Assembler::for_provider(provider_id);
    for data in events {
        let event = data["type"].as_str().unwrap_or_default().to_owned();
        let message = SseMessage {
            event,
            data: data.to_string(),
        };
        assembler.handle(&message, on_event).unwrap();
    }
    assembler.finish().unwrap()
}

/// Rebuilds the assistant message from stream events.
#[derive(Default)]
pub(super) struct Assembler {
    blocks: Vec<PartialBlock>,
    stop_reason: Option<String>,
    usage: Usage,
    /// Whether any output reached the UI; such attempts cannot be retried cleanly.
    emitted: bool,
    /// Tags a reply holding server-tool blocks as this provider's.
    provider_id: Option<String>,
}

impl Assembler {
    pub(super) fn for_provider(provider_id: &str) -> Self {
        Self {
            provider_id: Some(provider_id.to_owned()),
            ..Self::default()
        }
    }

    fn show(&mut self, event: Option<StreamEvent>, on_event: &mut (dyn FnMut(StreamEvent) + Send)) {
        if let Some(event) = event {
            self.emitted = true;
            on_event(event);
        }
    }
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
    /// A text block's citations, one per delta.
    citations: Vec<Value>,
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
                // Search and fetch results arrive whole.
                let finished = server_tools::finished(&block);
                self.blocks[index].block = block;
                self.show(finished, on_event);
            }
            "content_block_stop" => {
                let index = data["index"].as_u64().unwrap_or(0) as usize;
                let Some(partial) = self.blocks.get(index) else {
                    return Ok(());
                };
                let shown = match partial.block["type"].as_str().unwrap_or_default() {
                    "server_tool_use" => {
                        let mut block = partial.block.clone();
                        if let Ok(input) = serde_json::from_str::<Value>(&partial.input_json) {
                            block["input"] = input;
                        }
                        server_tools::started(&block)
                    }
                    "text" => server_tools::cited(&partial.citations),
                    _ => None,
                };
                self.show(shown, on_event);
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
                        // Reasoning under `display: "updates"` comes back empty: nothing to show.
                        if !t.is_empty() {
                            on_event(StreamEvent::ThinkingDelta(t));
                        }
                    }
                    "signature_delta" => partial.signature.push_str(&text("signature")),
                    "input_json_delta" => partial.input_json.push_str(&text("partial_json")),
                    "compaction_delta" => partial.compaction = Some(delta["content"].clone()),
                    "citations_delta" => partial.citations.push(delta["citation"].clone()),
                    _ => {}
                }
            }
            "message_delta" => {
                if let Some(reason) = data["delta"]["stop_reason"].as_str() {
                    self.stop_reason = Some(reason.to_owned());
                }
                read_usage(&data["usage"], &mut self.usage);
                if let Some(cleared) = cleared_tool_outputs(&data["context_management"]) {
                    on_event(cleared);
                }
            }
            "error" => {
                let message = data["error"]["message"].as_str().unwrap_or("unknown");
                let kind = data["error"]["type"].as_str().unwrap_or("error");
                return Err(format!("Anthropic API error ({kind}): {message}"));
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
        let mut content: Vec<Value> = self
            .blocks
            .into_iter()
            .filter(|p| !p.block.is_null())
            .map(|p| finalize_block(p, &mut invalid_tool_inputs))
            .collect();
        let has_server_tools = content
            .iter()
            .any(|b| super::server_tools::is_server_block(b) || b.get("citations").is_some());
        if let (Some(provider_id), true) = (&self.provider_id, has_server_tools) {
            content.insert(0, server_tools::owner_marker(provider_id));
        }
        Ok(ModelResponse {
            content,
            stop_reason: StopReason::parse(&stop_reason),
            usage: self.usage,
            invalid_tool_inputs,
            rate_limits: Vec::new(),
            duration_ms: 0,
        })
    }
}

fn finalize_block(partial: PartialBlock, invalid: &mut HashMap<String, String>) -> Value {
    let mut block = partial.block;
    match block["type"].as_str().unwrap_or_default() {
        "text" => {
            block["text"] = json!(partial.text);
            // Sent back as they came: web search citations carry encrypted indexes.
            if !partial.citations.is_empty() {
                block["citations"] = json!(partial.citations);
            } else if block
                .get("citations")
                .is_some_and(|c| !c.is_array() || c == &json!([]))
                && let Some(block) = block.as_object_mut()
            {
                block.remove("citations");
            }
        }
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
        "server_tool_use"
            if partial.input_json.trim().is_empty() && block.get("input").is_none() =>
        {
            block["input"] = json!({});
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

/// What the server's context editing cleared before the model read the
/// prompt (`applied_edits` in the final `message_delta`).
fn cleared_tool_outputs(context_management: &Value) -> Option<StreamEvent> {
    let cleared: Vec<&Value> = context_management["applied_edits"]
        .as_array()?
        .iter()
        .filter(|e| e["type"] == CLEAR_TOOL_USES)
        .collect();
    let sum = |key: &str| cleared.iter().filter_map(|e| e[key].as_u64()).sum::<u64>();
    let outputs = sum("cleared_tool_uses");
    (outputs > 0).then(|| StreamEvent::ToolOutputsCleared {
        outputs: outputs as u32,
        tokens: sum("cleared_input_tokens"),
    })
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
            clear_tool_outputs: None,
            long_cache,
            cache_key: None,
            max_tokens: None,
            server_tools: Vec::new(),
            show_reasoning: false,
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
    fn models_say_which_effort_they_default_to() {
        use crate::protocol::Effort;
        assert_eq!(
            known_model("claude-opus-5-5").default_effort,
            Some(Effort::Medium)
        );
        assert_eq!(
            known_model("claude-haiku-5-5-20261001").default_effort,
            Some(Effort::Medium)
        );
        assert_eq!(known_model("claude-sonnet-5-5").default_effort, None);
        assert_eq!(known_model("claude-opus-5").default_effort, None);
        let bedrock =
            super::super::definition::builtin("bedrock").describe(&super::super::ListedModel {
                id: "us.anthropic.claude-opus-5-5-v1:0".into(),
                ..Default::default()
            });
        assert_eq!(bedrock.default_effort, Some(Effort::Medium));
    }

    #[test]
    fn replies_may_use_the_models_whole_output_limit() {
        let listed = |max_output_tokens| {
            super::super::definition::builtin("anthropic").describe(&super::super::ListedModel {
                id: "claude-opus-5-5".into(),
                max_output_tokens,
                ..Default::default()
            })
        };
        let body = request_body(&listed(Some(128_000)), &request(false), &[]);
        assert_eq!(body["max_tokens"], 128_000);
        let unknown = request_body(&listed(None), &request(false), &[]);
        assert_eq!(unknown["max_tokens"], DEFAULT_MAX_TOKENS);
        let capped = ModelRequest {
            max_tokens: Some(4_000),
            ..request(false)
        };
        assert_eq!(
            request_body(&listed(Some(128_000)), &capped, &[])["max_tokens"],
            4_000
        );
    }

    #[test]
    fn models_that_write_progress_updates_show_them_instead_of_reasoning() {
        let body = |id: &str, show_reasoning: bool| {
            let request = ModelRequest {
                show_reasoning,
                ..request(false)
            };
            request_body(&known_model(id), &request, &[])
        };
        let updates = body("claude-opus-5-5", false);
        assert_eq!(
            updates["thinking"],
            json!({ "type": "adaptive", "display": "updates" })
        );
        assert!(betas(&updates).contains(&THINKING_UPDATES_BETA));
        assert_eq!(
            body("claude-sonnet-5-5-20261001", false)["thinking"]["display"],
            "updates"
        );
        // The user asked for the reasoning, or the model writes no updates.
        for (id, show_reasoning) in [
            ("claude-opus-5-5", true),
            ("claude-haiku-5-5", false),
            ("claude-opus-5", false),
        ] {
            let summarized = body(id, show_reasoning);
            assert_eq!(summarized["thinking"]["display"], "summarized", "{id}");
            assert!(!betas(&summarized).contains(&THINKING_UPDATES_BETA), "{id}");
        }
    }

    #[test]
    fn progress_updates_and_empty_reasoning_round_trip_unchanged() {
        let mut assembler = Assembler::default();
        let mut thinking = Vec::new();
        let mut on_event = |e: StreamEvent| {
            if let StreamEvent::ThinkingDelta(t) = e {
                thinking.push(t)
            }
        };
        let block = |index: u32, kind: &str| json!({"type":"content_block_start","index":index,"content_block":{"type":kind,"thinking":"","signature":""}});
        let delta = |index: u32, delta: Value| json!({"type":"content_block_delta","index":index,"delta":delta});
        let events = [
            json!({"type":"message_start","message":{"usage":{"input_tokens":10}}}),
            // Reasoning: empty under "updates", but signed.
            block(0, "thinking"),
            delta(0, json!({"type":"thinking_delta","thinking":""})),
            delta(
                0,
                json!({"type":"signature_delta","signature":"sig-reasoning"}),
            ),
            json!({"type":"content_block_stop","index":0}),
            // The progress update before the call it introduces.
            block(1, "thinking"),
            delta(
                1,
                json!({"type":"thinking_delta","thinking":"Editing auth.py to refresh the token."}),
            ),
            delta(
                1,
                json!({"type":"signature_delta","signature":"sig-update"}),
            ),
            json!({"type":"content_block_stop","index":1}),
            json!({"type":"content_block_start","index":2,"content_block":{"type":"tool_use","id":"toolu_1","name":"read_file","input":{}}}),
            delta(
                2,
                json!({"type":"input_json_delta","partial_json":"{\"path\":\"auth.py\"}"}),
            ),
            json!({"type":"content_block_stop","index":2}),
            json!({"type":"message_delta","delta":{"stop_reason":"tool_use"},"usage":{"output_tokens":5}}),
        ];
        for event in events {
            assembler.handle(&message(event), &mut on_event).unwrap();
        }
        let response = assembler.finish().unwrap();
        // Only the update streams; empty reasoning shows nothing.
        assert_eq!(thinking, ["Editing auth.py to refresh the token."]);
        assert_eq!(
            response.content[..2],
            [
                json!({"type":"thinking","thinking":"","signature":"sig-reasoning"}),
                json!({"type":"thinking","thinking":"Editing auth.py to refresh the token.","signature":"sig-update"}),
            ]
        );
        // Sent back exactly as they came, whatever the display now.
        let history = vec![
            json!({"role":"user","content":[{"type":"text","text":"Fix auth"}]}),
            json!({"role":"assistant","content":response.content}),
            json!({"role":"user","content":[{"type":"tool_result","tool_use_id":"toolu_1","content":"ok"}]}),
        ];
        for show_reasoning in [false, true] {
            let request = ModelRequest {
                show_reasoning,
                ..request(false)
            };
            let sent = for_anthropic(&history);
            let body = request_body(&known_model("claude-opus-5-5"), &request, &sent);
            assert_eq!(body["messages"][1], history[1]);
        }
    }

    #[test]
    fn only_capable_models_get_thinking_effort_fallbacks_and_compaction() {
        let known = request_body(&known_model("claude-opus-5-5"), &request(false), &[]);
        assert_eq!(known["output_config"]["effort"], "high");
        assert_eq!(known["thinking"]["type"], "adaptive");
        assert_eq!(
            betas(&known),
            [FALLBACK_BETA, COMPACTION_BETA, THINKING_UPDATES_BETA]
        );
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
        assert!(
            !body.to_string().contains("\"origin\""),
            "no Muon-only fields"
        );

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
    fn clears_old_tool_outputs_on_the_server_before_compacting() {
        let mut request = request(false);
        request.clear_tool_outputs = Some(super::super::ClearToolOutputs {
            at_tokens: 90_000,
            keep_recent: 6,
            at_least_tokens: 20_000,
            keep_tools: vec!["ask_user", "task"],
        });
        let body = request_body(&known_model("claude-opus-5-5"), &request, &[]);
        assert_eq!(
            body["context_management"]["edits"][0],
            json!({
                "type": "clear_tool_uses_20250919",
                "trigger": {"type": "input_tokens", "value": 90_000},
                "keep": {"type": "tool_uses", "value": 6},
                "clear_at_least": {"type": "input_tokens", "value": 20_000},
                "exclude_tools": ["ask_user", "task"],
            })
        );
        assert_eq!(
            body["context_management"]["edits"][1]["type"],
            "compact_20260112"
        );
        assert_eq!(
            betas(&body),
            [
                FALLBACK_BETA,
                COMPACTION_BETA,
                CONTEXT_EDITING_BETA,
                THINKING_UPDATES_BETA
            ]
        );
        let old = request_body(&known_model("claude-3-opus"), &request, &[]);
        assert!(old.get("context_management").is_none());

        let mut assembler = Assembler::default();
        let mut cleared = Vec::new();
        let mut on_event = |e: StreamEvent| cleared.push(e);
        let delta = json!({"type":"message_delta","delta":{"stop_reason":"end_turn"},"usage":{"output_tokens":1},
            "context_management":{"applied_edits":[{"type":"clear_tool_uses_20250919","cleared_tool_uses":8,"cleared_input_tokens":50000}]}});
        assembler.handle(&message(delta), &mut on_event).unwrap();
        assert_eq!(
            cleared,
            [StreamEvent::ToolOutputsCleared {
                outputs: 8,
                tokens: 50_000
            }]
        );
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

    fn assemble(events: Vec<Value>, provider_id: &str) -> (ModelResponse, Vec<StreamEvent>) {
        let mut assembler = Assembler::for_provider(provider_id);
        let mut shown = Vec::new();
        let mut on_event = |e: StreamEvent| shown.push(e);
        for event in events {
            assembler.handle(&message(event), &mut on_event).unwrap();
        }
        (assembler.finish().unwrap(), shown)
    }

    #[test]
    fn adds_web_search_and_fetch_to_the_tools() {
        let mut request = request(false);
        request.tools = vec![json!({"name": "read_file", "input_schema": {"type": "object"}})];
        request.server_tools = ["webSearch", "webFetch"]
            .into_iter()
            .map(|name| super::super::ServerToolRequest {
                name: name.into(),
                max_uses: Some(5),
                ..Default::default()
            })
            .collect();
        let body = request_body(&known_model("claude-opus-5-5"), &request, &[]);
        assert_eq!(body["tools"][0]["name"], "read_file");
        assert_eq!(
            body["tools"][1],
            json!({"type": "web_search_20260318", "name": "web_search", "max_uses": 5})
        );
        assert_eq!(body["tools"][2]["type"], "web_fetch_20260318");
        assert_eq!(
            betas(&body),
            [FALLBACK_BETA, COMPACTION_BETA, THINKING_UPDATES_BETA],
            "no beta needed for the tools"
        );
        let older = request_body(&known_model("claude-haiku-4-5"), &request, &[]);
        assert_eq!(older["tools"][1]["type"], "web_search_20250305");
    }

    #[test]
    fn shows_searches_and_citations_and_keeps_their_blocks() {
        let (response, shown) = assemble(
            server_tools::sample_stream("rust 2027 edition"),
            "anthropic",
        );
        let guide = crate::protocol::WebSource {
            url: "https://doc.rust-lang.org/edition-guide/".into(),
            title: Some("The Rust Edition Guide".into()),
        };
        let server: Vec<&super::super::ServerToolEvent> = shown
            .iter()
            .filter_map(|e| match e {
                StreamEvent::ServerTool(event) => Some(event),
                _ => None,
            })
            .collect();
        assert_eq!(
            server,
            [
                &super::super::ServerToolEvent::Started {
                    id: "srvtoolu_1".into(),
                    name: super::super::WEB_SEARCH,
                    input: "rust 2027 edition".into(),
                },
                &super::super::ServerToolEvent::Finished {
                    id: "srvtoolu_1".into(),
                    name: super::super::WEB_SEARCH,
                    sources: vec![
                        guide.clone(),
                        crate::protocol::WebSource {
                            url: "https://blog.rust-lang.org/".into(),
                            title: Some("Rust Blog".into()),
                        },
                    ],
                    error: None,
                },
                &super::super::ServerToolEvent::Cited(vec![guide]),
            ]
        );
        let content = &response.content;
        assert_eq!(content[0], server_tools::owner_marker("anthropic"));
        assert_eq!(
            content[2],
            json!({"type": "server_tool_use", "id": "srvtoolu_1", "name": "web_search", "input": {"query": "rust 2027 edition"}})
        );
        assert_eq!(content[3]["content"][0]["encrypted_content"], "ENC1");
        assert_eq!(content[4]["citations"][0]["encrypted_index"], "IDX1");
        assert!(content[1].get("citations").is_none());
    }

    #[test]
    fn server_tool_blocks_round_trip_to_their_provider_only() {
        let (response, _) = assemble(server_tools::sample_stream("q"), "anthropic");
        let history = vec![
            json!({"role": "user", "content": "What's the next Rust edition?"}),
            json!({"role": "assistant", "content": response.content.clone()}),
            json!({"role": "user", "content": "Thanks"}),
        ];
        let own = for_provider(&history, "anthropic");
        let sent: Vec<Value> = response.content[1..].to_vec();
        assert_eq!(
            own[1]["content"],
            json!(sent),
            "everything but the marker, as it came"
        );

        // Another Anthropic-format provider (a proxy, Claude on Bedrock)
        // can't read the encrypted results.
        for other in [
            for_provider(&history, "anthropic-proxy"),
            for_provider_without_server_tools(&history),
        ] {
            let blocks = other[1]["content"].as_array().unwrap();
            assert!(
                blocks
                    .iter()
                    .all(|b| !super::super::server_tools::is_server_block(b))
            );
            assert!(blocks.iter().all(|b| b.get("citations").is_none()));
            assert_eq!(blocks.len(), 2, "the two text blocks stay");
            assert_eq!(blocks[1]["text"], "Rust 2027 is the next edition.");
        }

        // And other APIs never see them.
        let model = ModelDef::unlisted(crate::protocol::ProviderApi::Gemini, "m");
        let turns = content::conversation(&history, "gemini", &model);
        assert_eq!(turns[1].blocks.len(), 2);
    }

    #[test]
    fn a_paused_search_is_kept_for_the_continuation() {
        let events = vec![
            json!({"type":"content_block_start","index":0,"content_block":{"type":"server_tool_use","id":"srvtoolu_9","name":"web_search","input":{"query":"q"}}}),
            json!({"type":"content_block_stop","index":0}),
            json!({"type":"message_delta","delta":{"stop_reason":"pause_turn"}}),
        ];
        let (response, shown) = assemble(events, "anthropic");
        assert_eq!(response.stop_reason, StopReason::PauseTurn);
        assert_eq!(response.content[1]["input"], json!({"query": "q"}));
        assert_eq!(
            shown.len(),
            1,
            "started; the result comes with the continuation"
        );
    }
}
