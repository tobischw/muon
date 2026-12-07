//! What runners need from the engine beyond the thread commands
//! (docs/remote-runners.md): projects whose ids the desktop chose, the
//! threads it has, and running a command on someone's behalf.

use std::future::Future;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use anyhow::{Result, anyhow};

use super::Engine;
use super::emitter::ACTOR;
use crate::git;
use crate::protocol::{
    AgentEvent, AgentId, EngineEvent, MemberId, PermissionMode, Project, ProjectId,
};
use crate::store::Store;

/// A thread a runner has, for the desktop to compare with what it mirrors.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HostedThread {
    pub id: AgentId,
    pub project_id: ProjectId,
}

impl Engine {
    /// Where this engine keeps its files: settings, keys and threads.
    pub(crate) fn store(&self) -> &Arc<Store> {
        &self.inner.store
    }

    /// The folder this engine keeps its files in (`~/.muon` on a desktop).
    pub fn data_dir(&self) -> PathBuf {
        let settings = self.inner.store.settings_path();
        settings.parent().map(Path::to_path_buf).unwrap_or(settings)
    }

    /// Register `path` as project `id`, as a desktop names it, unless it's
    /// known already. A runner keeps one repository per desktop project.
    pub async fn ensure_project(&self, id: &str, name: &str, path: &Path) -> Result<Project> {
        if let Ok(project) = self.inner.project(id) {
            return Ok(project);
        }
        let project = Project {
            id: id.to_owned(),
            name: name.to_owned(),
            path: path.to_string_lossy().into_owned(),
            is_git: git::is_repo(path).await,
            default_model: None,
        };
        let stored = self.inner.insert_project(project)?;
        if stored.id != id {
            return Err(anyhow!(
                "{} is already project {}",
                path.display(),
                stored.id
            ));
        }
        Ok(stored)
    }

    /// Every thread there is, oldest first.
    pub fn hosted_threads(&self) -> Vec<HostedThread> {
        self.inner.emitter.read(|events| {
            events
                .iter()
                .filter_map(|e| match &e.event {
                    AgentEvent::Spawned { agent } if agent.id == agent.root_id => {
                        Some(HostedThread {
                            id: agent.id.clone(),
                            project_id: agent.project_id.clone(),
                        })
                    }
                    _ => None,
                })
                .collect()
        })
    }

    /// The project an agent that ever existed works in.
    pub fn project_of(&self, agent_id: &str) -> Option<ProjectId> {
        self.inner.emitter.info_of(agent_id).map(|i| i.project_id)
    }

    /// The project of whatever introduced `id`: a permission request,
    /// question, schedule or MCP server proposal, or a process. Role checks
    /// judge answering one by the project it's about.
    pub fn project_of_pending(&self, id: &str) -> Option<ProjectId> {
        let agent = self.inner.emitter.read(|events| {
            events.iter().rev().find_map(|e| {
                let introduced = match &e.event {
                    AgentEvent::PermissionRequested { request } => &request.id,
                    AgentEvent::QuestionAsked { request } => &request.id,
                    AgentEvent::ScheduleProposed { proposal } => &proposal.id,
                    AgentEvent::McpServerProposed { proposal } => &proposal.id,
                    AgentEvent::ProcessUpdated { process } => &process.id,
                    _ => return None,
                };
                (introduced == id).then(|| e.agent_id.clone())
            })
        });
        // A remote turn's lease, whoever holds it.
        let agent = agent.or_else(|| self.inner.turns.server.lease_thread(id))?;
        self.project_of(&agent)
    }

    /// Stop treating `project` as shared: its turns run here, as before.
    pub fn unshare_project(&self, project: &str) {
        self.inner.unshare_project(project);
    }

    /// Whether an agent in a shared project is thinking or running a tool:
    /// a member's turn, or the owner's own agents.
    pub fn shared_agents_running(&self) -> bool {
        self.inner.shared_agents_running()
    }

    /// Who started the thread `agent` belongs to, in a shared project: the
    /// owner of its renames, archiving and schedule (protocol §4.2). `None`
    /// for the host's own user.
    pub fn thread_starter(&self, agent: &str) -> Option<MemberId> {
        let root = self.inner.emitter.root_of(agent)?;
        self.inner.emitter.info_of(&root)?.started_by
    }

    /// Who queued message `message_id` in `agent`'s thread; `None` for the
    /// host's own user or a message that isn't there.
    pub fn queued_by(&self, agent: &str, message_id: &str) -> Option<String> {
        self.inner.emitter.read(|events| {
            events.iter().rev().find_map(|e| match &e.event {
                AgentEvent::MessageQueued { message_id: id, .. }
                    if id == message_id && e.agent_id == agent =>
                {
                    Some(e.by.clone())
                }
                _ => None,
            })
        })?
    }

    /// The members a question was addressed to; empty when anyone may answer.
    pub fn question_to(&self, request_id: &str) -> Vec<MemberId> {
        self.inner.emitter.read(|events| {
            events
                .iter()
                .rev()
                .find_map(|e| match &e.event {
                    AgentEvent::QuestionAsked { request } if request.id == request_id => {
                        Some(request.to.clone())
                    }
                    _ => None,
                })
                .unwrap_or_default()
        })
    }

    /// An agent's permission mode now.
    pub fn permission_mode(&self, agent: &str) -> Option<PermissionMode> {
        let agent = self.inner.agent(agent).ok()?;
        let mode = agent.options.lock().expect("options lock").mode;
        Some(mode)
    }

    /// Who answered a permission request or question: `Some(None)` for the
    /// host's own user, `None` while it's unanswered.
    pub fn answered_by(&self, request_id: &str) -> Option<Option<String>> {
        self.inner.emitter.read(|events| {
            events.iter().rev().find_map(|e| match &e.event {
                AgentEvent::PermissionResolved { request_id: id, .. }
                | AgentEvent::QuestionAnswered { request_id: id, .. }
                    if id == request_id =>
                {
                    Some(e.by.clone())
                }
                _ => None,
            })
        })
    }

    /// Engine-wide news from a host serving this engine, such as someone in
    /// a shared project's waiting room: to this engine's own window, and to
    /// whoever its stream is served to.
    pub fn announce(&self, event: EngineEvent) {
        self.inner.emitter.engine_event(event);
    }

    /// A thread's repository (the project's) and its branch, for git sync.
    pub fn thread_repo(&self, thread_id: &str) -> Result<(PathBuf, Option<String>)> {
        let info = self
            .inner
            .emitter
            .info_of(thread_id)
            .filter(|i| i.id == i.root_id)
            .ok_or_else(|| anyhow!("No thread {thread_id}"))?;
        let project = self.inner.project(&info.project_id)?;
        Ok((PathBuf::from(project.path), info.branch))
    }
}

/// Run `work` for `actor` (a runner's client id): the events it emits along
/// the way carry `by`. `None` is the local user.
pub(crate) async fn as_actor<F: Future>(actor: Option<String>, work: F) -> F::Output {
    match actor {
        Some(actor) => ACTOR.scope(actor, work).await,
        None => work.await,
    }
}
