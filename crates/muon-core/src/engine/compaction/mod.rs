//! Keeping an agent's context within its model's window, for every provider.
//!
//! Claude compacts on the server and clears old tool outputs there (context
//! editing); Muon picks the trigger for each request. Other models (and
//! Claude where the API doesn't offer it) are handled here, before each
//! request, from an estimate of the prompt's size: what the last reply
//! reported, plus a character-based estimate of what was added since.
//!
//! Past the trigger ([`policy`]), old tool outputs are cleared first
//! ([`clearing`]); if that isn't enough, everything before the last few
//! turns is summarized ([`summary`]), by the provider's fast model when
//! smart models are on. History stays append-only: a `compaction` marker
//! holding the summary is appended, then copies of the kept turns, so every
//! translator sends "summary + what follows", as after a server-side
//! compaction. Nothing is removed from storage.
//!
//! Compaction runs in the loop, on its copy of the history; the clearing
//! and the marker reach the project as steps through the turn's
//! [`TurnHost`], which appends them the same way.

mod clearing;
mod history;
mod policy;
mod summary;

pub(crate) use history::compacted;
#[cfg(test)]
pub(crate) use summary::SYSTEM;

use std::sync::Arc;
use std::time::Instant;

use serde_json::{Value, json};
use tokio_util::sync::CancellationToken;

use super::Inner;
use super::agent::Agent;
use super::runner::{LoopError, TurnHistory};
use super::tasks::render;
use super::turns::TurnHost;
use super::turns::local::KEEP_FROM;
use crate::preferences::keys;
use crate::protocol::{AgentEvent, AgentStatus, CompactionReason, ContextUsage, TaskStatus, Usage};
use crate::provider::{
    ClearToolOutputs, ModelResponse, cleared_ids, cleared_outputs, client_compaction, visible_start,
};

/// The kept recent turns may use this share of the threshold (1/5).
const KEEP_DIVISOR: u64 = 5;
/// The Anthropic API's smallest compaction trigger.
const SERVER_MIN_TRIGGER: u64 = 50_000;

/// An agent's context across its turns.
#[derive(Default)]
pub(crate) struct ContextState {
    /// The number of messages last sent, and the prompt tokens the reply reported.
    reported: Option<(usize, u64)>,
    /// Of the last reply's prompt, read from the cache.
    cached: u64,
    /// Output tokens of the current turn.
    turn_output: u64,
    last_reply_at: Option<Instant>,
    /// Finished tasks at the last compaction.
    tasks_done_at_compaction: usize,
    /// Outputs the server last said it cleared; it clears again on every
    /// request, so only a rise is news.
    server_cleared: u32,
}

impl ContextState {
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

/// What the next request carries for its context, decided before it.
pub(crate) struct RequestPlan {
    /// The server-side compaction trigger (Claude).
    pub compact_at_tokens: Option<u64>,
    /// Server-side clearing of old tool outputs (Claude).
    pub clear_tool_outputs: Option<ClearToolOutputs>,
    reason: CompactionReason,
    /// The system prompt and tools, estimated.
    fixed: u64,
    compact_at: u64,
}

/// Decide the request's context management, compacting first when the
/// model has no server-side compaction and the prompt is past the trigger.
/// Runs only between rounds, when the history ends with a user message
/// (never between a tool call and its result). Only cancellation is an
/// error: a failed summary falls back to dropping the oldest turns.
#[allow(clippy::too_many_arguments)]
pub(crate) async fn before_request(
    inner: &Arc<Inner>,
    agent: &Agent,
    host: &dyn TurnHost,
    history: &mut TurnHistory,
    system: &str,
    tools: &[Value],
    turn_start: bool,
    cancel: &CancellationToken,
) -> Result<RequestPlan, LoopError> {
    let prefs = inner.prefs();
    let smart = prefs.bool(keys::SMART_COMPACTION);
    let options = agent.options();
    let model = inner.providers().model_def(&options.model);
    let window = model.as_ref().and_then(|m| m.context_window);
    let limit = history::threshold(prefs.u64(keys::COMPACT_AT_TOKENS), window);
    let tasks_done = tasks_done(inner, agent);
    let moment = {
        let mut state = agent.context.lock().expect("context lock");
        if turn_start {
            state.turn_output = 0;
        }
        policy::Moment {
            turn_start,
            idle: state.last_reply_at.map(|at| at.elapsed()),
            cache_ttl: policy::cache_ttl(prefs.str(keys::CACHE_DURATION)),
            tasks_done: tasks_done.saturating_sub(state.tasks_done_at_compaction),
        }
    };
    let (at, reason) = policy::trigger(limit, smart, &moment);
    let fixed = history::text_tokens(system) + tools.iter().map(history::json_tokens).sum::<u64>();
    let mut plan = RequestPlan {
        compact_at_tokens: None,
        clear_tool_outputs: None,
        reason,
        fixed,
        compact_at: limit,
    };
    if model.as_ref().is_none_or(|m| m.compaction) {
        plan.compact_at_tokens = Some(at.max(SERVER_MIN_TRIGGER));
        plan.clear_tool_outputs = smart.then(|| clearing::server_policy(limit));
        return Ok(plan);
    }
    let local = Local {
        plan: &plan,
        at,
        smart,
        tasks_done,
    };
    compact_locally(inner, agent, host, history, local, cancel).await?;
    Ok(plan)
}

fn tasks_done(inner: &Inner, agent: &Agent) -> usize {
    inner
        .tasks
        .get(&inner.emitter, &agent.info.id)
        .iter()
        .filter(|t| t.status == TaskStatus::Done)
        .count()
}

/// What Muon's own compaction goes by: the plan, the trigger in tokens,
/// whether smart compaction is on, and the finished tasks.
struct Local<'a> {
    plan: &'a RequestPlan,
    at: u64,
    smart: bool,
    tasks_done: usize,
}

