//! The `openai-chat` translator: the Chat Completions API that most
//! OpenAI-compatible servers speak (OpenRouter, Ollama, LM Studio, vLLM,
//! Groq, Together…).
//!
//! Tool messages take text only, so images from tool results follow them in
//! a user message. OpenRouter's `reasoning_details` must come back unchanged
//! with tool calls; they're kept in a state block.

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

pub(super) async fn stream(
    endpoint: &Endpoint,
    request: &ModelRequest,
    on_event: &mut (dyn FnMut(StreamEvent) + Send),
    cancel: &CancellationToken,
) -> Result<ModelResponse, ProviderError> {
    let model = endpoint.model(&request.model);
    let body = request_body(&endpoint.def.id, &model, request);
    let http = endpoint
        .request(Method::POST, "chat/completions")
        .await?
        .json(&body);
    let provider_id = endpoint.def.id.as_str();
    endpoint
        .stream(http, || Decoder::new(provider_id), on_event, cancel)
        .await
}

fn request_body(provider_id: &str, model: &ModelDef, request: &ModelRequest) -> Value {
    let mut messages = vec![json!({ "role": "system", "content": request.system })];
    for turn in content::conversation(&request.messages, provider_id, model) {
        messages.extend(chat_messages(&turn));
    }
    let mut body = json!({
        "model": model.id,
        "messages": messages,
        "stream": true,
        "stream_options": { "include_usage": true },
    });
    if !request.tools.is_empty() {
        let tools: Vec<Value> = request
            .tools
            .iter()
            .map(|tool| {
                json!({ "type": "function", "function": {
                    "name": tool["name"],
                    "description": tool["description"],
                    "parameters": tool["input_schema"],
                }})
            })
            .collect();
        body["tools"] = json!(tools);
    }
    // Servers that don't know this field (Ollama) ignore it; without a known
    // limit, each server's own default applies.
    if let Some(limit) = request.output_limit(model.max_output_tokens) {
        body["max_completion_tokens"] = json!(limit);
    }
    if model.reasoning {
        body["reasoning_effort"] = json!(model.effort(request.effort));
    }
    body
}

fn chat_messages(turn: &Turn) -> Vec<Value> {
    if turn.role == Role::Assistant {
        let mut message = json!({ "role": "assistant", "content": Value::Null });
        let texts: Vec<&str> = turn
            .blocks
            .iter()
            .filter_map(|b| match b {
                Block::Text(text) => Some(text.as_ref()),
                _ => None,
            })
            .collect();
        if !texts.is_empty() {
            message["content"] = json!(texts.join("\n\n"));
        }
        let calls: Vec<Value> = turn
            .blocks
            .iter()
            .filter_map(|b| match b {
                Block::ToolUse { id, name, input } => Some(json!({
                    "id": id,
                    "type": "function",
                    "function": { "name": name, "arguments": input.to_string() },
                })),
                _ => None,
            })
            .collect();
        if !calls.is_empty() {
            message["tool_calls"] = json!(calls);
        }
        if let Some(details) = turn.state().map(|s| &s["reasoning_details"]) {
            message["reasoning_details"] = details.clone();
        }
        return vec![message];
    }

    let mut messages = Vec::new();
    let mut tool_images = Vec::new();
    let mut parts = Vec::new();
    for block in &turn.blocks {
        match block {
            Block::ToolResult { id, content, .. } => {
                let text = Block::plain_text(content);
                messages.push(json!({
                    "role": "tool",
                    "tool_call_id": id,
                    "content": if text.is_empty() { "(no output)".to_owned() } else { text },
                }));
                tool_images.extend(
                    content
                        .iter()
                        .filter(|b| matches!(b, Block::Image { .. }))
                        .filter_map(content_part),
                );
            }
            other => parts.extend(content_part(other)),
        }
    }
    if !tool_images.is_empty() {
        let note = json!({ "type": "text", "text": "Images from the tool results above:" });
        tool_images.insert(0, note);
        messages.push(json!({ "role": "user", "content": tool_images }));
    }
    if parts.iter().all(|p| p["type"] == "text") {
        // Plain strings work with every server; some don't take parts.
        let texts: Vec<&str> = parts.iter().filter_map(|p| p["text"].as_str()).collect();
        if !texts.is_empty() {
            messages.push(json!({ "role": "user", "content": texts.join("\n\n") }));
        }
    } else {
        messages.push(json!({ "role": "user", "content": parts }));
    }
    messages
}

