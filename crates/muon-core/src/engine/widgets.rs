//! The `show_widget` tool: agents show small interactive UIs in their thread
//! (launch bars, settings forms, progress and summary cards), from the fixed
//! vocabulary in `protocol::WidgetNode`.
//!
//! Re-sending a widget's id replaces it (version + 1). With `wait: true` the
//! agent blocks until the user submits, like `ask_user`; a widget submitted
//! while nobody waits reaches its agent as a note at its next step. A button's
//! `run` command runs only if it really is one of that widget's buttons, and
//! only when the permission policy allows it without asking.
//!
//! Widgets go away with `WidgetDismissed`: the agent removes its own
//! (`remove: true`), or the user dismisses a pinned one, which its agent hears
//! about at its next step so it doesn't pin it again.

mod schema;
mod validate;

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use anyhow::{Context, Result, anyhow, bail};
use serde_json::{Map, Value};
use tokio_util::sync::CancellationToken;

pub(crate) use self::schema::{TOOL_NAME, definition};
use self::validate::Call;
use super::agent::Agent;
use super::emitter::Emitter;
use super::runner::{PendingCall, finish_call};
use super::{Engine, Inner};
use crate::pending::Pending;
use crate::permissions::{self, Subject, Verdict};
use crate::preferences::keys;
use crate::protocol::{
    AgentEvent, AgentId, AgentKind, AgentStatus, NotificationKind, ProcessStatus, ToolCall, Widget,
};
use crate::tools::{Access, ToolOutput};

/// Submitted input values, by input id.
type Values = Map<String, Value>;

/// The longest `WidgetCommandRan` summary.
const MAX_SUMMARY_CHARS: usize = 200;

/// Every widget shown in this session or found in the event history, by
/// (thread, widget id), and the agents waiting on one.
pub(crate) struct Widgets {
    waiting: Pending<Values>,
    /// Filled from the event history on first use, so widgets shown before a
    /// restart (a pinned launch bar) keep working.
    shown: Mutex<Option<HashMap<(AgentId, String), Shown>>>,
}

struct Shown {
    widget: Widget,
    /// The agent that showed it; only it may update it.
    owner: AgentId,
    /// The pending request while its agent waits for a submit.
    request: Option<String>,
}

impl Default for Widgets {
    fn default() -> Self {
        Self {
            waiting: Pending::new("widget"),
            shown: Mutex::new(None),
        }
    }
}

impl Widgets {
    /// Forget the widgets of a deleted thread.
    pub(crate) fn forget_thread(&self, thread: &str) {
        if let Some(shown) = self.shown.lock().expect("widgets lock").as_mut() {
            shown.retain(|(owner_thread, _), _| owner_thread != thread);
        }
    }

    fn with<R>(
        &self,
        emitter: &Emitter,
        f: impl FnOnce(&mut HashMap<(AgentId, String), Shown>) -> R,
    ) -> R {
        let mut shown = self.shown.lock().expect("widgets lock");
        f(shown.get_or_insert_with(|| from_history(emitter)))
    }
}

/// The latest version of every widget in the event history. Nothing waits
/// on them any more.
fn from_history(emitter: &Emitter) -> HashMap<(AgentId, String), Shown> {
    let mut roots: HashMap<AgentId, AgentId> = HashMap::new();
    let mut shown = HashMap::new();
    for envelope in emitter.snapshot() {
        match envelope.event {
            AgentEvent::Spawned { agent } => {
                roots.insert(agent.id, agent.root_id);
            }
            AgentEvent::WidgetShown { mut widget } => {
                let Some(root) = roots.get(&envelope.agent_id) else {
                    continue;
                };
                widget.waiting = false;
                let key = (root.clone(), widget.id.clone());
                let owner = envelope.agent_id;
                shown.insert(
                    key,
                    Shown {
                        widget,
                        owner,
                        request: None,
                    },
                );
            }
            AgentEvent::WidgetDismissed { widget_id } => {
                if let Some(root) = roots.get(&envelope.agent_id) {
                    shown.remove(&(root.clone(), widget_id));
                }
            }
            _ => {}
        }
    }
    shown
}

