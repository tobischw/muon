//! One small request to a (usually cheap) model for a short text answer,
//! as thread titles and folder grouping make.

use std::time::Duration;

use serde_json::json;
use tokio_util::sync::CancellationToken;

use super::Inner;
use super::agent::Agent;
use crate::protocol::{Effort, Usage};
use crate::provider::{ModelRequest, ProviderError};
use crate::tools::truncate_middle;

/// A call that takes longer than this is dropped.
const TIMEOUT: Duration = Duration::from_secs(60);

pub(super) struct ShortQuestion<'a> {
    pub model: &'a str,
    pub system: &'a str,
    pub prompt: &'a str,
    /// Room for a short reasoning pass on models that always reason.
    pub max_tokens: u32,
    /// The agent whose usage the call counts toward, if any.
    pub charge_to: Option<&'a Agent>,
}

/// Why a short question got no answer.
#[derive(Debug, thiserror::Error)]
pub(super) enum NoAnswer {
    #[error(transparent)]
    Failed(#[from] ProviderError),
    #[error("timed out")]
    TimedOut,
    #[error("the answer was empty")]
    Empty,
}

impl Inner {
    /// Ask `question.model` and return its text, joined across blocks.
    pub(super) async fn ask_short(&self, question: ShortQuestion<'_>) -> Result<String, NoAnswer> {
        let (provider, model) = self.providers().route(question.model)?;
        let request = ModelRequest {
            model,
            system: question.system.into(),
            messages: vec![
                json!({ "role": "user", "content": [{ "type": "text", "text": question.prompt }] }),
            ],
            tools: Vec::new(),
            effort: Effort::Low,
            compact_at_tokens: None,
            clear_tool_outputs: None,
            long_cache: false,
            cache_key: None,
            max_tokens: Some(question.max_tokens),
            server_tools: Vec::new(),
            show_reasoning: false,
        };
        let cancel = CancellationToken::new();
        let mut ignore_stream = |_| {};
        let call = provider.stream(&request, &mut ignore_stream, &cancel);
        let response = tokio::time::timeout(TIMEOUT, call)
            .await
            .map_err(|_| NoAnswer::TimedOut)??;
        if let Some(agent) = question.charge_to
            && has_tokens(&response.usage)
        {
            agent.add_usage(&self.emitter, &response.usage);
        }
        let text: Vec<&str> = response
            .content
            .iter()
            .filter(|b| b["type"] == "text")
            .filter_map(|b| b["text"].as_str())
            .collect();
        let text = text.join("\n");
        if text.trim().is_empty() {
            return Err(NoAnswer::Empty);
        }
        Ok(text)
    }
}

/// A call that reports no usage adds nothing to count.
fn has_tokens(usage: &Usage) -> bool {
    usage.input_tokens + usage.output_tokens + usage.cache_read_tokens + usage.cache_write_tokens
        > 0
}

/// `text` on one line (whitespace runs become one space), shortened in the
/// middle to `max` characters.
pub(super) fn one_line(text: &str, max: usize) -> String {
    let joined = text.split_whitespace().collect::<Vec<_>>().join(" ");
    truncate_middle(&joined, max)
}
