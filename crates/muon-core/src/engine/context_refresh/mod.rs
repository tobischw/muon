//! Keeping a project's context document current. Major changes on the
//! project's branch (merges through Muon, commits made elsewhere, threads
//! working in the project folder) queue an update; changes close together
//! make one update, one context agent runs per project at a time, and when
//! it's done the project's threads get a short note instead of a new system
//! prompt (which would break prompt caching).
//!
//! Work on a thread's own branch never updates the document: other threads
//! branch from the project's branch and wouldn't have it. A thread with large
//! unmerged changes only tells the others, once, so they can steer clear.

mod change;
mod debounce;
mod update;

use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::{Arc, Mutex, Weak};
use std::time::Duration;

use anyhow::Result;

pub(super) use self::debounce::Change;
#[cfg(test)]
pub(super) use self::debounce::Timing;
pub(super) use self::update::{UpdateReply, compare, parse_reply as parse_update_reply};

use self::change::Assessment;
use self::debounce::Debouncer;
use self::update::{Plan, UpdateInput};
use super::Inner;
use super::agent::Agent;
use super::project_context::BUILD_REQUEST;
use crate::git;
use crate::preferences::keys;
use crate::protocol::{AgentId, AgentKind, FileStatus, Project, ProjectId, now_ms};
use crate::tools::truncate_middle;

/// How often each project's branch is checked for commits made outside Muon.
const DRIFT_CHECK_INTERVAL: Duration = Duration::from_secs(10 * 60);
/// The first check after launch, once startup has settled.
const FIRST_DRIFT_CHECK: Duration = Duration::from_secs(30);

/// What a context agent's run is for, and what to record when it's done.
#[derive(Debug, Clone)]
pub(super) struct ContextRun {
    pub project: ProjectId,
    /// The project's commit when it started: what the document will describe.
    pub head: Option<String>,
    /// Why it runs, fitting "Updated after …"; `None` for builds and "Update now".
    pub reason: Option<String>,
    /// Whether the project's threads hear about the new document.
    pub notify: bool,
    /// The document it replaces, to tell what changed.
    pub previous: Option<String>,
    /// Threads that made the changes, which need no note about them.
    pub exclude: Vec<AgentId>,
}

#[derive(Default)]
struct ProjectState {
    debouncer: Debouncer,
    /// A task is waiting to start the queued update.
    timer_armed: bool,
    /// The last project commit checked for drift, so an unchanged branch isn't diffed again.
    checked_head: Option<String>,
}

enum Poll {
    Wait(Duration),
    Start(Vec<Change>),
    Idle,
}

#[derive(Default)]
pub(crate) struct ContextRefresh {
    projects: Mutex<HashMap<ProjectId, ProjectState>>,
    runs: Mutex<HashMap<AgentId, ContextRun>>,
    /// Threads whose large unmerged changes were announced to the others.
    announced: Mutex<HashSet<AgentId>>,
    timing: Mutex<debounce::Timing>,
}

impl ContextRefresh {
    fn with_project<T>(&self, project: &ProjectId, f: impl FnOnce(&mut ProjectState) -> T) -> T {
        let mut projects = self.projects.lock().expect("context refresh lock");
        f(projects.entry(project.clone()).or_default())
    }

    pub(super) fn add_run(&self, agent: &AgentId, run: ContextRun) {
        self.runs
            .lock()
            .expect("context runs lock")
            .insert(agent.clone(), run);
    }

    pub(super) fn run(&self, agent: &AgentId) -> Option<ContextRun> {
        self.runs
            .lock()
            .expect("context runs lock")
            .get(agent)
            .cloned()
    }

    /// A build started; queued updates wait for it.
    pub(super) fn build_started(&self, project: &ProjectId) {
        self.with_project(project, |state| state.debouncer.started());
    }

    /// Count an update the user asked for as running, with the changes it
    /// takes over. `None` while a context agent runs for the project.
    pub(super) fn start_now(&self, project: &ProjectId) -> Option<Vec<Change>> {
        self.with_project(project, |state| state.debouncer.start_now())
    }

    fn is_running(&self, project: &ProjectId) -> bool {
        self.with_project(project, |state| state.debouncer.is_running())
    }

    /// Whether `head` wasn't the last commit checked for `project`.
    fn newly_checked(&self, project: &ProjectId, head: &str) -> bool {
        self.with_project(project, |state| {
            let new = state.checked_head.as_deref() != Some(head);
            state.checked_head = Some(head.to_owned());
            new
        })
    }