/// Muon's own clearing and compaction, past `at` tokens.
async fn compact_locally(
    inner: &Arc<Inner>,
    agent: &Agent,
    host: &dyn TurnHost,
    history: &mut TurnHistory,
    Local {
        plan,
        at,
        smart,
        tasks_done,
    }: Local<'_>,
    cancel: &CancellationToken,
) -> Result<(), LoopError> {
    let messages = &history.messages;
    if messages.last().is_none_or(|m| m["role"] != "user") {
        return Ok(());
    }
    let before = agent
        .context
        .lock()
        .expect("context lock")
        .estimate(messages, plan.fixed);
    if before < at {
        return Ok(());
    }
    let start = visible_start(messages);
    let model = agent.options().model;
    // Old tool outputs go first: their stubs are recorded in the unsent last message.
    let batch = smart
        .then(|| clearing::choose(&messages[start..], &cleared_ids(&messages[start..])))
        .flatten();
    let cleared = match batch {
        Some(batch) => {
            let marker = cleared_outputs(&batch.ids);
            history
                .record(host, vec![marker], &model, Usage::default())
                .await?;
            agent.context.lock().expect("context lock").reported = None;
            agent.reads.reset();
            (batch.ids.len() as u32, batch.tokens)
        }
        None => (0, 0),
    };
    let messages = &history.messages;
    let keep = history::keep_from(messages, start, plan.compact_at / KEEP_DIVISOR);
    let needs_summary = before.saturating_sub(cleared.1) >= at;
    let Some(keep) = keep.filter(|_| needs_summary) else {
        if cleared.0 > 0 {
            report(inner, agent, None, plan, cleared, before, messages);
        }
        return Ok(());
    };
    let summarized = messages[start..keep].to_vec();

    agent.set_status(
        &inner.emitter,
        AgentStatus::Thinking,
        Some("Compacting context".into()),
    );
    let options = agent.options();
    let (summary, usage) = summary::write(inner, agent, &options, &summarized, cancel).await?;
    let mut text = match summary {
        Some(summary) => summary,
        None => {
            let message = "Couldn't summarize the earlier context, so the oldest turns were \
                           dropped to stay within the context window."
                .to_owned();
            agent.emit(&inner.emitter, AgentEvent::Notice { message });
            history::trimmed_notice(&summarized)
        }
    };
    // The task list goes in as it is, so no summary can lose it.
    let tasks = inner.tasks.get(&inner.emitter, &agent.info.id);
    if !tasks.is_empty() {
        text.push_str(&format!("\n\n## Task list\n{}", render::for_model(&tasks)));
    }
    // The host copies the kept turns after the marker.
    let mut marker = client_compaction(&text);
    marker[KEEP_FROM] = json!(keep);
    history.record(host, vec![marker], &model, usage).await?;
    {
        let mut state = agent.context.lock().expect("context lock");
        state.reported = None;
        state.tasks_done_at_compaction = tasks_done;
    }
    agent.reads.reset();
    report(
        inner,
        agent,
        Some(text),
        plan,
        cleared,
        before,
        &history.messages,
    );
    agent.set_status(
        &inner.emitter,
        AgentStatus::Thinking,
        Some("Thinking".into()),
    );
    Ok(())
}

/// Announce a compaction or a clearing (`cleared`: outputs and their
/// tokens), with what it saved, and the new size of `messages`.
fn report(
    inner: &Inner,
    agent: &Agent,
    summary: Option<String>,
    plan: &RequestPlan,
    (cleared_outputs, cleared_tokens): (u32, u64),
    before: u64,
    messages: &[Value],
) {
    let after = agent
        .context
        .lock()
        .expect("context lock")
        .estimate(messages, plan.fixed);
    // Without a summary the estimate before was the reported size and the
    // one after a character count; the cleared outputs' size is the better number.
    let saved = match summary {
        Some(_) => before.saturating_sub(after),
        None => cleared_tokens,
    };
    agent.emit(
        &inner.emitter,
        AgentEvent::Compacted {
            summary,
            reason: Some(plan.reason),
            cleared_outputs,
            saved_tokens: Some(saved),
        },
    );
    emit_context(inner, agent, plan, after);
}

