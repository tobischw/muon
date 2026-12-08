//! The `tasks` tool: every agent except context agents keeps its own ordered
//! task list, a plan the user follows live and can edit too.
//!
//! Each edit publishes the whole list as a `TasksChanged` event, so lists
//! replay from the event history like everything else; the engine keeps the
//! latest list per agent, filled from the history on first use. Edits by the
//! user reach the agent as a note at its next step, without starting a turn.

mod ops;
pub(crate) mod render;
pub(crate) mod upkeep;

use std::collections::{HashMap, HashSet};
use std::sync::Mutex;

use anyhow::{Result, anyhow, bail};
use serde::Deserialize;
use serde_json::{Value, json};

use self::ops::Applied;
use super::agent::Agent;
use super::emitter::Emitter;
use super::runner::{PendingCall, finish_call};
use super::{Engine, Inner};
use crate::protocol::{
    AgentEvent, AgentId, AgentInfo, AgentKind, Task, TaskEditor, TaskOp, ToolCall,
};
use crate::tools::{self, ToolOutput};

pub(crate) const TOOL_NAME: &str = "tasks";

pub(crate) fn definition() -> Value {
    tools::definition(
        TOOL_NAME,
        "Your task list: plan multi-step work as tasks, then keep them current as you go. The \
         user watches the list live and can edit it too; their changes reach you as notes. Use it \
         when the work takes three or more steps or the user asks for several things; skip it \
         for quick, single-step requests. Before you start, lay out the plan with `set`. Tasks are \
         work you do with tools; don't add one for your final reply or report, which can't be \
         marked done before you write it. While waiting on the user (a question), mark that task \
         `blocked`. Keep \
         exactly one task `in_progress`: mark it `done` as soon as it is (not in a batch at the \
         end) and start the next in the same call. If you get stuck, mark the task `blocked` with \
         a `note` saying why. When the plan changes, add, move, remove or mark tasks `cancelled`. \
         Never end your turn with a task left `in_progress`. A `note` on a finished task records \
         its outcome. Ops in one call apply in order, all or nothing. Every call returns the \
         current list; call it with no ops to just see it.",
        json!({
            "type": "object",
            "properties": {
                "ops": {
                    "type": "array",
                    "items": {
                        "type": "object",
                        "properties": {
                            "op": {"type": "string", "enum": ["set", "add", "update", "remove", "move"]},
                            "tasks": {
                                "type": "array",
                                "description": "set: the whole plan, in order",
                                "items": {
                                    "type": "object",
                                    "properties": {
                                        "title": {"type": "string"},
                                        "detail": {"type": "string"},
                                        "status": {"type": "string", "enum": ["pending", "in_progress", "done", "blocked", "cancelled"]}
                                    },
                                    "required": ["title"]
                                }
                            },
                            "id": {"type": "integer", "description": "update, remove, move: the task's id"},
                            "title": {"type": "string", "description": "add, update: a short imperative title, e.g. \"Add the settings page\""},
                            "detail": {"type": "string", "description": "add, update: optional specifics; \"\" clears it"},
                            "status": {"type": "string", "enum": ["pending", "in_progress", "done", "blocked", "cancelled"], "description": "add, update (add defaults to pending)"},
                            "note": {"type": "string", "description": "update: the outcome, or what it's blocked on; \"\" clears it"},
                            "before": {"type": "integer", "description": "add, move: put it before this task; leave out for the end"}
                        },
                        "required": ["op"]
                    }
                }
            }
        }),
    )
}

/// The latest list of every agent that has one.
#[derive(Default)]
pub(crate) struct TaskLists {
    /// Filled from the event history on first use.
    lists: Mutex<Option<HashMap<AgentId, Vec<Task>>>>,
}

impl TaskLists {
    /// Forget the lists of deleted agents.
    pub(crate) fn forget(&self, agents: &HashSet<AgentId>) {
        if let Some(lists) = self.lists.lock().expect("task lists lock").as_mut() {
            lists.retain(|agent, _| !agents.contains(agent));
        }
    }

    fn with<R>(
        &self,
        emitter: &Emitter,
        f: impl FnOnce(&mut HashMap<AgentId, Vec<Task>>) -> R,
    ) -> R {
        let mut lists = self.lists.lock().expect("task lists lock");
        f(lists.get_or_insert_with(|| from_history(emitter)))
    }

