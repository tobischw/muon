//! Client-side compaction, for models without Anthropic's server-side
//! compaction (every model that isn't Claude, and Claude where the API
//! doesn't offer it).
//!
//! Before each request the prompt's size is estimated: what the last reply
//! reported, plus a character-based estimate of what was appended since.
//! Past `context.compactAtTokens` (capped by the model's context window),
//! everything before the last few turns is summarized, by the provider's
//! fast model when smart models are on. History stays append-only: a
//! `compaction` marker holding the summary is appended, then copies of the
//! kept turns, so every translator sends "summary + what follows", as after
//! a server-side compaction. Nothing is removed from storage.

mod history;

use std::sync::Arc;

use serde_json::{Value, json};
use tokio_util::sync::CancellationToken;

use super::Inner;
use super::agent::Agent;
use super::routing;
use super::runner::LoopError;
use crate::preferences::keys;
use crate::protocol::{AgentEvent, AgentOptions, AgentStatus, Effort, ModelPricing, Usage};
use crate::provider::{ModelRequest, ProviderError, Tier, client_compaction, visible_start};

/// The kept recent turns may use this share of the threshold (1/5).
const KEEP_DIVISOR: u64 = 5;
/// The summarizer reads at most this share of its context window (7/10),
/// leaving room for the instructions and the summary.
const TRANSCRIPT_WINDOW_SHARE: (u64, u64) = (7, 10);
/// The summarizer's input when its context window isn't known.
const DEFAULT_TRANSCRIPT_TOKENS: u64 = 100_000;
const MAX_SUMMARY_TOKENS: u32 = 8_000;

pub(crate) const SYSTEM: &str = "You summarize a coding agent's conversation so that the agent \
can continue the work from your summary alone.";

/// What the summary must keep, as the server-side compaction's instructions
/// ask (`provider/anthropic.rs`). Losing plans and failed approaches is what
/// makes long sessions go wrong, so they're named explicitly.
const INSTRUCTIONS: &str = "Summarize the conversation below. The agent will continue from your \
summary; its most recent messages are kept as they are and follow the summary. Keep: the user's \
goals, instructions and preferences, in their words; the current plan, what is done and the open \
tasks; decisions made and why; approaches that failed and why; files created or changed, why, and \
their current state; important findings from tools (errors, test results, what searches found); \
commands that build, test or run the project. Refer to images and documents by their path or \
title. Be specific: paths, names, numbers, error messages. Reply with the summary only.";

/// How big the prompt was at the last reply, to estimate the next one.
#[derive(Default)]
pub(crate) struct PromptSize {
    /// The number of messages sent, and the prompt tokens the reply reported.
    reported: Option<(usize, u64)>,
}

impl PromptSize {
    pub fn record(&mut self, messages_sent: usize, usage: &Usage) {
        let prompt = usage.input_tokens + usage.cache_read_tokens + usage.cache_write_tokens;
        self.reported = (prompt > 0).then_some((messages_sent, prompt));
    }

    /// Reported tokens plus an estimate of what came after them, or an
    /// estimate of the whole visible history (plus `fixed`, the system
    /// prompt and tools) when nothing usable was reported.
    fn estimate(&self, messages: &[Value], fixed: u64) -> u64 {
        let start = visible_start(messages);
        match self.reported {
            Some((sent, prompt)) if sent > start && sent <= messages.len() => {
                prompt + history::messages_tokens(&messages[sent..])
            }
            _ => fixed + history::messages_tokens(&messages[start..]),
        }
    }
}

