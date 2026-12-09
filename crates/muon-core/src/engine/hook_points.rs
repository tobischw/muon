//! Where the agent loop runs hooks (§19), and the engine's side of them:
//! which hooks apply to an agent, reporting runs, and approving a project's
//! own hook files.
//!
//! The hooks an agent runs are gathered at each step, so enabling an
//! extension, changing a setting or a code hook registering applies from
//! the agent's next step.

use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::{Arc, Mutex, OnceLock, Weak};
use std::time::Duration;

use anyhow::{Result, anyhow};
use async_trait::async_trait;

use super::agent::{Agent, UserMessage};
use super::{Engine, Inner};
use crate::hooks::project_file::{self, ProjectHookFile};
use crate::hooks::{HookContext, HookHost, HookOrigin, HookSpec, HookVerdict, Hooks};
use crate::mcp::project_file::Approval;
use crate::pending::Pending;
use crate::protocol::{
    AgentEvent, AgentId, AgentKind, CodeHookRegistration, EngineEvent, GuardOff, HookEvent,
    HookInput, HookOutput, HookToolResponse, NotificationKind, Project, ProjectHookFileStatus,
    ProjectHooksState, ProjectId, SessionSource,
};
use crate::tools::{ToolOutput, truncate_middle};

/// How often stop hooks may keep one agent run going before it ends anyway,
/// so a hook that always blocks can't loop forever.
pub(super) const MAX_STOP_BLOCKS: u32 = 3;
/// How much of a tool's output `PostToolUse` hooks get.
const MAX_HOOK_TOOL_OUTPUT: usize = 20_000;

/// The engine's hook state.
pub(super) struct HookState {
    /// The engine itself, for hooks that outlive the call that built them.
    engine: OnceLock<Weak<Inner>>,
    /// Code hooks by extension id, as each `main` page last registered them.
    pub(super) registrations: Mutex<HashMap<String, Vec<CodeHookRegistration>>>,
    /// Code hook calls waiting for `extension_hook_result`.
    pub(super) calls: Pending<Option<HookOutput>>,
    /// Whose each waiting call is, as (extension id, project), so turning an
    /// extension off can end its calls.
    pub(super) call_owners: Mutex<HashMap<String, (String, ProjectId)>>,
    /// Threads whose `SessionStart` has run since Muon started.
    started: Mutex<HashSet<AgentId>>,
    /// Problems already recorded, as (extension id, message), so a hook that
    /// fails on every call is reported once.
    reported: Mutex<HashSet<(String, String)>>,
    /// Extensions whose guard hooks can't run, until one runs again; on
    /// their summaries as `guardOff`.
    pub(super) guards_off: Mutex<HashMap<String, GuardOff>>,
}

impl HookState {
    pub(super) fn new() -> Self {
        Self {
            engine: OnceLock::new(),
            registrations: Mutex::default(),
            calls: Pending::new("hook"),
            call_owners: Mutex::default(),
            started: Mutex::default(),
            reported: Mutex::default(),
            guards_off: Mutex::default(),
        }
    }

    pub(super) fn bind(&self, inner: &Arc<Inner>) {
        let _ = self.engine.set(Arc::downgrade(inner));
    }

    /// Forget a deleted thread.
    pub(super) fn forget_thread(&self, thread: &str) {
        self.started.lock().expect("hooks lock").remove(thread);
    }
}

impl Inner {
    /// The hooks that apply to `agent` now: bundled and installed extensions'
    /// command and code hooks in install order, then the project's approved
    /// files. Context agents run none.
    pub(super) fn hooks_for(&self, agent: &Agent) -> Hooks {
        let Some(engine) = self.hooks.engine.get().and_then(Weak::upgrade) else {
            return Hooks::default();
        };
        if agent.info.kind == AgentKind::Context {
            return Hooks::default();
        }
        let project = &agent.info.project_id;
        let registry = self.extensions();
        let mut specs: Vec<HookSpec> = registry.effective(Some(project)).hooks().to_vec();
        specs.extend(self.code_hook_specs(&registry, project));
        // Stable, so each extension's command hooks stay before its code hooks.
        let order = |spec: &HookSpec| {
            registry
                .extensions()
                .iter()
                .position(|e| Some(e.id.as_str()) == spec.origin.extension_id())
        };
        specs.sort_by_key(|spec| order(spec).unwrap_or(usize::MAX));
        if let Ok(project) = self.project(project) {
            specs.extend(self.approved_project_hooks(&project));
        }
        Hooks::new(specs, Arc::new(EngineHost(engine)))
    }