    pub(crate) fn get(&self, emitter: &Emitter, agent: &str) -> Vec<Task> {
        self.with(emitter, |lists| {
            lists.get(agent).cloned().unwrap_or_default()
        })
    }

    /// Apply `ops` to `agent`'s list and publish the result. `announce` runs
    /// first, under the same lock, so whatever it emits comes before the new
    /// list and no other edit slips in between.
    fn edit(
        &self,
        emitter: &Emitter,
        agent: &AgentInfo,
        ops: &[TaskOp],
        by: TaskEditor,
        announce: impl FnOnce(&Applied),
    ) -> Result<Applied, String> {
        self.with(emitter, |lists| {
            let current = lists.get(&agent.id).cloned().unwrap_or_default();
            let applied = ops::apply(&current, ops)?;
            announce(&applied);
            if applied.tasks != current {
                lists.insert(agent.id.clone(), applied.tasks.clone());
                let event = AgentEvent::TasksChanged {
                    tasks: applied.tasks.clone(),
                    by,
                };
                emitter.emit(&agent.root_id, &agent.id, event);
            }
            Ok(applied)
        })
    }
}

fn from_history(emitter: &Emitter) -> HashMap<AgentId, Vec<Task>> {
    emitter
        .snapshot()
        .into_iter()
        .filter_map(|envelope| match envelope.event {
            AgentEvent::TasksChanged { tasks, .. } => Some((envelope.agent_id, tasks)),
            _ => None,
        })
        .collect()
}

#[derive(Deserialize)]
struct TasksInput {
    #[serde(default)]
    ops: Vec<TaskOp>,
}

pub(crate) fn run(inner: &Inner, agent: &Agent, call: &PendingCall) -> ToolOutput {
    if agent.info.kind == AgentKind::Context {
        return ToolOutput::error("Task lists aren't available while building project context.");
    }
    let input: TasksInput = match tools::parse_input(call.input.clone()) {
        Ok(input) => input,
        Err(error) => return error,
    };
    // The call shows in the transcript before the list changes, so the UI can
    // point at it as where each task last changed.
    let announce = |applied: &Applied| {
        let title = render::headline(&applied.changes);
        let tool_call = ToolCall {
            id: call.id.clone(),
            name: TOOL_NAME.into(),
            title: title.clone(),
            detail: None,
            child_agent_id: None,
            description: None,
        };
        agent.emit(&inner.emitter, AgentEvent::ToolStarted { call: tool_call });
        agent.tool_started(&inner.emitter, &call.id, &title);
    };
    let edited = inner.tasks.edit(
        &inner.emitter,
        &agent.info,
        &input.ops,
        TaskEditor::Agent,
        announce,
    );
    let output = match edited {
        Ok(applied) => ToolOutput::ok(
            render::for_model(&applied.tasks),
            render::summary(&applied.tasks),
        ),
        // Rejected before anything was shown; like other invalid input, it only goes back to the model.
        Err(message) => return ToolOutput::error(message),
    };
    finish_call(inner, agent, &call.id, &output);
    output
}

/// How an agent's plan is going, for its parent's `list_subagents`.
pub(crate) fn progress_line(inner: &Inner, agent: &str) -> Option<String> {
    render::progress_line(&inner.tasks.get(&inner.emitter, agent))
}

impl Engine {
    /// The user edited an agent's task list. The agent is told at its next
    /// step (or its next turn), and no turn starts because of it.
    pub fn edit_tasks(&self, agent_id: &str, ops: Vec<TaskOp>) -> Result<()> {
        let inner = &self.inner;
        let info = match inner.agent(agent_id) {
            Ok(agent) => agent.info.clone(),
            // A finished subagent: no longer registered, still in the history.
            Err(e) => inner.emitter.info_of(agent_id).ok_or(e)?,
        };
        if info.kind == AgentKind::Context {
            bail!("Project context agents don't keep a task list");
        }
        let applied = inner
            .tasks
            .edit(&inner.emitter, &info, &ops, TaskEditor::User, |_| {})
            .map_err(|message| anyhow!(message))?;
        if let Some(note) = render::user_note(&applied.changes) {
            inner.leave_note(&info.id, note);
        }
        Ok(())
    }
}
