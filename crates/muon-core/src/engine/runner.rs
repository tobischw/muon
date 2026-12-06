//! The agent loop: call the model, run the tools it asks for, repeat.
//!
//! The loop calls the model, routes, decides on compaction and keeps its own
//! copy of the history. Everything that touches the project (the context,
//! tool calls with their permission checks, recording steps) goes through
//! the turn's [`TurnHost`]: [`LocalTurnHost`] for this engine's own threads
//! and subagents, or a Chamber host for a shared project's remote turn
//! (docs/multiplayer/plan.md, R6).

use std::sync::Arc;

use futures::future::join_all;
use serde_json::{Value, json};
use tokio_util::sync::CancellationToken;

use super::Inner;
use super::agent::{Agent, UserMessage};
use super::compaction;
use super::step_stream::StepStream;
use super::turns::local::{append_step, emit_user_message};
use super::turns::{self, LocalTurnHost, Step, ToolCallRequest, TurnEnd, TurnHost};
use crate::git;
use crate::image_fit;
use crate::preferences::keys;
use crate::protocol::{
    AgentEvent, AgentKind, AgentStatus, MemberId, NotificationKind, StreamedKind, Usage,
};
use crate::provider::{ModelRequest, ProviderError, StopReason, StreamEvent};

// The tool modules reach the helpers for running a call here.
pub(crate) use super::turns::local::{PendingCall, decide, finish_call};

