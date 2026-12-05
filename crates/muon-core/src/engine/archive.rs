//! Deleting threads, moving them to Done (archived) and back, and archiving idle ones on
//! their own. Archiving can remove a thread's worktree folder to keep disk use
//! down; the branch keeps every commit, and reopening checks it out again.

use std::sync::{Arc, Weak};
use std::time::Duration;

use anyhow::{Result, bail};

use super::agent::Agent;
use super::{Engine, Inner};
use crate::git;
use crate::preferences::keys;
use crate::protocol::{AgentEvent, now_ms};

/// How often idle threads are looked for.
const SWEEP_INTERVAL: Duration = Duration::from_secs(5 * 60);

impl Engine {
    /// Delete a thread for good: stop it, its subagents and its processes, remove its worktree,
    /// branch and checkpoints (only Muon's own, never a project folder or the
    /// user's branches), and everything stored for it.
    pub async fn delete_thread(&self, agent_id: &str) -> Result<()> {
        let thread = self.inner.agent(agent_id)?;
        if thread.inbox().is_none() {
            bail!("Only threads can be deleted");
        }
        thread.cancel();
        thread.withdraw_all();
        self.inner.unregister_thread(agent_id);
        // Before its files go: stopping records each process in its log.
        self.inner.processes.stop_thread(&thread.info.id).await;
        if let Err(e) = self.inner.remove_thread_git(&thread).await {
            tracing::warn!("couldn't fully clean up git for {agent_id}: {e:#}");
        }
        self.inner.store.delete_thread(&thread.info.id)?;
        self.inner.emitter.delete_thread(&thread.info.id);
        Ok(())
    }

    /// Move a thread to Done (stopping it and its processes), or reopen it.
    pub async fn archive_thread(&self, agent_id: &str, archived: bool) -> Result<()> {
        let thread = self.inner.agent(agent_id)?;
        if thread.inbox().is_none() {
            bail!("Only threads can be moved to Done");
        }
        self.inner.set_archived(&thread, archived, false).await;
        Ok(())
    }
}

impl Engine {
    /// Pin a thread to keep it on top and out of auto-archiving, or unpin it.
    pub async fn pin_thread(&self, agent_id: &str, pinned: bool) -> Result<()> {
        let thread = self.inner.agent(agent_id)?;
        if thread.inbox().is_none() {
            bail!("Only threads can be pinned");
        }
        {
            let mut conversation = thread.conversation.lock().await;
            if conversation.pinned == pinned {
                return Ok(());
            }
            conversation.pinned = pinned;
        }
        thread.emit(&self.inner.emitter, AgentEvent::Pinned { pinned });
        self.inner.save(&thread).await;
        Ok(())
    }
}

impl Inner {
    /// Forget a thread and all its subagents.
    fn unregister_thread(&self, thread: &str) {
        self.agents
            .lock()
            .expect("agents lock")
            .retain(|_, a| a.info.root_id != thread);
    }

    /// Remove a thread's worktree, branch and checkpoint refs, if they're Muon's.
    async fn remove_thread_git(&self, thread: &Agent) -> Result<()> {
        let project = self.project(&thread.info.project_id)?;
        let repo = std::path::Path::new(&project.path);
        let cwd = thread.cwd();
        let ours = cwd.starts_with(self.store.worktrees_dir());
        if ours && cwd.exists() {
            retry_git(|| git::force_remove_worktree(repo, &cwd)).await?;
        }
        if let Some(branch) = thread
            .info
            .branch
            .as_deref()
            .filter(|b| ours && b.starts_with("muon/"))
        {
            retry_git(|| git::delete_branch(repo, branch)).await?;
        }
        if project.is_git {
            let refs = format!("refs/muon/{}/", thread.info.id);
            retry_git(|| git::delete_refs(repo, &refs)).await?;
        }
        Ok(())
    }

