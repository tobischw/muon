//! The `gemini` translator: the Gemini API's `streamGenerateContent`.
//!
//! Gemini signs its reasoning with thought signatures on the parts of a
//! reply and rejects function calls sent back without them. A reply's parts
//! are kept verbatim in a state block and replayed as they were, since
//! signatures must stay on the part they came with. Function calls from
//! other models carry the documented placeholder signature instead.

use std::collections::HashMap;

use reqwest::Method;
use serde_json::{Value, json};
use tokio_util::sync::CancellationToken;

use super::content::{self, Block, Role, Turn, state_block};
use super::definition::ModelDef;
use super::http::{Endpoint, StreamDecoder};
use super::sse::SseMessage;
use super::{ModelRequest, ModelResponse, ProviderError, StopReason, StreamEvent};
use crate::protocol::{Effort, Usage};

const MAX_OUTPUT_TOKENS: u32 = 64_000;
/// Gemini's documented signature for function calls it didn't write.
const FOREIGN_SIGNATURE: &str = "skip_thought_signature_validator";
/// Image types a function response may carry.
const TOOL_IMAGE_TYPES: [&str; 3] = ["image/png", "image/jpeg", "image/webp"];

pub(super) async fn stream(
    endpoint: &Endpoint,
    request: &ModelRequest,
    on_event: &mut (dyn FnMut(StreamEvent) + Send),
    cancel: &CancellationToken,
) -> Result<ModelResponse, ProviderError> {
    let model = endpoint.model(&request.model);
    let body = request_body(&endpoint.def.id, &model, request);
    let path = format!("models/{}:streamGenerateContent?alt=sse", model.id);
    let http = endpoint.request(Method::POST, &path).await?.json(&body);
    let provider_id = endpoint.def.id.as_str();
    endpoint
        .stream(http, || Decoder::new(provider_id), on_event, cancel)
        .await
}

fn request_body(provider_id: &str, model: &ModelDef, request: &ModelRequest) -> Value {
    let mut contents: Vec<Value> = Vec::new();
    for turn in content::conversation(&request.messages, provider_id, model) {
        let (role, parts) = match turn.role {
            Role::User => ("user", user_parts(&turn, model)),
            Role::Assistant => ("model", model_parts(&turn)),
        };
        // Consecutive turns of one role become one content.
        match contents.last_mut() {
            Some(last) if last["role"] == role => {
                let existing = last["parts"].as_array_mut().expect("parts are arrays");
                existing.extend(parts);
            }
            _ if parts.is_empty() => {}
            _ => contents.push(json!({ "role": role, "parts": parts })),
        }
    }
    let max_output = request
        .output_limit(Some(
            model
                .max_output_tokens
                .map_or(MAX_OUTPUT_TOKENS, |m| m.min(MAX_OUTPUT_TOKENS)),
        ))
        .unwrap_or(MAX_OUTPUT_TOKENS);
    let mut body = json!({
        "systemInstruction": { "parts": [{ "text": request.system }] },
        "contents": contents,
        "generationConfig": { "maxOutputTokens": max_output },
    });
    if !request.tools.is_empty() {
        // `parametersJsonSchema` takes full JSON Schema, including `$defs`,
        // recursive `$ref` and `anyOf`; `parameters` takes only an OpenAPI subset.
        let declarations: Vec<Value> = request
            .tools
            .iter()
            .map(|tool| {
                json!({
                    "name": tool["name"],
                    "description": tool["description"],
                    "parametersJsonSchema": tool["input_schema"],
                })
            })
            .collect();
        body["tools"] = json!([{ "functionDeclarations": declarations }]);
    }
    if model.reasoning {
        body["generationConfig"]["thinkingConfig"] = json!({
            "thinkingLevel": thinking_level(model, request.effort),
            "includeThoughts": true,
        });
    }
    body
}

/// Without a list of the model's levels, stay within those every thinking
/// model takes.
fn thinking_level(model: &ModelDef, effort: Effort) -> Effort {
    match (&model.efforts, model.effort(effort)) {
        (None, Effort::Xhigh | Effort::Max) => Effort::High,
        (_, effort) => effort,
    }
}