pub(crate) async fn run(
    inner: &Inner,
    agent: &Agent,
    call: &PendingCall,
    cancel: &CancellationToken,
) -> ToolOutput {
    if agent.info.kind == AgentKind::Context {
        return ToolOutput::error("Widgets aren't available while building project context.");
    }
    let input = match validate::parse(call.input.clone()) {
        Ok(Call::Show(input)) => input,
        Ok(Call::Remove(id)) => return remove(inner, agent, call, &id),
        Err(message) => return ToolOutput::error(message),
    };
    let root = agent.info.root_id.clone();
    let owner = agent.info.id.clone();
    let id = input
        .id
        .clone()
        .unwrap_or_else(|| format!("w_{}", &uuid::Uuid::new_v4().simple().to_string()[..8]));
    let name =
        validate::display_name(input.title.as_deref(), &input.body).unwrap_or_else(|| id.clone());
    let has_inputs = !validate::input_ids(&input.body).is_empty();
    let request = input.wait.then(|| inner.widgets.waiting.register());

    let placed = inner.widgets.with(&inner.emitter, |shown| {
        let key = (root.clone(), id.clone());
        let previous = shown.get(&key);
        if let Some(previous) = previous {
            if previous.owner != owner {
                return Err(format!(
                    "Widget id \"{id}\" belongs to another agent in this thread. Use a different id."
                ));
            }
            if previous.request.is_some() {
                return Err(format!(
                    "Widget \"{id}\" is waiting for the user. Use a different id, or wait for it first."
                ));
            }
        }
        let version = previous.map_or(1, |p| p.widget.version + 1);
        let widget = Widget {
            id: id.clone(),
            title: input.title.clone(),
            pinned: input.pin,
            waiting: input.wait,
            body: input.body,
            version,
        };
        let entry = Shown {
            widget: widget.clone(),
            owner: owner.clone(),
            request: request.as_ref().map(|(request, _)| request.clone()),
        };
        shown.insert(key, entry);
        Ok(widget)
    });
    let widget = match placed {
        Ok(widget) => widget,
        Err(message) => {
            if let Some((request, _)) = &request {
                inner.widgets.waiting.forget(request);
            }
            return ToolOutput::error(message);
        }
    };
    let version = widget.version;

    let tool_call = ToolCall {
        id: call.id.clone(),
        name: TOOL_NAME.into(),
        title: format!("Widget: {name}"),
        detail: None,
        child_agent_id: None,
        description: None,
    };
    agent.emit(&inner.emitter, AgentEvent::ToolStarted { call: tool_call });
    agent.emit(&inner.emitter, AgentEvent::WidgetShown { widget });

    let output = match request {
        None => {
            let mut text = if version == 1 {
                format!("Shown widget {id}.")
            } else {
                format!("Updated widget {id} (version {version}).")
            };
            if input.pin {
                text.push_str(" Pinned to the thread.");
            }
            if has_inputs {
                text.push_str(" When the user submits it, the values reach you as a note.");
            }
            ToolOutput::ok(text, if version == 1 { "shown" } else { "updated" })
        }
        Some((request, answer)) => {
            let activity = format!("Waiting for you: {name}");
            agent.set_status(&inner.emitter, AgentStatus::Waiting, Some(activity.clone()));
            inner.notify_hooks(agent, NotificationKind::Waiting, &activity);
            let values = tokio::select! {
                values = answer => values.ok(),
                _ = cancel.cancelled() => None,
            };
            inner.widgets.waiting.forget(&request);
            let unanswered = inner.widgets.with(&inner.emitter, |shown| {
                let entry = shown.get_mut(&(root.clone(), id.clone()))?;
                entry.request = None;
                entry.widget.waiting = false;
                if values.is_some() {
                    return None;
                }
                // Not submitted: show it as no longer waiting.
                entry.widget.version += 1;
                Some(entry.widget.clone())
            });
            if let Some(widget) = unanswered {
                agent.emit(&inner.emitter, AgentEvent::WidgetShown { widget });
            }
            match values {
                Some(values) => {
                    let event = AgentEvent::WidgetSubmitted {
                        widget_id: id.clone(),
                        values: values.clone(),
                    };
                    agent.emit(&inner.emitter, event);
                    ToolOutput::ok(
                        format!("The user submitted {id}:\n{}", pretty(&values)),
                        "submitted",
                    )
                }
                None if cancel.is_cancelled() => ToolOutput::error("Cancelled."),
                None => ToolOutput::error("The widget was closed before the user submitted it."),
            }
        }
    };
    finish_call(inner, agent, &call.id, &output);
    output
}