fn content_part(block: &Block) -> Option<Value> {
    Some(match block {
        Block::Text(text) => json!({ "type": "text", "text": text }),
        Block::Image { media_type, data } => {
            json!({ "type": "image_url", "image_url": { "url": data_url(media_type, data) } })
        }
        Block::Pdf { data, title } => json!({ "type": "file", "file": {
            "filename": title.unwrap_or("document.pdf"),
            "file_data": data_url("application/pdf", data),
        }}),
        _ => return None,
    })
}

#[derive(Default)]
struct PartialCall {
    id: String,
    name: String,
    arguments: String,
}

struct Decoder<'a> {
    provider_id: &'a str,
    text: String,
    calls: BTreeMap<u64, PartialCall>,
    reasoning_details: Vec<Value>,
    finish_reason: Option<String>,
    done: bool,
    usage: Usage,
    emitted: bool,
}

impl<'a> Decoder<'a> {
    fn new(provider_id: &'a str) -> Self {
        Self {
            provider_id,
            text: String::new(),
            calls: BTreeMap::new(),
            reasoning_details: Vec::new(),
            finish_reason: None,
            done: false,
            usage: Usage::default(),
            emitted: false,
        }
    }

    fn read_delta(&mut self, delta: &Value, on_event: &mut (dyn FnMut(StreamEvent) + Send)) {
        if let Some(text) = delta["content"].as_str().filter(|t| !t.is_empty()) {
            self.text.push_str(text);
            self.emitted = true;
            on_event(StreamEvent::TextDelta(text.to_owned()));
        }
        // OpenRouter and Ollama say `reasoning`; vLLM and others `reasoning_content`.
        let reasoning = delta["reasoning"]
            .as_str()
            .or(delta["reasoning_content"].as_str());
        if let Some(text) = reasoning.filter(|t| !t.is_empty()) {
            self.emitted = true;
            on_event(StreamEvent::ThinkingDelta(text.to_owned()));
        }
        for detail in delta["reasoning_details"].as_array().into_iter().flatten() {
            merge_detail(&mut self.reasoning_details, detail);
        }
        for call in delta["tool_calls"].as_array().into_iter().flatten() {
            let index = call["index"].as_u64().unwrap_or(self.calls.len() as u64);
            let partial = self.calls.entry(index).or_default();
            if let Some(id) = call["id"].as_str() {
                partial.id = id.to_owned();
            }
            let function = &call["function"];
            if let Some(name) = function["name"].as_str().filter(|n| !n.is_empty()) {
                if partial.name.is_empty() {
                    on_event(StreamEvent::ToolInputStarted {
                        name: name.to_owned(),
                    });
                }
                partial.name = name.to_owned();
            }
            if let Some(arguments) = function["arguments"].as_str() {
                partial.arguments.push_str(arguments);
            }
        }
    }
}

/// Reasoning details stream in pieces that share an `index`; their text
/// fields concatenate, other fields (signatures, ids) are taken as they come.
fn merge_detail(details: &mut Vec<Value>, piece: &Value) {
    let existing = details
        .iter_mut()
        .filter_map(Value::as_object_mut)
        .find(|d| d.get("index") == piece.get("index") && d.get("type") == piece.get("type"));
    let (Some(target), Some(fields)) = (existing, piece.as_object()) else {
        details.push(piece.clone());
        return;
    };
    for (key, value) in fields {
        match (key.as_str(), target.get_mut(key), value.as_str()) {
            ("text" | "summary" | "data", Some(Value::String(text)), Some(more)) => {
                text.push_str(more)
            }
            (_, _, _) if !value.is_null() => {
                target.insert(key.clone(), value.clone());
            }
            _ => {}
        }
    }
}

