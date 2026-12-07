//! Getting finished work merged back, and keeping threads close to the
//! project's branch. Each thread on its own branch is compared with the
//! branch the project's checkout is on (`MergeChecked`): at the end of its
//! turns, after commits and merges, and when the project's branch moves
//! (another thread merged, or the user committed). A finished thread merges
//! on its own when the user chose that, and Update brings the project
//! branch's new commits into a thread's worktree. Nothing here touches the
//! project's checkout except a merge.

use std::collections::HashMap;
use std::path::Path;
use std::sync::{Arc, Mutex, Weak};
use std::time::Duration;

use anyhow::{Result, anyhow, bail};

use super::agent::Agent;
use super::{Engine, Inner};
use crate::git::merging::{self, Target, UpdateWith};
use crate::git::{self, Hooks};
use crate::history::EventHistory;
use crate::preferences::keys;
use crate::protocol::{
    AgentEvent, AgentId, AgentKind, AgentStatus, MergeState, Project, ProjectId,
};

/// How often each project's checkout is looked at for a moved branch.
/// Two local `rev-parse`s per project, so it can be often.
const TARGET_CHECK_INTERVAL: Duration = Duration::from_secs(30);
/// The first look after launch, which compares every thread once.
const FIRST_CHECK: Duration = Duration::from_secs(5);

/// What `threads.whenFinished` says to do with a finished thread's unmerged work.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum WhenFinished {
    Ask,
    Merge,
    DontAsk,
}

impl WhenFinished {
    fn from_setting(value: &str) -> Self {
        match value {
            "merge" => Self::Merge,
            "never" => Self::DontAsk,
            _ => Self::Ask,
        }
    }
}

/// What the watch remembers between looks.
#[derive(Default)]
pub(super) struct MergeWatch {
    /// The state last told for each thread, so only changes are sent.
    told: Mutex<HashMap<AgentId, Option<MergeState>>>,
    /// Where each project's checkout was at the last look.
    targets: Mutex<HashMap<ProjectId, Option<Target>>>,
    /// Held while merging into a checkout: two threads finishing together
    /// would otherwise race for its index.
    merging: tokio::sync::Mutex<()>,
}

impl MergeWatch {
    /// Starts from what the event log last said about each thread.
    pub(super) fn from_history(history: &EventHistory) -> Self {
        let told = history
            .events()
            .iter()
            .filter_map(|envelope| match &envelope.event {
                AgentEvent::MergeChecked { state } => {
                    Some((envelope.agent_id.clone(), state.clone()))
                }
                _ => None,
            })
            .collect();
        Self {
            told: Mutex::new(told),
            ..Self::default()
        }
    }

    /// Records `state` for `thread`; whether it's news. A thread never told
    /// anything has no news while there's nothing to merge or bring in.
    fn is_news(&self, thread: &AgentId, state: &Option<MergeState>) -> bool {
        let mut told = self.told.lock().expect("merge watch lock");
        let news = match told.get(thread) {
            Some(last) => last != state,
            None => state.as_ref().is_some_and(|s| !is_even(s)),
        };
        told.insert(thread.clone(), state.clone());
        news
    }

    /// Records where `project`'s checkout is, and how that compares with the last look.
    fn look(&self, project: &ProjectId, target: &Option<Target>) -> Look {
        let mut targets = self.targets.lock().expect("merge watch lock");
        match targets.insert(project.clone(), target.clone()) {
            None => Look::First,
            Some(last) if &last == target => Look::Same,
            Some(_) => Look::Moved,
        }
    }

    /// Whether `thread` was last said to have commits to merge.
    fn has_unmerged(&self, thread: &AgentId) -> bool {
        let told = self.told.lock().expect("merge watch lock");
        told.get(thread)
            .is_some_and(|state| state.as_ref().is_some_and(|s| s.ahead > 0))
    }

    pub(super) fn forget(&self, thread: &str) {
        self.told.lock().expect("merge watch lock").remove(thread);
    }
}

/// A project's checkout against the last look at it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Look {
    /// Not looked at since launch.
    First,
    Moved,
    Same,
}

/// Nothing to merge and nothing to bring in.
fn is_even(state: &MergeState) -> bool {
    state.ahead == 0 && state.behind == 0 && !state.uncommitted
}

/// Whether a finished thread merges without asking: the user chose that, it
/// has commits to merge, and nothing stands in the way. Never with
/// conflicts (or when they can't be predicted), uncommitted changes, or in a
/// project shared with people, where merging is an approver's call.
fn merges_on_its_own(when: WhenFinished, state: &MergeState, shared: bool) -> bool {
    when == WhenFinished::Merge
        && !shared
        && state.ahead > 0
        && !state.uncommitted
        && state.conflicts == Some(0)
}

