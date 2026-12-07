//! Bedrock's Converse API (`converse-stream`), for the models on Bedrock
//! other than Claude: one request and stream format across Llama, Mistral,
//! Nova, DeepSeek, Qwen, gpt-oss and the rest. Tools, images, PDFs and
//! reasoning are translated; which of them a model takes is up to the model.
//!
//! Some models' reasoning must come back with the next request as it was,
//! signature included. A reply's reasoning blocks are kept in a state block
//! tagged with the model and replayed to that model only.

use std::borrow::Cow;
use std::collections::{BTreeMap, HashMap, HashSet};

use reqwest::Method;
use serde_json::{Value, json};
use tokio_util::sync::CancellationToken;

use super::anthropic::replacement_id;
use super::content::{self, Block, Role, Turn, state_block};
use super::definition::ModelDef;
use super::http::{Endpoint, Framing, StreamDecoder, percent_encode};
use super::sse::SseMessage;
use super::{ModelRequest, ModelResponse, ProviderError, StopReason, StreamEvent};
use crate::protocol::{Effort, Usage};

const MAX_OUTPUT_TOKENS: u32 = 64_000;
/// The longest document name Converse takes is 200 characters; this leaves
/// room for a ` (n)` that makes it unique.
const MAX_DOCUMENT_NAME: usize = 190;

/// `model` is the one `request.model` names, described.
pub(super) async fn stream(
    endpoint: &Endpoint,
    model: &ModelDef,
    request: &ModelRequest,
    on_event: &mut (dyn FnMut(StreamEvent) + Send),
    cancel: &CancellationToken,
) -> Result<ModelResponse, ProviderError> {
    let body = request_body(&endpoint.def.id, model, request);
    let path = format!("model/{}/converse-stream", percent_encode(&model.id));
    let http = endpoint.request(Method::POST, &path).await?.json(&body);
    let provider_id = endpoint.def.id.as_str();
    let model_id = model.id.as_str();
    endpoint
        .stream(
            http,
            || Decoder::new(provider_id, model_id),
            on_event,
            cancel,
        )
        .await
}

fn request_body(provider_id: &str, model: &ModelDef, request: &ModelRequest) -> Value {
    let mut documents = DocumentNames::default();
    let mut messages: Vec<Value> = Vec::new();
    for turn in content::conversation(&request.messages, provider_id, model) {
        let (role, blocks) = match turn.role {
            Role::User => ("user", user_content(&turn, &mut documents)),
            Role::Assistant => ("assistant", assistant_content(&turn, &model.id)),
        };
        // Converse takes neither empty messages nor two in a row from one role.
        match messages.last_mut() {
            _ if blocks.is_empty() => {}
            Some(last) if last["role"] == role => {
                let existing = last["content"].as_array_mut().expect("content is an array");
                existing.extend(blocks);
            }
            _ => messages.push(json!({ "role": role, "content": blocks })),
        }
    }
    let mut body = json!({ "messages": messages });
    if !request.system.trim().is_empty() {
        body["system"] = json!([{ "text": request.system }]);
    }
    if !request.tools.is_empty() {
        let tools: Vec<Value> = request
            .tools
            .iter()
            .map(|tool| {
                json!({ "toolSpec": {
                    "name": tool["name"],
                    "description": tool["description"],
                    "inputSchema": { "json": tool["input_schema"] },
                }})
            })
            .collect();
        body["toolConfig"] = json!({ "tools": tools });
    }
    // Models' output limits vary widely and a larger request fails, so it's
    // sent only when known; otherwise the model's default applies.
    if let Some(max) = request.output_limit(model.max_output_tokens) {
        body["inferenceConfig"] = json!({ "maxTokens": max.min(MAX_OUTPUT_TOKENS) });
    }
    if model.reasoning {
        body["outputConfig"] = json!({ "effort": converse_effort(model, request.effort) });
    }
    body
}

/// Converse doesn't turn on extended thinking, and without it efforts
/// above `high` are refused.
fn converse_effort(model: &ModelDef, requested: Effort) -> Effort {
    let effort = model.effort(requested);
    if effort as u8 > Effort::High as u8 {
        Effort::High
    } else {
        effort
    }
}

fn user_content(turn: &Turn, documents: &mut DocumentNames) -> Vec<Value> {
    turn.blocks
        .iter()
        .filter_map(|block| match block {
            Block::ToolResult {
                id,
                content,
                is_error,
                ..
            } => {
                let mut parts: Vec<Value> = content.iter().filter_map(media).collect();
                // A result needs some content.
                if parts.is_empty() {
                    parts.push(json!({ "text": "(no output)" }));
                }
                let status = if *is_error { "error" } else { "success" };
                Some(json!({ "toolResult": {
                    "toolUseId": tool_id(id), "content": parts, "status": status,
                }}))
            }
            Block::Pdf { data, title } => Some(json!({ "document": {
                "format": "pdf", "name": documents.name(*title), "source": { "bytes": data },
            }})),
            other => media(other),
        })
        .collect()
}