impl StreamDecoder for Decoder<'_> {
    fn handle(
        &mut self,
        message: &SseMessage,
        on_event: &mut (dyn FnMut(StreamEvent) + Send),
    ) -> Result<(), String> {
        if message.data.trim() == "[DONE]" {
            self.done = true;
            return Ok(());
        }
        let Ok(data) = serde_json::from_str::<Value>(&message.data) else {
            return Ok(());
        };
        if let Some(error) = data.get("error").filter(|e| !e.is_null()) {
            let message = error["message"]
                .as_str()
                .or(error.as_str())
                .unwrap_or("unknown");
            // The type or code is what tells a retryable error from a fatal one.
            let kind = error["type"].as_str().or(error["code"].as_str());
            return Err(match kind {
                Some(kind) => format!("API error ({kind}): {message}"),
                None => format!("API error: {message}"),
            });
        }
        if !data["usage"].is_null() {
            self.usage = usage(&data["usage"]);
        }
        let choice = &data["choices"][0];
        self.read_delta(&choice["delta"], on_event);
        if let Some(reason) = choice["finish_reason"].as_str() {
            self.finish_reason = Some(reason.to_owned());
        }
        Ok(())
    }

    fn emitted(&self) -> bool {
        self.emitted
    }

    fn finish(self) -> Result<ModelResponse, String> {
        if self.finish_reason.is_none() && !self.done {
            return Err("The stream ended early".into());
        }
        let mut content = Vec::new();
        if !self.reasoning_details.is_empty() {
            let state = json!({ "reasoning_details": self.reasoning_details });
            content.push(state_block(self.provider_id, state));
        }
        if !self.text.is_empty() {
            content.push(json!({ "type": "text", "text": self.text }));
        }
        let mut invalid_tool_inputs = HashMap::new();
        for (index, call) in &self.calls {
            // Some servers leave out call ids.
            let id = match call.id.as_str() {
                "" => format!("call_{index}_{}", uuid::Uuid::new_v4().simple()),
                id => id.to_owned(),
            };
            content.push(content::tool_use(
                &id,
                &call.name,
                &call.arguments,
                &mut invalid_tool_inputs,
            ));
        }
        let stop_reason = match self.finish_reason.as_deref() {
            _ if !self.calls.is_empty() => StopReason::ToolUse,
            Some("length") => StopReason::MaxTokens,
            Some("content_filter") => StopReason::Refusal,
            Some("stop") | None => StopReason::EndTurn,
            Some(other) => StopReason::Other(other.to_owned()),
        };
        Ok(ModelResponse {
            content,
            stop_reason,
            usage: self.usage,
            invalid_tool_inputs,
            rate_limits: Vec::new(),
            duration_ms: 0,
        })
    }
}

