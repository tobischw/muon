//! Lifecycle hooks (docs/extensions-design.md §19), compatible with Claude
//! Code's: command hooks from manifests and approved project files, and code
//! hooks registered by extension `main` pages.
//!
//! `runner.rs` calls one function per event and acts on the merged
//! [`HookVerdict`]. Hooks run one at a time in a fixed order (built-in, then
//! extensions by install order, then project); the first `deny` or `block`
//! wins and stops the rest, and input and prompt rewrites chain. Every run
//! is reported as `AgentEvent::HookRan`. A hook that fails doesn't block,
//! except a guard's: see [`FailClosed`].

mod command;
mod output;
pub mod project_file;
pub mod scripts;
mod served;
#[cfg(test)]
mod tests;

use std::collections::{BTreeMap, HashMap};
use std::ffi::OsString;
use std::path::PathBuf;
use std::sync::{Arc, LazyLock, Mutex};
use std::time::{Duration, Instant};

use async_trait::async_trait;
use regex::Regex;
use serde_json::Value;
use tokio_util::sync::CancellationToken;

use self::command::Exit;
use crate::protocol::{
    AgentEvent, AgentId, Attachment, HookDecision, HookEvent, HookEventInput, HookInput,
    HookOutput, HookToolResponse, NotificationKind, PermissionRequest, ProjectId, SessionSource,
};

/// Per hook, unless it sets `timeout`.
pub const DEFAULT_TIMEOUT: Duration = Duration::from_secs(60);
pub const MAX_TIMEOUT: Duration = Duration::from_secs(600);

/// Exit code with which a command hook blocks, with stderr as the reason.
pub const BLOCK_EXIT_CODE: i32 = 2;

/// One hook to run.
#[derive(Debug, Clone, PartialEq)]
pub struct HookSpec {
    pub event: HookEvent,
    /// Claude Code's matcher: tool names separated by `|`, or a regex
    /// (`mcp__.*`). `None` matches every call.
    pub matcher: Option<String>,
    pub origin: HookOrigin,
    pub action: HookAction,
    /// The extension's folder, given to command hooks as
    /// `MUON_EXTENSION_DIR` (and Claude Code's `CLAUDE_PLUGIN_ROOT`).
    pub extension_dir: Option<PathBuf>,
    /// More environment for a command hook: the extension's
    /// `MUON_EXTENSION_PATH` and `MUON_SETTING_*` values. Settings reach
    /// hooks only this way, never substituted into the command line.
    pub env: Vec<(String, String)>,
    pub timeout: Duration,
    /// What a `PreToolUse` guard blocks while it can't run.
    pub fail_closed: Option<FailClosed>,
    /// A command hook whose process stays running between calls (manifest
    /// `persistent`; see `served`).
    pub persistent: bool,
    /// A project hook's scripts as approved; a changed copy in the agent's
    /// worktree isn't run.
    pub scripts: scripts::Scripts,
}

/// A guard hook's answer for when it can't run (manifest `failClosed`):
/// deny the tool calls whose input field (the key, e.g. `command` or `path`)
/// matches one of its regexes, and let the rest through unchecked.
///
/// A hook that fails otherwise lets every call through, so one whose program
/// is missing would silently stop guarding anything. Failing closed on every
/// call instead would stop all work until it's fixed, for a check that almost
/// never fires; so a guard names, coarsely, the calls it exists to stop, and
/// only those wait for it. The engine also shows that the guard is off
/// ([`HookHost::guard`]).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FailClosed(pub BTreeMap<String, Vec<String>>);

