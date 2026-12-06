//! The agent loop: call the model, run the tools it asks for, repeat.

use std::sync::Arc;
use std::time::Duration;

use futures::future::join_all;
use serde_json::{Value, json};
use tokio_util::sync::CancellationToken;

use super::Inner;
use super::agent::{Agent, UserMessage};
use super::external::tool as ask_external;
use super::hook_points::{self, StopGate};
use super::step_stream::StepStream;
use super::{
    api_errors, ask, collapse, compaction, delegate, mcp_add, memory, schedule, scout,
    suggest_layout, tasks, widgets,
};
use crate::git;
use crate::hooks::Hooks;
use crate::image_fit;
use crate::permissions::{self, Rule, Subject, Verdict};
use crate::preferences::keys;
use crate::protocol::{
    AgentEvent, AgentKind, AgentStatus, HookDecision, NotificationKind, PermissionDecision,
    PermissionRequest, StreamedKind, ToolCall, ToolResult,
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

    complete_turn(inner, agent, turn, &cancel).await;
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
    complete_turn(inner, agent, turn, &cancel).await;
}

/// The agent loop for a turn whose messages are in, and what follows it.
async fn complete_turn(
    inner: &Arc<Inner>,
    agent: &Arc<Agent>,
    turn: u32,
    cancel: &CancellationToken,
) {
    let result = run_loop(inner, agent, cancel).await;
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
            mentions: Vec::new(),
        },
    );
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