/// Cached tokens are counted inside `prompt_tokens`; Muon counts them apart.
fn usage(value: &Value) -> Usage {
    let count = |v: &Value| v.as_u64().unwrap_or_default();
    let details = &value["prompt_tokens_details"];
    let cache_read = count(&details["cached_tokens"]);
    let cache_write = count(&details["cache_write_tokens"]);
    Usage {
        input_tokens: count(&value["prompt_tokens"]).saturating_sub(cache_read + cache_write),
        output_tokens: count(&value["completion_tokens"]),
        cache_read_tokens: cache_read,
        cache_write_tokens: cache_write,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::{Effort, ProviderApi};
    use crate::provider::http::decode_fixture;

    fn request(messages: Vec<Value>) -> ModelRequest {
        ModelRequest {
            model: "m".into(),
            system: "Be brief".into(),
            messages,
            tools: vec![crate::tools::definition(
                "read_file",
                "Read",
                json!({"type": "object"}),
            )],
            effort: Effort::High,
            compact_at_tokens: Some(1000),
            clear_tool_outputs: None,
            long_cache: false,
            cache_key: Some("t".into()),
            max_tokens: None,
            server_tools: Vec::new(),
            show_reasoning: false,
        }
    }

    fn capable_model() -> ModelDef {
        let mut model = ModelDef::unlisted(ProviderApi::OpenaiChat, "acme/coder");
        model.images = true;
        model.pdfs = true;
        model.reasoning = true;
        model.max_output_tokens = Some(32000);
        model
    }

    #[test]
    fn builds_messages_from_the_canonical_history() {
        let body = request_body(
            "openrouter",
            &capable_model(),
            &request(content::sample_history()),
        );
        assert_eq!(body["reasoning_effort"], "high");
        assert_eq!(body["max_completion_tokens"], 32000);
        assert_eq!(body["tools"][0]["function"]["name"], "read_file");
        let messages = body["messages"].as_array().unwrap();
        assert_eq!(
            messages[0],
            json!({"role": "system", "content": "Be brief"})
        );
        let user = &messages[1]["content"];
        assert_eq!(user[1]["image_url"]["url"], "data:image/png;base64,iVBO");
        assert_eq!(user[2]["file"]["filename"], "spec.pdf");
        assert_eq!(
            messages[2],
            json!({"role": "assistant", "content": "Taking a screenshot.", "tool_calls": [
                {"id": "call_1", "type": "function", "function": {"name": "screenshot", "arguments": "{\"url\":\"http://x\"}"}}
            ]})
        );
        assert_eq!(messages[3]["role"], "tool");
        assert_eq!(
            messages[3]["content"],
            "Saved shot.png\n[The image from this result is attached below.]"
        );
        assert_eq!(
            messages[4]["content"][1]["image_url"]["url"],
            "data:image/png;base64,SHOT"
        );
        assert_eq!(
            messages[5],
            json!({"role": "user", "content": "Now fix it"})
        );
    }

    #[test]
    fn a_plain_local_model_gets_text_only_and_no_extras() {
        let model = ModelDef::unlisted(ProviderApi::OpenaiChat, "llama3:8b");
        let body = request_body("ollama", &model, &request(content::sample_history()));
        assert!(
            body.get("reasoning_effort").is_none() && body.get("max_completion_tokens").is_none()
        );
        let user = &body["messages"][1]["content"];
        assert!(user.as_str().unwrap().contains("can't read images"));
        // No image follow-up after the tool message.
        assert_eq!(
            body["messages"][4],
            json!({"role": "user", "content": "Now fix it"})
        );
    }

    #[test]
    fn sends_back_its_own_reasoning_details() {
        let details = json!([{"type": "reasoning.encrypted", "data": "xyz", "index": 0}]);
        let history = vec![
            json!({"role": "user", "content": "go"}),
            json!({"role": "assistant", "content": [
                state_block("openrouter", json!({"reasoning_details": details})),
                {"type": "tool_use", "id": "c1", "name": "x", "input": {}},
            ]}),
        ];
        let body = request_body("openrouter", &capable_model(), &request(history.clone()));
        assert_eq!(body["messages"][2]["reasoning_details"], details);
        let body = request_body("ollama", &capable_model(), &request(history));
        assert!(body["messages"][2].get("reasoning_details").is_none());
    }

    const STREAM: &str = r#": OPENROUTER PROCESSING

data: {"choices":[{"index":0,"delta":{"role":"assistant","reasoning":"Look","reasoning_details":[{"type":"reasoning.text","text":"Look","index":0}]}}]}

data: {"choices":[{"index":0,"delta":{"reasoning":"ing","reasoning_details":[{"type":"reasoning.text","text":"ing","signature":"sig","index":0}]}}]}

data: {"choices":[{"index":0,"delta":{"content":"On it."}}]}

data: {"choices":[{"index":0,"delta":{"tool_calls":[{"index":0,"id":"call_a","type":"function","function":{"name":"read_file","arguments":""}}]}}]}

data: {"choices":[{"index":0,"delta":{"tool_calls":[{"index":0,"function":{"arguments":"{\"path\":"}}]}}]}

data: {"choices":[{"index":0,"delta":{"tool_calls":[{"index":0,"function":{"arguments":"\"a.rs\"}"}}]}}]}

data: {"choices":[{"index":0,"delta":{},"finish_reason":"tool_calls"}]}

data: {"choices":[{"index":0,"delta":{},"finish_reason":"tool_calls"}],"usage":{"prompt_tokens":500,"completion_tokens":40,"prompt_tokens_details":{"cached_tokens":300}}}

data: [DONE]

"#;

    #[test]
    fn decodes_streamed_tool_calls_reasoning_and_usage() {
        let (response, events) = decode_fixture(Decoder::new("openrouter"), STREAM);
        let response = response.unwrap();
        assert_eq!(
            events,
            [
                StreamEvent::ThinkingDelta("Look".into()),
                StreamEvent::ThinkingDelta("ing".into()),
                StreamEvent::TextDelta("On it.".into()),
                StreamEvent::ToolInputStarted {
                    name: "read_file".into()
                },
            ]
        );
        assert_eq!(response.stop_reason, StopReason::ToolUse);
        assert_eq!(
            response.content[0]["state"]["reasoning_details"],
            json!([{"type": "reasoning.text", "text": "Looking", "signature": "sig", "index": 0}])
        );
        assert_eq!(
            response.content[1],
            json!({"type": "text", "text": "On it."})
        );
        assert_eq!(response.content[2]["input"], json!({"path": "a.rs"}));
        assert_eq!(
            (
                response.usage.input_tokens,
                response.usage.cache_read_tokens
            ),
            (200, 300)
        );
    }

    #[test]
    fn flags_invalid_arguments_and_names_missing_ids() {
        let stream = "data: {\"choices\":[{\"delta\":{\"tool_calls\":[{\"index\":0,\"function\":{\"name\":\"x\",\"arguments\":\"{oops\"}}]},\"finish_reason\":\"length\"}]}\n\n";
        let (response, _) = decode_fixture(Decoder::new("ollama"), stream);
        let response = response.unwrap();
        let id = response.content[0]["id"].as_str().unwrap();
        assert!(id.starts_with("call_0_"));
        assert_eq!(response.invalid_tool_inputs[id], "{oops");
        let (response, _) = decode_fixture(
            Decoder::new("ollama"),
            "data: {\"choices\":[{\"delta\":{\"content\":\"hi\"}}]}\n\n",
        );
        assert!(response.is_err(), "a stream that just stops is incomplete");
    }

    #[test]
    fn sends_a_client_summary_and_the_tail_after_it() {
        let history = content::client_compacted_history("openrouter");
        let body = request_body("openrouter", &capable_model(), &request(history));
        content::assert_summary_and_tail(&body);
        assert_eq!(body["messages"][1]["role"], "user");
    }

    #[test]
    fn cleared_outputs_keep_the_request_prefix_stable() {
        let round = |id: &str, output: &str| {
            [
                json!({"role": "assistant", "content": [
                    {"type": "tool_use", "id": id, "name": "read_file", "input": {"path": "big.rs"}},
                ]}),
                json!({"role": "user", "content": [
                    {"type": "tool_result", "tool_use_id": id, "content": output},
                ]}),
            ]
        };
        let mut history = vec![json!({"role": "user", "content": "Go"})];
        history.extend(round("r1", &"x".repeat(5_000)));
        history.extend(round("r2", "y"));
        // Muon clears r1 in the batch it records with the newest message.
        history.last_mut().unwrap()["content"]
            .as_array_mut()
            .unwrap()
            .push(content::cleared_outputs(&["r1".to_owned()]));
        let first = request_body("local", &capable_model(), &request(history.clone()));
        history.extend(round("r3", "z"));
        let second = request_body("local", &capable_model(), &request(history));

        let first = first["messages"].as_array().unwrap();
        let second = second["messages"].as_array().unwrap();
        assert_eq!(
            &second[..first.len()],
            first.as_slice(),
            "the next request extends this one"
        );
        assert!(
            first[3]["content"]
                .as_str()
                .unwrap()
                .starts_with("[Output cleared")
        );
    }
}
