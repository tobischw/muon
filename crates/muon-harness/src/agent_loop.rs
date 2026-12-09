//! The agent loop: call the model, run the tools it asks for, repeat.
//!
//! The loop calls the model, routes, decides on compaction and keeps its own
//! copy of the history. Everything that touches the project (the context,
//! tool calls with their permission checks, recording steps) goes through
//! the turn's [`TurnHost`]: muon-core's for its own threads and subagents,
//! or a Chamber host for a shared project's remote turn
//! (docs/multiplayer/plan.md, R6). What it needs from the agent it runs
//! (options, settings, where its news goes) comes through a [`LoopAgent`].

use std::sync::{Arc, Mutex};

use futures::future::join_all;
use serde_json::{Value, json};
use tokio_util::sync::CancellationToken;

use super::compaction::{self, ContextState};
use super::step_stream::StepStream;
use super::turns::{ReplyEnd, Step, ToolCallRequest, TurnEnd, TurnHost, append_step};
use crate::image_fit;
use crate::protocol::{
    AgentEvent, AgentOptions, AgentStatus, RateLimit, StreamedKind, Task, Usage,
};
use crate::provider::{
    ModelRequest, ProviderError, Registry, ServerToolEvent, ServerToolRequest, StopReason,
    StreamEvent,
};

/// What the loop needs from the agent it runs. The project side (context,
/// tool calls, recorded steps) is the [`TurnHost`]'s.
pub trait LoopAgent: Send + Sync {
    /// The prompt cache key, and for logs.
    fn id(&self) -> &str;
    /// Read at every step, so a model change applies at the next one.
    fn options(&self) -> AgentOptions;
    /// The model providers, as they are now.
    fn providers(&self) -> Arc<Registry>;
    /// The settings the loop reads, as they are now.
    fn settings(&self) -> LoopSettings;
    /// The provider-run tools (a web search, say) its requests ask for.
    fn server_tools(&self) -> Vec<ServerToolRequest>;
    /// How full its context is, kept across turns.
    fn context(&self) -> &Mutex<ContextState>;
    /// Compaction keeps the task list whole.
    fn tasks(&self) -> Vec<Task>;
    /// The model no longer sees what it read.
    fn forget_reads(&self);
    fn set_status(&self, status: AgentStatus, activity: Option<String>);
    fn emit(&self, event: AgentEvent);
    /// A provider-run tool started, made progress or finished.
    fn server_tool(&self, event: ServerToolEvent);
    /// `provider` answered a request, with these rate limits.
    fn provider_replied(&self, provider: &str, rate_limits: &[RateLimit]);
    /// One model call finished: its stats go out for local-model panels.
    fn model_call(&self, model: &str, duration_ms: u64, usage: &Usage, error: Option<&str>);
}

/// The settings the loop reads, as they are when it asks.
pub struct LoopSettings {
    /// How long the prompt cache lasts: `"1h"` asks for the long one.
    pub cache_duration: String,
    /// Compact once a prompt reaches this many tokens (or 80% of the
    /// model's window, if that's smaller).
    pub compact_at_tokens: u64,
    /// Compact at good moments rather than only at the limit, clearing old
    /// tool outputs first.
    pub smart_compaction: bool,
    /// Summaries come from the provider's fast model.
    pub smart_models: bool,
    /// Reasoning summaries rather than progress updates, on models that
    /// write progress updates.
    pub show_reasoning: bool,
}

/// Why a loop ended early.
pub enum LoopError {
    /// Its owner stopped it.
    Cancelled,
    /// A model call failed for good.
    Failed(String),
    /// The turn's host failed, or stopped the turn (a remote turn paused).
    Host(anyhow::Error),
}

impl From<ProviderError> for LoopError {
    fn from(error: ProviderError) -> Self {
        match error {
            ProviderError::Cancelled => Self::Cancelled,
            other => Self::Failed(other.to_string()),
        }
    }
}

impl LoopError {
    /// Why the turn ended early, for the transcript.
    pub fn reason(self) -> String {
        match self {
            Self::Cancelled => "Stopped".into(),
            Self::Failed(reason) => reason,
            Self::Host(error) => format!("{error:#}"),
        }
    }
}

/// The loop's copy of the history, kept in step with its host's: the host
/// appends what it adds (results, notes, steering), and the loop appends
/// its own steps the way the host records them.
pub(crate) struct TurnHistory {
    pub messages: Vec<Value>,
    /// The next step's index in the turn.
    next_step: u32,
}