/// After a reply (already appended to `messages`, the history): remember
/// its size, announce what the server compacted or cleared, and how full
/// the context is now. `server_cleared` is what the server's context
/// editing reported clearing for this request.
pub(crate) fn after_response(
    inner: &Inner,
    agent: &Agent,
    plan: &RequestPlan,
    messages_sent: usize,
    response: &ModelResponse,
    server_cleared: Option<(u32, u64)>,
    messages: &[Value],
) {
    let usage = &response.usage;
    let summaries: Vec<Option<String>> = response
        .content
        .iter()
        .filter(|b| b["type"] == "compaction")
        .map(|b| b["content"].as_str().map(str::to_owned))
        .collect();
    let newly_cleared = {
        let mut state = agent.context.lock().expect("context lock");
        let prompt = usage.input_tokens + usage.cache_read_tokens + usage.cache_write_tokens;
        // A compacting reply bills the summary pass too; its size says
        // nothing about the prompt from here on.
        state.reported = (prompt > 0 && summaries.is_empty()).then_some((messages_sent, prompt));
        state.cached = usage.cache_read_tokens;
        state.turn_output += usage.output_tokens;
        state.last_reply_at = Some(Instant::now());
        let (outputs, tokens) = server_cleared.unwrap_or_default();
        let news = outputs > state.server_cleared;
        state.server_cleared = outputs;
        news.then_some((outputs, tokens))
    };
    for summary in summaries.iter().cloned() {
        agent.emit(
            &inner.emitter,
            AgentEvent::Compacted {
                summary,
                reason: Some(plan.reason),
                cleared_outputs: 0,
                saved_tokens: None,
            },
        );
    }
    if !summaries.is_empty() {
        let tasks_done = tasks_done(inner, agent);
        let mut state = agent.context.lock().expect("context lock");
        state.tasks_done_at_compaction = tasks_done;
        state.server_cleared = 0;
    }
    if let Some((outputs, tokens)) = newly_cleared {
        agent.emit(
            &inner.emitter,
            AgentEvent::Compacted {
                summary: None,
                reason: None,
                cleared_outputs: outputs,
                saved_tokens: Some(tokens),
            },
        );
    }
    // The model no longer sees what was compacted or cleared.
    if !summaries.is_empty() || newly_cleared.is_some() {
        agent.reads.reset();
    }
    let prompt = agent
        .context
        .lock()
        .expect("context lock")
        .estimate(messages, plan.fixed);
    emit_context(inner, agent, plan, prompt);
}

fn emit_context(inner: &Inner, agent: &Agent, plan: &RequestPlan, prompt_tokens: u64) {
    let model = agent.options().model;
    let def = inner.providers().model_def(&model);
    let (cached, turn_output) = {
        let state = agent.context.lock().expect("context lock");
        (state.cached, state.turn_output)
    };
    let context = ContextUsage {
        model,
        prompt_tokens,
        cached_tokens: cached,
        turn_output_tokens: turn_output,
        context_window: def.as_ref().and_then(|m| m.context_window),
        max_output_tokens: def.as_ref().and_then(|m| m.max_output_tokens),
        compact_at: plan.compact_at,
    };
    agent.emit(&inner.emitter, AgentEvent::ContextUsed { context });
}

/// Make `agent` look idle since its last reply for `idle`.
#[cfg(test)]
pub(crate) fn pretend_idle(agent: &Agent, idle: std::time::Duration) {
    let mut state = agent.context.lock().expect("context lock");
    state.last_reply_at = Some(Instant::now() - idle);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_estimate_starts_from_the_last_reported_size() {
        let messages = vec![
            json!({ "role": "user", "content": "a".repeat(400) }),
            json!({ "role": "assistant", "content": "b".repeat(400) }),
            json!({ "role": "user", "content": "c".repeat(4_000) }),
        ];
        let mut state = ContextState::default();
        let whole = state.estimate(&messages, 10);
        assert_eq!(whole, 10 + history::messages_tokens(&messages));
        state.reported = Some((1, 20_500));
        assert_eq!(
            state.estimate(&messages, 10),
            20_500 + history::messages_tokens(&messages[1..])
        );
        // A report from before the last compaction says nothing about now.
        let mut compacted = messages.clone();
        compacted.push(json!({ "role": "assistant", "content": [client_compaction("S")] }));
        compacted.push(json!({ "role": "user", "content": "next" }));
        assert_eq!(
            state.estimate(&compacted, 10),
            10 + history::messages_tokens(&compacted[3..])
        );
    }
}