    /// The project's hook files the user approved, in file order.
    fn approved_project_hooks(&self, project: &Project) -> Vec<HookSpec> {
        let decisions = self.store.rules(&project.id).project_hooks;
        project_file::read(Path::new(&project.path))
            .into_iter()
            .filter(|file| file.approval(&decisions) == Approval::Approved)
            .flat_map(|file| file.specs)
            .collect()
    }

    /// Hook files in the project that wait for the user's approval.
    fn pending_project_hooks(&self, project: &Project) -> Vec<String> {
        let decisions = self.store.rules(&project.id).project_hooks;
        project_file::read(Path::new(&project.path))
            .into_iter()
            .filter(|file| file.approval(&decisions) == Approval::Pending)
            .map(|file| file.file)
            .collect()
    }

    /// Run `Notification` hooks in the background: they never hold the agent up.
    pub(super) fn notify_hooks(&self, agent: &Agent, kind: NotificationKind, message: &str) {
        let hooks = self.hooks_for(agent);
        if !hooks.has(HookEvent::Notification) {
            return;
        }
        let (ctx, message) = (context(agent), message.to_owned());
        tokio::spawn(async move { hooks.notification(&ctx, kind, &message).await });
    }

    /// Before a thread's turn: `SessionStart` the first time this thread runs
    /// since Muon started, then `UserPromptSubmit`. Returns the message to
    /// send (maybe rewritten) and the context hooks added, or why a hook
    /// blocked it.
    pub(super) async fn before_turn(
        &self,
        agent: &Agent,
        message: UserMessage,
    ) -> Result<(UserMessage, Vec<String>), String> {
        let hooks = self.hooks_for(agent);
        let mut notes = Vec::new();
        let first_run = self
            .hooks
            .started
            .lock()
            .expect("hooks lock")
            .insert(agent.info.id.clone());
        if first_run {
            if let Ok(project) = self.project(&agent.info.project_id) {
                let pending = self.pending_project_hooks(&project);
                if !pending.is_empty() {
                    let message = format!(
                        "This project's {} has hooks waiting for your approval. They run once you approve them.",
                        pending.join(" and ")
                    );
                    agent.emit(&self.emitter, AgentEvent::ApprovalsPending { message });
                }
            }
            let source = if agent.conversation.lock().await.messages.is_empty() {
                SessionSource::Startup
            } else {
                SessionSource::Resume
            };
            let verdict = hooks.session_start(&context(agent), source).await;
            notes.extend(context_notes(HookEvent::SessionStart, &verdict));
        }
        let (message, more) = submit_prompt(&hooks, agent, message).await?;
        notes.extend(more);
        Ok((message, notes))
    }

    /// `UserPromptSubmit` for a message sent while the agent works.
    pub(super) async fn before_steering(
        &self,
        agent: &Agent,
        message: UserMessage,
    ) -> Result<(UserMessage, Vec<String>), String> {
        submit_prompt(&self.hooks_for(agent), agent, message).await
    }

    /// Record whether extension `id`'s guard running `command` ran or
    /// couldn't (with why), and tell the UI when that changes its notice.
    pub(super) fn set_guard(&self, id: &str, command: &str, ran: Result<(), &str>) {
        let off = ran.err().map(|why| self.guard_off(command, why));
        let changed = {
            let mut guards = self.hooks.guards_off.lock().expect("hooks lock");
            match off {
                Some(off) => guards.insert(id.to_owned(), off.clone()) != Some(off),
                None => guards.remove(id).is_some(),
            }
        };
        if changed {
            let generation = self.extensions().generation();
            self.emitter
                .engine_event(EngineEvent::ExtensionsChanged { generation });
        }
    }

    /// `runtime` is set up now: a guard that was off for want of it gets
    /// another chance, and its notice goes until it fails again.
    pub(super) fn guard_runtime_ready(&self, id: &str, runtime: &str) {
        let waiting = self
            .hooks
            .guards_off
            .lock()
            .expect("hooks lock")
            .get(id)
            .is_some_and(|off| off.runtime.as_deref() == Some(runtime));
        if waiting {
            self.set_guard(id, "", Ok(()));
        }
    }