impl TurnHistory {
    /// Record a step with the host, then keep it here too.
    pub(crate) async fn record(
        &mut self,
        host: &dyn TurnHost,
        content: Vec<Value>,
        model: &str,
        usage: Usage,
    ) -> Result<(), LoopError> {
        let step = Step {
            index: self.next_step,
            content: content.clone(),
            model: model.to_owned(),
            usage,
        };
        self.next_step += 1;
        host.step(step).await.map_err(LoopError::Host)?;
        append_step(&mut self.messages, content);
        Ok(())
    }
}

/// Run `agent`'s loop against `host` until the model is done, then tell the
/// host how the turn ended.
pub async fn run_loop(
    agent: &dyn LoopAgent,
    host: &dyn TurnHost,
    cancel: &CancellationToken,
) -> Result<(), LoopError> {
    let result = drive(agent, host, cancel).await;
    let end = match &result {
        Ok(()) => TurnEnd::Done,
        Err(LoopError::Cancelled) => TurnEnd::Cancelled,
        Err(LoopError::Failed(error)) => TurnEnd::Failed {
            error: error.clone(),
        },
        Err(LoopError::Host(error)) => TurnEnd::Failed {
            error: format!("{error:#}"),
        },
    };
    let ended = host.end(end).await.map_err(LoopError::Host);
    result.and(ended)
}

async fn drive(
    agent: &dyn LoopAgent,
    host: &dyn TurnHost,
    cancel: &CancellationToken,
) -> Result<(), LoopError> {
    let mut history = TurnHistory {
        messages: Vec::new(),
        next_step: 0,
    };
    // The whole context at first and after the host changed what was sent;
    // after that, only what's new.
    let mut whole = true;
    let (mut system, mut tools) = (String::new(), Vec::new());
    // The first request answers the user's message; later ones follow tool rounds.
    let mut turn_start = true;
    // A paused server-side turn (a long web search) is resumed by sending the
    // paused reply back last, so nothing may join the conversation after it.
    let mut resuming = false;
    // A request whose image or document the API refused runs again once
    // without it; a second refusal in the same step fails the turn.
    let mut fed_back = false;
    loop {
        if cancel.is_cancelled() {
            return Err(LoopError::Cancelled);
        }
        if !std::mem::take(&mut resuming) {
            let after = (!whole).then_some(history.messages.len() as u64);
            let context = host.context(after).await.map_err(LoopError::Host)?;
            match std::mem::take(&mut whole) {
                true => history.messages = context.history,
                false => history.messages.extend(context.history),
            }
            (system, tools) = (context.system, context.tools);
        }
        agent.set_status(AgentStatus::Thinking, Some("Thinking".into()));

        let plan = compaction::before_request(
            agent,
            host,
            &mut history,
            &system,
            &tools,
            turn_start,
            cancel,
        )
        .await?;
        turn_start = false;
        let options = agent.options();
        let settings = agent.settings();
        let registry = agent.providers();
        let (provider, model) = registry.route(&options.model)?;
        let provider_id = registry.provider_id(&options.model);
        let request = ModelRequest {
            model,
            system: system.clone(),
            messages: image_fit::sendable_history(history.messages.clone()).await,
            tools: tools.clone(),
            effort: options.effort,
            compact_at_tokens: plan.compact_at_tokens,
            clear_tool_outputs: plan.clear_tool_outputs.clone(),
            long_cache: settings.cache_duration == "1h",
            cache_key: Some(agent.id().to_owned()),
            max_tokens: None,
            server_tools: agent.server_tools(),
            show_reasoning: settings.show_reasoning,
        };
        let mut server_cleared = None;
        let mut step = StepStream::new(agent, host);
        let mut on_event = |event: StreamEvent| match event {
            StreamEvent::ThinkingDelta(text) => step.text(StreamedKind::Thinking, text),
            StreamEvent::TextDelta(text) => step.text(StreamedKind::Text, text),
            StreamEvent::ToolInputStarted { name } => step.tool_input(&name),
            StreamEvent::Retrying {
                message,
                retry_at,
                offline,
            } => step.retrying(message, retry_at, offline),
            StreamEvent::Restarted { reason } => {
                server_cleared = None;
                step.restarted(reason)
            }
            StreamEvent::ToolOutputsCleared { outputs, tokens } => {
                server_cleared = Some((outputs, tokens))
            }
            StreamEvent::ServerTool(event) => agent.server_tool(event),
        };
        let response = match provider.stream(&request, &mut on_event, cancel).await {
            Ok(response) => response,
            Err(ProviderError::Api(error)) => {
                agent.model_call(&options.model, 0, &Usage::default(), Some(&error));
                let rejected = (!fed_back)
                    .then(|| provider.rejected_block(&request, &error))
                    .flatten();
                let sent = request.messages.len();
                if host
                    .refused(&error, rejected, sent)
                    .await
                    .map_err(LoopError::Host)?
                {
                    fed_back = true;
                    whole = true;
                    continue;
                }
                return Err(LoopError::Failed(error));
            }
            Err(other) => {
                agent.model_call(&options.model, 0, &Usage::default(), Some(&other.to_string()));
                return Err(other.into());
            }
        };
        fed_back = false;
        // A refused reply counts its usage but never joins the history.
        let refused = response.stop_reason == StopReason::Refusal;
        let content = match refused {
            true => Vec::new(),
            false => response.content.clone(),
        };
        history
            .record(host, content, &options.model, response.usage)
            .await?;
        if let Some(provider_id) = &provider_id {
            agent.provider_replied(provider_id, &response.rate_limits);
        }
        agent.model_call(
            &options.model,
            response.duration_ms,
            &response.usage,
            None,
        );
        if refused {
            return Err(LoopError::Failed(
                "The model declined to continue this request.".into(),
            ));
        }

        let sent = request.messages.len();
        compaction::after_response(
            agent,
            &plan,
            sent,
            &response,
            server_cleared,
            &history.messages,
        );
        let calls: Vec<&Value> = response
            .content
            .iter()
            .filter(|block| block["type"] == "tool_use")
            .collect();

        if calls.is_empty() {
            if response.stop_reason == StopReason::PauseTurn {
                resuming = true;
                continue;
            }
            let reply = match &response.stop_reason {
                stop if stop.cut_off() => ReplyEnd::CutOff,
                StopReason::EndTurn
                    if is_empty_after_results(&response.content, &request.messages) =>
                {
                    ReplyEnd::Empty
                }
                _ => ReplyEnd::Done,
            };
            if host.goes_on(reply).await.map_err(LoopError::Host)? {
                // An empty reply never joined the host's history, and the
                // host adds its news to the last message, which was sent.
                whole = whole || response.content.iter().all(is_blank);
                continue;
            }
            if let Some(message) = cut_off_notice(&response.stop_reason) {
                agent.emit(AgentEvent::Notice { message });
            }
            return Ok(());
        }

        // A reply cut off at a limit may hold a truncated call; never run it.
        // Past the context window, the next request compacts first.
        let truncated = response.stop_reason.cut_off();
        let calls = calls.into_iter().map(|block| {
            let id = block["id"].as_str().unwrap_or_default().to_owned();
            let invalid = response.invalid_tool_inputs.get(&id).cloned();
            let request = ToolCallRequest {
                call_id: id,
                name: block["name"].as_str().unwrap_or_default().to_owned(),
                input: block["input"].clone(),
            };
            send_call(host, request, invalid, truncated)
        });
        // Every call runs to its end, even when another one's host call failed.
        let sent: anyhow::Result<Vec<()>> = join_all(calls).await.into_iter().collect();
        sent.map_err(LoopError::Host)?;
    }
}

