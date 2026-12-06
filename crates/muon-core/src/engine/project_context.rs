//! A project's context document: written by a read-only `context` agent (or
//! the user) and given to every agent that works in the project. Keeping it
//! current after changes is `context_refresh`.

use std::sync::Arc;

use anyhow::{Result, bail};

use super::agent::{Agent, Conversation};
use super::context_refresh::{ContextRun, UpdateReply, compare, parse_update_reply};
use super::{Engine, Inner, new_id};
use crate::preferences::keys;
use crate::protocol::{
    AgentEvent, AgentId, AgentInfo, AgentKind, AgentOptions, Effort, EngineEvent, Project,
    ProjectContext, now_ms,
};
use crate::provider::Tier;

pub(super) const BUILD_REQUEST: &str = "Build the context document for this project.";

impl Engine {
    pub fn project_context(&self, project_id: &str) -> Option<ProjectContext> {
        self.inner.store.project_context(&project_id.to_owned())
    }

    /// Save `text` as the document, written by whoever is acting: in a
    /// shared project, a member or its owner.
    pub fn set_project_context(&self, project_id: &str, text: &str) -> Result<ProjectContext> {
        let project = self.inner.project(project_id)?;
        // The user's edit doesn't move the base: changes since it still need folding in.
        let base_sha = self
            .inner
            .store
            .project_context(&project.id)
            .and_then(|c| c.base_sha);
        let context = ProjectContext {
            text: text.to_owned(),
            updated_at: now_ms(),
            agent_id: None,
            base_sha,
            reason: None,
            by: self.inner.author(&project.id),
        };
        self.inner.save_context(&project.id, &context)?;
        Ok(context)
    }

    /// Start a `context` agent that explores the project and rewrites its document.
    pub async fn rebuild_project_context(&self, project_id: &str) -> Result<AgentId> {
        self.inner.start_context_agent(project_id).await
    }

    /// Start a `context` agent that updates the document from what changed
    /// since it was written (or rebuilds it when it can't be updated).
    /// `None` when it already describes the project's current commit.
    pub async fn update_project_context(&self, project_id: &str) -> Result<Option<AgentId>> {
        let project = self.inner.project(project_id)?;
        let Some(changes) = self.inner.context_refresh.start_now(&project.id) else {
            bail!("The project context is already being updated");
        };
        self.inner.refresh_context(&project.id, changes).await
    }
}

impl Inner {
    /// Save the project's document and say so, to the UI and to the
    /// members of a shared project, who read it again.
    fn save_context(&self, project_id: &str, context: &ProjectContext) -> Result<()> {
        let project_id = project_id.to_owned();
        self.store.save_project_context(&project_id, context)?;
        self.emitter
            .engine_event(EngineEvent::ContextChanged { project_id });
        Ok(())
    }

    /// Build the project's document from scratch.
    pub(super) async fn start_context_agent(self: &Arc<Self>, project_id: &str) -> Result<AgentId> {
        let project = self.project(project_id)?;
        self.context_refresh.build_started(&project.id);
        let run = ContextRun {
            project: project.id.clone(),
            head: self.project_head(&project).await,
            reason: None,
            notify: false,
            previous: None,
            exclude: Vec::new(),
        };
        let started = self
            .spawn_context_agent(&project, BUILD_REQUEST.to_owned(), run, false)
            .await;
        if started.is_err() {
            self.context_run_finished(&project.id);
        }
        started
    }

    /// Start a context agent with `request` as its first message. The caller
    /// has counted it as running for the project; its end is reported to
    /// `context_agent_ended`.
    pub(super) async fn spawn_context_agent(
        self: &Arc<Self>,
        project: &Project,
        request: String,
        run: ContextRun,
        updates_context: bool,
    ) -> Result<AgentId> {
        let id = new_id("c");
        let info = AgentInfo {
            id: id.clone(),
            parent_id: None,
            root_id: id.clone(),
            project_id: project.id.clone(),
            kind: AgentKind::Context,
            title: "Project context".into(),
            color: self.next_color(),
            options: self.context_agent_options(project, updates_context),
            cwd: project.path.clone(),
            branch: None,
            forked_from: None,
            created_at: now_ms(),
            updates_context,
            runner: None,
            started_by: None,
        };
        self.context_refresh.add_run(&id, run);
        let agent = self.start_thread(info.clone(), Conversation::default());
        agent.emit(&self.emitter, AgentEvent::Spawned { agent: info });
        self.save(&agent).await;
        agent.queue_message(request, None)?;
        Ok(id)
    }