    pub(super) async fn set_archived(&self, agent: &Agent, archived: bool, automatic: bool) {
        {
            let mut conversation = agent.conversation.lock().await;
            if conversation.archived == archived {
                return;
            }
            conversation.archived = archived;
        }
        if archived {
            agent.cancel();
            self.processes.stop_thread(&agent.info.id).await;
        }
        agent.emit(
            &self.emitter,
            AgentEvent::Archived {
                archived,
                automatic,
            },
        );
        if archived {
            self.remove_worktree(agent).await;
        } else {
            self.restore_worktree(agent).await;
        }
        self.save(agent).await;
    }

    /// Archive threads that have been idle for at least `idle_for`. Returns how many.
    pub(super) async fn archive_idle(&self, idle_for: Duration) -> usize {
        let cutoff = now_ms().saturating_sub(idle_for.as_millis() as u64);
        let candidates: Vec<Arc<Agent>> = self
            .agents
            .lock()
            .expect("agents lock")
            .values()
            .filter(|a| {
                a.inbox().is_some() && !a.status().is_active() && a.last_activity() <= cutoff
            })
            .cloned()
            .collect();
        let mut archived = 0;
        for agent in candidates {
            let conversation = agent.conversation.lock().await;
            let keep = conversation.archived || conversation.pinned;
            drop(conversation);
            if !keep {
                self.set_archived(&agent, true, true).await;
                archived += 1;
            }
        }
        archived
    }

    /// Only Muon's own worktrees are ever removed, and only when nothing is
    /// uncommitted. A thread working directly in a project folder keeps it.
    async fn remove_worktree(&self, agent: &Agent) {
        let cwd = agent.cwd();
        let ours = agent.info.branch.is_some() && cwd.starts_with(self.store.worktrees_dir());
        if !ours || !cwd.exists() || !self.prefs().bool(keys::REMOVE_WORKTREE_ON_ARCHIVE) {
            return;
        }
        if !git::is_clean(&cwd).await.unwrap_or(false) {
            let message = "Kept the worktree folder: it has uncommitted changes.".to_owned();
            agent.emit(&self.emitter, AgentEvent::Notice { message });
            return;
        }
        let result = match self.project(&agent.info.project_id) {
            Ok(project) => git::remove_worktree(std::path::Path::new(&project.path), &cwd).await,
            Err(e) => Err(e),
        };
        if let Err(e) = result {
            tracing::warn!("couldn't remove the worktree of {}: {e:#}", agent.info.id);
        }
    }

    async fn restore_worktree(&self, agent: &Agent) {
        let cwd = agent.cwd();
        let Some(branch) = &agent.info.branch else {
            return;
        };
        if cwd.exists() || !cwd.starts_with(self.store.worktrees_dir()) {
            return;
        }
        let result = match self.project(&agent.info.project_id) {
            Ok(project) => {
                git::restore_worktree(std::path::Path::new(&project.path), &cwd, branch).await
            }
            Err(e) => Err(e),
        };
        if let Err(e) = result {
            let message = format!("Couldn't bring back the worktree folder: {e:#}");
            agent.emit(&self.emitter, AgentEvent::Notice { message });
        }
    }
}

/// Periodically move idle threads to Done, per the user's setting. Stops when the engine is dropped.
pub(super) fn start_sweeper(inner: Weak<Inner>) {
    tokio::spawn(async move {
        loop {
            tokio::time::sleep(SWEEP_INTERVAL).await;
            let Some(inner) = inner.upgrade() else { break };
            let hours = inner.prefs().u64(keys::AUTO_ARCHIVE_HOURS);
            if hours > 0 {
                inner.archive_idle(Duration::from_secs(hours * 3600)).await;
            }
        }
    });
}

/// Git steps can lose a race for the repository's lock files with work that was still finishing
/// as the thread stopped (a last checkpoint, a background check). Try a few times before giving up.
async fn retry_git<F, Fut, T>(mut step: F) -> Result<T>
where
    F: FnMut() -> Fut,
    Fut: std::future::Future<Output = Result<T>>,
{
    let mut attempt = 0;
    loop {
        match step().await {
            Ok(value) => return Ok(value),
            Err(_) if attempt < 4 => {
                attempt += 1;
                tokio::time::sleep(std::time::Duration::from_millis(50 * attempt)).await;
            }
            Err(e) => return Err(e),
        }
    }
}