/// A thread's branch against `target`; `None` when its branch is gone. A
/// thread in Done is only asked what's unmerged: nothing is brought into
/// it there, so how far behind it falls isn't news.
async fn compare(
    repo: &Path,
    target: &Target,
    branch: &str,
    worktree: &Path,
    in_done: bool,
) -> Option<MergeState> {
    let head = git::rev_parse(repo, branch).await.ok()?;
    let (ahead, behind) = merging::ahead_behind(repo, &target.sha, &head).await.ok()?;
    let behind = if in_done { 0 } else { behind };
    // Only branches that both moved on can conflict.
    let conflicts = if ahead > 0 && behind > 0 {
        merging::predict_conflicts(repo, &target.sha, &head)
            .await
            .unwrap_or(None)
    } else {
        Some(0)
    };
    // A thread in Done may have no worktree folder any more: then nothing is uncommitted.
    let uncommitted = worktree.exists() && !git::is_clean(worktree).await.unwrap_or(true);
    Some(MergeState {
        target: target.branch.clone(),
        head,
        ahead,
        behind,
        uncommitted,
        conflicts,
    })
}

/// Look at each project's checkout now and then, for a branch that moved
/// outside Muon: the user committed, pulled or switched branches.
pub(super) fn start_watch(inner: Weak<Inner>) {
    tokio::spawn(async move {
        tokio::time::sleep(FIRST_CHECK).await;
        loop {
            let Some(inner) = inner.upgrade() else { return };
            let projects: Vec<Project> = inner
                .projects
                .lock()
                .expect("projects lock")
                .iter()
                .filter(|p| p.is_git)
                .cloned()
                .collect();
            for project in projects {
                inner.check_merges_if_moved(&project).await;
            }
            drop(inner);
            tokio::time::sleep(TARGET_CHECK_INTERVAL).await;
        }
    });
}

impl Engine {
    /// Merge the thread's branch into the branch the project's checkout is on.
    pub async fn merge(&self, agent_id: &str) -> Result<String> {
        let thread = self.inner.thread_of(agent_id)?;
        self.inner.merge_thread(&thread).await
    }

    /// Bring the project branch's new commits into the thread's branch, in
    /// its own worktree, by merging or rebasing as the settings say. The
    /// project's checkout isn't touched. Returns the branch's new commit.
    pub async fn update_thread(&self, agent_id: &str) -> Result<String> {
        let thread = self.inner.thread_of(agent_id)?;
        self.inner.update_thread(&thread).await
    }
}

impl Inner {
    /// Compare `thread`'s branch with the project's, telling the UI when that changed.
    pub(super) async fn check_merge(&self, thread: &Agent) -> Option<MergeState> {
        if !has_own_branch(thread) {
            return None;
        }
        let state = self.merge_state(thread).await;
        if self.merges.is_news(&thread.info.id, &state) {
            let event = AgentEvent::MergeChecked {
                state: state.clone(),
            };
            thread.emit(&self.emitter, event);
        }
        state
    }

    async fn merge_state(&self, thread: &Agent) -> Option<MergeState> {
        let branch = thread.info.branch.as_deref()?;
        let project = self.project(&thread.info.project_id).ok()?;
        let repo = Path::new(&project.path);
        let target = merging::target(repo).await?;
        let in_done = thread.conversation.lock().await.archived;
        compare(repo, &target, branch, &thread.cwd(), in_done).await
    }

    /// Compare `project`'s threads again if its checkout moved since the last
    /// look: every one the first time, then all but those working (compared
    /// when their turns end) and those in Done with nothing to merge (which
    /// moving on can't change).
    pub(super) async fn check_merges_if_moved(&self, project: &Project) {
        let threads = self.threads_on_branches(&project.id);
        if threads.is_empty() {
            return;
        }
        let target = merging::target(Path::new(&project.path)).await;
        let look = self.merges.look(&project.id, &target);
        if look == Look::Same {
            return;
        }
        for thread in threads {
            if thread.status().is_active() {
                continue;
            }
            let in_done = thread.conversation.lock().await.archived;
            if look == Look::First || !in_done || self.merges.has_unmerged(&thread.info.id) {
                self.check_merge(&thread).await;
            }
        }
    }

    /// The project's threads that work on branches of their own.
    fn threads_on_branches(&self, project: &ProjectId) -> Vec<Arc<Agent>> {
        self.agents
            .lock()
            .expect("agents lock")
            .values()
            .filter(|a| &a.info.project_id == project && has_own_branch(a))
            .cloned()
            .collect()
    }