    /// Exploring and summarizing doesn't need the deepest thinking. With
    /// smart models on, a build runs on the project model's standard tier,
    /// and an update from recent changes, a narrow edit, on its fast tier.
    fn context_agent_options(&self, project: &Project, updates_context: bool) -> AgentOptions {
        let options = AgentOptions {
            effort: Effort::Medium,
            ..self.project_options(project)
        };
        let tier = if updates_context {
            Tier::Fast
        } else {
            Tier::Standard
        };
        let wanted = self.prefs().bool(keys::SMART_MODELS).then_some(tier);
        self.router().options(&options, wanted)
    }

    /// After a thread's turn: a project created from a prompt gets its context
    /// rebuilt from what was actually built, once its first turn is done; and
    /// what the turn changed may call for an update.
    pub(super) async fn after_thread_turn(self: &Arc<Self>, agent: &Agent) {
        if !matches!(agent.info.kind, AgentKind::Thread | AgentKind::Fork) {
            return;
        }
        let due = agent.info.kind == AgentKind::Thread
            && self
                .seed_context_after_first_turn
                .lock()
                .expect("seed lock")
                .remove(&agent.info.project_id);
        let prefs = self.prefs();
        if due
            && prefs.bool(keys::PROJECT_CONTEXT)
            && prefs.bool(keys::BUILD_CONTEXT_AUTOMATICALLY)
            && let Err(e) = self.start_context_agent(&agent.info.project_id).await
        {
            tracing::warn!("couldn't rebuild project context: {e:#}");
        }
        // After the rebuild started, so changes it covers wait for it.
        self.check_turn_changes_soon(agent);
    }

    /// Save a context agent's final reply as its project's context document,
    /// and tell the project's threads what changed when the run calls for it.
    pub(super) async fn save_built_context(self: &Arc<Self>, agent: &Agent) {
        let reply = agent.conversation.lock().await.last_reply();
        if reply.trim().is_empty() {
            return;
        }
        let project_id = &agent.info.project_id;
        // A finished context agent the user talked to again has no run: it just rewrites.
        let run = match self.context_refresh.run(&agent.info.id) {
            Some(run) => run,
            None => ContextRun {
                project: project_id.clone(),
                head: match self.project(project_id) {
                    Ok(project) => self.project_head(&project).await,
                    Err(_) => None,
                },
                reason: None,
                notify: false,
                previous: None,
                exclude: Vec::new(),
            },
        };
        let outcome = match (&run.previous, agent.info.updates_context) {
            (Some(previous), true) => parse_update_reply(&reply, previous),
            (Some(previous), false) => compare(previous, reply.trim()),
            (None, _) => UpdateReply::Updated {
                document: reply.trim().to_owned(),
                summary: Vec::new(),
            },
        };
        let (context, summary) = match outcome {
            // Still accurate: it now describes the newer commit.
            UpdateReply::Unchanged => {
                let Some(current) = self.store.project_context(project_id) else {
                    return;
                };
                let context = ProjectContext {
                    agent_id: Some(agent.info.id.clone()),
                    base_sha: run.head.clone(),
                    by: None,
                    ..current
                };
                (context, None)
            }
            UpdateReply::Updated { document, summary } => {
                let context = ProjectContext {
                    text: document,
                    updated_at: now_ms(),
                    agent_id: Some(agent.info.id.clone()),
                    base_sha: run.head.clone(),
                    reason: run.reason.clone(),
                    by: None,
                };
                (context, Some(summary))
            }
        };
        if let Err(e) = self.save_context(project_id, &context) {
            tracing::error!("failed to save project context: {e:#}");
            return;
        }
        if let Some(summary) = summary.filter(|_| run.notify) {
            self.tell_threads_context_changed(&run, &summary).await;
        }
    }
}