/// The agent removes a widget it showed: gone from the pinned bar and the transcript.
fn remove(inner: &Inner, agent: &Agent, call: &PendingCall, id: &str) -> ToolOutput {
    let root = &agent.info.root_id;
    let removed = inner.widgets.with(&inner.emitter, |shown| {
        let entry = owned_widget(shown, root, &agent.info.id, id)?;
        let name = validate::display_name(entry.widget.title.as_deref(), &entry.widget.body)
            .unwrap_or_else(|| id.to_owned());
        take_unless_waiting(shown, root, id)?;
        anyhow::Ok(name)
    });
    let name = match removed {
        Ok(name) => name,
        Err(e) => return ToolOutput::error(format!("{e}.")),
    };
    let tool_call = ToolCall {
        id: call.id.clone(),
        name: TOOL_NAME.into(),
        title: format!("Remove widget: {name}"),
        detail: None,
        child_agent_id: None,
        description: None,
    };
    agent.emit(&inner.emitter, AgentEvent::ToolStarted { call: tool_call });
    let event = AgentEvent::WidgetDismissed {
        widget_id: id.to_owned(),
    };
    agent.emit(&inner.emitter, event);
    let output = ToolOutput::ok(format!("Removed widget {id}."), "removed");
    finish_call(inner, agent, &call.id, &output);
    output
}

/// Forget a widget, unless its agent is blocked waiting for the user to submit it.
fn take_unless_waiting(
    shown: &mut HashMap<(AgentId, String), Shown>,
    root: &str,
    id: &str,
) -> Result<Shown> {
    let key = (root.to_owned(), id.to_owned());
    if shown.get(&key).is_some_and(|entry| entry.request.is_some()) {
        bail!("Widget {id} is waiting for the user to submit it");
    }
    shown
        .remove(&key)
        .ok_or_else(|| anyhow!("There's no widget {id} in this thread"))
}

/// How a note to the agent names a widget: its title and id, or just the id.
fn note_name(title: Option<&str>, id: &str) -> String {
    title.map_or_else(|| id.to_owned(), |t| format!("\"{t}\" ({id})"))
}

fn pretty(values: &Values) -> String {
    serde_json::to_string_pretty(values).unwrap_or_else(|_| "{}".into())
}

/// The thread an agent belongs to, also for subagents that have finished.
fn thread_of(inner: &Inner, agent_id: &str) -> Result<AgentId> {
    match inner.agent(agent_id) {
        Ok(agent) => Ok(agent.info.root_id.clone()),
        Err(e) => inner.emitter.root_of(agent_id).ok_or(e),
    }
}

impl Engine {
    /// The user submitted a widget's inputs. Its agent gets them as the
    /// result of its waiting `show_widget` call, or as a note at its next step.
    pub fn submit_widget(&self, agent_id: &str, widget_id: &str, values: Values) -> Result<()> {
        let inner = &self.inner;
        let root = thread_of(inner, agent_id)?;
        let (request, ids, title) = inner.widgets.with(&inner.emitter, |shown| {
            let entry = owned_widget(shown, &root, agent_id, widget_id)?;
            let ids = validate::input_ids(&entry.widget.body);
            anyhow::Ok((entry.request.clone(), ids, entry.widget.title.clone()))
        })?;
        // Only the widget's own inputs.
        let values: Values = values
            .into_iter()
            .filter(|(key, _)| ids.contains(key))
            .collect();
        if let Some(request) = request
            && inner.widgets.waiting.resolve(&request, values.clone())
        {
            return Ok(());
        }
        let note = format!(
            "[Muon] The user submitted the widget {}:\n{}",
            note_name(title.as_deref(), widget_id),
            pretty(&values)
        );
        inner.leave_note(&agent_id.to_owned(), note);
        let event = AgentEvent::WidgetSubmitted {
            widget_id: widget_id.to_owned(),
            values,
        };
        inner.emitter.emit(&root, &agent_id.to_owned(), event);
        Ok(())
    }

