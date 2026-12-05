//! Model providers.
//!
//! The conversation history uses Anthropic Messages content blocks as its
//! canonical format (stored as raw JSON so unknown block types such as
//! `thinking` signatures or `fallback` markers round-trip untouched). Each
//! provider is described by a definition file (see `definition`) whose `api`
//! picks the translator that speaks its wire protocol; translators convert
//! to and from the canonical format inside their own module.

mod anthropic;
mod aws;
mod bedrock;
mod bedrock_converse;
mod content;
mod definition;
mod event_stream;
mod gemini;
mod http;
mod limits;
mod listing;
mod openai_chat;
mod openai_responses;
mod registry;
pub(crate) mod sse;

pub use definition::{TEMPLATE as PROVIDER_TEMPLATE, Tier, parse as parse_definition};
pub(crate) use content::{client_compaction, visible_start};
pub use registry::{Registry, Sources};
#[cfg(test)]
pub(crate) use registry::testing;
#[cfg(test)]
pub(crate) use anthropic::for_anthropic;

use std::collections::HashMap;
use std::sync::Arc;

use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tokio_util::sync::CancellationToken;

use crate::protocol::{Balance, Effort, ModelPricing, ProviderApi, RateLimit, Usage};

pub struct ModelRequest {
    /// The provider's own model id (never qualified with the provider).
    pub model: String,
    pub system: String,
    pub messages: Vec<Value>,
    pub tools: Vec<Value>,
    pub effort: Effort,
    /// Summarize earlier context server-side once the prompt reaches this many tokens.
    pub compact_at_tokens: Option<u64>,
    /// Keep the prompt cache for an hour instead of five minutes.
    pub long_cache: bool,
    /// Groups requests that share a prompt prefix, for providers that route
    /// cache hits by key (OpenAI's `prompt_cache_key`).
    pub cache_key: Option<String>,
    /// Caps the reply below the model's own output limit, for small side calls.
    pub max_tokens: Option<u32>,
}

impl ModelRequest {
    /// `model_limit` (the model's, or the translator's default), lowered to `max_tokens`.
    pub(crate) fn output_limit(&self, model_limit: Option<u32>) -> Option<u32> {
        match (model_limit, self.max_tokens) {
            (Some(limit), Some(cap)) => Some(limit.min(cap)),
            (limit, cap) => limit.or(cap),
        }
    }
}

/// Incremental output, forwarded to the UI while the response streams.
#[derive(Debug, PartialEq)]
pub enum StreamEvent {
    ThinkingDelta(String),
    TextDelta(String),
    /// The model began writing a tool call; its input is still streaming.
    ToolInputStarted {
        name: String,
    },
    /// A retryable failure; the provider is about to retry.
    Retrying(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StopReason {
    EndTurn,
    ToolUse,
    MaxTokens,
    PauseTurn,
    Refusal,
    Other(String),
}

impl StopReason {
    fn parse(s: &str) -> Self {
        match s {
            "end_turn" | "stop_sequence" => Self::EndTurn,
            "tool_use" => Self::ToolUse,
            "max_tokens" => Self::MaxTokens,
            "pause_turn" => Self::PauseTurn,
            "refusal" => Self::Refusal,
            other => Self::Other(other.to_owned()),
        }
    }
}

#[derive(Debug)]
pub struct ModelResponse {
    /// Assistant content blocks, exactly as they must be sent back.
    pub content: Vec<Value>,
    pub stop_reason: StopReason,
    pub usage: Usage,
    /// Tool calls whose streamed input was not valid JSON, keyed by tool_use id,
    /// holding the raw text. Their `input` in `content` is `{}`.
    pub invalid_tool_inputs: HashMap<String, String>,
    /// What the reply's headers said about the provider's rate limits.
    pub rate_limits: Vec<RateLimit>,
}

#[derive(Debug, thiserror::Error)]
pub enum ProviderError {
    /// Names the provider.
    #[error("No API key for {0}. Add one in Settings.")]
    MissingApiKey(String),
    #[error("cancelled")]
    Cancelled,
    #[error("{0}")]
    Api(String),
    #[error("network error: {0}")]
    Network(String),
}

/// A model a provider's API says it offers, normalized across list formats.
/// `None` means the list doesn't say.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ListedModel {
    pub id: String,
    /// The API's display name.
    pub label: Option<String>,
    pub context_window: Option<u64>,
    pub max_output_tokens: Option<u32>,
    pub pricing: Option<ModelPricing>,
    /// Takes a reasoning effort.
    pub reasoning: Option<bool>,
    pub efforts: Option<Vec<Effort>>,
    pub images: Option<bool>,
    pub pdfs: Option<bool>,
    pub tools: Option<bool>,
    /// Anthropic's server-side compaction.
    pub compaction: Option<bool>,
    /// Unix seconds.
    pub created: Option<i64>,
}

#[async_trait]
pub trait Provider: Send + Sync {
    async fn stream(
        &self,
        request: &ModelRequest,
        on_event: &mut (dyn FnMut(StreamEvent) + Send),
        cancel: &CancellationToken,
    ) -> Result<ModelResponse, ProviderError>;

    /// The chat models with tool use the API offers right now.
    async fn list_models(&self) -> Result<Vec<ListedModel>, ProviderError> {
        Ok(Vec::new())
    }

    /// The key's credit, if the provider reports it.
    async fn balance(&self) -> Result<Option<Balance>, ProviderError> {
        Ok(None)
    }
}

/// A provider definition, connected: requests go through the translator for
/// its `api`, model lists through the lister for its `modelList`.
///
/// A new wire protocol is a `ProviderApi` variant, a translator module with
/// a `stream` function, and an arm here.
struct ApiProvider(http::Endpoint);

#[async_trait]
impl Provider for ApiProvider {
    async fn stream(
        &self,
        request: &ModelRequest,
        on_event: &mut (dyn FnMut(StreamEvent) + Send),
        cancel: &CancellationToken,
    ) -> Result<ModelResponse, ProviderError> {
        let endpoint = &self.0;
        match endpoint.def.api {
            ProviderApi::AnthropicMessages => {
                anthropic::stream(endpoint, request, on_event, cancel).await
            }
            ProviderApi::OpenaiResponses => {
                openai_responses::stream(endpoint, request, on_event, cancel).await
            }
            ProviderApi::OpenaiChat => {
                openai_chat::stream(endpoint, request, on_event, cancel).await
            }
            ProviderApi::Gemini => gemini::stream(endpoint, request, on_event, cancel).await,
            ProviderApi::Bedrock => bedrock::stream(endpoint, request, on_event, cancel).await,
        }
    }

    async fn list_models(&self) -> Result<Vec<ListedModel>, ProviderError> {
        listing::list(&self.0).await
    }

    async fn balance(&self) -> Result<Option<Balance>, ProviderError> {
        limits::balance(&self.0).await
    }
}

fn connect(
    def: Arc<definition::ProviderDef>,
    key: Option<String>,
    aws: Option<Arc<aws::Session>>,
    models: Arc<Vec<definition::ModelDef>>,
) -> Arc<dyn Provider> {
    Arc::new(ApiProvider(http::Endpoint::new(def, key, aws, models)))
}