    fn poll(&self, project: &ProjectId, now: u64) -> Poll {
        let timing = *self.timing.lock().expect("timing lock");
        self.with_project(project, |state| match state.debouncer.due_at(timing) {
            Some(due) if due > now => Poll::Wait(Duration::from_millis(due - now)),
            Some(_) => {
                state.timer_armed = false;
                match state.debouncer.start_if_due(now, timing) {
                    Some(changes) => Poll::Start(changes),
                    None => Poll::Idle,
                }
            }
            None => {
                state.timer_armed = false;
                Poll::Idle
            }
        })
    }

    #[cfg(test)]
    pub(super) fn set_timing(&self, timing: Timing) {
        *self.timing.lock().expect("timing lock") = timing;
    }

    #[cfg(test)]
    pub(super) fn waiting(&self, project: &ProjectId) -> usize {
        self.with_project(project, |state| state.debouncer.waiting())
    }
}

/// Check every project's branch now and then, for commits made outside Muon.
pub(super) fn start_drift_watch(inner: Weak<Inner>) {
    tokio::spawn(async move {
        tokio::time::sleep(FIRST_DRIFT_CHECK).await;
        loop {
            let Some(inner) = inner.upgrade() else { return };
            let projects: Vec<ProjectId> = inner
                .projects
                .lock()
                .expect("projects lock")
                .iter()
                .map(|p| p.id.clone())
                .collect();
            for project in projects {
                inner.check_drift(&project, None).await;
            }
            drop(inner);
            tokio::time::sleep(DRIFT_CHECK_INTERVAL).await;
        }
    });
}

impl Inner {
    /// Whether major changes update context documents and agents hear about it.
    /// Never when documents aren't built automatically: that's the cost switch.
    fn auto_refresh_enabled(&self) -> bool {
        let prefs = self.prefs();
        prefs.bool(keys::PROJECT_CONTEXT)
            && prefs.bool(keys::BUILD_CONTEXT_AUTOMATICALLY)
            && prefs.bool(keys::AUTO_REFRESH_CONTEXT)
    }

    /// The project's current commit, if it's a git repository with one.
    pub(super) async fn project_head(&self, project: &Project) -> Option<String> {
        if !project.is_git {
            return None;
        }
        git::head(Path::new(&project.path)).await.ok()
    }

    /// `thread`'s branch was merged into the project's branch.
    pub(super) fn after_merge(self: &Arc<Self>, thread: &Agent, branch: &str) {
        let change = Change {
            reason: format!("merging `{branch}`"),
            source: Some(thread.info.id.clone()),
        };
        self.check_drift_soon(&thread.info.project_id, Some(change));
    }

    /// Look for commits made outside Muon, e.g. when a thread starts.
    pub(super) fn check_context_drift_soon(self: &Arc<Self>, project: &ProjectId) {
        self.check_drift_soon(project, None);
    }

    fn check_drift_soon(self: &Arc<Self>, project: &ProjectId, change: Option<Change>) {
        let (inner, project) = (Arc::clone(self), project.clone());
        tokio::spawn(async move { inner.check_drift(&project, change).await });
    }

    /// A thread's turn ended: one working in the project folder may have moved
    /// its branch; one on its own branch may have large unmerged changes.
    pub(super) fn check_turn_changes_soon(self: &Arc<Self>, agent: &Agent) {
        let Ok(thread) = self.agent(&agent.info.id) else {
            return;
        };
        let inner = Arc::clone(self);
        tokio::spawn(async move {
            if !inner.auto_refresh_enabled() {
                return;
            }
            let Ok(project) = inner.project(&thread.info.project_id) else {
                return;
            };
            if thread.cwd() == Path::new(&project.path) {
                inner.check_drift(&project.id, None).await;
            } else {
                inner.announce_large_changes(&thread).await;
            }
        });
    }