/// Why the turn ended with its reply incomplete, for the transcript.
fn cut_off_notice(stop: &StopReason) -> Option<String> {
    match stop {
        StopReason::MaxTokens => Some("The reply hit the output limit and was cut off.".into()),
        StopReason::ContextWindowExceeded => {
            Some("The reply filled the model's context window and was cut off.".into())
        }
        _ => None,
    }
}

/// A reply with nothing to show (no text, no calls) to a request that
/// ended with tool results: the model took the results as the end.
fn is_empty_after_results(content: &[Value], sent: &[Value]) -> bool {
    let after_results = sent.last().is_some_and(|message| {
        message["role"] == "user"
            && message["content"]
                .as_array()
                .is_some_and(|blocks| blocks.iter().any(|b| b["type"] == "tool_result"))
    });
    after_results
        && content
            .iter()
            .all(|block| is_blank(block) || is_thinking(block))
}

fn is_blank(block: &Value) -> bool {
    block["type"] == "text" && block["text"].as_str().is_none_or(|t| t.trim().is_empty())
}

fn is_thinking(block: &Value) -> bool {
    matches!(
        block["type"].as_str(),
        Some("thinking" | "redacted_thinking")
    )
}

/// Send one call to the host, or tell it why the call won't run.
async fn send_call(
    host: &dyn TurnHost,
    call: ToolCallRequest,
    invalid_json: Option<String>,
    truncated: bool,
) -> anyhow::Result<()> {
    if let Some(raw) = invalid_json {
        let error = json!({ "INVALID_JSON": raw }).to_string();
        return host.refuse_call(&call.call_id, &error).await;
    }
    if truncated {
        let error =
            "Your reply was cut off before this call was complete. Retry with a smaller input.";
        return host.refuse_call(&call.call_id, error).await;
    }
    host.tool_call(call).await.map(drop)
}