    /// The code hooks of extensions active in `project`, unordered.
    fn code_hook_specs(
        &self,
        registry: &crate::extensions::Registry,
        project: &crate::protocol::ProjectId,
    ) -> Vec<HookSpec> {
        let overrides = registry.overrides(Some(project));
        let registrations = self.hooks.registrations.lock().expect("hooks lock");
        registrations
            .iter()
            .filter(|(id, _)| {
                registry
                    .extension(id)
                    .is_some_and(|ext| registry.is_active(ext, &overrides))
            })
            .flat_map(|(id, list)| {
                list.iter().map(|registration| HookSpec {
                    event: registration.event,
                    matcher: registration.matcher.clone(),
                    origin: HookOrigin::Extension(id.clone()),
                    action: crate::hooks::HookAction::Code {
                        registration_id: registration.id.clone(),
                    },
                    extension_dir: None,
                    env: Vec::new(),
                    timeout: crate::hooks::DEFAULT_TIMEOUT,
                    fail_closed: None,
                    persistent: false,
                    scripts: Default::default(),
                })
            })
            .collect()
    }
}

async fn submit_prompt(
    hooks: &Hooks,
    agent: &Agent,
    mut message: UserMessage,
) -> Result<(UserMessage, Vec<String>), String> {
    if !hooks.has(HookEvent::UserPromptSubmit) {
        return Ok((message, Vec::new()));
    }
    let attachments = message.attached.attachments.clone();
    let verdict = hooks
        .prompt_submit(&context(agent), &message.text, &attachments)
        .await;
    if verdict.stops() {
        return Err(verdict
            .reason
            .unwrap_or_else(|| "A hook blocked this message.".into()));
    }
    if let Some(prompt) = &verdict.updated_prompt {
        message.text = prompt.clone();
    }
    Ok((
        message,
        context_notes(HookEvent::UserPromptSubmit, &verdict),
    ))
}

/// Who a hook runs for.
pub(super) fn context(agent: &Agent) -> HookContext {
    HookContext {
        thread: agent.info.root_id.clone(),
        agent: agent.info.id.clone(),
        project: agent.info.project_id.clone(),
        cwd: agent.cwd(),
        cancel: agent.turn_token(),
    }
}

/// What hooks added for the agent, as notes it reads with the message.
fn context_notes(event: HookEvent, verdict: &HookVerdict) -> Vec<String> {
    verdict
        .additional_context
        .iter()
        .map(|text| format!("[Muon] From a {event:?} hook:\n{text}"))
        .collect()
}

/// Who decided, for messages to the agent: " (muon.guardrails)" or "".
fn by(verdict: &HookVerdict) -> String {
    match &verdict.decided_by {
        Some(id) => format!(" ({id})"),
        None => " (project)".into(),
    }
}

/// The result an agent gets for a call a `PreToolUse` hook denied.
pub(super) fn denied_by_hook(verdict: &HookVerdict) -> ToolOutput {
    let reason = verdict.reason.as_deref().unwrap_or("no reason given");
    ToolOutput::error(format!(
        "A PreToolUse hook{} blocked this call: {reason}",
        by(verdict)
    ))
}

/// The result an agent gets for a call a `PermissionRequest` hook denied.
pub(super) fn permission_denied_by_hook(verdict: &HookVerdict) -> String {
    let reason = verdict.reason.as_deref().unwrap_or("no reason given");
    format!(
        "A PermissionRequest hook{} denied this action: {reason}",
        by(verdict)
    )
}

/// `PostToolUse`: what hooks said about a finished call joins its result,
/// after the output the transcript shows.
pub(super) async fn after_tool(
    hooks: &Hooks,
    agent: &Agent,
    tool: &str,
    input: &serde_json::Value,
    output: &mut ToolOutput,
) {
    if !hooks.has(HookEvent::PostToolUse) {
        return;
    }
    let response = HookToolResponse {
        is_error: !output.ok,
        summary: output.summary.clone(),
        output: truncate_middle(&output.content, MAX_HOOK_TOOL_OUTPUT),
    };
    let verdict = hooks
        .post_tool(&context(agent), tool, input, &response)
        .await;
    let mut notes = context_notes(HookEvent::PostToolUse, &verdict);
    if verdict.stops() {
        let reason = verdict.reason.as_deref().unwrap_or("no reason given");
        notes.push(format!(
            "[Muon] A PostToolUse hook{} flagged this result: {reason}",
            by(&verdict)
        ));
    }
    for note in notes {
        output.content.push_str("\n\n");
        output.content.push_str(&note);
    }
}