impl FailClosed {
    /// Whether `input` is a call the guard must not let through unchecked.
    pub fn covers(&self, input: &Value) -> bool {
        self.0.iter().any(|(field, patterns)| {
            input
                .get(field)
                .and_then(Value::as_str)
                .is_some_and(|text| {
                    patterns
                        .iter()
                        .any(|p| compiled(p).is_some_and(|regex| regex.is_match(text)))
                })
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HookOrigin {
    /// The extension id.
    Extension(String),
    /// `.muon/hooks.json` or `.claude/settings.json`, approved once per project.
    ProjectFile,
}

impl HookOrigin {
    pub fn extension_id(&self) -> Option<&str> {
        match self {
            Self::Extension(id) => Some(id),
            Self::ProjectFile => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HookAction {
    /// Runs in the agent's worktree with the input as JSON on stdin.
    Command { command: String },
    /// Runs in the extension's `main` page (`EngineEvent::ExtensionHookCall`).
    Code { registration_id: String },
}

/// Who the event is about.
#[derive(Debug, Clone)]
pub struct HookContext {
    pub thread: AgentId,
    pub agent: AgentId,
    pub project: ProjectId,
    pub cwd: PathBuf,
    /// The agent's turn: stopping it stops the hook that's running and
    /// skips the rest.
    pub cancel: CancellationToken,
}

/// Every hook's output for one event, merged. The default is "proceed".
#[derive(Debug, Clone, Default, PartialEq)]
pub struct HookVerdict {
    /// Already spelled for the event (see `output::for_event`).
    pub decision: Option<HookDecision>,
    pub reason: Option<String>,
    /// Who decided: the extension id, or `None` for a project hook.
    pub decided_by: Option<String>,
    /// For the agent, in hook order.
    pub additional_context: Vec<String>,
    /// `PreToolUse` and `PermissionRequest`: the input after every rewrite.
    pub updated_input: Option<Value>,
    /// `UserPromptSubmit`: the message after every rewrite.
    pub updated_prompt: Option<String>,
}

impl HookVerdict {
    /// A `deny` or `block`.
    pub fn stops(&self) -> bool {
        matches!(
            self.decision,
            Some(HookDecision::Deny | HookDecision::Block)
        )
    }

    /// Fold in one hook's output; returns whether it rewrote the input or
    /// prompt. `deny` and `block` beat `ask`, which beats `allow`.
    fn absorb(&mut self, output: HookOutput, origin: &HookOrigin) -> bool {
        if let Some(context) = output.additional_context.filter(|c| !c.trim().is_empty()) {
            self.additional_context.push(context);
        }
        let mut rewrote = false;
        if let Some(input) = output.updated_input
            && self.updated_input.as_ref() != Some(&input)
        {
            self.updated_input = Some(input);
            rewrote = true;
        }
        if let Some(prompt) = output.updated_prompt
            && self.updated_prompt.as_ref() != Some(&prompt)
        {
            self.updated_prompt = Some(prompt);
            rewrote = true;
        }
        let rank = |d: Option<HookDecision>| match d {
            None => 0,
            Some(HookDecision::Allow) => 1,
            Some(HookDecision::Ask) => 2,
            Some(HookDecision::Deny | HookDecision::Block) => 3,
        };
        if rank(output.decision) > rank(self.decision) {
            self.decision = output.decision;
            self.reason = output.reason;
            self.decided_by = origin.extension_id().map(str::to_owned);
        }
        rewrote
    }
}

/// What the engine does for hooks: report runs, run code hooks in their
/// extension's page, and record problems.
#[async_trait]
pub trait HookHost: Send + Sync {
    /// `AgentEvent::HookRan`, for the agent in `ctx`.
    fn report(&self, ctx: &HookContext, event: AgentEvent);

    /// Run a code hook and wait for its output, at most `timeout`. An error
    /// (the page isn't loaded, the handler threw) counts as "proceed".
    async fn call_code(
        &self,
        extension_id: &str,
        registration_id: &str,
        input: &HookInput,
        timeout: Duration,
    ) -> Result<HookOutput, String>;

    /// A hook couldn't run, e.g. its program isn't installed.
    fn problem(&self, origin: &HookOrigin, message: &str, missing_program: bool);

    /// A guard (a hook with [`FailClosed`]) running `command` ran (`Ok`) or
    /// couldn't (`Err` with why), so the user can be told the guard is off
    /// until it runs again.
    fn guard(&self, _origin: &HookOrigin, _command: &str, _ran: Result<(), &str>) {}

    /// More environment for a command hook, e.g. PATH to Muon's own uv when
    /// the command runs `uvx` and the user has none. An error (the runtime
    /// couldn't be set up) means the hook fails without running.
    async fn command_env(
        &self,
        _origin: &HookOrigin,
        _command: &str,
    ) -> Result<Vec<(String, OsString)>, String> {
        Ok(Vec::new())
    }
}

/// For [`Hooks::default`]: no code hooks, nothing reported.
struct NoHost;

#[async_trait]
impl HookHost for NoHost {
    fn report(&self, _: &HookContext, _: AgentEvent) {}
    async fn call_code(
        &self,
        _: &str,
        _: &str,
        _: &HookInput,
        _: Duration,
    ) -> Result<HookOutput, String> {
        Err("no extension host".into())
    }
    fn problem(&self, _: &HookOrigin, _: &str, _: bool) {}
}

/// The hooks that apply to one agent at one step, in the order they run.
#[derive(Clone)]
pub struct Hooks {
    specs: Vec<HookSpec>,
    host: Arc<dyn HookHost>,
}

impl Default for Hooks {
    fn default() -> Self {
        Self::new(Vec::new(), Arc::new(NoHost))
    }
}

impl std::fmt::Debug for Hooks {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Hooks").field("specs", &self.specs).finish()
    }
}

/// How one hook ended.
enum Outcome {
    Output(HookOutput),
    /// Exit code 2, with stderr.
    Blocked(String),
    Failed {
        message: String,
        missing_program: bool,
    },
}

impl Hooks {
    /// `specs` must already be in run order.
    pub fn new(specs: Vec<HookSpec>, host: Arc<dyn HookHost>) -> Self {
        Self { specs, host }
    }

    /// A thread starts or resumes: may add context.
    pub async fn session_start(&self, ctx: &HookContext, source: SessionSource) -> HookVerdict {
        let subject = match source {
            SessionSource::Startup => "startup",
            SessionSource::Resume => "resume",
        };
        self.run(ctx, HookEvent::SessionStart, Some(subject), |_| {
            HookEventInput::SessionStart { source }
        })
        .await
    }

    /// Before a user message reaches the agent: may block it, rewrite it or add context.
    pub async fn prompt_submit(
        &self,
        ctx: &HookContext,
        prompt: &str,
        attachments: &[Attachment],
    ) -> HookVerdict {
        self.run(ctx, HookEvent::UserPromptSubmit, None, |verdict| {
            HookEventInput::UserPromptSubmit {
                prompt: verdict
                    .updated_prompt
                    .as_deref()
                    .unwrap_or(prompt)
                    .to_owned(),
                attachments: attachments.to_vec(),
            }
        })
        .await
    }

    /// Before a tool runs: may allow (skipping the permission check), deny,
    /// force a prompt, or rewrite the input.
    pub async fn pre_tool(&self, ctx: &HookContext, tool: &str, input: &Value) -> HookVerdict {
        self.run(ctx, HookEvent::PreToolUse, Some(tool), |verdict| {
            HookEventInput::PreToolUse {
                tool_name: tool.to_owned(),
                tool_input: verdict.updated_input.as_ref().unwrap_or(input).clone(),
            }
        })
        .await
    }

    /// Before Muon asks the user: `allow` or `deny` answers for them.
    pub async fn permission_request(
        &self,
        ctx: &HookContext,
        request: &PermissionRequest,
        input: &Value,
    ) -> HookVerdict {
        self.run(
            ctx,
            HookEvent::PermissionRequest,
            Some(&request.tool),
            |verdict| HookEventInput::PermissionRequest {
                tool_name: request.tool.clone(),
                tool_input: verdict.updated_input.as_ref().unwrap_or(input).clone(),
                title: request.title.clone(),
                detail: request.detail.clone(),
            },
        )
        .await
    }

    /// After a tool finishes: may add context or block (the agent sees the
    /// reason as feedback).
    pub async fn post_tool(
        &self,
        ctx: &HookContext,
        tool: &str,
        input: &Value,
        response: &HookToolResponse,
    ) -> HookVerdict {
        self.run(ctx, HookEvent::PostToolUse, Some(tool), |_| {
            HookEventInput::PostToolUse {
                tool_name: tool.to_owned(),
                tool_input: input.clone(),
                tool_response: response.clone(),
            }
        })
        .await
    }

    /// Before an agent ends its turn (`SubagentStop` for subagents): `block`
    /// keeps it working with the reason as a note.
    pub async fn stop(
        &self,
        ctx: &HookContext,
        last_reply: &str,
        stop_hook_active: bool,
    ) -> HookVerdict {
        let last_reply = last_reply.to_owned();
        if ctx.agent == ctx.thread {
            self.run(ctx, HookEvent::Stop, None, |_| HookEventInput::Stop {
                stop_hook_active,
                last_reply: last_reply.clone(),
            })
            .await
        } else {
            self.run(ctx, HookEvent::SubagentStop, None, |_| {
                HookEventInput::SubagentStop {
                    stop_hook_active,
                    last_reply: last_reply.clone(),
                }
            })
            .await
        }
    }

    /// The agent waits on the user, finished, or reported a problem. Output is ignored.
    pub async fn notification(&self, ctx: &HookContext, kind: NotificationKind, message: &str) {
        let subject = match kind {
            NotificationKind::Waiting => "waiting",
            NotificationKind::Finished => "finished",
            NotificationKind::Problem => "problem",
        };
        self.run(ctx, HookEvent::Notification, Some(subject), |_| {
            HookEventInput::Notification {
                kind,
                message: message.to_owned(),
            }
        })
        .await;
    }

    /// Whether any hook would run for `event`, so callers can skip work.
    pub fn has(&self, event: HookEvent) -> bool {
        self.specs.iter().any(|s| s.event == event)
    }

    /// Run the hooks for `event` that match `subject` (a tool name, or the
    /// session source), building each one's input from what earlier hooks
    /// decided so rewrites chain.
    async fn run(
        &self,
        ctx: &HookContext,
        event: HookEvent,
        subject: Option<&str>,
        input_for: impl Fn(&HookVerdict) -> HookEventInput + Send,
    ) -> HookVerdict {
        let mut verdict = HookVerdict::default();
        for spec in &self.specs {
            if spec.event != event || !matches(spec.matcher.as_deref(), subject) {
                continue;
            }
            let input = HookInput {
                session_id: ctx.thread.clone(),
                agent_id: ctx.agent.clone(),
                project_id: ctx.project.clone(),
                cwd: ctx.cwd.to_string_lossy().into_owned(),
                event: input_for(&verdict),
            };
            let started = Instant::now();
            let outcome = self.run_one(spec, ctx, &input).await;
            let ms = started.elapsed().as_millis() as u64;
            if ctx.cancel.is_cancelled() {
                break;
            }

            if !matches!(outcome, Outcome::Failed { .. }) {
                self.report_guard(spec, Ok(()));
            }
            let (ok, mut output) = match outcome {
                Outcome::Output(output) => (true, output),
                Outcome::Blocked(stderr) => (
                    true,
                    HookOutput {
                        decision: Some(HookDecision::Block),
                        reason: Some(match stderr.trim() {
                            "" => "A hook blocked this.".to_owned(),
                            why => why.to_owned(),
                        }),
                        ..HookOutput::default()
                    },
                ),
                Outcome::Failed {
                    message,
                    missing_program,
                } => {
                    tracing::warn!("{event:?} hook from {:?} failed: {message}", spec.origin);
                    self.report_guard(spec, Err(&message));
                    self.host.problem(&spec.origin, &message, missing_program);
                    (false, failed_output(spec, &input, message))
                }
            };
            output.decision = output::for_event(event, output.decision);
            let decision = output.decision;
            let reason = output.reason.clone();
            let added_context = output
                .additional_context
                .as_deref()
                .is_some_and(|c| !c.trim().is_empty());
            let rewrote = verdict.absorb(output, &spec.origin);
            self.host.report(
                ctx,
                AgentEvent::HookRan {
                    extension_id: spec.origin.extension_id().map(str::to_owned),
                    event,
                    ok,
                    decision,
                    reason,
                    rewrote,
                    added_context,
                    ms,
                },
            );
            if verdict.stops() {
                break;
            }
        }
        verdict
    }

    /// Tell the host whether a guard ran.
    fn report_guard(&self, spec: &HookSpec, ran: Result<(), &str>) {
        if let (Some(_), HookAction::Command { command }) = (&spec.fail_closed, &spec.action) {
            self.host.guard(&spec.origin, command, ran);
        }
    }

    async fn run_one(&self, spec: &HookSpec, ctx: &HookContext, input: &HookInput) -> Outcome {
        match &spec.action {
            HookAction::Command { command } => {
                if let Some(script) = scripts::changed(&ctx.cwd, &spec.scripts) {
                    return Outcome::Failed {
                        message: format!(
                            "{script} changed since you approved this project's hooks, so it didn't run"
                        ),
                        missing_program: false,
                    };
                }
                let json = serde_json::to_string(input).expect("hook input serializes");
                let runtimes = match self.host.command_env(&spec.origin, command).await {
                    Ok(env) => env,
                    Err(message) => {
                        return Outcome::Failed {
                            message,
                            missing_program: false,
                        };
                    }
                };
                let mut env: Vec<(&str, OsString)> = command_env(ctx, spec);
                env.extend(spec.env.iter().map(|(k, v)| (k.as_str(), v.into())));
                env.extend(runtimes.iter().map(|(k, v)| (k.as_str(), v.clone())));
                let (cwd, timeout, cancel) = (&ctx.cwd, spec.timeout, &ctx.cancel);
                let exit = match spec.persistent {
                    true => served::run(command, cwd, &env, &json, timeout, cancel).await,
                    false => command::run(command, cwd, &env, &json, timeout, cancel).await,
                };
                match exit {
                    Exit::Proceed { stdout } => match output::parse(spec.event, &stdout) {
                        Ok(output) => Outcome::Output(output),
                        Err(message) => Outcome::Failed {
                            message,
                            missing_program: false,
                        },
                    },
                    Exit::Block { stderr } => Outcome::Blocked(stderr),
                    Exit::Failed {
                        message,
                        missing_program,
                    } => Outcome::Failed {
                        message,
                        missing_program,
                    },
                }
            }
            HookAction::Code { registration_id } => {
                let Some(extension) = spec.origin.extension_id() else {
                    return Outcome::Failed {
                        message: "code hooks come from extensions".into(),
                        missing_program: false,
                    };
                };
                let call = self
                    .host
                    .call_code(extension, registration_id, input, spec.timeout);
                let answer = tokio::select! {
                    answer = call => answer,
                    _ = ctx.cancel.cancelled() => Err("stopped".into()),
                };
                match answer {
                    Ok(output) => Outcome::Output(output),
                    Err(message) => Outcome::Failed {
                        message,
                        missing_program: false,
                    },
                }
            }
        }
    }
}

/// A failed hook's output: nothing, so the call proceeds, unless it's a
/// guard and the call is one it fails closed on.
fn failed_output(spec: &HookSpec, input: &HookInput, message: String) -> HookOutput {
    let guarded = match (&spec.fail_closed, &input.event) {
        (Some(fail_closed), HookEventInput::PreToolUse { tool_input, .. }) => {
            fail_closed.covers(tool_input)
        }
        _ => false,
    };
    if !guarded {
        return HookOutput {
            reason: Some(message),
            ..HookOutput::default()
        };
    }
    HookOutput {
        decision: Some(HookDecision::Deny),
        reason: Some(format!(
            "it couldn't run ({message}) and this is a call it checks. Tell the user; they \
             can fix it from the notice at the top of Muon or run the command themselves."
        )),
        ..HookOutput::default()
    }
}

/// What a command hook gets on top of Muon's environment. The project
/// directory is the agent's worktree, where its files are. PATH keeps only
/// absolute folders, so the worktree can't supply the hook's programs.
fn command_env(ctx: &HookContext, spec: &HookSpec) -> Vec<(&'static str, OsString)> {
    let dir = ctx.cwd.clone().into_os_string();
    let mut env = vec![
        ("PATH", crate::child_env::absolute_path()),
        ("MUON_PROJECT_DIR", dir.clone()),
        ("CLAUDE_PROJECT_DIR", dir),
    ];
    if let Some(extension) = &spec.extension_dir {
        let extension = extension.clone().into_os_string();
        env.push(("MUON_EXTENSION_DIR", extension.clone()));
        env.push(("CLAUDE_PLUGIN_ROOT", extension));
    }
    env
}

/// Claude Code's matcher rules: no matcher, an empty one or `*` match
/// everything; a plain name or `a|b` list matches those names exactly;
/// anything else is a regex searched in the name. Events without a subject
/// ignore matchers.
pub fn matches(matcher: Option<&str>, subject: Option<&str>) -> bool {
    let Some(matcher) = matcher
        .map(str::trim)
        .filter(|m| !m.is_empty() && *m != "*")
    else {
        return true;
    };
    let Some(subject) = subject else {
        return true;
    };
    let plain = matcher
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '|');
    if plain {
        return matcher.split('|').any(|name| name == subject);
    }
    compiled(matcher).is_some_and(|regex| regex.is_match(subject))
}

/// A Claude Code matcher (`Edit|Write`, `Bash`, `*`) over Muon's tool names.
pub fn claude_matcher(matcher: &str) -> Option<String> {
    let matcher = matcher.trim();
    if matcher.is_empty() || matcher == "*" {
        return None;
    }
    let mut names: Vec<&str> = Vec::new();
    for name in matcher.split('|') {
        let mapped = match name.trim() {
            "Bash" => "bash",
            "Read" => "read_file",
            "Write" => "write_file",
            "Edit" | "MultiEdit" => "edit_file",
            "Glob" => "glob",
            "Grep" => "grep",
            other => other,
        };
        if !names.contains(&mapped) {
            names.push(mapped);
        }
    }
    Some(names.join("|"))
}

/// Matchers and [`FailClosed`] patterns seen so far, compiled once: hooks
/// are matched on every tool call. `None` for one that isn't a valid regex
/// (warned about once).
static MATCHERS: LazyLock<Mutex<HashMap<String, Option<Regex>>>> = LazyLock::new(Mutex::default);
/// They come from manifests and approved project files, so few exist;
/// past this many the cache starts over rather than grow.
const MAX_CACHED_MATCHERS: usize = 512;

fn compiled(matcher: &str) -> Option<Regex> {
    let mut cache = MATCHERS.lock().expect("matcher cache lock");
    if let Some(regex) = cache.get(matcher) {
        return regex.clone();
    }
    let regex = Regex::new(matcher)
        .inspect_err(|e| tracing::warn!("hook matcher /{matcher}/ isn't a valid regex: {e}"))
        .ok();
    if cache.len() >= MAX_CACHED_MATCHERS {
        cache.clear();
    }
    cache.insert(matcher.to_owned(), regex.clone());
    regex
}