/// Text and images, which go the same way in messages and tool results.
fn media(block: &Block) -> Option<Value> {
    match block {
        // Converse refuses blank text.
        Block::Text(text) if !text.trim().is_empty() => Some(json!({ "text": text })),
        Block::Image { media_type, data } => Some(match image_format(media_type) {
            Some(format) => json!({ "image": { "format": format, "source": { "bytes": data } } }),
            None => json!({ "text": format!("[An image of type {media_type} was left out.]") }),
        }),
        _ => None,
    }
}

fn image_format(media_type: &str) -> Option<&'static str> {
    match media_type {
        "image/png" => Some("png"),
        "image/jpeg" | "image/jpg" => Some("jpeg"),
        "image/gif" => Some("gif"),
        "image/webp" => Some("webp"),
        _ => None,
    }
}

fn assistant_content(turn: &Turn, model_id: &str) -> Vec<Value> {
    let reasoning = turn
        .state()
        .filter(|state| state["model"] == model_id)
        .and_then(|state| state["reasoning"].as_array())
        .cloned()
        .unwrap_or_default();
    let replies = turn.blocks.iter().filter_map(|block| match block {
        Block::Text(text) if !text.trim().is_empty() => Some(json!({ "text": text })),
        Block::ToolUse { id, name, input } => Some(json!({ "toolUse": {
            "toolUseId": tool_id(id), "name": name, "input": input,
        }})),
        _ => None,
    });
    reasoning.into_iter().chain(replies).collect()
}

/// Converse takes the same tool call ids as Anthropic (`[a-zA-Z0-9_-]+`).
fn tool_id(id: &str) -> Cow<'_, str> {
    replacement_id(id).map_or(Cow::Borrowed(id), Cow::Owned)
}

/// Converse needs a name for each document, unique within the request and
/// made of letters, digits, single spaces, hyphens, parentheses and brackets.
#[derive(Default)]
struct DocumentNames(HashSet<String>);

impl DocumentNames {
    fn name(&mut self, title: Option<&str>) -> String {
        let allowed = |c: char| c.is_alphanumeric() || "-()[]".contains(c);
        let cleaned: String = title
            .unwrap_or_default()
            .chars()
            .map(|c| if allowed(c) { c } else { ' ' })
            .collect();
        let words: Vec<&str> = cleaned.split_whitespace().collect();
        let mut base: String = words.join(" ").chars().take(MAX_DOCUMENT_NAME).collect();
        if base.trim().is_empty() {
            base = "Document".into();
        }
        let base = base.trim_end().to_owned();
        let mut name = base.clone();
        for n in 2.. {
            if self.0.insert(name.clone()) {
                break;
            }
            name = format!("{base} ({n})");
        }
        name
    }
}

struct Decoder<'a> {
    provider_id: &'a str,
    model_id: &'a str,
    /// The reply's content blocks by index.
    blocks: BTreeMap<u64, PartialBlock>,
    stop_reason: Option<String>,
    usage: Usage,
    emitted: bool,
}

enum PartialBlock {
    Text(String),
    ToolUse {
        id: String,
        name: String,
        input: String,
    },
    Reasoning {
        text: String,
        signature: String,
        /// Reasoning the model encrypted, base64.
        redacted: Option<String>,
    },
}

impl<'a> Decoder<'a> {
    fn new(provider_id: &'a str, model_id: &'a str) -> Self {
        Self {
            provider_id,
            model_id,
            blocks: BTreeMap::new(),
            stop_reason: None,
            usage: Usage::default(),
            emitted: false,
        }
    }