/// Stop hooks for one agent run.
#[derive(Default)]
pub(super) struct StopGate {
    blocks: u32,
}

impl StopGate {
    /// The agent is about to end its turn: run `Stop` (`SubagentStop`)
    /// hooks. A block leaves the reason as a note and returns true, so the
    /// loop gives it another step; after [`MAX_STOP_BLOCKS`] the run ends.
    pub(super) async fn keeps_working(
        &mut self,
        inner: &Inner,
        agent: &Agent,
        hooks: &Hooks,
    ) -> bool {
        if !hooks.has(HookEvent::Stop) && !hooks.has(HookEvent::SubagentStop) {
            return false;
        }
        if self.blocks >= MAX_STOP_BLOCKS {
            let message = format!(
                "Stop hooks kept this agent working {MAX_STOP_BLOCKS} times; the turn ends here."
            );
            agent.emit(&inner.emitter, AgentEvent::Notice { message });
            return false;
        }
        let last_reply = agent.conversation.lock().await.last_reply();
        let verdict = hooks
            .stop(&context(agent), &last_reply, self.blocks > 0)
            .await;
        if !verdict.stops() {
            return false;
        }
        self.blocks += 1;
        let reason = verdict.reason.as_deref().unwrap_or("no reason given");
        let note = format!(
            "[Muon] A stop hook{} kept you working: {reason}",
            by(&verdict)
        );
        inner.leave_note(&agent.info.id, note);
        true
    }
}

/// Serves hooks for the engine.
struct EngineHost(Arc<Inner>);

#[async_trait]
impl HookHost for EngineHost {
    fn report(&self, ctx: &HookContext, event: AgentEvent) {
        self.0.emitter.emit(&ctx.thread, &ctx.agent, event);
    }

    async fn call_code(
        &self,
        extension_id: &str,
        registration_id: &str,
        input: &HookInput,
        timeout: Duration,
    ) -> Result<HookOutput, String> {
        self.0
            .call_code_hook(extension_id, registration_id, input, timeout)
            .await
    }

    fn problem(&self, origin: &HookOrigin, message: &str, missing_program: bool) {
        let Some(id) = origin.extension_id() else {
            return;
        };
        let first = self
            .0
            .hooks
            .reported
            .lock()
            .expect("hooks lock")
            .insert((id.to_owned(), message.to_owned()));
        if first {
            let message = if missing_program {
                format!("a hook's program isn't installed or isn't on PATH ({message})")
            } else {
                message.to_owned()
            };
            self.0.record_extension_problem(id, "hooks", &message);
        }
    }

    async fn command_env(
        &self,
        origin: &HookOrigin,
        command: &str,
    ) -> Result<Vec<(String, std::ffi::OsString)>, String> {
        self.0.runtime_env_for(command, origin.extension_id()).await
    }

    fn guard(&self, origin: &HookOrigin, command: &str, ran: Result<(), &str>) {
        if let Some(id) = origin.extension_id() {
            self.0.set_guard(id, command, ran);
        }
    }
}

impl Engine {
    /// The project's own hook files and whether each may run.
    pub fn project_hooks(&self, project_id: &str) -> Result<Vec<ProjectHookFileStatus>> {
        let project = self.inner.project(project_id)?;
        let decisions = self.inner.store.rules(&project.id).project_hooks;
        Ok(project_file::read(Path::new(&project.path))
            .into_iter()
            .map(|file| ProjectHookFileStatus {
                hooks: file.contributions(),
                state: match file.approval(&decisions) {
                    Approval::Pending => ProjectHooksState::NeedsApproval,
                    Approval::Approved => ProjectHooksState::Approved,
                    Approval::Denied => ProjectHooksState::Denied,
                },
                file: file.file,
            })
            .collect())
    }

    /// Approve or deny the hooks in one of the project's hook files, as
    /// they're written now. Applies from each agent's next step.
    pub fn set_project_hooks_approval(
        &self,
        project_id: &str,
        file: &str,
        approved: bool,
    ) -> Result<()> {
        let project = self.inner.project(project_id)?;
        let found: ProjectHookFile = project_file::read(Path::new(&project.path))
            .into_iter()
            .find(|f| f.file == file)
            .ok_or_else(|| anyhow!("This project has no hooks in {file}"))?;
        self.inner.store.update_rules(&project.id, |rules| {
            project_file::decide(&mut rules.project_hooks, &found, approved);
            true
        })?;
        Ok(())
    }
}
