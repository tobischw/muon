//! Running one tool call on this machine: `PreToolUse` hooks, the engine's
//! own tools, the permission check with its approval, the tool itself, and
//! `PostToolUse` hooks. Moved here from the loop with the turn seam
//! (docs/multiplayer/plan.md, R6), unchanged.

use std::sync::Arc;
use std::time::Duration;

use serde_json::{Value, json};
use tokio_util::sync::CancellationToken;

use crate::engine::Inner;
use crate::engine::agent::Agent;
use crate::engine::external::tool as ask_external;
use crate::engine::hook_points;
use crate::engine::multiplayer::{self, as_author};
use crate::engine::{
    ask, collapse, delegate, mcp_add, memory, problems, schedule, scout, suggest_layout, tasks,
    widgets,
};
use crate::hooks::Hooks;
use crate::permissions::{self, Rule, Subject, Verdict};
use crate::preferences::keys;
use crate::protocol::{
    AgentEvent, AgentStatus, HookDecision, MemberId, NotificationKind, PermissionDecision,
    PermissionRequest, ToolCall, ToolResult,
};
use crate::tools::{Access, CallView, ToolContext, ToolOutput, truncate_middle};

/// How much tool output the UI keeps per call.
const MAX_DISPLAY_OUTPUT: usize = 20_000;

/// A tool call on its way to running, as the tool modules see it.
pub(crate) struct PendingCall {
    pub id: String,
    pub name: String,
    pub input: Value,
}

/// Run one tool call. Never fails: every
/// problem becomes an error result the model can react to. `PreToolUse`
/// hooks run first and may block the call or rewrite its input;
/// `PostToolUse` hooks run after and may add to its result.
pub(super) async fn execute_call(
    inner: &Arc<Inner>,
    agent: &Arc<Agent>,
    hooks: &Hooks,
    mut call: PendingCall,
    cancel: &CancellationToken,
) -> ToolOutput {
    let pre = hooks
        .pre_tool(&hook_points::context(agent), &call.name, &call.input)
        .await;
    if pre.stops() {
        return hook_points::denied_by_hook(&pre);
    }
    if let Some(input) = pre.updated_input {
        call.input = input;
    }
    let mut output = run_call(inner, agent, hooks, &call, pre.decision, cancel).await;
    hook_points::after_tool(hooks, agent, &call.name, &call.input, &mut output).await;
    output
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
    if call.name == problems::TOOL_NAME {
        return problems::run(inner, agent, call);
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
    let purpose = tool.stated_purpose(&call.input);
    let tool_call = ToolCall {
        id: call.id.clone(),
        name: call.name.clone(),
        title: view.title.clone(),
        detail: view.detail.clone(),
        child_agent_id: None,
        description: purpose.clone(),
    };
    agent.emit(&inner.emitter, AgentEvent::ToolStarted { call: tool_call });
    // What the agent is doing now reads as its own words when it gave some.
    let activity = purpose.as_deref().unwrap_or(&view.title);
    agent.tool_started(&inner.emitter, &call.id, activity);

    let roots = inner.roots(agent);
    let subject = match tool.command(&call.input) {
        Some(command) => Subject::Command(command, &roots),
        None => Subject::Tool(&call.name),
    };
    let permission = Permission {
        access: tool.access(&call.input),
        subject,
        hook_decision,
        always_asks: tool.always_asks(),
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
    /// The tool asks for every call (`Tool::always_asks`).
    always_asks: bool,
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
    // A shared-input turn runs no looser than the project's floor, and its
    // network tools and reads of secret-looking files ask (protocol §8.5).
    let shared_input = inner.shared_input(agent);
    let mode = match &shared_input {
        Some(shared) => permissions::no_looser_than(agent.options().mode, shared.policy.floor),
        None => agent.options().mode,
    };
    let access = permission.access;
    let mut policy = permissions::evaluate(mode, access, permission.subject, &rules);
    // The git commands a merge the user asked for needs in their checkout.
    if let Subject::Command(command, _) = permission.subject
        && inner.merge_allows(agent, command)
    {
        policy = Verdict::Allow;
    }
    let risky = multiplayer::is_network_tool(&call.name)
        || (access == Access::Read && multiplayer::reads_secret_file(&call.input));
    if shared_input.is_some() && risky && policy == Verdict::Allow {
        policy = Verdict::Ask {
            suggested_rule: None,
        };
    }
    let mut hook_decision = permission.hook_decision;
    // Neither the mode, a rule nor a hook's `allow` skips the user here.
    if permission.always_asks {
        policy = Verdict::Ask {
            suggested_rule: None,
        };
        hook_decision = hook_decision.filter(|d| *d != HookDecision::Allow);
    }
    decide(
        inner,
        agent,
        hooks,
        call,
        policy,
        hook_decision,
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
    inner.asked_permission(&request_id, agent);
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
    let by = inner.take_answer(&request_id);
    let resolved = AgentEvent::PermissionResolved {
        request_id,
        decision,
    };
    as_author(by.as_ref(), || agent.emit(&inner.emitter, resolved));

    // In a shared project a rule changes everyone's: below admin, it's allowed once.
    if decision == PermissionDecision::AllowAlways
        && inner.may_save_rules(project, by.as_ref())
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
        PermissionDecision::Deny => Err(denied(inner, project, by.as_ref())),
        _ => Ok(()),
    }
}

/// What the agent is told of a denial: in a project with people, who gave it.
fn denied(inner: &Inner, project: &str, by: Option<&MemberId>) -> String {
    match (inner.project_with_people(project), by) {
        (Some(shared), Some(by)) => format!(
            "{}: the action was denied. Ask how to proceed if it is needed.",
            multiplayer::answered_by(&shared.member(by))
        ),
        _ => USER_DENIED.into(),
    }
}