    /// Queue an update when the project's branch has changed in a major way
    /// since its document was written. `change` says why when the caller
    /// knows (a merge); otherwise it's new commits.
    async fn check_drift(self: &Arc<Self>, project_id: &ProjectId, change: Option<Change>) {
        if !self.auto_refresh_enabled() {
            return;
        }
        let Ok(project) = self.project(project_id) else {
            return;
        };
        let Some(head) = self.project_head(&project).await else {
            return;
        };
        let Some(context) = self.store.project_context(project_id) else {
            return;
        };
        let path = Path::new(&project.path);
        let base = match context.base_sha.clone() {
            Some(base) => base,
            None => {
                // A document from before bases were recorded: the commit it was written at.
                let base = git::commit_at(path, context.updated_at)
                    .await
                    .unwrap_or_else(|| head.clone());
                // A running agent may be saving a newer document; don't write over it.
                if !self.context_refresh.is_running(project_id) {
                    let recorded = crate::protocol::ProjectContext {
                        base_sha: Some(base.clone()),
                        ..context
                    };
                    if let Err(e) = self.store.save_project_context(project_id, &recorded) {
                        tracing::warn!("couldn't record the context's base commit: {e:#}");
                    }
                }
                base
            }
        };
        let newly_checked = self.context_refresh.newly_checked(project_id, &head);
        if base == head || (change.is_none() && !newly_checked) {
            return;
        }
        let Some(assessment) = assess_commits(path, &base, &head).await else {
            return;
        };
        if !assessment.is_major() {
            return;
        }
        let change = match change {
            Some(change) => change,
            None => Change {
                reason: match git::current_branch(path).await {
                    Some(branch) => format!("new commits on `{branch}`"),
                    None => "new commits".to_owned(),
                },
                source: None,
            },
        };
        self.queue_context_refresh(project_id, change);
    }

    fn queue_context_refresh(self: &Arc<Self>, project: &ProjectId, change: Change) {
        self.context_refresh
            .with_project(project, |state| state.debouncer.change(now_ms(), change));
        self.arm_context_timer(project);
    }

    /// Start the queued update once it's due, unless a task already waits for it.
    fn arm_context_timer(self: &Arc<Self>, project: &ProjectId) {
        let armed = self.context_refresh.with_project(project, |state| {
            std::mem::replace(&mut state.timer_armed, true)
        });
        if armed {
            return;
        }
        let (inner, project) = (Arc::downgrade(self), project.clone());
        tokio::spawn(async move {
            loop {
                let Some(strong) = inner.upgrade() else {
                    return;
                };
                match strong.context_refresh.poll(&project, now_ms()) {
                    Poll::Wait(wait) => {
                        drop(strong);
                        tokio::time::sleep(wait).await;
                    }
                    Poll::Start(changes) => {
                        if let Err(e) = strong.refresh_context(&project, changes).await {
                            tracing::warn!("couldn't update project context: {e:#}");
                        }
                        return;
                    }
                    Poll::Idle => return,
                }
            }
        });
    }

    /// Start a context agent for `changes`, already counted as running:
    /// an update when the document allows it, else a full build. `None`
    /// when the document already describes the current commit.
    pub(super) async fn refresh_context(
        self: &Arc<Self>,
        project_id: &ProjectId,
        changes: Vec<Change>,
    ) -> Result<Option<AgentId>> {
        let started = self.start_refresh(project_id, changes).await;
        if !matches!(started, Ok(Some(_))) {
            self.context_run_finished(project_id);
        }
        started
    }

    async fn start_refresh(
        self: &Arc<Self>,
        project_id: &ProjectId,
        changes: Vec<Change>,
    ) -> Result<Option<AgentId>> {
        let project = self.project(project_id)?;
        let path = Path::new(&project.path);
        let previous = self.store.project_context(&project.id);
        let head = self.project_head(&project).await;
        let base = previous.as_ref().and_then(|c| c.base_sha.clone());
        let behind = match (&base, &head) {
            (Some(base), Some(head)) => git::commit_count(path, base, head).await.ok(),
            _ => None,
        };
        let reasons: Vec<String> = changes.iter().map(|c| c.reason.clone()).collect();
        let run = ContextRun {
            project: project.id.clone(),
            head: head.clone(),
            reason: update::combined_reason(&reasons),
            notify: true,
            previous: previous.as_ref().map(|c| c.text.clone()),
            exclude: changes.into_iter().filter_map(|c| c.source).collect(),
        };
        let (request, updates) = match update::plan(previous.as_ref(), behind) {
            Plan::Incremental { .. } if behind == Some(0) => return Ok(None),
            Plan::Incremental { base } => {
                let head = head.as_deref().expect("an update has a head commit");
                let log = git::log_stat(path, &base, head, update::LOGGED_COMMITS).await?;
                let diff = git::diff_summary(path, &base, head).await?;
                let request = update::request(&UpdateInput {
                    reason: run.reason.as_deref(),
                    previous: run.previous.as_deref().unwrap_or_default(),
                    commits: behind.unwrap_or_default(),
                    log: &truncate_middle(&log, update::MAX_LOG_CHARS),
                    diff_summary: &truncate_middle(&diff, update::MAX_DIFF_CHARS),
                });
                (request, true)
            }
            Plan::Full => (BUILD_REQUEST.to_owned(), false),
        };
        let id = self
            .spawn_context_agent(&project, request, run, updates)
            .await?;
        Ok(Some(id))
    }