pub(crate) enum LoopError {
    Cancelled,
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

/// One user message on a thread, through to the model's final answer.
pub(crate) async fn run_thread_turn(inner: &Arc<Inner>, agent: &Arc<Agent>, message: UserMessage) {
    // A message to a thread in Done reopens it.
    if agent.conversation.lock().await.archived {
        inner.set_archived(agent, false, false).await;
    }
    let cancel = agent.start_turn();
    let by = message.by.clone();
    // Hooks may block the message, rewrite it or add context for the agent.
    let (mut message, notes) = match inner.before_turn(agent, message).await {
        Ok(prepared) => prepared,
        Err(reason) => {
            let message = format!("A hook blocked this message: {reason}");
            agent.emit(&inner.emitter, AgentEvent::Notice { message });
            agent.set_status(&inner.emitter, AgentStatus::Idle, None);
            queue_late_steering(agent);
            return;
        }
    };
    // External agents the message also mentioned answer first (docs/external-agents.md §4).
    let ask_first = std::mem::take(&mut message.ask_first);
    let asked = (!ask_first.is_empty())
        .then(|| (message.text.clone(), message.attached.attachments.clone()));
    inner.begin_turn(&agent.info.id, message.by.clone());
    let turn = {
        let mut conversation = agent.conversation.lock().await;
        super::turns::local::push_message(inner, agent, &mut conversation, &mut message);
        for note in &notes {
            conversation.push_user_text(note);
        }
        conversation.next_turn()
    };
    emit_user_message(inner, agent, turn, message);
    if let Some((text, attachments)) = asked {
        inner
            .answer_mentions_first(agent, turn, &text, &attachments, ask_first, &cancel)
            .await;
    }

    complete_turn(inner, agent, turn, &cancel, by.as_ref()).await;
}

/// Run the last turn's failed step again ("Retry" on a failed turn): no new
/// message, the same turn. The history ends with what the model never
/// answered, so asking again picks up exactly there.
pub(crate) async fn retry_thread_turn(inner: &Arc<Inner>, agent: &Arc<Agent>) {
    let cancel = agent.start_turn();
    let turn = {
        let mut conversation = agent.conversation.lock().await;
        // Reopen the failed turn; it ends again with this run.
        if conversation.turn_ends.last() == Some(&conversation.messages.len()) {
            conversation.turn_ends.pop();
        }
        conversation.next_turn()
    };
    complete_turn(inner, agent, turn, &cancel, None).await;
}

/// The agent loop for a turn whose messages are in, and what follows it.
/// `by` sent the message; in a shared project their own Muon may run the
/// loop (docs/multiplayer/protocol.md §9.3).
async fn complete_turn(
    inner: &Arc<Inner>,
    agent: &Arc<Agent>,
    turn: u32,
    cancel: &CancellationToken,
    by: Option<&MemberId>,
) {
    let remote = turns::remote_author(inner, agent, by).await;
    let result = match &remote {
        Some(author) => turns::run_remote(inner, agent, turn, author, cancel).await,
        None => {
            let host = LocalTurnHost::new(inner, agent, cancel.clone());
            run_loop(inner, agent, &host, cancel).await
        }
    };
    match result {
        Ok(()) => {
            if agent.info.kind == AgentKind::Context {
                inner.save_built_context(agent).await;
            }
            inner.after_thread_turn(agent).await;
            // A title call would run on this host's keys.
            if remote.is_none() {
                inner.review_title(agent, turn);
            }
            agent.set_status(&inner.emitter, AgentStatus::Idle, None);
            let message = format!("{} finished", agent.title());
            inner.notify_hooks(agent, NotificationKind::Finished, &message);
        }
        Err(LoopError::Cancelled) => agent.set_status(
            &inner.emitter,
            AgentStatus::Cancelled,
            Some("Stopped".into()),
        ),
        Err(error) => {
            let message = error.reason();
            agent.emit(
                &inner.emitter,
                AgentEvent::Notice {
                    message: message.clone(),
                },
            );
            agent.set_status(&inner.emitter, AgentStatus::Failed, Some(message));
        }
    }
    finish_turn(inner, agent, turn).await;
    if agent.info.kind == AgentKind::Context {
        inner.context_agent_ended(agent);
    }
    queue_late_steering(agent);
}

/// Steering that arrived just as the turn ended becomes the next turn. After
/// "interrupt now", it joins the promoted message's turn at its first step instead.
fn queue_late_steering(agent: &Agent) {
    if agent.has_promoted() {
        return;
    }
    for (message_id, message) in agent.take_steering() {
        if let Err(e) = agent.queue_message(message, Some(message_id)) {
            tracing::warn!("couldn't queue a late message: {e:#}");
        }
    }
}

/// Record the turn boundary, checkpoint the worktree, and save the thread.
async fn finish_turn(inner: &Inner, agent: &Agent, turn: u32) {
    // A deleted thread leaves nothing behind: no commit, checkpoint or save.
    if agent.is_retired() {
        return;
    }
    let mut conversation = agent.conversation.lock().await;
    let end = conversation.messages.len();
    conversation.turn_ends.push(end);
    let prefs = inner.prefs();
    if agent.info.branch.is_some() && prefs.bool(keys::AUTO_COMMIT) {
        commit_leftovers(inner, agent, turn).await;
    }
    if agent.info.branch.is_some() && prefs.bool(keys::CHECKPOINTS) {
        let ref_name = format!("refs/muon/{}/{turn}", agent.info.id);
        let message = format!("muon checkpoint: {} (turn {turn})", agent.title());
        match git::checkpoint(&agent.cwd(), &ref_name, &message).await {
            Ok(sha) => {
                conversation.checkpoints.insert(turn, sha.clone());
                agent.emit(&inner.emitter, AgentEvent::Checkpoint { turn, sha });
            }
            Err(e) => tracing::warn!("checkpoint failed: {e:#}"),
        }
    }
    if let Err(e) = inner.store.save_thread(&agent.to_record(&conversation)) {
        tracing::error!("failed to save thread: {e:#}");
    }
}

/// Commit whatever the agent left uncommitted on its branch this turn.
async fn commit_leftovers(inner: &Inner, agent: &Agent, turn: u32) {
    let cwd = agent.cwd();
    if git::is_clean(&cwd).await.unwrap_or(true) {
        return;
    }
    let message = format!("muon: {} (turn {turn})", agent.title());
    match git::auto_commit_all(&cwd, &message).await {
        Ok(sha) => {
            let message = format!("Committed remaining changes ({})", &sha[..sha.len().min(7)]);
            agent.emit(&inner.emitter, AgentEvent::Notice { message });
        }
        Err(e) => {
            let message = format!("Couldn't commit the remaining changes: {e:#}");
            agent.emit(&inner.emitter, AgentEvent::Notice { message });
        }
    }
}

impl LoopError {
    /// Why the turn ended early, for the transcript.
    pub(crate) fn reason(self) -> String {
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
pub(crate) async fn run_loop(
    inner: &Arc<Inner>,
    agent: &Arc<Agent>,
    host: &dyn TurnHost,
    cancel: &CancellationToken,
) -> Result<(), LoopError> {
    let result = drive(inner, agent, host, cancel).await;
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
    inner: &Arc<Inner>,
    agent: &Arc<Agent>,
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
        agent.set_status(
            &inner.emitter,
            AgentStatus::Thinking,
            Some("Thinking".into()),
        );

        let plan = compaction::before_request(
            inner,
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
        let registry = inner.providers();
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
            long_cache: inner.prefs().str(keys::CACHE_DURATION) == "1h",
            cache_key: Some(agent.info.id.clone()),
            max_tokens: None,
            server_tools: inner.provider_tool_requests(agent),
        };
        let mut server_cleared = None;
        let mut step = StepStream::new(inner, agent, host);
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
            StreamEvent::ServerTool(event) => inner.show_server_tool(agent, event),
        };
        let response = match provider.stream(&request, &mut on_event, cancel).await {
            Ok(response) => response,
            Err(ProviderError::Api(error)) => {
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
            Err(other) => return Err(other.into()),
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
            inner.record_rate_limits(provider_id, &response.rate_limits);
            inner.refresh_balances(Some(provider_id));
        }
        if refused {
            return Err(LoopError::Failed(
                "The model declined to continue this request.".into(),
            ));
        }

        let sent = request.messages.len();
        compaction::after_response(
            inner,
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
            let cut_off = response.stop_reason == StopReason::MaxTokens;
            if host.goes_on(cut_off).await.map_err(LoopError::Host)? {
                continue;
            }
            if cut_off {
                let message = "The reply hit the output limit and was cut off.".to_owned();
                agent.emit(&inner.emitter, AgentEvent::Notice { message });
            }
            return Ok(());
        }

        // A reply cut off at max_tokens may hold a truncated call; never run it.
        let truncated = response.stop_reason == StopReason::MaxTokens;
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

/// [`Engine::run_turn_with`](super::Engine::run_turn_with): `agent`'s loop
/// against `host`, stopped like the agent's other turns. A stopped turn
/// isn't an error; the host hears how it ended either way.
pub(crate) async fn run_turn_with(
    inner: &Arc<Inner>,
    agent: &str,
    host: Arc<dyn TurnHost>,
) -> anyhow::Result<()> {
    let agent = inner.agent(agent)?;
    let cancel = agent.turn_token();
    match run_loop(inner, &agent, &*host, &cancel).await {
        Ok(()) | Err(LoopError::Cancelled) => Ok(()),
        Err(LoopError::Failed(reason)) => Err(anyhow::anyhow!(reason)),
        Err(LoopError::Host(error)) => Err(error),
    }
}