fn model_parts(turn: &Turn) -> Vec<Value> {
    if let Some(parts) = turn.state().and_then(|s| s["parts"].as_array()) {
        return parts.clone();
    }
    let mut signed = false;
    turn.blocks
        .iter()
        .filter_map(|block| match block {
            Block::Text(text) => Some(json!({ "text": text })),
            Block::ToolUse { id, name, input } => {
                let mut part = json!({ "functionCall": { "name": name, "args": input, "id": id } });
                // Only the first call of a reply carries a signature.
                if !std::mem::replace(&mut signed, true) {
                    part["thoughtSignature"] = json!(FOREIGN_SIGNATURE);
                }
                Some(part)
            }
            _ => None,
        })
        .collect()
}

fn user_parts(turn: &Turn, model: &ModelDef) -> Vec<Value> {
    turn.blocks
        .iter()
        .filter_map(|block| match block {
            Block::ToolResult {
                id,
                name,
                content,
                is_error,
            } => Some(function_response(id, name, content, *is_error, model)),
            other => media_part(other),
        })
        .collect()
}

fn media_part(block: &Block) -> Option<Value> {
    Some(match block {
        Block::Text(text) => json!({ "text": text }),
        Block::Image { media_type, data } => {
            json!({ "inlineData": { "mimeType": media_type, "data": data } })
        }
        Block::Pdf { data, .. } => {
            json!({ "inlineData": { "mimeType": "application/pdf", "data": data } })
        }
        _ => return None,
    })
}

/// Images go in the response's own `parts`, referenced from `response` by
/// display name, as multimodal function responses work.
fn function_response(
    id: &str,
    name: &str,
    content: &[Block],
    is_error: bool,
    model: &ModelDef,
) -> Value {
    let mut texts = Vec::new();
    let mut images = Vec::new();
    let mut refs = Vec::new();
    for block in content {
        match block {
            Block::Text(text) => texts.push(text.to_string()),
            Block::Image { media_type, data }
                if model.images && TOOL_IMAGE_TYPES.contains(media_type) =>
            {
                let extension = media_type.trim_start_matches("image/");
                let display_name = format!("{id}-{}.{extension}", images.len() + 1);
                refs.push(json!({ "$ref": display_name }));
                images.push(json!({ "inlineData": {
                    "mimeType": media_type, "data": data, "displayName": display_name,
                }}));
            }
            Block::Image { .. } => {
                texts.push("[An image Gemini can't take here was left out.]".into())
            }
            _ => {}
        }
    }
    let text = texts.join("\n");
    let mut response = if is_error {
        json!({ "error": text })
    } else {
        json!({ "output": text })
    };
    if !refs.is_empty() {
        response["images"] = json!(refs);
    }
    let mut function_response = json!({ "name": name, "id": id, "response": response });
    if !images.is_empty() {
        function_response["parts"] = json!(images);
    }
    json!({ "functionResponse": function_response })
}

struct Decoder<'a> {
    provider_id: &'a str,
    /// The reply's parts, with streamed text pieces joined.
    parts: Vec<Value>,
    finish_reason: Option<String>,
    blocked: bool,
    usage: Usage,
    emitted: bool,
}

impl<'a> Decoder<'a> {
    fn new(provider_id: &'a str) -> Self {
        Self {
            provider_id,
            parts: Vec::new(),
            finish_reason: None,
            blocked: false,
            usage: Usage::default(),
            emitted: false,
        }
    }