    /// The user dismissed a pinned widget. It goes away for good (`WidgetDismissed`),
    /// and its agent hears about it at its next step so it doesn't pin it again.
    /// Not while its agent waits for it to be submitted: that would leave it blocked.
    pub fn dismiss_widget(&self, agent_id: &str, widget_id: &str) -> Result<()> {
        let inner = &self.inner;
        let root = thread_of(inner, agent_id)?;
        let widget = inner.widgets.with(&inner.emitter, |shown| {
            let entry = owned_widget(shown, &root, agent_id, widget_id)?;
            if !entry.widget.pinned {
                bail!("Only pinned widgets can be dismissed");
            }
            take_unless_waiting(shown, &root, widget_id).map(|entry| entry.widget)
        })?;
        let note = format!(
            "[Muon] The user dismissed the pinned widget {}. Don't show it again unless they ask.",
            note_name(widget.title.as_deref(), widget_id)
        );
        inner.leave_note(&agent_id.to_owned(), note);
        let event = AgentEvent::WidgetDismissed {
            widget_id: widget_id.to_owned(),
        };
        inner.emitter.emit(&root, &agent_id.to_owned(), event);
        Ok(())
    }

    /// Run one of a widget's `run` buttons in its thread's worktree, if the
    /// permission policy allows it without asking. Emits `WidgetCommandRan`
    /// when it starts and again when it ends.
    pub async fn run_widget_command(
        &self,
        agent_id: &str,
        widget_id: &str,
        command: &str,
    ) -> Result<()> {
        let inner = &self.inner;
        let root = thread_of(inner, agent_id)?;
        inner.widgets.with(&inner.emitter, |shown| {
            let entry = owned_widget(shown, &root, agent_id, widget_id)?;
            if !validate::has_run_command(&entry.widget.body, command) {
                bail!("That command isn't one of this widget's buttons.");
            }
            Ok(())
        })?;
        let thread = inner.agent(&root)?;
        // The agent's own mode while it runs; a finished subagent's thread decides otherwise.
        let mode = inner
            .agent(agent_id)
            .unwrap_or_else(|_| thread.clone())
            .options()
            .mode;
        let mut rules = inner.store.rules(&thread.info.project_id);
        rules
            .commands
            .extend(inner.prefs().strings(keys::ALLOWED_COMMANDS));
        let roots = inner.roots(&thread);
        let subject = Subject::Command(command, &roots);
        if let Verdict::Ask { .. } = permissions::evaluate(mode, Access::Execute, subject, &rules) {
            bail!("Needs permission: allow it from the agent or switch to Auto-allow");
        }

        // A background process, so a launched server shows in the processes
        // panel and keeps running; how it ends is reported when it does.
        let mut scope = inner.process_scope(&thread, None);
        scope.owner.agent = agent_id.to_owned();
        let process = scope
            .start(command, true)
            .context("Cannot start the command")?;
        let ran = CommandRan {
            thread: root,
            agent: agent_id.to_owned(),
            widget: widget_id.to_owned(),
            command: command.to_owned(),
        };
        ran.report(inner, true, "started");
        let inner = Arc::downgrade(&self.inner);
        tokio::spawn(async move {
            process.finished().await;
            // Not for a thread deleted meanwhile: its log is gone.
            let Some(inner) = inner.upgrade().filter(|i| i.is_registered(&ran.thread)) else {
                return;
            };
            let (ok, summary) = match process.info().status {
                ProcessStatus::Exited { code } => (code == 0, format!("exit {code}")),
                ProcessStatus::TimedOut => (false, "timed out".into()),
                ProcessStatus::Killed | ProcessStatus::Running => (true, "stopped".into()),
            };
            ran.report(&inner, ok, &summary);
        });
        Ok(())
    }
}

/// A widget button's command, for reporting how it went.
struct CommandRan {
    thread: AgentId,
    agent: AgentId,
    widget: String,
    command: String,
}

impl CommandRan {
    fn report(&self, inner: &Inner, ok: bool, summary: &str) {
        let event = AgentEvent::WidgetCommandRan {
            widget_id: self.widget.clone(),
            command: self.command.clone(),
            ok,
            summary: summary.chars().take(MAX_SUMMARY_CHARS).collect(),
        };
        inner.emitter.emit(&self.thread, &self.agent, event);
    }
}

fn owned_widget<'a>(
    shown: &'a mut HashMap<(AgentId, String), Shown>,
    root: &str,
    agent_id: &str,
    widget_id: &str,
) -> Result<&'a mut Shown> {
    let entry = shown
        .get_mut(&(root.to_owned(), widget_id.to_owned()))
        .ok_or_else(|| anyhow!("There's no widget {widget_id} in this thread"))?;
    if entry.owner != agent_id {
        bail!("Widget {widget_id} belongs to another agent");
    }
    Ok(entry)
}
