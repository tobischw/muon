//! The `openai-responses` translator: OpenAI's Responses API, used
//! statelessly (`store: false`).
//!
//! Reasoning models return encrypted reasoning items that must be sent back
//! with later tool results. A reply's output items are therefore kept,
//! verbatim and in order, in a state block, and replayed instead of being
//! rebuilt from the canonical blocks, as OpenAI recommends.

use std::collections::{BTreeMap, HashMap};

use reqwest::Method;
use serde_json::{Value, json};
use tokio_util::sync::CancellationToken;

use super::content::{self, Block, Role, Turn, data_url, state_block};
use super::definition::ModelDef;
use super::http::{Endpoint, StreamDecoder};
use super::sse::SseMessage;
use super::{ModelRequest, ModelResponse, ProviderError, StopReason, StreamEvent};
use crate::protocol::Usage;

const MAX_OUTPUT_TOKENS: u32 = 64_000;

pub(super) async fn stream(
    endpoint: &Endpoint,
    request: &ModelRequest,
    on_event: &mut (dyn FnMut(StreamEvent) + Send),
    cancel: &CancellationToken,
) -> Result<ModelResponse, ProviderError> {
    let model = endpoint.model(&request.model);
    let body = request_body(&endpoint.def.id, &model, request);
    let http = endpoint
        .request(Method::POST, "responses")
        .await?
        .json(&body);
    let provider_id = endpoint.def.id.as_str();
    endpoint
        .stream(http, || Decoder::new(provider_id), on_event, cancel)
        .await
}

fn request_body(provider_id: &str, model: &ModelDef, request: &ModelRequest) -> Value {
    // As the first input item rather than `instructions`, so it stays at the
    // front of the cached prefix.
    let mut input = vec![json!({ "role": "developer", "content": request.system })];
    for turn in content::conversation(&request.messages, provider_id, model) {
        input.extend(items(&turn));
    }
    let mut body = json!({
        "model": model.id,
        "input": input,
        "stream": true,
        "store": false,
        "max_output_tokens": request
            .output_limit(Some(model.max_output_tokens.map_or(MAX_OUTPUT_TOKENS, |m| m.min(MAX_OUTPUT_TOKENS))))
            .unwrap_or(MAX_OUTPUT_TOKENS),
        "stream_options": { "include_obfuscation": false },
    });
    if !request.tools.is_empty() {
        body["tools"] = request.tools.iter().map(function_tool).collect();
    }
    if model.reasoning {
        body["reasoning"] = json!({ "effort": model.effort(request.effort), "summary": "auto" });
        body["include"] = json!(["reasoning.encrypted_content"]);
    }
    if let Some(key) = &request.cache_key {
        body["prompt_cache_key"] = json!(key);
    }
    body
}

/// Not strict: strict mode would require every property and forbid extra
/// ones, which Muon's optional tool parameters don't fit. `$defs` and
/// recursive `$ref` are passed through as is.
fn function_tool(tool: &Value) -> Value {
    json!({
        "type": "function",
        "name": tool["name"],
        "description": tool["description"],
        "parameters": tool["input_schema"],
        "strict": false,
    })
}

fn items(turn: &Turn) -> Vec<Value> {
    if turn.role == Role::Assistant {
        if let Some(items) = turn.state().and_then(|s| s["items"].as_array()) {
            return items.clone();
        }
        return turn
            .blocks
            .iter()
            .filter_map(|block| match block {
                Block::Text(text) => Some(json!({ "role": "assistant", "content": text })),
                Block::ToolUse { id, name, input } => Some(json!({
                    "type": "function_call",
                    "call_id": id,
                    "name": name,
                    "arguments": input.to_string(),
                })),
                _ => None,
            })
            .collect();
    }

    let mut items = Vec::new();
    let mut parts = Vec::new();
    for block in &turn.blocks {
        match block {
            Block::ToolResult { id, content, .. } => items.push(json!({
                "type": "function_call_output",
                "call_id": id,
                "output": tool_output(content),
            })),
            other => parts.extend(input_part(other)),
        }
    }
    if !parts.is_empty() {
        items.push(json!({ "role": "user", "content": parts }));
    }
    items
}

fn input_part(block: &Block) -> Option<Value> {
    Some(match block {
        Block::Text(text) => json!({ "type": "input_text", "text": text }),
        Block::Image { media_type, data } => {
            json!({ "type": "input_image", "image_url": data_url(media_type, data) })
        }
        Block::Pdf { data, title } => json!({
            "type": "input_file",
            "filename": title.unwrap_or("document.pdf"),
            "file_data": data_url("application/pdf", data),
        }),
        _ => return None,
    })
}