    /// A context agent's turn ended, however it went.
    pub(super) fn context_agent_ended(self: &Arc<Self>, agent: &Agent) {
        let run = self
            .context_refresh
            .runs
            .lock()
            .expect("context runs lock")
            .remove(&agent.info.id);
        if let Some(run) = run {
            self.context_run_finished(&run.project);
        }
    }

    /// A counted run is over; start what queued up meanwhile.
    pub(super) fn context_run_finished(self: &Arc<Self>, project: &ProjectId) {
        let waiting = self
            .context_refresh
            .with_project(project, |state| state.debouncer.finished());
        if waiting {
            self.arm_context_timer(project);
        }
    }

    /// Leave each of the project's open threads a note about the updated
    /// document, replacing an earlier one they haven't read. Subagents get
    /// none: their thread relays what matters.
    pub(super) async fn tell_threads_context_changed(&self, run: &ContextRun, summary: &[String]) {
        if !self.auto_refresh_enabled() {
            return;
        }
        let note = update::note(run.reason.as_deref(), summary);
        for thread in self.open_threads(&run.project, &run.exclude).await {
            self.replace_note(&thread, update::NOTE_PREFIX, note.clone());
        }
    }

    /// Tell the project's other threads, once, that `thread` has large changes they don't have.
    async fn announce_large_changes(&self, thread: &Agent) {
        let Some(branch) = thread.info.branch.as_deref() else {
            return;
        };
        let Some(base) = thread.conversation.lock().await.base_sha.clone() else {
            return;
        };
        if self
            .context_refresh
            .announced
            .lock()
            .expect("announced lock")
            .contains(&thread.info.id)
        {
            return;
        }
        let cwd = thread.cwd();
        let Ok(changed) = git::changes(&cwd, &base).await else {
            return;
        };
        let Ok(before) = git::top_level_dirs(&cwd, &base).await else {
            return;
        };
        let before: HashSet<String> = before.into_iter().collect();
        let written: Vec<String> = changed
            .iter()
            .filter(|f| f.status != FileStatus::Deleted)
            .map(|f| f.path.clone())
            .collect();
        let paths: Vec<String> = changed.into_iter().map(|f| f.path).collect();
        let assessment =
            change::assess(&paths, &before, &change::top_level_after(&before, &written));
        if !assessment.is_major() {
            return;
        }
        let first = self
            .context_refresh
            .announced
            .lock()
            .expect("announced lock")
            .insert(thread.info.id.clone());
        if !first {
            return;
        }
        let note = format!(
            "[Muon] Thread \"{}\" (`{branch}`) has large changes that aren't merged yet: {}. \
             Your branch doesn't have them; avoid conflicting edits to the same files.",
            thread.title(),
            assessment.describe(),
        );
        let exclude = [thread.info.id.clone()];
        for other in self.open_threads(&thread.info.project_id, &exclude).await {
            self.leave_note(&other, note.clone());
        }
    }

    /// The project's threads and forks that aren't in Done, except `exclude`.
    async fn open_threads(&self, project: &ProjectId, exclude: &[AgentId]) -> Vec<AgentId> {
        let threads: Vec<Arc<Agent>> = self
            .agents
            .lock()
            .expect("agents lock")
            .values()
            .filter(|a| &a.info.project_id == project && !exclude.contains(&a.info.id))
            .filter(|a| matches!(a.info.kind, AgentKind::Thread | AgentKind::Fork))
            .cloned()
            .collect();
        let mut open = Vec::new();
        for thread in threads {
            if !thread.conversation.lock().await.archived {
                open.push(thread.info.id.clone());
            }
        }
        open
    }

    /// Leave a note, dropping unread ones that start with `prefix` (they're out of date).
    fn replace_note(&self, agent: &AgentId, prefix: &str, note: String) {
        self.notes.replace(&self.emitter, agent, prefix, note);
    }
}

/// How the project's branch changed between two commits.
async fn assess_commits(path: &Path, base: &str, head: &str) -> Option<Assessment> {
    let changed = git::changed_paths(path, base, head).await.ok()?;
    let before: HashSet<String> = git::top_level_dirs(path, base)
        .await
        .ok()?
        .into_iter()
        .collect();
    let after: HashSet<String> = git::top_level_dirs(path, head)
        .await
        .ok()?
        .into_iter()
        .collect();
    Some(change::assess(&changed, &before, &after))
}