    /// A thread's turn ended, after its leftovers were committed: compare its
    /// branch again, and merge it if the user wants finished threads merged
    /// and nothing stands in the way. A thread working in the project's own
    /// folder may have moved the project's branch instead.
    pub(super) fn after_turn_merges(self: &Arc<Self>, agent: &Arc<Agent>) {
        if !matches!(agent.info.kind, AgentKind::Thread | AgentKind::Fork) || agent.is_retired() {
            return;
        }
        let (inner, thread) = (Arc::clone(self), Arc::clone(agent));
        tokio::spawn(async move {
            if !has_own_branch(&thread) {
                if let Ok(project) = inner.project(&thread.info.project_id) {
                    inner.check_merges_if_moved(&project).await;
                }
                return;
            }
            let Some(state) = inner.check_merge(&thread).await else {
                return;
            };
            let when = WhenFinished::from_setting(inner.prefs().str(keys::WHEN_FINISHED));
            let shared = inner.project_with_people(&thread.info.project_id).is_some();
            // Only a turn that ended well, with nothing more queued.
            let finished = thread.status() == AgentStatus::Idle && !thread.is_busy();
            if finished && merges_on_its_own(when, &state, shared) {
                inner.merge_on_its_own(&thread, &state).await;
            }
        });
    }

    /// A merge that fails leaves the bar offering it, and says why here.
    async fn merge_on_its_own(self: &Arc<Self>, thread: &Agent, state: &MergeState) {
        if let Err(e) = self.merge_thread(thread).await {
            let message = format!("Couldn't merge into {} on its own: {e:#}", state.target);
            thread.emit(&self.emitter, AgentEvent::Notice { message });
        }
    }

    /// Merge `thread`'s branch into the project's checkout, running the
    /// user's hooks as git does, and say so in the thread. Then compare the
    /// project's threads again: the merged one has nothing left, and the
    /// others may be behind.
    async fn merge_thread(self: &Arc<Self>, thread: &Agent) -> Result<String> {
        let branch = thread
            .info
            .branch
            .as_deref()
            .ok_or_else(|| anyhow!("This thread isn't on its own branch"))?;
        let worktree = thread.cwd();
        // A thread in Done may have had its (clean) worktree folder removed.
        if worktree.exists() && !git::is_clean(&worktree).await? {
            bail!("Commit the thread's changes before merging");
        }
        let project = self.project(&thread.info.project_id)?;
        // The user's merge into their own checkout runs their hooks, as git does.
        let merged = {
            let _one_at_a_time = self.merges.merging.lock().await;
            git::merge(Path::new(&project.path), branch, Hooks::User).await?
        };
        let into = git::current_branch(Path::new(&project.path))
            .await
            .unwrap_or_else(|| "the project's checkout".to_owned());
        let message = format!("Merged into {into}");
        thread.emit(&self.emitter, AgentEvent::Notice { message });
        self.after_merge(thread, branch);
        self.check_merge(thread).await;
        self.check_merges_if_moved(&project).await;
        Ok(merged)
    }

    async fn update_thread(&self, thread: &Agent) -> Result<String> {
        let branch = thread
            .info
            .branch
            .as_deref()
            .filter(|_| has_own_branch(thread))
            .ok_or_else(|| anyhow!("This thread isn't on its own branch"))?;
        if thread.is_busy() {
            bail!("The agent is working. Update once it's done.");
        }
        let worktree = thread.cwd();
        if !worktree.exists() {
            bail!("Reopen the thread first: its worktree folder was cleaned up.");
        }
        let project = self.project(&thread.info.project_id)?;
        let repo = Path::new(&project.path);
        let target = merging::target(repo)
            .await
            .ok_or_else(|| anyhow!("The project's checkout isn't on a branch"))?;
        let (_, behind) = merging::ahead_behind(repo, &target.sha, branch).await?;
        if behind == 0 {
            return git::rev_parse(repo, branch).await;
        }
        let how = match self.prefs().str(keys::UPDATE_WITH) {
            "rebase" => UpdateWith::Rebase,
            _ => UpdateWith::Merge,
        };
        let head = merging::update(&worktree, &target.branch, how).await?;
        let commits = match behind {
            1 => "1 new commit".to_owned(),
            n => format!("{n} new commits"),
        };
        let message = format!("Brought in {commits} from {}", target.branch);
        thread.emit(&self.emitter, AgentEvent::Notice { message });
        // Its files changed between turns; it should know before it edits them.
        let note = format!(
            "[Muon] The user brought {commits} from `{}` into this branch ({}). Your worktree has them now.",
            target.branch,
            match how {
                UpdateWith::Merge => "merged",
                UpdateWith::Rebase => "rebased onto it",
            }
        );
        self.leave_note(&thread.info.id, note);
        self.check_merge(thread).await;
        Ok(head)
    }

