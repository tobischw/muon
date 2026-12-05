//! The agent loop: call the model, run the tools it asks for, repeat.

use std::sync::Arc;
use std::time::Duration;

use futures::future::join_all;
use serde_json::{Value, json};
use tokio_util::sync::CancellationToken;

use super::Inner;
use super::agent::{Agent, UserMessage};
use super::hook_points::{self, StopGate};
use super::{ask, collapse, compaction, delegate, tasks, widgets};
use crate::git;
use crate::hooks::Hooks;
use crate::permissions::{self, Subject, Verdict};
use crate::preferences::keys;
use crate::protocol::{
    AgentEvent, AgentKind, AgentStatus, HookDecision, NotificationKind, PermissionDecision,
    PermissionRequest, ToolCall, ToolResult,
};
use crate::provider::{ModelRequest, ProviderError, StopReason, StreamEvent};
use crate::tools::{Access, CallView, ToolContext, ToolOutput, truncate_middle};

/// How much tool output the UI keeps per call.
const MAX_DISPLAY_OUTPUT: usize = 20_000;

pub(crate) enum LoopError {
    Cancelled,
    Failed(String),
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
    let turn = {
        let mut conversation = agent.conversation.lock().await;
        conversation.push_user_message(&message);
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

    let result = run_loop(inner, agent, &cancel).await;
    match result {
        Ok(()) => {
            if agent.info.kind == AgentKind::Context {
                inner.save_built_context(agent).await;
            }
            inner.after_thread_turn(agent).await;
            inner.review_title(agent, turn);
            agent.set_status(&inner.emitter, AgentStatus::Idle, None);
            let message = format!("{} finished", agent.title());
            inner.notify_hooks(agent, NotificationKind::Finished, &message);
        }
        Err(LoopError::Cancelled) => agent.set_status(
            &inner.emitter,
            AgentStatus::Cancelled,
            Some("Stopped".into()),
        ),
        Err(LoopError::Failed(message)) => {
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

/// Steering that arrived just as the turn ended becomes the next turn.
fn queue_late_steering(agent: &Agent) {
    for (message_id, message) in agent.take_steering() {
        if let Err(e) = agent.queue_message(message, Some(message_id)) {
            tracing::warn!("couldn't queue a late message: {e:#}");
        }
    }
}

/// Messages the user sent mid-turn join the conversation at this step,
/// unless a hook blocks them.
async fn deliver_steering(inner: &Inner, agent: &Agent) {
    for (message_id, message) in agent.take_steering() {
        let (message, notes) = match inner.before_steering(agent, message).await {
            Ok(prepared) => prepared,
            Err(reason) => {
                agent.emit(&inner.emitter, AgentEvent::MessageDelivered { message_id });
                let message = format!("A hook blocked this message: {reason}");
                agent.emit(&inner.emitter, AgentEvent::Notice { message });
                continue;
            }
        };
        let turn = {
            let mut conversation = agent.conversation.lock().await;
            conversation.push_user_message(&message);
            for note in &notes {
                conversation.push_user_text(note);
            }
            conversation.next_turn()
        };
        agent.emit(&inner.emitter, AgentEvent::MessageDelivered { message_id });
        emit_user_message(inner, agent, turn, message);
    }
}

/// The UI's copy of a user message: its text and where its files were saved, not their bytes.
fn emit_user_message(inner: &Inner, agent: &Agent, turn: u32, message: UserMessage) {
    let UserMessage { text, attached, .. } = message;
    let attachments = attached.attachments;
    agent.emit(
        &inner.emitter,
        AgentEvent::UserMessage {
            turn,
            text,
            attachments,
        },
    );
}

/// Record the turn boundary, checkpoint the worktree, and save the thread.
async fn finish_turn(inner: &Inner, agent: &Agent, turn: u32) {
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
    match git::commit_all(&cwd, &message).await {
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

pub(crate) async fn run_loop(
    inner: &Arc<Inner>,
    agent: &Arc<Agent>,
    cancel: &CancellationToken,
) -> Result<(), LoopError> {
    let mut upkeep = tasks::upkeep::Upkeep::default();
    let mut stop_gate = StopGate::default();
    let mut prompt_size = compaction::PromptSize::default();
    loop {
        if cancel.is_cancelled() {
            return Err(LoopError::Cancelled);
        }
        // Notes left for this agent (e.g. the user talked to one of its subagents)
        // join the latest user message, after any tool results.
        for note in inner.take_notes(&agent.info.id) {
            agent.conversation.lock().await.push_user_text(&note);
        }
        deliver_steering(inner, agent).await;
        inner.load_mcp_tools(agent).await;
        let hooks = inner.hooks_for(agent);
        agent.set_status(
            &inner.emitter,
            AgentStatus::Thinking,
            Some("Thinking".into()),
        );

        let tools = tool_definitions(inner, agent);
        compaction::before_request(inner, agent, &mut prompt_size, &tools, cancel).await?;
        let options = agent.options();
        let registry = inner.providers();
        let (provider, model) = registry.route(&options.model)?;
        let provider_id = registry.provider_id(&options.model);
        let request = ModelRequest {
            model,
            system: agent.system_prompt.clone(),
            messages: agent.conversation.lock().await.messages.clone(),
            tools,
            effort: options.effort,
            compact_at_tokens: Some(inner.prefs().u64(keys::COMPACT_AT_TOKENS)),
            long_cache: inner.prefs().str(keys::CACHE_DURATION) == "1h",
            cache_key: Some(agent.info.id.clone()),
            max_tokens: None,
        };
        let mut on_event = |event: StreamEvent| match event {
            StreamEvent::ThinkingDelta(text) => {
                agent.emit(&inner.emitter, AgentEvent::ThinkingDelta { text })
            }
            StreamEvent::TextDelta(text) => {
                agent.emit(&inner.emitter, AgentEvent::TextDelta { text })
            }
            StreamEvent::ToolInputStarted { name } => {
                let activity = format!("Preparing {}", name.replace('_', " "));
                agent.set_status(&inner.emitter, AgentStatus::Thinking, Some(activity));
            }
            StreamEvent::Retrying(message) => {
                agent.emit(&inner.emitter, AgentEvent::Notice { message })
            }
        };
        let response = provider.stream(&request, &mut on_event, cancel).await?;
        agent.add_usage(&inner.emitter, &response.usage);
        prompt_size.record(request.messages.len(), &response.usage);
        if let Some(provider_id) = &provider_id {
            inner.record_rate_limits(provider_id, &response.rate_limits);
            inner.refresh_balances(Some(provider_id));
        }
        for block in response
            .content
            .iter()
            .filter(|b| b["type"] == "compaction")
        {
            let summary = block["content"].as_str().map(str::to_owned);
            agent.emit(&inner.emitter, AgentEvent::Compacted { summary });
        }

        if response.stop_reason == StopReason::Refusal {
            return Err(LoopError::Failed(
                "The model declined to continue this request.".into(),
            ));
        }

        let calls: Vec<PendingCall> = response
            .content
            .iter()
            .filter(|block| block["type"] == "tool_use")
            .map(|block| PendingCall {
                id: block["id"].as_str().unwrap_or_default().to_owned(),
                name: block["name"].as_str().unwrap_or_default().to_owned(),
                input: block["input"].clone(),
                invalid_json: response
                    .invalid_tool_inputs
                    .get(block["id"].as_str().unwrap_or_default())
                    .cloned(),
            })
            .collect();
        agent
            .conversation
            .lock()
            .await
            .messages
            .push(json!({ "role": "assistant", "content": response.content }));

        if calls.is_empty() {
            // The user said something while it was answering: keep going so it's heard.
            if agent.has_steering() {
                continue;
            }
            match response.stop_reason {
                StopReason::PauseTurn => continue,
                StopReason::MaxTokens => {
                    let message = "The reply hit the output limit and was cut off.".to_owned();
                    agent.emit(&inner.emitter, AgentEvent::Notice { message });
                    return Ok(());
                }
                _ => {}
            }
            // One nudge to settle a task left in progress, then the stop
            // hooks (which may run tests) on the settled work; then the turn ends.
            if upkeep.remind_at_turn_end(inner, agent)
                || stop_gate.keeps_working(inner, agent, &hooks).await
            {
                continue;
            }
            return Ok(());
        }

        // A reply cut off at max_tokens may hold a truncated call; never run it.
        let truncated = response.stop_reason == StopReason::MaxTokens;
        upkeep.after_calls(inner, agent, &calls);
        let results = join_all(
            calls
                .into_iter()
                .map(|call| execute_call(inner, agent, &hooks, call, truncated, cancel)),
        )
        .await;
        agent
            .conversation
            .lock()
            .await
            .messages
            .push(json!({ "role": "user", "content": results }));
        // Save after every round, so quitting mid-turn loses nothing.
        if agent.inbox().is_some() {
            inner.save(agent).await;
        } else if agent.info.kind == AgentKind::Subagent {
            inner.save_subagent(agent, agent.status(), None).await;
        }
    }
}

fn tool_definitions(inner: &Inner, agent: &Agent) -> Vec<Value> {
    let mut definitions = agent.tools.definitions();
    if delegate::can_delegate(inner, agent) {
        definitions.push(delegate::definition(inner.prefs().bool(keys::SMART_MODELS)));
        definitions.push(delegate::list_definition());
    }
    // Context agents run unattended, so they never stop to ask, keep a plan or tidy their transcript.
    if agent.info.kind != AgentKind::Context {
        definitions.push(ask::definition());
        definitions.push(widgets::definition());
        definitions.push(tasks::definition());
        definitions.push(collapse::definition());
    }
    definitions
}

pub(crate) struct PendingCall {
    pub id: String,
    pub name: String,
    pub input: Value,
    pub invalid_json: Option<String>,
}

/// Run one tool call and return its `tool_result` block. Never fails: every
/// problem becomes an error result the model can react to. `PreToolUse`
/// hooks run first and may block the call or rewrite its input;
/// `PostToolUse` hooks run after and may add to its result.
async fn execute_call(
    inner: &Arc<Inner>,
    agent: &Arc<Agent>,
    hooks: &Hooks,
    mut call: PendingCall,
    truncated: bool,
    cancel: &CancellationToken,
) -> Value {
    if let Some(raw) = &call.invalid_json {
        return tool_result(
            &call.id,
            &ToolOutput::error(json!({ "INVALID_JSON": raw }).to_string()),
        );
    }
    if truncated {
        let message =
            "Your reply was cut off before this call was complete. Retry with a smaller input.";
        return tool_result(&call.id, &ToolOutput::error(message));
    }
    let pre = hooks
        .pre_tool(&hook_points::context(agent), &call.name, &call.input)
        .await;
    if pre.stops() {
        return tool_result(&call.id, &hook_points::denied_by_hook(&pre));
    }
    if let Some(input) = pre.updated_input {
        call.input = input;
    }
    let mut output = run_call(inner, agent, hooks, &call, pre.decision, cancel).await;
    hook_points::after_tool(hooks, agent, &call.name, &call.input, &mut output).await;
    tool_result(&call.id, &output)
}

/// Run a call the hooks let through. `hook_decision` is `PreToolUse`'s
/// `allow` or `ask`, which the permission check combines with the policy.
async fn run_call(
    inner: &Arc<Inner>,
    agent: &Arc<Agent>,
    hooks: &Hooks,
    call: &PendingCall,
    hook_decision: Option<HookDecision>,
    cancel: &CancellationToken,
) -> ToolOutput {
    if call.name == widgets::TOOL_NAME {
        return widgets::run(inner, agent, call, cancel).await;
    }
    if call.name == ask::TOOL_NAME {
        return ask::run(inner, agent, call, cancel).await;
    }
    if call.name == tasks::TOOL_NAME {
        return tasks::run(inner, agent, call);
    }
    if call.name == collapse::TOOL_NAME {
        return collapse::run(inner, agent, call).await;
    }
    if call.name == delegate::LIST_TOOL_NAME {
        return delegate::list(inner, agent, call);
    }
    if call.name == delegate::TOOL_NAME {
        if !delegate::can_delegate(inner, agent) {
            let message = "Subagents can't be nested any deeper. Do this part yourself.";
            return ToolOutput::error(message);
        }
        return delegate::run(inner, agent, call, cancel).await;
    }
    let Some(tool) = agent.tools.get(&call.name).cloned() else {
        return ToolOutput::error(format!("Unknown tool {}.", call.name));
    };

    let view = tool.view(&call.input);
    let tool_call = ToolCall {
        id: call.id.clone(),
        name: call.name.clone(),
        title: view.title.clone(),
        detail: view.detail.clone(),
        child_agent_id: None,
    };
    agent.emit(&inner.emitter, AgentEvent::ToolStarted { call: tool_call });
    agent.tool_started(&inner.emitter, &call.id, &view.title);

    let subject = match tool.command(&call.input) {
        Some(command) => Subject::Command(command),
        None => Subject::Tool(&call.name),
    };
    let permission = Permission {
        access: tool.access(&call.input),
        subject,
        hook_decision,
    };
    let output = match authorize(inner, agent, hooks, call, permission, &view, cancel).await {
        Ok(()) => {
            let ctx = ToolContext {
                roots: inner.roots(agent),
                cancel: cancel.clone(),
                command_timeout: Duration::from_secs(inner.prefs().u64(keys::COMMAND_TIMEOUT)),
                processes: inner.process_scope(agent, Some(&call.id)),
            };
            tool.run(call.input.clone(), &ctx).await
        }
        Err(denied) => ToolOutput::error(denied),
    };

    finish_call(inner, agent, &call.id, &output);
    output
}

pub(crate) fn finish_call(inner: &Inner, agent: &Agent, call_id: &str, output: &ToolOutput) {
    let result = ToolResult {
        call_id: call_id.to_owned(),
        ok: output.ok,
        summary: output.summary.clone(),
        output: truncate_middle(&output.content, MAX_DISPLAY_OUTPUT),
        patch: output.patch.clone(),
        images: output.images.clone(),
    };
    agent.emit(&inner.emitter, AgentEvent::ToolFinished { result });
    agent.tool_finished(&inner.emitter, call_id);
}

pub(crate) fn tool_result(call_id: &str, output: &ToolOutput) -> Value {
    let content = match &output.image_for_model {
        Some(image) => json!([
            { "type": "text", "text": output.content },
            { "type": "image", "source": { "type": "base64", "media_type": image.media_type, "data": image.base64 } },
        ]),
        None => json!(output.content),
    };
    json!({ "type": "tool_result", "tool_use_id": call_id, "content": content, "is_error": !output.ok })
}

/// What a call's permission check weighs.
struct Permission<'a> {
    access: Access,
    subject: Subject<'a>,
    /// A `PreToolUse` hook's `allow` (skip the prompt for this call) or
    /// `ask` (prompt even if the policy allows it). Its `deny` never gets here.
    hook_decision: Option<HookDecision>,
}

const USER_DENIED: &str = "The user denied this action. Ask them how to proceed if it is needed.";

/// Decide whether a call may run, asking the user if the policy or a hook
/// says so. `PermissionRequest` hooks may answer for the user. The error
/// is what the agent is told.
async fn authorize(
    inner: &Inner,
    agent: &Agent,
    hooks: &Hooks,
    call: &PendingCall,
    permission: Permission<'_>,
    view: &CallView,
    cancel: &CancellationToken,
) -> Result<(), String> {
    let project = &agent.info.project_id;
    // Project rules plus the commands allowed everywhere in settings.
    let mut rules = inner.store.rules(project);
    rules
        .commands
        .extend(inner.prefs().strings(keys::ALLOWED_COMMANDS));
    let policy = permissions::evaluate(
        agent.options().mode,
        permission.access,
        permission.subject,
        &rules,
    );
    let suggested_rule = match (permission.hook_decision, policy) {
        (Some(HookDecision::Allow), _) => return Ok(()),
        // Asked only because of the hook: "Always allow" would change nothing.
        (Some(HookDecision::Ask), Verdict::Allow) => None,
        (_, Verdict::Allow) => return Ok(()),
        (_, Verdict::Ask { suggested_rule }) => suggested_rule,
    };

    let (request_id, decision) = inner.broker.register();
    let request = PermissionRequest {
        id: request_id.clone(),
        tool: call.name.clone(),
        title: view.title.clone(),
        detail: view.detail.clone(),
        suggested_rule: suggested_rule.as_ref().map(|rule| rule.label().to_owned()),
    };
    let answer = hooks
        .permission_request(&hook_points::context(agent), &request, &call.input)
        .await;
    match answer.decision {
        Some(HookDecision::Allow) => {
            inner.broker.forget(&request_id);
            return Ok(());
        }
        Some(HookDecision::Deny) => {
            inner.broker.forget(&request_id);
            return Err(hook_points::permission_denied_by_hook(&answer));
        }
        _ => {}
    }
    let activity = format!("Needs approval: {}", view.title);
    agent.emit(&inner.emitter, AgentEvent::PermissionRequested { request });
    agent.set_status(&inner.emitter, AgentStatus::Waiting, Some(activity.clone()));
    inner.notify_hooks(agent, NotificationKind::Waiting, &activity);

    let decision = tokio::select! {
        decision = decision => decision.unwrap_or(PermissionDecision::Deny),
        _ = cancel.cancelled() => {
            inner.broker.forget(&request_id);
            PermissionDecision::Deny
        }
    };
    agent.emit(
        &inner.emitter,
        AgentEvent::PermissionResolved {
            request_id,
            decision,
        },
    );

    if decision == PermissionDecision::AllowAlways
        && let Some(rule) = suggested_rule
    {
        let saved = inner
            .store
            .update_rules(project, |rules| permissions::remember(rules, &rule));
        if let Err(e) = saved {
            tracing::error!("failed to save permission rule: {e:#}");
        }
    }
    if !cancel.is_cancelled() {
        agent.report_running(&inner.emitter);
    }
    match decision {
        PermissionDecision::Deny => Err(USER_DENIED.into()),
        _ => Ok(()),
    }
}
