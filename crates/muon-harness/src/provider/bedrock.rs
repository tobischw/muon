//! The `bedrock` translator: models on Amazon Bedrock's runtime API.
//!
//! Claude takes the Anthropic Messages body through InvokeModel, so it keeps
//! what the `anthropic-messages` translator does: thinking, tools, images,
//! PDFs, prompt caching and compaction. Other models go through Converse
//! (`bedrock_converse`). Both stream AWS event-stream frames; InvokeModel
//! wraps each Messages API event in a `chunk`.
//!
//! What Bedrock does differently from Anthropic's API: the model is in the
//! URL, the version and betas are body fields (`anthropic_version`,
//! `anthropic_beta`), and there are no server-side fallbacks and no
//! automatic caching (the conversation's end is marked explicitly instead).

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as BASE64;
use reqwest::Method;
use serde_json::{Value, json};
use tokio_util::sync::CancellationToken;

use super::definition::ModelDef;
use super::http::{Endpoint, Framing, StreamDecoder, percent_encode};
use super::sse::SseMessage;
use super::{ModelRequest, ModelResponse, ProviderError, StreamEvent, anthropic, bedrock_converse};

/// The Messages API version InvokeModel takes in the body. Claude 4.7 and
/// later also take `2026-10-21`; this one works for every Claude model, and
/// Muon sends nothing the two versions treat differently.
const ANTHROPIC_VERSION: &str = "bedrock-2023-05-31";

pub(super) async fn stream(
    endpoint: &Endpoint,
    request: &ModelRequest,
    on_event: &mut (dyn FnMut(StreamEvent) + Send),
    cancel: &CancellationToken,
) -> Result<ModelResponse, ProviderError> {
    let model = endpoint.model(&request.model);
    if !is_anthropic(&model.id) {
        return bedrock_converse::stream(endpoint, &model, request, on_event, cancel).await;
    }
    let body = invoke_body(&model, request);
    let path = format!(
        "model/{}/invoke-with-response-stream",
        percent_encode(&model.id)
    );
    let http = endpoint
        .request(Method::POST, &path)
        .await?
        .header("accept", "application/vnd.amazon.eventstream")
        .json(&body);
    endpoint
        .stream(http, ChunkDecoder::default, on_event, cancel)
        .await
}

/// The control plane (model lists) is the runtime's host with `-runtime`
/// dropped: `bedrock-runtime.<region>.amazonaws.com` → `bedrock.<region>.amazonaws.com`.
pub(super) fn control_plane_url(runtime_url: &str) -> String {
    runtime_url.replacen("bedrock-runtime", "bedrock", 1)
}

/// Bedrock model ids are `provider.model`, behind a geography for inference
/// profiles (`us.anthropic.claude-…`), and possibly inside an ARN.
pub(super) fn is_anthropic(model_id: &str) -> bool {
    let id = model_id.rsplit('/').next().unwrap_or(model_id);
    id.split('.').take(2).any(|part| part == "anthropic")
}

/// The Messages API body, adapted to InvokeModel.
fn invoke_body(model: &ModelDef, request: &ModelRequest) -> Value {
    let messages = anthropic::for_provider_without_server_tools(&request.messages);
    let mut body = anthropic::request_body(model, request, &messages);
    let fields = body.as_object_mut().expect("request bodies are objects");
    // The model is in the URL, and the endpoint always streams.
    fields.remove("model");
    fields.remove("stream");
    fields.remove("fallbacks");
    if let Some(cache_control) = fields.remove("cache_control") {
        mark_conversation_end(&mut body["messages"], cache_control);
    }
    // Some Claude deployments on Bedrock reject it; tool input then arrives
    // whole instead of streaming, which changes nothing else.
    for tool in body["tools"].as_array_mut().into_iter().flatten() {
        if let Some(tool) = tool.as_object_mut() {
            tool.remove("eager_input_streaming");
        }
    }
    let betas = anthropic::betas(&body);
    body["anthropic_version"] = json!(ANTHROPIC_VERSION);
    if !betas.is_empty() {
        body["anthropic_beta"] = json!(betas);
    }
    body
}

/// A cache breakpoint on the conversation's last block, where automatic
/// caching would put it, so each turn reads the previous turn's cache.
fn mark_conversation_end(messages: &mut Value, cache_control: Value) {
    let Some(last) = messages.as_array_mut().and_then(|m| m.last_mut()) else {
        return;
    };
    if let Some(text) = last["content"].as_str().filter(|t| !t.is_empty()) {
        last["content"] = json!([{ "type": "text", "text": text }]);
    }
    let Some(blocks) = last["content"].as_array_mut() else {
        return;
    };
    // Thinking blocks can't carry a breakpoint.
    let cacheable = blocks
        .iter_mut()
        .rev()
        .find(|b| !matches!(b["type"].as_str(), Some("thinking" | "redacted_thinking")));
    if let Some(block) = cacheable {
        block["cache_control"] = cache_control;
    }
}