/// A string, or content parts when the result has images.
fn tool_output(content: &[Block]) -> Value {
    if content.iter().any(|b| matches!(b, Block::Image { .. })) {
        return content.iter().filter_map(input_part).collect();
    }
    let text = Block::plain_text(content);
    json!(if text.is_empty() {
        "(no output)".to_owned()
    } else {
        text
    })
}

struct Decoder<'a> {
    provider_id: &'a str,
    /// Finished output items by output index.
    items: BTreeMap<u64, Value>,
    /// The terminal response, from `response.completed` or `.incomplete`.
    response: Option<Value>,
    emitted: bool,
}

impl<'a> Decoder<'a> {
    fn new(provider_id: &'a str) -> Self {
        Self {
            provider_id,
            items: BTreeMap::new(),
            response: None,
            emitted: false,
        }
    }

    fn emit(&mut self, on_event: &mut (dyn FnMut(StreamEvent) + Send), event: StreamEvent) {
        self.emitted = true;
        on_event(event);
    }
}

impl StreamDecoder for Decoder<'_> {
    fn handle(
        &mut self,
        message: &SseMessage,
        on_event: &mut (dyn FnMut(StreamEvent) + Send),
    ) -> Result<(), String> {
        let Ok(data) = serde_json::from_str::<Value>(&message.data) else {
            return Ok(());
        };
        let text = |key: &str| data[key].as_str().unwrap_or_default().to_owned();
        match data["type"].as_str().unwrap_or_default() {
            "response.output_item.added" if data["item"]["type"] == "function_call" => {
                let name = data["item"]["name"].as_str().unwrap_or_default().to_owned();
                on_event(StreamEvent::ToolInputStarted { name });
            }
            "response.output_text.delta" | "response.refusal.delta" => {
                self.emit(on_event, StreamEvent::TextDelta(text("delta")));
            }
            "response.reasoning_summary_text.delta" => {
                self.emit(on_event, StreamEvent::ThinkingDelta(text("delta")));
            }
            "response.reasoning_summary_part.added" if data["summary_index"].as_u64() > Some(0) => {
                self.emit(on_event, StreamEvent::ThinkingDelta("\n\n".into()));
            }
            // The reasoning item's encrypted content is only complete here.
            "response.output_item.done" => {
                let index = data["output_index"]
                    .as_u64()
                    .unwrap_or(self.items.len() as u64);
                self.items.insert(index, data["item"].clone());
            }
            "response.completed" | "response.incomplete" => {
                self.response = Some(data["response"].clone());
            }
            "response.failed" => {
                let error = &data["response"]["error"];
                return Err(format!(
                    "OpenAI response failed: {}",
                    error["message"].as_str().unwrap_or("unknown error")
                ));
            }
            "error" => {
                return Err(format!("OpenAI API error: {}", text("message")));
            }
            _ => {}
        }
        Ok(())
    }

    fn emitted(&self) -> bool {
        self.emitted
    }

    fn finish(self) -> Result<ModelResponse, String> {
        let response = self.response.ok_or("The stream ended early")?;
        let items: Vec<Value> = match response["output"].as_array() {
            Some(output) if !output.is_empty() => output.clone(),
            _ => self.items.into_values().collect(),
        };

        let mut content = Vec::new();
        let mut invalid_tool_inputs = HashMap::new();
        let needs_replay = items
            .iter()
            .any(|item| item["type"] == "reasoning" || item.get("phase").is_some());
        if needs_replay {
            content.push(state_block(self.provider_id, json!({ "items": items })));
        }
        for item in &items {
            match item["type"].as_str().unwrap_or_default() {
                "message" => {
                    let parts = item["content"]
                        .as_array()
                        .map(Vec::as_slice)
                        .unwrap_or_default();
                    for part in parts {
                        let text = part["text"].as_str().or(part["refusal"].as_str());
                        if let Some(text) = text.filter(|t| !t.is_empty()) {
                            content.push(json!({ "type": "text", "text": text }));
                        }
                    }
                }
                "function_call" => content.push(content::tool_use(
                    item["call_id"].as_str().unwrap_or_default(),
                    item["name"].as_str().unwrap_or_default(),
                    item["arguments"].as_str().unwrap_or_default(),
                    &mut invalid_tool_inputs,
                )),
                _ => {}
            }
        }

        let called = items.iter().any(|item| item["type"] == "function_call");
        let stop_reason = match response["status"].as_str() {
            Some("incomplete") => match response["incomplete_details"]["reason"].as_str() {
                Some("max_output_tokens") => StopReason::MaxTokens,
                Some("content_filter") => StopReason::Refusal,
                other => StopReason::Other(other.unwrap_or("incomplete").to_owned()),
            },
            _ if called => StopReason::ToolUse,
            _ => StopReason::EndTurn,
        };
        Ok(ModelResponse {
            content,
            stop_reason,
            usage: usage(&response["usage"]),
            invalid_tool_inputs,
            rate_limits: Vec::new(),
        })
    }
}