    fn delta(&mut self, index: u64, delta: &Value, on_event: &mut (dyn FnMut(StreamEvent) + Send)) {
        let text = |value: &Value| value.as_str().map(str::to_owned);
        if let Some(piece) = text(&delta["text"]) {
            let block = self
                .blocks
                .entry(index)
                .or_insert_with(|| PartialBlock::Text(String::new()));
            if let PartialBlock::Text(text) = block {
                text.push_str(&piece);
                self.emitted = true;
                on_event(StreamEvent::TextDelta(piece));
            }
        } else if let Some(piece) = text(&delta["toolUse"]["input"]) {
            if let Some(PartialBlock::ToolUse { input, .. }) = self.blocks.get_mut(&index) {
                input.push_str(&piece);
            }
        } else if delta["reasoningContent"].is_object() {
            let reasoning = &delta["reasoningContent"];
            let block = self
                .blocks
                .entry(index)
                .or_insert_with(|| PartialBlock::Reasoning {
                    text: String::new(),
                    signature: String::new(),
                    redacted: None,
                });
            let PartialBlock::Reasoning {
                text: thinking,
                signature,
                redacted,
            } = block
            else {
                return;
            };
            if let Some(piece) = text(&reasoning["text"]) {
                thinking.push_str(&piece);
                self.emitted = true;
                on_event(StreamEvent::ThinkingDelta(piece));
            }
            if let Some(piece) = text(&reasoning["signature"]) {
                signature.push_str(&piece);
            }
            if let Some(data) = text(&reasoning["redactedContent"]) {
                *redacted = Some(data);
            }
        }
    }
}

impl StreamDecoder for Decoder<'_> {
    const FRAMING: Framing = Framing::AwsEventStream;

    fn handle(
        &mut self,
        message: &SseMessage,
        on_event: &mut (dyn FnMut(StreamEvent) + Send),
    ) -> Result<(), String> {
        let Ok(data) = serde_json::from_str::<Value>(&message.data) else {
            return Ok(());
        };
        let index = data["contentBlockIndex"].as_u64().unwrap_or(0);
        match message.event.as_str() {
            "contentBlockStart" => {
                let tool = &data["start"]["toolUse"];
                if let Some(name) = tool["name"].as_str() {
                    on_event(StreamEvent::ToolInputStarted {
                        name: name.to_owned(),
                    });
                    self.blocks.insert(
                        index,
                        PartialBlock::ToolUse {
                            id: tool["toolUseId"].as_str().unwrap_or_default().to_owned(),
                            name: name.to_owned(),
                            input: String::new(),
                        },
                    );
                }
            }
            "contentBlockDelta" => self.delta(index, &data["delta"], on_event),
            "messageStop" => {
                self.stop_reason = data["stopReason"].as_str().map(str::to_owned);
            }
            "metadata" => self.usage = usage(&data["usage"]),
            _ => {}
        }
        Ok(())
    }

    fn emitted(&self) -> bool {
        self.emitted
    }

    fn finish(self) -> Result<ModelResponse, String> {
        let has_tool_calls = self
            .blocks
            .values()
            .any(|b| matches!(b, PartialBlock::ToolUse { .. }));
        let stop_reason = match self.stop_reason.as_deref() {
            None => return Err("The stream ended early".into()),
            // Usually passing glitches; a retry tends to go through.
            Some(reason @ ("malformed_model_output" | "malformed_tool_use")) => {
                return Err(format!("The model stopped with {reason}"));
            }
            _ if has_tool_calls => StopReason::ToolUse,
            Some("guardrail_intervened" | "content_filtered") => StopReason::Refusal,
            Some("model_context_window_exceeded") => StopReason::MaxTokens,
            Some(reason) => StopReason::parse(reason),
        };

        let mut reasoning = Vec::new();
        let mut content = Vec::new();
        let mut invalid_tool_inputs = HashMap::new();
        for block in self.blocks.into_values() {
            match block {
                PartialBlock::Text(text) if !text.is_empty() => {
                    content.push(json!({ "type": "text", "text": text }));
                }
                PartialBlock::Text(_) => {}
                PartialBlock::ToolUse { id, name, input } => {
                    content.push(content::tool_use(
                        &id,
                        &name,
                        &input,
                        &mut invalid_tool_inputs,
                    ));
                }
                PartialBlock::Reasoning {
                    redacted: Some(data),
                    ..
                } => reasoning.push(json!({ "reasoningContent": { "redactedContent": data } })),
                PartialBlock::Reasoning {
                    text, signature, ..
                } => {
                    let mut reasoning_text = json!({ "text": text });
                    if !signature.is_empty() {
                        reasoning_text["signature"] = json!(signature);
                    }
                    reasoning
                        .push(json!({ "reasoningContent": { "reasoningText": reasoning_text } }));
                }
            }
        }
        if !reasoning.is_empty() {
            let state = json!({ "model": self.model_id, "reasoning": reasoning });
            content.insert(0, state_block(self.provider_id, state));
        }
        Ok(ModelResponse {
            content,
            stop_reason,
            usage: self.usage,
            invalid_tool_inputs,
            rate_limits: Vec::new(),
        })
    }
}