/// InvokeModel's stream: each `chunk` event carries one Messages API event,
/// base64-encoded, which the Anthropic translator reads as it would from SSE.
#[derive(Default)]
struct ChunkDecoder(anthropic::Assembler);

impl StreamDecoder for ChunkDecoder {
    const FRAMING: Framing = Framing::AwsEventStream;

    fn handle(
        &mut self,
        message: &SseMessage,
        on_event: &mut (dyn FnMut(StreamEvent) + Send),
    ) -> Result<(), String> {
        if message.event != "chunk" {
            return Ok(());
        }
        let chunk: Value = serde_json::from_str(&message.data)
            .map_err(|e| format!("Unreadable chunk from Bedrock: {e}"))?;
        let bytes = BASE64
            .decode(chunk["bytes"].as_str().unwrap_or_default())
            .map_err(|e| format!("Unreadable chunk from Bedrock: {e}"))?;
        let data = String::from_utf8_lossy(&bytes).into_owned();
        let event = serde_json::from_str::<Value>(&data).unwrap_or_default()["type"]
            .as_str()
            .unwrap_or_default()
            .to_owned();
        self.0.handle(&SseMessage { event, data }, on_event)
    }

    fn emitted(&self) -> bool {
        self.0.emitted()
    }

    fn finish(self) -> Result<ModelResponse, String> {
        self.0.finish()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::Effort;
    use crate::provider::event_stream::{exception_frame, frame};
    use crate::provider::http::decode_frames;
    use crate::provider::{ListedModel, StopReason, content, definition};

    fn model(id: &str) -> ModelDef {
        definition::builtin("bedrock").describe(&ListedModel {
            id: id.into(),
            ..ListedModel::default()
        })
    }

    fn request(model: &str, messages: Vec<Value>) -> ModelRequest {
        ModelRequest {
            model: model.into(),
            system: "sys".into(),
            messages,
            tools: vec![crate::tools::definition(
                "read_file",
                "Read a file",
                json!({"type": "object"}),
            )],
            effort: Effort::Xhigh,
            compact_at_tokens: Some(150_000),
            clear_tool_outputs: None,
            long_cache: true,
            cache_key: None,
            max_tokens: None,
            server_tools: Vec::new(),
            show_reasoning: false,
        }
    }

    #[test]
    fn routes_claude_to_invoke_model_and_others_to_converse() {
        for id in [
            "us.anthropic.claude-opus-5-5",
            "anthropic.claude-haiku-4-5-20251001-v1:0",
            "arn:aws:bedrock:us-east-1:123456789012:inference-profile/global.anthropic.claude-sonnet-5-5",
        ] {
            assert!(is_anthropic(id), "{id}");
        }
        for id in [
            "us.meta.llama4-maverick-17b-instruct-v1:0",
            "amazon.nova-pro-v1:0",
            "openai.gpt-oss-120b-1:0",
        ] {
            assert!(!is_anthropic(id), "{id}");
        }
        assert_eq!(
            control_plane_url("https://bedrock-runtime.eu-west-1.amazonaws.com"),
            "https://bedrock.eu-west-1.amazonaws.com"
        );
    }

    #[test]
    fn builds_the_invoke_model_body_from_the_capabilities_the_file_gives() {
        let opus = model("us.anthropic.claude-opus-5-5");
        let body = invoke_body(&opus, &request(&opus.id, content::sample_history()));
        assert_eq!(body["anthropic_version"], ANTHROPIC_VERSION);
        assert_eq!(body["anthropic_beta"], json!(["compact-2026-01-12"]));
        for key in ["model", "stream", "fallbacks", "cache_control"] {
            assert!(body.get(key).is_none(), "{key}");
        }
        assert_eq!(body["thinking"]["type"], "adaptive");
        assert_eq!(body["output_config"]["effort"], "xhigh");
        assert_eq!(
            body["context_management"]["edits"][0]["trigger"]["value"],
            150_000
        );
        assert!(body["tools"][0].get("eager_input_streaming").is_none());
        assert_eq!(body["tools"][0]["name"], "read_file");
        // Explicit breakpoints: the system prompt and the conversation's end.
        assert_eq!(body["system"][0]["cache_control"]["ttl"], "1h");
        let messages = body["messages"].as_array().unwrap();
        let last = messages.last().unwrap()["content"].as_array().unwrap();
        assert_eq!(last.last().unwrap()["cache_control"]["ttl"], "1h");
        assert!(last[0].get("cache_control").is_none());
        // Images, PDFs and thinking go as they are; other providers' state doesn't.
        assert_eq!(messages[0]["content"][1]["type"], "image");
        assert_eq!(
            messages[0]["content"][2]["source"]["media_type"],
            "application/pdf"
        );
        assert_eq!(messages[1]["content"][0]["type"], "thinking");
        assert!(
            messages[1]["content"]
                .as_array()
                .unwrap()
                .iter()
                .all(|b| b["type"] != "muon_provider_state")
        );

        // Opus 4.6 takes no `xhigh`; Haiku 4.5 takes neither adaptive
        // thinking nor compaction.
        let older = model("us.anthropic.claude-opus-4-6-v1");
        let body = invoke_body(&older, &request(&older.id, content::sample_history()));
        assert_eq!(body["output_config"]["effort"], "high");
        let haiku = model("us.anthropic.claude-haiku-4-5-20251001-v1:0");
        let body = invoke_body(&haiku, &request(&haiku.id, content::sample_history()));
        for key in [
            "thinking",
            "output_config",
            "context_management",
            "anthropic_beta",
        ] {
            assert!(body.get(key).is_none(), "{key}");
        }
    }

    #[test]
    fn a_text_only_last_message_becomes_a_block_for_the_breakpoint() {
        let mut messages = json!([{"role": "user", "content": "hi"}]);
        mark_conversation_end(&mut messages, json!({"type": "ephemeral"}));
        assert_eq!(
            messages[0]["content"],
            json!([{"type": "text", "text": "hi", "cache_control": {"type": "ephemeral"}}])
        );
    }

    fn chunk(event: Value) -> Vec<u8> {
        let bytes = BASE64.encode(event.to_string());
        frame(
            "chunk",
            &json!({ "bytes": bytes, "p": "abcdef" }).to_string(),
        )
    }

    #[test]
    fn decodes_messages_events_from_invoke_model_chunks() {
        let mut body = Vec::new();
        for event in [
            json!({"type":"message_start","message":{"usage":{"input_tokens":12,"cache_read_input_tokens":900}}}),
            json!({"type":"content_block_start","index":0,"content_block":{"type":"thinking","thinking":""}}),
            json!({"type":"content_block_delta","index":0,"delta":{"type":"thinking_delta","thinking":"Plan"}}),
            json!({"type":"content_block_delta","index":0,"delta":{"type":"signature_delta","signature":"sig"}}),
            json!({"type":"content_block_start","index":1,"content_block":{"type":"tool_use","id":"toolu_1","name":"read_file","input":{}}}),
            json!({"type":"content_block_delta","index":1,"delta":{"type":"input_json_delta","partial_json":"{\"path\":\"a.rs\"}"}}),
            json!({"type":"message_delta","delta":{"stop_reason":"tool_use"},"usage":{"output_tokens":7}}),
            json!({"type":"message_stop","amazon-bedrock-invocationMetrics":{"inputTokenCount":12,"outputTokenCount":7,"invocationLatency":900,"firstByteLatency":300}}),
        ] {
            body.extend(chunk(event));
        }
        let (response, events) = decode_frames(ChunkDecoder::default(), &body);
        let response = response.unwrap();
        assert_eq!(
            events,
            [
                StreamEvent::ThinkingDelta("Plan".into()),
                StreamEvent::ToolInputStarted {
                    name: "read_file".into()
                },
            ]
        );
        assert_eq!(response.stop_reason, StopReason::ToolUse);
        assert_eq!(response.content[0]["signature"], "sig");
        assert_eq!(response.content[1]["input"]["path"], "a.rs");
        assert_eq!(
            (
                response.usage.input_tokens,
                response.usage.cache_read_tokens,
                response.usage.output_tokens
            ),
            (12, 900, 7)
        );
    }

    #[test]
    fn exceptions_mid_stream_fail_the_attempt() {
        let mut body = chunk(json!({"type":"message_start","message":{"usage":{}}}));
        body.extend(exception_frame(
            "modelStreamErrorException",
            "The model stopped",
        ));
        let (response, _) = decode_frames(ChunkDecoder::default(), &body);
        assert_eq!(
            response.unwrap_err(),
            "modelStreamErrorException: The model stopped"
        );
    }

    #[test]
    fn claude_on_bedrock_takes_a_client_summary() {
        let opus = model("us.anthropic.claude-opus-5-5");
        let history = content::client_compacted_history("bedrock");
        let body = invoke_body(&opus, &request(&opus.id, history));
        content::assert_summary_and_tail(&body);
        assert_eq!(body["messages"][0]["role"], "user");
    }
}