    fn add_part(&mut self, part: &Value, on_event: &mut (dyn FnMut(StreamEvent) + Send)) {
        if let Some(text) = part["text"].as_str() {
            let thought = part["thought"] == true;
            if !text.is_empty() {
                self.emitted = true;
                on_event(if thought {
                    StreamEvent::ThinkingDelta(text.to_owned())
                } else {
                    StreamEvent::TextDelta(text.to_owned())
                });
            }
            // A signature belongs to its own part; never merge across one.
            let joinable = |last: &Value| {
                last["text"].is_string()
                    && (last["thought"] == true) == thought
                    && last.get("thoughtSignature").is_none()
                    && part.get("thoughtSignature").is_none()
            };
            if let Some(last) = self.parts.last_mut().filter(|last| joinable(last)) {
                let joined = format!("{}{text}", last["text"].as_str().unwrap_or_default());
                last["text"] = json!(joined);
                return;
            }
        }
        let mut part = part.clone();
        if let Some(call) = part.get_mut("functionCall") {
            let name = call["name"].as_str().unwrap_or_default().to_owned();
            on_event(StreamEvent::ToolInputStarted { name });
            // Older models leave out call ids; the tool result needs one.
            if call["id"].as_str().is_none_or(str::is_empty) {
                call["id"] = json!(format!("call_{}", uuid::Uuid::new_v4().simple()));
            }
        }
        self.parts.push(part);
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
        if let Some(error) = data.get("error") {
            let message = error["message"].as_str().unwrap_or("unknown");
            return Err(format!("Gemini API error: {message}"));
        }
        if data["promptFeedback"]["blockReason"].is_string() {
            self.blocked = true;
        }
        let candidate = &data["candidates"][0];
        for part in candidate["content"]["parts"]
            .as_array()
            .into_iter()
            .flatten()
        {
            self.add_part(part, on_event);
        }
        if let Some(reason) = candidate["finishReason"].as_str() {
            self.finish_reason = Some(reason.to_owned());
        }
        // Cumulative within a stream: the last report is the total.
        if data["usageMetadata"].is_object() {
            self.usage = usage(&data["usageMetadata"]);
        }
        Ok(())
    }

    fn emitted(&self) -> bool {
        self.emitted
    }