pub(crate) async fn run_loop(
    inner: &Arc<Inner>,
    agent: &Arc<Agent>,
    cancel: &CancellationToken,
) -> Result<(), LoopError> {
    let mut upkeep = tasks::upkeep::Upkeep::default();
    let mut stop_gate = StopGate::default();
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
        if turn_start && memory::offered(agent) {
            // Hand edits to the memory files reach running threads as notes.
            inner.notice_memory_edits(&agent.info.project_id);
        }
        if !std::mem::take(&mut resuming) {
            // Notes left for this agent (e.g. the user talked to one of its subagents)
            // join the latest user message, after any tool results.
            for note in inner.take_notes(agent) {
                agent.conversation.lock().await.push_user_text(&note);
            }
            deliver_steering(inner, agent).await;
        }
        inner.load_mcp_tools(agent, turn_start).await;
        inner.note_provider_tools(agent).await;
        let hooks = inner.hooks_for(agent);
        agent.set_status(
            &inner.emitter,
            AgentStatus::Thinking,
            Some("Thinking".into()),
        );

        let tools = tool_definitions(inner, agent);
        let plan = compaction::before_request(inner, agent, &tools, turn_start, cancel).await?;
        turn_start = false;
        let options = agent.options();
        let registry = inner.providers();
        let (provider, model) = registry.route(&options.model)?;
        let provider_id = registry.provider_id(&options.model);
        let history = agent.conversation.lock().await.messages.clone();
        let request = ModelRequest {
            model,
            system: agent.system_prompt.clone(),
            messages: image_fit::sendable_history(history).await,
            tools,
            effort: options.effort,
            compact_at_tokens: plan.compact_at_tokens,
            clear_tool_outputs: plan.clear_tool_outputs.clone(),
            long_cache: inner.prefs().str(keys::CACHE_DURATION) == "1h",
            cache_key: Some(agent.info.id.clone()),
            max_tokens: None,
            server_tools: inner.provider_tool_requests(agent),
        };
        let mut server_cleared = None;
        let mut step = StepStream::new(inner, agent);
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
                if !fed_back
                    && api_errors::feed_back(inner, agent, &provider, &request, &error).await
                {
                    fed_back = true;
                    continue;
                }
                api_errors::note_failure(inner, agent, &error);
                return Err(LoopError::Failed(error));
            }
            Err(other) => return Err(other.into()),
        };
        fed_back = false;
        agent.add_usage(&inner.emitter, &response.usage);
        agent.reads.next_step();
        if let Some(provider_id) = &provider_id {
            inner.record_rate_limits(provider_id, &response.rate_limits);
            inner.refresh_balances(Some(provider_id));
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
            .push(json!({ "role": "assistant", "content": response.content.clone() }));
        let sent = request.messages.len();
        compaction::after_response(inner, agent, &plan, sent, &response, server_cleared).await;

        if calls.is_empty() {
            if response.stop_reason == StopReason::PauseTurn {
                resuming = true;
                continue;
            }
            // The user said something while it was answering: keep going so it's heard.
            if agent.has_steering() {
                continue;
            }
            if response.stop_reason == StopReason::MaxTokens {
                let message = "The reply hit the output limit and was cut off.".to_owned();
                agent.emit(&inner.emitter, AgentEvent::Notice { message });
                return Ok(());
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
        let results = image_fit::fit_new_blocks(results).await;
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
    let prefs = inner.prefs();
    let mut definitions = agent.tools.definitions(prefs.bool(keys::EFFICIENT_READS));
    if agent.own_tools_only {
        return definitions;
    }
    if delegate::can_delegate(inner, agent) {
        definitions.push(delegate::definition(prefs.bool(keys::SMART_MODELS)));
        definitions.push(delegate::list_definition());
    }
    if scout::offered(inner, agent, &prefs) {
        definitions.push(scout::definition());
    }
    // Context agents run unattended, so they never stop to ask, keep a plan or tidy their transcript.
    if agent.info.kind != AgentKind::Context {
        definitions.push(ask::definition());
        definitions.push(widgets::definition());
        definitions.push(tasks::definition());
        definitions.push(collapse::definition());
    }
    // Offered only when some external agent may be asked (docs/external-agents.md §9).
    if let Some(definition) = ask_external::definition(inner, agent) {
        definitions.push(definition);
    }
    if schedule::offered(agent) {
        definitions.push(schedule::definition());
        definitions.push(schedule::reminder_definition());
        definitions.push(schedule::list_definition());
    }
    if mcp_add::offered(agent) {
        definitions.push(mcp_add::definition());
    }
    if memory::offered(agent) {
        definitions.extend(memory::definitions());
    }
    if suggest_layout::offered(agent, &prefs) {
        definitions.push(suggest_layout::definition(inner, agent));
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
    if agent.own_tools_only && agent.tools.get(&call.name).is_none() {
        return ToolOutput::error(format!("Unknown tool {}.", call.name));
    }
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
    if schedule::offered(agent) && call.name == schedule::TOOL_NAME {
        return schedule::run(inner, agent, call, cancel).await;
    }
    if schedule::offered(agent) && call.name == schedule::REMINDER_TOOL_NAME {
        return schedule::set_reminder(inner, agent, call).await;
    }
    if schedule::offered(agent) && call.name == schedule::LIST_TOOL_NAME {
        return schedule::list_threads(inner, agent, call).await;
    }
    if mcp_add::offered(agent) && call.name == mcp_add::TOOL_NAME {
        return mcp_add::run(inner, agent, call, cancel).await;
    }
    if memory::offered(agent) && memory::is_tool(&call.name) {
        return memory::run(inner, agent, hooks, call, hook_decision, cancel).await;
    }
    if call.name == suggest_layout::TOOL_NAME && suggest_layout::offered(agent, &inner.prefs()) {
        return suggest_layout::run(inner, agent, call);
    }
    if call.name == delegate::TOOL_NAME {
        if !delegate::can_delegate(inner, agent) {
            let message = "Subagents can't be nested any deeper. Do this part yourself.";
            return ToolOutput::error(message);
        }
        return delegate::run(inner, agent, call, cancel).await;
    }
    if call.name == ask_external::TOOL_NAME {
        return ask_external::run(inner, agent, call, cancel).await;
    }
    if call.name == scout::TOOL_NAME {
        return scout::run(inner, agent, call, cancel).await;
    }
    let Some(tool) = agent.tools.get(&call.name) else {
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

    let roots = inner.roots(agent);
    let subject = match tool.command(&call.input) {
        Some(command) => Subject::Command(command, &roots),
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
                roots,
                cancel: cancel.clone(),
                command_timeout: Duration::from_secs(inner.prefs().u64(keys::COMMAND_TIMEOUT)),
                processes: inner.process_scope(agent, Some(&call.id)),
                reads: inner
                    .prefs()
                    .bool(keys::EFFICIENT_READS)
                    .then(|| agent.reads.clone()),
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
        links: Vec::new(),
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
    decide(
        inner,
        agent,
        hooks,
        call,
        policy,
        permission.hook_decision,
        view,
        cancel,
    )
    .await
}

/// Let a call run or not, given its policy: asking the user when the policy
/// or a hook says so (`PermissionRequest` hooks may answer for them), and
/// saving "Always allow" as the policy's suggested rule. The error is what
/// the agent is told.
#[allow(clippy::too_many_arguments)]
pub(crate) async fn decide(
    inner: &Inner,
    agent: &Agent,
    hooks: &Hooks,
    call: &PendingCall,
    policy: Verdict,
    hook_decision: Option<HookDecision>,
    view: &CallView,
    cancel: &CancellationToken,
) -> Result<(), String> {
    let project = &agent.info.project_id;
    let suggested_rule = match (hook_decision, policy) {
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
        rule_runs_project_code: suggested_rule.as_ref().is_some_and(Rule::runs_project_code),
        external_ask: None,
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