/// Compact the agent's history first if the next request would pass the
/// threshold and its model has no server-side compaction. Runs only
/// between rounds, when the history ends with a user message (never
/// between a tool call and its result). Only cancellation is an error: a
/// failed summary falls back to dropping the oldest turns.
pub(crate) async fn before_request(
    inner: &Arc<Inner>,
    agent: &Agent,
    size: &mut PromptSize,
    tools: &[Value],
    cancel: &CancellationToken,
) -> Result<(), LoopError> {
    let options = agent.options();
    let Some(model) = inner.providers().model_def(&options.model) else {
        return Ok(());
    };
    if model.compaction {
        return Ok(());
    }
    let limit = history::threshold(
        inner.prefs().u64(keys::COMPACT_AT_TOKENS),
        model.context_window,
    );
    let (messages, keep) = {
        let conversation = agent.conversation.lock().await;
        let messages = &conversation.messages;
        if messages.last().is_none_or(|m| m["role"] != "user") {
            return Ok(());
        }
        let fixed = history::text_tokens(&agent.system_prompt)
            + tools.iter().map(history::json_tokens).sum::<u64>();
        if size.estimate(messages, fixed) < limit {
            return Ok(());
        }
        let start = visible_start(messages);
        let Some(keep) = history::keep_from(messages, start, limit / KEEP_DIVISOR) else {
            return Ok(());
        };
        (messages[start..keep].to_vec(), keep)
    };

    agent.set_status(
        &inner.emitter,
        AgentStatus::Thinking,
        Some("Compacting context".into()),
    );
    let summary = match summarize(inner, agent, &options, &messages, cancel).await? {
        Some(summary) => summary,
        None => {
            let message = "Couldn't summarize the earlier context, so the oldest turns were \
                           dropped to stay within the context window."
                .to_owned();
            agent.emit(&inner.emitter, AgentEvent::Notice { message });
            history::trimmed_notice(&messages)
        }
    };
    {
        let mut conversation = agent.conversation.lock().await;
        // Copies the live tail: anything appended meanwhile stays after the summary.
        let appended = history::compacted(client_compaction(&summary), &conversation.messages[keep..]);
        conversation.messages.extend(appended);
    }
    agent.emit(
        &inner.emitter,
        AgentEvent::Compacted {
            summary: Some(summary),
        },
    );
    *size = PromptSize::default();
    agent.set_status(
        &inner.emitter,
        AgentStatus::Thinking,
        Some("Thinking".into()),
    );
    Ok(())
}

/// The summary of `messages`, from the summary model, then (once) from the
/// agent's own model if that's another one, else from the same model again.
/// `None` when both attempts failed or came back empty.
async fn summarize(
    inner: &Inner,
    agent: &Agent,
    options: &AgentOptions,
    messages: &[Value],
    cancel: &CancellationToken,
) -> Result<Option<String>, LoopError> {
    let first = summary_model(inner, options);
    let retry = options.model.clone();
    for model in [first, retry] {
        match ask(inner, agent, &model, messages, cancel).await {
            Ok(Some(summary)) => return Ok(Some(summary)),
            Ok(None) => tracing::info!("empty summary from {model} for {}", agent.info.id),
            Err(ProviderError::Cancelled) => return Err(LoopError::Cancelled),
            Err(e) => tracing::info!("summary by {model} for {} failed: {e}", agent.info.id),
        }
        if cancel.is_cancelled() {
            return Err(LoopError::Cancelled);
        }
    }
    Ok(None)
}

/// The provider's fast model under the agent's model (the ceiling), when
/// smart models are on; otherwise, or without a fast model, the agent's own.
fn summary_model(inner: &Inner, options: &AgentOptions) -> String {
    if !inner.prefs().bool(keys::SMART_MODELS) {
        return options.model.clone();
    }
    let registry = inner.providers();
    let routed = routing::routed_options(&registry, options, Some(Tier::Fast)).model;
    if registry.model_tier(&routed) == Some(Tier::Fast) {
        routed
    } else {
        options.model.clone()
    }
}