/// OpenAI counts cached tokens inside `input_tokens`; Muon's usage counts
/// them apart, as Anthropic does.
fn usage(value: &Value) -> Usage {
    let count = |v: &Value| v.as_u64().unwrap_or_default();
    let details = &value["input_tokens_details"];
    let cache_read = count(&details["cached_tokens"]);
    let cache_write = count(&details["cache_write_tokens"]);
    Usage {
        input_tokens: count(&value["input_tokens"]).saturating_sub(cache_read + cache_write),
        output_tokens: count(&value["output_tokens"]),
        cache_read_tokens: cache_read,
        cache_write_tokens: cache_write,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::{Effort, ProviderApi};
    use crate::provider::http::decode_fixture;

    fn model() -> ModelDef {
        super::super::definition::builtin("openai").describe(&super::super::ListedModel {
            id: "gpt-6.2-sol".into(),
            ..Default::default()
        })
    }

    fn request(messages: Vec<Value>) -> ModelRequest {
        ModelRequest {
            model: "gpt-6.2-sol".into(),
            system: "Be brief".into(),
            messages,
            tools: vec![crate::tools::definition(
                "read_file",
                "Read a file",
                json!({"type": "object", "properties": {"path": {"type": "string"}}, "$defs": {}}),
            )],
            effort: Effort::Xhigh,
            compact_at_tokens: Some(1000),
            long_cache: true,
            cache_key: Some("thread-1".into()),
            max_tokens: None,
        }
    }

    #[test]
    fn builds_input_items_from_the_canonical_history() {
        let body = request_body("openai", &model(), &request(content::sample_history()));
        assert_eq!(body["store"], false);
        assert_eq!(
            body["reasoning"],
            json!({"effort": "xhigh", "summary": "auto"})
        );
        assert_eq!(body["prompt_cache_key"], "thread-1");
        assert!(body.get("context_management").is_none());
        assert_eq!(
            body["tools"][0],
            json!({"type": "function", "name": "read_file", "description": "Read a file",
                   "parameters": {"type": "object", "properties": {"path": {"type": "string"}}, "$defs": {}},
                   "strict": false})
        );
        let input = body["input"].as_array().unwrap();
        assert_eq!(
            input[0],
            json!({"role": "developer", "content": "Be brief"})
        );
        let user = &input[1]["content"];
        assert_eq!(
            user[0],
            json!({"type": "input_text", "text": "Look at this"})
        );
        assert_eq!(user[1]["image_url"], "data:image/png;base64,iVBO");
        assert_eq!(
            user[2],
            json!({"type": "input_file", "filename": "spec.pdf", "file_data": "data:application/pdf;base64,JVBE"})
        );
        assert_eq!(user[3]["text"], "Document \"notes.txt\":\nremember");
        // Anthropic thinking and another provider's state are gone.
        assert_eq!(
            input[2],
            json!({"role": "assistant", "content": "Taking a screenshot."})
        );
        assert_eq!(
            input[3],
            json!({"type": "function_call", "call_id": "call_1", "name": "screenshot", "arguments": "{\"url\":\"http://x\"}"})
        );
        let output = &input[4]["output"];
        assert_eq!(
            output[0],
            json!({"type": "input_text", "text": "Saved shot.png"})
        );
        assert_eq!(output[1]["image_url"], "data:image/png;base64,SHOT");
        assert_eq!(input[5]["content"][0]["text"], "Now fix it");
        assert_eq!(input.len(), 6);
    }

    #[test]
    fn replays_its_own_output_items_verbatim() {
        let items = json!([
            {"type": "reasoning", "id": "rs_1", "summary": [], "encrypted_content": "enc"},
            {"type": "function_call", "id": "fc_1", "call_id": "call_9", "name": "x", "arguments": "{}"},
        ]);
        let history = vec![
            json!({"role": "user", "content": "go"}),
            json!({"role": "assistant", "content": [
                state_block("openai", json!({"items": items})),
                {"type": "tool_use", "id": "call_9", "name": "x", "input": {}},
            ]}),
        ];
        let body = request_body("openai", &model(), &request(history));
        assert_eq!(body["input"][2], items[0]);
        assert_eq!(body["input"][3], items[1]);
        assert_eq!(body["input"].as_array().unwrap().len(), 4);
    }

    #[test]
    fn unlisted_models_get_no_reasoning_settings() {
        let model = ModelDef::unlisted(ProviderApi::OpenaiResponses, "gpt-4.1");
        let body = request_body("openai", &model, &request(vec![]));
        assert!(body.get("reasoning").is_none() && body.get("include").is_none());
    }

    const STREAM: &str = r#"event: response.created
data: {"type":"response.created","sequence_number":0,"response":{"status":"in_progress"}}

event: response.output_item.added
data: {"type":"response.output_item.added","output_index":0,"item":{"type":"reasoning","id":"rs_1","summary":[]}}

event: response.reasoning_summary_part.added
data: {"type":"response.reasoning_summary_part.added","output_index":0,"summary_index":0,"part":{"type":"summary_text","text":""}}

event: response.reasoning_summary_text.delta
data: {"type":"response.reasoning_summary_text.delta","output_index":0,"summary_index":0,"delta":"Checking"}

event: response.output_item.done
data: {"type":"response.output_item.done","output_index":0,"item":{"type":"reasoning","id":"rs_1","summary":[{"type":"summary_text","text":"Checking"}],"encrypted_content":"gAAA"}}

event: response.output_item.added
data: {"type":"response.output_item.added","output_index":1,"item":{"type":"message","id":"msg_1","role":"assistant","content":[]}}

event: response.output_text.delta
data: {"type":"response.output_text.delta","output_index":1,"content_index":0,"delta":"Reading it."}

event: response.output_item.done
data: {"type":"response.output_item.done","output_index":1,"item":{"type":"message","id":"msg_1","role":"assistant","status":"completed","content":[{"type":"output_text","text":"Reading it.","annotations":[]}]}}

event: response.output_item.added
data: {"type":"response.output_item.added","output_index":2,"item":{"type":"function_call","id":"fc_1","call_id":"call_1","name":"read_file","arguments":""}}

event: response.function_call_arguments.delta
data: {"type":"response.function_call_arguments.delta","item_id":"fc_1","output_index":2,"delta":"{\"path\":"}

event: response.function_call_arguments.delta
data: {"type":"response.function_call_arguments.delta","item_id":"fc_1","output_index":2,"delta":"\"a.rs\"}"}

event: response.output_item.done
data: {"type":"response.output_item.done","output_index":2,"item":{"type":"function_call","id":"fc_1","call_id":"call_1","name":"read_file","arguments":"{\"path\":\"a.rs\"}","status":"completed"}}

event: response.completed
data: {"type":"response.completed","response":{"status":"completed","output":[],"usage":{"input_tokens":1200,"input_tokens_details":{"cached_tokens":1000,"cache_write_tokens":0},"output_tokens":80,"output_tokens_details":{"reasoning_tokens":50}}}}

"#;

    #[test]
    fn decodes_a_streamed_tool_call_with_reasoning() {
        let (response, events) = decode_fixture(Decoder::new("openai"), STREAM);
        let response = response.unwrap();
        assert_eq!(
            events,
            [
                StreamEvent::ThinkingDelta("Checking".into()),
                StreamEvent::TextDelta("Reading it.".into()),
                StreamEvent::ToolInputStarted {
                    name: "read_file".into()
                },
            ]
        );
        assert_eq!(response.stop_reason, StopReason::ToolUse);
        let state = &response.content[0];
        assert_eq!(state["provider"], "openai");
        assert_eq!(state["state"]["items"][0]["encrypted_content"], "gAAA");
        assert_eq!(
            response.content[1],
            json!({"type": "text", "text": "Reading it."})
        );
        assert_eq!(
            response.content[2],
            json!({"type": "tool_use", "id": "call_1", "name": "read_file", "input": {"path": "a.rs"}})
        );
        assert_eq!(
            (
                response.usage.input_tokens,
                response.usage.cache_read_tokens,
                response.usage.output_tokens
            ),
            (200, 1000, 80)
        );
    }

    #[test]
    fn reports_truncation_and_failures() {
        let incomplete = "data: {\"type\":\"response.incomplete\",\"response\":{\"status\":\"incomplete\",\"incomplete_details\":{\"reason\":\"max_output_tokens\"},\"output\":[]}}\n\n";
        let (response, _) = decode_fixture(Decoder::new("openai"), incomplete);
        assert_eq!(response.unwrap().stop_reason, StopReason::MaxTokens);

        let failed = "data: {\"type\":\"response.failed\",\"response\":{\"status\":\"failed\",\"error\":{\"code\":\"server_error\",\"message\":\"boom\"}}}\n\n";
        let (response, _) = decode_fixture(Decoder::new("openai"), failed);
        assert!(response.unwrap_err().contains("boom"));

        let (response, _) = decode_fixture(Decoder::new("openai"), "");
        assert!(response.is_err());
    }

    #[test]
    fn sends_a_client_summary_and_the_tail_after_it() {
        let history = content::client_compacted_history("openai");
        let body = request_body("openai", &model(), &request(history));
        content::assert_summary_and_tail(&body);
    }
}