fn usage(value: &Value) -> Usage {
    let count = |key: &str| value[key].as_u64().unwrap_or_default();
    Usage {
        input_tokens: count("inputTokens"),
        output_tokens: count("outputTokens"),
        cache_read_tokens: count("cacheReadInputTokens"),
        cache_write_tokens: count("cacheWriteInputTokens"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::ProviderApi;
    use crate::provider::event_stream::frame;
    use crate::provider::http::decode_frames;

    fn model(id: &str) -> ModelDef {
        let mut model = ModelDef::unlisted(ProviderApi::Bedrock, id);
        model.images = true;
        model.pdfs = true;
        model
    }

    fn request(messages: Vec<Value>) -> ModelRequest {
        ModelRequest {
            model: "us.meta.llama4-maverick-17b-instruct-v1:0".into(),
            system: "Be brief".into(),
            messages,
            tools: vec![crate::tools::definition(
                "screenshot",
                "Take a screenshot",
                json!({"type": "object", "properties": {"url": {"type": "string"}}}),
            )],
            effort: Effort::Max,
            compact_at_tokens: None,
            clear_tool_outputs: None,
            long_cache: false,
            cache_key: None,
            max_tokens: None,
            server_tools: Vec::new(),
        }
    }

    #[test]
    fn builds_converse_messages_from_the_canonical_history() {
        let model = model("us.meta.llama4-maverick-17b-instruct-v1:0");
        let body = request_body("bedrock", &model, &request(content::sample_history()));
        assert_eq!(body["system"], json!([{"text": "Be brief"}]));
        assert_eq!(
            body["toolConfig"]["tools"][0]["toolSpec"]["inputSchema"]["json"]["properties"]["url"]
                ["type"],
            "string"
        );
        assert!(body.get("inferenceConfig").is_none(), "no limit is known");
        assert!(body.get("outputConfig").is_none(), "no reasoning hinted");

        let messages = body["messages"].as_array().unwrap();
        assert_eq!(messages.len(), 3);
        let user = &messages[0]["content"];
        assert_eq!(user[0], json!({"text": "Look at this"}));
        assert_eq!(
            user[1],
            json!({"image": {"format": "png", "source": {"bytes": "iVBO"}}})
        );
        assert_eq!(
            user[2],
            json!({"document": {"format": "pdf", "name": "spec pdf", "source": {"bytes": "JVBE"}}})
        );
        assert_eq!(
            user[3],
            json!({"text": "Document \"notes.txt\":\nremember"})
        );
        assert_eq!(
            messages[1]["content"],
            json!([
                {"text": "Taking a screenshot."},
                {"toolUse": {"toolUseId": "call_1", "name": "screenshot", "input": {"url": "http://x"}}},
            ])
        );
        assert_eq!(
            messages[2]["content"][0],
            json!({"toolResult": {"toolUseId": "call_1", "status": "success", "content": [
                {"text": "Saved shot.png"},
                {"image": {"format": "png", "source": {"bytes": "SHOT"}}},
            ]}})
        );
        assert_eq!(messages[2]["content"][1], json!({"text": "Now fix it"}));
    }

    #[test]
    fn replays_reasoning_to_the_model_that_wrote_it_only() {
        let reasoning =
            json!([{"reasoningContent": {"reasoningText": {"text": "hmm", "signature": "SIG"}}}]);
        let history = vec![
            json!({"role": "user", "content": "go"}),
            json!({"role": "assistant", "content": [
                state_block("bedrock", json!({"model": "deepseek.r1-v1:0", "reasoning": reasoning})),
                {"type": "text", "text": "done"},
            ]}),
            json!({"role": "user", "content": "next"}),
        ];
        let mut request = request(history);
        request.tools.clear();
        let own = request_body("bedrock", &model("deepseek.r1-v1:0"), &request);
        assert_eq!(own["messages"][1]["content"][0], reasoning[0]);
        assert!(own.get("toolConfig").is_none());
        let other = request_body("bedrock", &model("amazon.nova-pro-v1:0"), &request);
        assert_eq!(other["messages"][1]["content"], json!([{"text": "done"}]));
    }

    #[test]
    fn limits_effort_and_output_to_what_the_model_takes() {
        let mut model = model("acme.reasoner-v1:0");
        model.reasoning = true;
        model.max_output_tokens = Some(8192);
        let body = request_body(
            "bedrock",
            &model,
            &request(vec![json!({"role": "user", "content": "hi"})]),
        );
        assert_eq!(body["outputConfig"]["effort"], "high");
        assert_eq!(body["inferenceConfig"]["maxTokens"], 8192);
    }

    #[test]
    fn document_names_are_valid_and_unique() {
        let mut names = DocumentNames::default();
        assert_eq!(
            names.name(Some("Q3 report.final.pdf")),
            "Q3 report final pdf"
        );
        assert_eq!(
            names.name(Some("Q3 report final pdf")),
            "Q3 report final pdf (2)"
        );
        assert_eq!(names.name(Some("../..")), "Document");
        assert_eq!(names.name(None), "Document (2)");
    }

    #[test]
    fn decodes_a_converse_stream() {
        let mut body = Vec::new();
        for (event, payload) in [
            ("messageStart", json!({"role": "assistant"})),
            (
                "contentBlockDelta",
                json!({"contentBlockIndex": 0, "delta": {"reasoningContent": {"text": "Think"}}}),
            ),
            (
                "contentBlockDelta",
                json!({"contentBlockIndex": 0, "delta": {"reasoningContent": {"signature": "SIG"}}}),
            ),
            ("contentBlockStop", json!({"contentBlockIndex": 0})),
            (
                "contentBlockDelta",
                json!({"contentBlockIndex": 1, "delta": {"text": "Let me "}}),
            ),
            (
                "contentBlockDelta",
                json!({"contentBlockIndex": 1, "delta": {"text": "look."}}),
            ),
            (
                "contentBlockStart",
                json!({"contentBlockIndex": 2, "start": {"toolUse": {"toolUseId": "tooluse_1", "name": "read_file"}}}),
            ),
            (
                "contentBlockDelta",
                json!({"contentBlockIndex": 2, "delta": {"toolUse": {"input": "{\"path\":"}}}),
            ),
            (
                "contentBlockDelta",
                json!({"contentBlockIndex": 2, "delta": {"toolUse": {"input": "\"a.rs\"}"}}}),
            ),
            ("messageStop", json!({"stopReason": "tool_use"})),
            (
                "metadata",
                json!({"usage": {"inputTokens": 30, "outputTokens": 9, "cacheReadInputTokens": 100, "totalTokens": 139}, "metrics": {"latencyMs": 400}}),
            ),
        ] {
            body.extend(frame(event, &payload.to_string()));
        }
        let (response, events) = decode_frames(Decoder::new("bedrock", "deepseek.r1-v1:0"), &body);
        let response = response.unwrap();
        assert_eq!(
            events,
            [
                StreamEvent::ThinkingDelta("Think".into()),
                StreamEvent::TextDelta("Let me ".into()),
                StreamEvent::TextDelta("look.".into()),
                StreamEvent::ToolInputStarted {
                    name: "read_file".into()
                },
            ]
        );
        assert_eq!(response.stop_reason, StopReason::ToolUse);
        assert_eq!(
            response.content[0]["state"],
            json!({"model": "deepseek.r1-v1:0", "reasoning": [
                {"reasoningContent": {"reasoningText": {"text": "Think", "signature": "SIG"}}},
            ]})
        );
        assert_eq!(
            response.content[1],
            json!({"type": "text", "text": "Let me look."})
        );
        assert_eq!(
            response.content[2],
            json!({"type": "tool_use", "id": "tooluse_1", "name": "read_file", "input": {"path": "a.rs"}})
        );
        assert_eq!(
            (
                response.usage.input_tokens,
                response.usage.cache_read_tokens,
                response.usage.output_tokens
            ),
            (30, 100, 9)
        );
    }

    #[test]
    fn maps_stop_reasons() {
        let stop = |reason: &str| {
            let body = frame("messageStop", &json!({"stopReason": reason}).to_string());
            decode_frames(Decoder::new("bedrock", "m"), &body).0
        };
        assert_eq!(stop("end_turn").unwrap().stop_reason, StopReason::EndTurn);
        assert_eq!(
            stop("max_tokens").unwrap().stop_reason,
            StopReason::MaxTokens
        );
        assert_eq!(
            stop("content_filtered").unwrap().stop_reason,
            StopReason::Refusal
        );
        assert!(stop("malformed_tool_use").is_err());
        let (ended_early, _) = decode_frames(Decoder::new("bedrock", "m"), &[]);
        assert!(ended_early.is_err());
    }

    #[test]
    fn sends_a_client_summary_and_the_tail_after_it() {
        let model = model("us.meta.llama4-maverick-17b-instruct-v1:0");
        let history = content::client_compacted_history("bedrock");
        let body = request_body("bedrock", &model, &request(history));
        content::assert_summary_and_tail(&body);
        let roles: Vec<&str> = body["messages"]
            .as_array()
            .unwrap()
            .iter()
            .map(|m| m["role"].as_str().unwrap())
            .collect();
        assert_eq!(
            roles,
            ["user", "assistant", "user"],
            "Converse needs alternating roles"
        );
    }
}