    fn finish(self) -> Result<ModelResponse, String> {
        let stop_reason = match self.finish_reason.as_deref() {
            _ if self.blocked => StopReason::Refusal,
            None => return Err("The stream ended early".into()),
            // Usually passing glitches; a retry tends to go through.
            Some(
                reason @ ("MALFORMED_FUNCTION_CALL"
                | "MALFORMED_RESPONSE"
                | "UNEXPECTED_TOOL_CALL"
                | "MISSING_THOUGHT_SIGNATURE"),
            ) => return Err(format!("Gemini stopped with {reason}")),
            _ if self.parts.iter().any(|p| p.get("functionCall").is_some()) => StopReason::ToolUse,
            Some("STOP") => StopReason::EndTurn,
            Some("MAX_TOKENS" | "CONTINUATION") => StopReason::MaxTokens,
            Some(
                "SAFETY"
                | "RECITATION"
                | "BLOCKLIST"
                | "PROHIBITED_CONTENT"
                | "SPII"
                | "IMAGE_SAFETY"
                | "IMAGE_PROHIBITED_CONTENT",
            ) => StopReason::Refusal,
            Some(other) => StopReason::Other(other.to_owned()),
        };

        let mut content = Vec::new();
        if self
            .parts
            .iter()
            .any(|p| p.get("thoughtSignature").is_some())
        {
            content.push(state_block(
                self.provider_id,
                json!({ "parts": self.parts }),
            ));
        }
        let mut invalid_tool_inputs = HashMap::new();
        let mut text = String::new();
        for part in self.parts.iter().filter(|p| p["thought"] != true) {
            if let Some(piece) = part["text"].as_str() {
                text.push_str(piece);
            } else if let Some(call) = part.get("functionCall") {
                let id = call["id"].as_str().unwrap_or_default();
                let name = call["name"].as_str().unwrap_or_default();
                let arguments = call.get("args").map(Value::to_string).unwrap_or_default();
                if !text.is_empty() {
                    content.push(json!({ "type": "text", "text": std::mem::take(&mut text) }));
                }
                content.push(content::tool_use(
                    id,
                    name,
                    &arguments,
                    &mut invalid_tool_inputs,
                ));
            }
        }
        if !text.is_empty() {
            content.push(json!({ "type": "text", "text": text }));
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

/// Cached tokens are counted inside `promptTokenCount`, thinking outside
/// `candidatesTokenCount`; Muon counts the former apart and the latter in.
fn usage(value: &Value) -> Usage {
    let count = |key: &str| value[key].as_u64().unwrap_or_default();
    let cached = count("cachedContentTokenCount");
    Usage {
        input_tokens: (count("promptTokenCount") + count("toolUsePromptTokenCount"))
            .saturating_sub(cached),
        output_tokens: count("candidatesTokenCount") + count("thoughtsTokenCount"),
        cache_read_tokens: cached,
        cache_write_tokens: 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::ProviderApi;
    use crate::provider::http::decode_fixture;

    fn model() -> ModelDef {
        super::super::definition::builtin("gemini").describe(&super::super::ListedModel {
            id: "gemini-4-carbon".into(),
            ..Default::default()
        })
    }

    fn request(messages: Vec<Value>) -> ModelRequest {
        ModelRequest {
            model: "gemini-4-carbon".into(),
            system: "Be brief".into(),
            messages,
            tools: vec![crate::tools::definition(
                "show_widget",
                "Show a widget",
                json!({"type": "object", "properties": {"node": {"$ref": "#/$defs/node"}},
                       "$defs": {"node": {"type": "object", "properties": {"children": {"type": "array", "items": {"$ref": "#/$defs/node"}}}}}}),
            )],
            effort: Effort::Max,
            compact_at_tokens: Some(1000),
            long_cache: false,
            cache_key: None,
            max_tokens: None,
        }
    }

    #[test]
    fn builds_contents_from_the_canonical_history() {
        let body = request_body("gemini", &model(), &request(content::sample_history()));
        assert_eq!(body["systemInstruction"]["parts"][0]["text"], "Be brief");
        assert_eq!(
            body["generationConfig"]["thinkingConfig"],
            json!({"thinkingLevel": "high", "includeThoughts": true})
        );
        let declaration = &body["tools"][0]["functionDeclarations"][0];
        assert_eq!(
            declaration["parametersJsonSchema"]["$defs"]["node"]["type"],
            "object"
        );
        assert!(declaration.get("parameters").is_none());

        let contents = body["contents"].as_array().unwrap();
        assert_eq!(contents.len(), 3);
        let user = &contents[0]["parts"];
        assert_eq!(
            user[1],
            json!({"inlineData": {"mimeType": "image/png", "data": "iVBO"}})
        );
        assert_eq!(
            user[2],
            json!({"inlineData": {"mimeType": "application/pdf", "data": "JVBE"}})
        );
        assert_eq!(contents[1]["role"], "model");
        assert_eq!(
            contents[1]["parts"],
            json!([
                {"text": "Taking a screenshot."},
                {"functionCall": {"name": "screenshot", "args": {"url": "http://x"}, "id": "call_1"},
                 "thoughtSignature": "skip_thought_signature_validator"},
            ])
        );
        let response = &contents[2]["parts"][0]["functionResponse"];
        assert_eq!(response["name"], "screenshot");
        assert_eq!(response["id"], "call_1");
        assert_eq!(
            response["response"],
            json!({"output": "Saved shot.png", "images": [{"$ref": "call_1-1.png"}]})
        );
        assert_eq!(
            response["parts"][0]["inlineData"]["displayName"],
            "call_1-1.png"
        );
        assert_eq!(contents[2]["parts"][1], json!({"text": "Now fix it"}));
    }

    #[test]
    fn replays_its_own_parts_and_clamps_effort_without_a_level_list() {
        let parts = json!([{"functionCall": {"name": "x", "args": {}, "id": "f1"}, "thoughtSignature": "real"}]);
        let history = vec![
            json!({"role": "user", "content": "go"}),
            json!({"role": "assistant", "content": [
                state_block("gemini", json!({"parts": parts})),
                {"type": "tool_use", "id": "f1", "name": "x", "input": {}},
            ]}),
        ];
        let mut model = ModelDef::unlisted(ProviderApi::Gemini, "gemini-next");
        model.reasoning = true;
        let body = request_body("gemini", &model, &request(history));
        assert_eq!(body["contents"][1]["parts"], parts);
        assert_eq!(
            body["generationConfig"]["thinkingConfig"]["thinkingLevel"],
            "high"
        );
    }

    const STREAM: &str = r#"data: {"candidates":[{"content":{"role":"model","parts":[{"text":"Planning","thought":true}]}}],"usageMetadata":{"promptTokenCount":900}}

data: {"candidates":[{"content":{"role":"model","parts":[{"text":"Let me "}]}}]}

data: {"candidates":[{"content":{"role":"model","parts":[{"text":"look."}]}}]}

data: {"candidates":[{"content":{"role":"model","parts":[{"functionCall":{"name":"read_file","args":{"path":"a.rs"},"id":"fc1"},"thoughtSignature":"SIG"}]},"finishReason":"STOP"}],"usageMetadata":{"promptTokenCount":900,"cachedContentTokenCount":600,"candidatesTokenCount":20,"thoughtsTokenCount":30}}

"#;

    #[test]
    fn decodes_streamed_parts_with_signatures_and_usage() {
        let (response, events) = decode_fixture(Decoder::new("gemini"), STREAM);
        let response = response.unwrap();
        assert_eq!(
            events,
            [
                StreamEvent::ThinkingDelta("Planning".into()),
                StreamEvent::TextDelta("Let me ".into()),
                StreamEvent::TextDelta("look.".into()),
                StreamEvent::ToolInputStarted {
                    name: "read_file".into()
                },
            ]
        );
        assert_eq!(response.stop_reason, StopReason::ToolUse);
        let parts = &response.content[0]["state"]["parts"];
        assert_eq!(parts[1], json!({"text": "Let me look."}));
        assert_eq!(parts[2]["thoughtSignature"], "SIG");
        assert_eq!(
            response.content[1],
            json!({"type": "text", "text": "Let me look."})
        );
        assert_eq!(
            response.content[2],
            json!({"type": "tool_use", "id": "fc1", "name": "read_file", "input": {"path": "a.rs"}})
        );
        let usage = &response.usage;
        assert_eq!(
            (
                usage.input_tokens,
                usage.cache_read_tokens,
                usage.output_tokens
            ),
            (300, 600, 50)
        );
    }

    #[test]
    fn maps_blocks_and_glitches() {
        let blocked = "data: {\"promptFeedback\":{\"blockReason\":\"SAFETY\"}}\n\n";
        let (response, _) = decode_fixture(Decoder::new("gemini"), blocked);
        assert_eq!(response.unwrap().stop_reason, StopReason::Refusal);
        let malformed =
            "data: {\"candidates\":[{\"finishReason\":\"MALFORMED_FUNCTION_CALL\"}]}\n\n";
        let (response, _) = decode_fixture(Decoder::new("gemini"), malformed);
        assert!(response.is_err());
        let call = "data: {\"candidates\":[{\"content\":{\"parts\":[{\"functionCall\":{\"name\":\"x\",\"args\":{}}}]},\"finishReason\":\"STOP\"}]}\n\n";
        let (response, _) = decode_fixture(Decoder::new("gemini"), call);
        let response = response.unwrap();
        assert!(
            response.content[0]["id"]
                .as_str()
                .unwrap()
                .starts_with("call_")
        );
    }

    #[test]
    fn sends_a_client_summary_and_the_tail_after_it() {
        let history = content::client_compacted_history("gemini");
        let body = request_body("gemini", &model(), &request(history));
        content::assert_summary_and_tail(&body);
        let roles: Vec<&str> = body["contents"]
            .as_array()
            .unwrap()
            .iter()
            .map(|c| c["role"].as_str().unwrap())
            .collect();
        assert_eq!(roles, ["user", "model", "user"], "the summary joins the kept message");
    }
}