    /// What a thread's changes are shown against: where it started, or the
    /// newest commit of the project's branch it has in its history since then
    /// (from an Update, a merge the agent made, or its own work merged in), so
    /// that's never shown as its own work. Changes then show what merging
    /// would bring.
    pub(super) async fn diff_base(&self, thread: &Agent, start: &str) -> String {
        let Some(branch) = thread
            .info
            .branch
            .as_deref()
            .filter(|_| has_own_branch(thread))
        else {
            return start.to_owned();
        };
        let Ok(project) = self.project(&thread.info.project_id) else {
            return start.to_owned();
        };
        let repo = Path::new(&project.path);
        let Some(target) = merging::target(repo).await else {
            return start.to_owned();
        };
        match merging::merge_base(repo, &target.sha, branch).await {
            Ok(base) if base != start && merging::is_ancestor(repo, start, &base).await => base,
            _ => start.to_owned(),
        }
    }
}

/// A thread (not a subagent or context agent) with a branch of its own.
fn has_own_branch(agent: &Agent) -> bool {
    matches!(agent.info.kind, AgentKind::Thread | AgentKind::Fork) && agent.info.branch.is_some()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::runner::{Action, Command};

    fn state(ahead: u32, behind: u32, uncommitted: bool, conflicts: Option<u32>) -> MergeState {
        MergeState {
            target: "main".into(),
            head: "abc".into(),
            ahead,
            behind,
            uncommitted,
            conflicts,
        }
    }

    #[test]
    fn merges_on_its_own_only_when_asked_and_nothing_stands_in_the_way() {
        let clean = state(2, 1, false, Some(0));
        assert!(merges_on_its_own(WhenFinished::Merge, &clean, false));
        assert!(!merges_on_its_own(WhenFinished::Ask, &clean, false));
        assert!(!merges_on_its_own(WhenFinished::DontAsk, &clean, false));
        // An approver merges in a shared project.
        assert!(!merges_on_its_own(WhenFinished::Merge, &clean, true));
        for blocked in [
            state(0, 1, false, Some(0)),
            state(2, 1, true, Some(0)),
            state(2, 1, false, Some(1)),
            state(2, 1, false, None),
        ] {
            assert!(
                !merges_on_its_own(WhenFinished::Merge, &blocked, false),
                "{blocked:?}"
            );
        }
    }

    #[test]
    fn the_setting_reads_as_ask_unless_it_says_otherwise() {
        assert_eq!(WhenFinished::from_setting("merge"), WhenFinished::Merge);
        assert_eq!(WhenFinished::from_setting("never"), WhenFinished::DontAsk);
        assert_eq!(WhenFinished::from_setting("ask"), WhenFinished::Ask);
        assert_eq!(WhenFinished::from_setting("bogus"), WhenFinished::Ask);
    }

    #[test]
    fn only_changes_are_news() {
        let watch = MergeWatch::default();
        let thread: AgentId = "t1".into();
        // A new thread with nothing to merge says nothing.
        assert!(!watch.is_news(&thread, &Some(state(0, 0, false, Some(0)))));
        assert!(watch.is_news(&thread, &Some(state(1, 0, false, Some(0)))));
        assert!(!watch.is_news(&thread, &Some(state(1, 0, false, Some(0)))));
        // Merged: back to even, which is news now.
        assert!(watch.is_news(&thread, &Some(state(0, 0, false, Some(0)))));
        assert!(watch.is_news(&thread, &None));

        assert!(!watch.has_unmerged(&thread));
        assert!(watch.is_news(&thread, &Some(state(2, 0, false, Some(0)))));
        assert!(watch.has_unmerged(&thread));

        let project: ProjectId = "p".into();
        let main = Some(Target {
            branch: "main".into(),
            sha: "a".into(),
        });
        assert_eq!(watch.look(&project, &main), Look::First);
        assert_eq!(watch.look(&project, &main), Look::Same);
        assert_eq!(watch.look(&project, &None), Look::Moved);
    }

    #[test]
    fn updating_and_merging_are_an_approvers_to_do() {
        // docs/multiplayer/protocol.md §4.2.
        for command in [
            Command::Merge {
                agent_id: "t".into(),
            },
            Command::UpdateThread {
                agent_id: "t".into(),
            },
        ] {
            assert_eq!(command.action(), Action::Approve);
        }
    }
}