/// One summary call to `model`; its tokens count toward the agent's usage.
async fn ask(
    inner: &Inner,
    agent: &Agent,
    model: &str,
    messages: &[Value],
    cancel: &CancellationToken,
) -> Result<Option<String>, ProviderError> {
    let registry = inner.providers();
    let (provider, local) = registry.route(model)?;
    let window = registry.model_def(model).and_then(|m| m.context_window);
    let (share, of) = TRANSCRIPT_WINDOW_SHARE;
    let transcript_tokens = window.map_or(DEFAULT_TRANSCRIPT_TOKENS, |w| w * share / of);
    let transcript = history::transcript(messages, (transcript_tokens * 4) as usize);
    let prompt = format!("{INSTRUCTIONS}\n\n<conversation>\n{transcript}\n</conversation>");
    let request = ModelRequest {
        model: local,
        system: SYSTEM.into(),
        messages: vec![json!({ "role": "user", "content": [{ "type": "text", "text": prompt }] })],
        tools: Vec::new(),
        effort: Effort::Low,
        compact_at_tokens: None,
        long_cache: false,
        cache_key: None,
        max_tokens: Some(MAX_SUMMARY_TOKENS),
    };
    let mut ignore_stream = |_| {};
    let response = provider.stream(&request, &mut ignore_stream, cancel).await?;
    let own = agent.options().model;
    let usage = priced_as(
        &response.usage,
        registry.pricing(model),
        registry.pricing(&own),
    );
    agent.add_usage(&inner.emitter, &usage);
    let text: Vec<&str> = response
        .content
        .iter()
        .filter(|b| b["type"] == "text")
        .filter_map(|b| b["text"].as_str())
        .collect();
    let text = text.join("\n");
    let summary = text
        .trim()
        .trim_start_matches("<summary>")
        .trim_end_matches("</summary>")
        .trim();
    Ok(Some(summary.to_owned()).filter(|s| !s.is_empty()))
}

/// Usage carries only token counts, which are priced at the agent's own
/// model. A call to another model is counted as the tokens that cost the
/// same at the agent's model, so the agent's cost is right; a price that
/// isn't known on both sides leaves that count as it is.
fn priced_as(usage: &Usage, used: Option<ModelPricing>, own: Option<ModelPricing>) -> Usage {
    let scale = |tokens: u64, price: fn(&ModelPricing) -> Option<f64>| {
        match (used.as_ref().and_then(price), own.as_ref().and_then(price)) {
            (Some(used), Some(own)) if own > 0.0 => (tokens as f64 * used / own).round() as u64,
            _ => tokens,
        }
    };
    Usage {
        input_tokens: scale(usage.input_tokens, |p| p.input),
        output_tokens: scale(usage.output_tokens, |p| p.output),
        cache_read_tokens: scale(usage.cache_read_tokens, |p| p.cache_read),
        cache_write_tokens: scale(usage.cache_write_tokens, |p| p.cache_write),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pricing(input: f64, output: f64) -> ModelPricing {
        ModelPricing {
            input: Some(input),
            output: Some(output),
            cache_read: None,
            cache_write: None,
        }
    }

    #[test]
    fn another_models_tokens_are_counted_at_its_price() {
        let usage = Usage {
            input_tokens: 100_000,
            output_tokens: 2_000,
            cache_read_tokens: 50,
            ..Usage::default()
        };
        let priced = priced_as(&usage, Some(pricing(0.1, 0.5)), Some(pricing(8.0, 40.0)));
        assert_eq!(priced.input_tokens, 1_250);
        assert_eq!(priced.output_tokens, 25);
        assert_eq!(priced.cache_read_tokens, 50, "unknown prices count as is");
        let unpriced = priced_as(&usage, None, Some(pricing(8.0, 40.0)));
        assert_eq!(unpriced.input_tokens, 100_000);
    }

    #[test]
    fn the_estimate_starts_from_the_last_reported_size() {
        let messages = vec![
            json!({ "role": "user", "content": "a".repeat(400) }),
            json!({ "role": "assistant", "content": "b".repeat(400) }),
            json!({ "role": "user", "content": "c".repeat(4_000) }),
        ];
        let mut size = PromptSize::default();
        let whole = size.estimate(&messages, 10);
        assert_eq!(whole, 10 + history::messages_tokens(&messages));
        size.record(
            1,
            &Usage {
                input_tokens: 500,
                cache_read_tokens: 20_000,
                ..Usage::default()
            },
        );
        assert_eq!(
            size.estimate(&messages, 10),
            20_500 + history::messages_tokens(&messages[1..])
        );
        // A report from before the last compaction says nothing about now.
        let mut compacted = messages.clone();
        compacted.push(json!({ "role": "assistant", "content": [client_compaction("S")] }));
        compacted.push(json!({ "role": "user", "content": "next" }));
        assert_eq!(
            size.estimate(&compacted, 10),
            10 + history::messages_tokens(&compacted[3..])
        );
    }
}
