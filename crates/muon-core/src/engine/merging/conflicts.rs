//! Handing conflicts with the project's branch to the thread's agent. Muon
//! asks on its own when a turn ends with conflicts predicted, and when Merge
//! or Update runs into them: once per commit of the project's branch, so an
//! agent that couldn't resolve them isn't asked again and again. The user
//! can always ask ("Ask the agent to fix"). The agent merges the project's
//! branch into its own, in its worktree; merging back stays the user's click.

use std::path::Path;

use anyhow::{Result, anyhow, bail};

use super::{MergeWatch, has_own_branch};
use crate::engine::agent::{Agent, UserMessage};
use crate::engine::{Engine, Inner};
use crate::git::merging::{self, Target};
use crate::preferences::keys;
use crate::protocol::{AgentEvent, MergeOutcome, MessageMode};

/// Conflicts a thread's agent was asked to resolve.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Asked {
    /// The commit of the project's branch they were with.
    target_head: String,
    /// The agent has finished a turn since: whatever is left, it couldn't resolve.
    tried: bool,
}

impl Asked {
    fn new(target_head: &str) -> Self {
        Self {
            target_head: target_head.to_owned(),
            tried: false,
        }
    }

    /// An ask from before this launch: whatever turn followed has ended.
    pub(super) fn before_launch(target_head: &str) -> Self {
        Self {
            tried: true,
            ..Self::new(target_head)
        }
    }
}

impl MergeWatch {
    /// Records an ask about conflicts with `target_head`, unless `thread`'s
    /// agent was asked about those already: whether to ask.
    fn first_ask(&self, thread: &str, target_head: &str) -> bool {
        let mut asked = self.asked.lock().expect("merge watch lock");
        if asked
            .get(thread)
            .is_some_and(|a| a.target_head == target_head)
        {
            return false;
        }
        asked.insert(thread.to_owned(), Asked::new(target_head));
        true
    }

    /// Records an ask the user made, whatever was asked before.
    fn ask_again(&self, thread: &str, target_head: &str) {
        let mut asked = self.asked.lock().expect("merge watch lock");
        asked.insert(thread.to_owned(), Asked::new(target_head));
    }

    /// `thread` finished a turn with nothing more queued: its agent has tried.
    pub(super) fn turn_ended(&self, thread: &str) {
        let mut asked = self.asked.lock().expect("merge watch lock");
        if let Some(asked) = asked.get_mut(thread) {
            asked.tried = true;
        }
    }

    /// Whether `thread`'s agent already tried to resolve conflicts with `target_head`.
    pub(super) fn unresolved(&self, thread: &str, target_head: &str) -> bool {
        let asked = self.asked.lock().expect("merge watch lock");
        asked
            .get(thread)
            .is_some_and(|a| a.tried && a.target_head == target_head)
    }
}

impl Engine {
    /// "Ask the agent to fix": ask the thread's agent to merge the project's
    /// branch into its own and resolve the conflicts, even if it was asked
    /// before. It runs after whatever the agent is doing.
    pub async fn resolve_conflicts(&self, agent_id: &str) -> Result<()> {
        let thread = self.inner.thread_of(agent_id)?;
        let branch = thread
            .info
            .branch
            .as_deref()
            .filter(|_| has_own_branch(&thread))
            .ok_or_else(|| anyhow!("This thread isn't on its own branch"))?;
        let project = self.inner.project(&thread.info.project_id)?;
        let repo = Path::new(&project.path);
        let target = merging::target(repo)
            .await
            .ok_or_else(|| anyhow!("The project's checkout isn't on a branch"))?;
        // A git too old to predict them can't say how many there are.
        let conflicts = merging::predict_conflicts(repo, &target.sha, branch)
            .await
            .unwrap_or(None);
        if conflicts == Some(0) {
            bail!("Nothing conflicts with {} now", target.branch);
        }
        self.inner.merges.ask_again(&thread.info.id, &target.sha);
        self.inner.send_conflicts(&thread, &target, conflicts)
    }
}

impl Inner {
    /// Conflicts with `target` that a turn's end, Merge or Update found: ask
    /// the agent to resolve them, unless the user turned that off or it was
    /// asked about these already. Whether it was asked.
    pub(super) fn conflicts_found(&self, thread: &Agent, target: &Target, conflicts: u32) -> bool {
        if !self.prefs().bool(keys::FIX_CONFLICTS)
            || !self.merges.first_ask(&thread.info.id, &target.sha)
        {
            return false;
        }
        match self.send_conflicts(thread, target, Some(conflicts)) {
            Ok(()) => true,
            Err(e) => {
                tracing::warn!(
                    "couldn't ask {} to resolve conflicts: {e:#}",
                    thread.info.id
                );
                false
            }
        }
    }

    /// What Merge or Update says about the conflicts it ran into.
    pub(super) fn conflicts_outcome(
        &self,
        thread: &Agent,
        target: &Target,
        conflicts: u32,
    ) -> MergeOutcome {
        let asked = self.conflicts_found(thread, target, conflicts);
        MergeOutcome::Conflicts {
            target: target.branch.clone(),
            conflicts,
            asked,
        }
    }

    /// Ask `thread`'s agent, after whatever it's doing, and say so in the thread.
    fn send_conflicts(
        &self,
        thread: &Agent,
        target: &Target,
        conflicts: Option<u32>,
    ) -> Result<()> {
        let event = AgentEvent::ConflictsSentToAgent {
            target_head: target.sha.clone(),
            message: sent_line(&target.branch, conflicts),
        };
        thread.emit(&self.emitter, event);
        // Muon's own request, not a person's: in a shared project the host runs it.
        let message = UserMessage::from(request(&target.branch, conflicts));
        self.deliver(thread, message, MessageMode::Queue)
    }
}

fn files(n: u32) -> String {
    if n == 1 {
        "1 file".to_owned()
    } else {
        format!("{n} files")
    }
}

/// The thread's line: "Conflicts with main in 2 files: asked the agent to resolve them".
fn sent_line(target: &str, conflicts: Option<u32>) -> String {
    match conflicts {
        Some(n) => format!(
            "Conflicts with {target} in {}: asked the agent to resolve them",
            files(n)
        ),
        None => format!("Conflicts with {target}: asked the agent to resolve them"),
    }
}

/// What the agent is asked: bring `target` in here, resolve, check and
/// commit, and leave the project's checkout alone.
fn request(target: &str, conflicts: Option<u32>) -> String {
    let in_files = conflicts
        .map(|n| format!(" in {}", files(n)))
        .unwrap_or_default();
    format!(
        "Merging this branch into `{target}` would conflict{in_files}. Merge `{target}` into this \
         branch here in your worktree, resolve every conflict, run the project's checks if you know \
         them, and commit the merge. Don't touch the project's own checkout, and don't merge into \
         `{target}` yourself: the user does that."
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_line_and_the_request_name_the_branch_and_the_files() {
        assert_eq!(
            sent_line("main", Some(2)),
            "Conflicts with main in 2 files: asked the agent to resolve them"
        );
        assert_eq!(
            sent_line("develop", Some(1)),
            "Conflicts with develop in 1 file: asked the agent to resolve them"
        );
        assert_eq!(
            sent_line("main", None),
            "Conflicts with main: asked the agent to resolve them"
        );
        let asked = request("main", Some(2));
        assert!(asked.starts_with("Merging this branch into `main` would conflict in 2 files."));
        assert!(asked.contains("Merge `main` into this branch here in your worktree"));
        assert!(asked.contains("run the project's checks"));
        assert!(asked.contains("commit the merge"));
        assert!(asked.contains("Don't touch the project's own checkout"));
    }

    #[test]
    fn the_agent_is_asked_once_per_commit_of_the_branch_unless_the_user_asks() {
        let watch = MergeWatch::default();
        assert!(watch.first_ask("t1", "a"));
        assert!(!watch.first_ask("t1", "a"), "asked already");
        // Still working on it: nothing to say yet.
        assert!(!watch.unresolved("t1", "a"));
        watch.turn_ended("t1");
        assert!(watch.unresolved("t1", "a"));
        assert!(!watch.first_ask("t1", "a"), "never again on its own");
        // The branch moved: new conflicts, a new ask.
        assert!(!watch.unresolved("t1", "b"));
        assert!(watch.first_ask("t1", "b"));
        // The user asks again, whatever was asked.
        watch.turn_ended("t1");
        watch.ask_again("t1", "b");
        assert!(!watch.unresolved("t1", "b"));
        // Other threads are their own.
        assert!(watch.first_ask("t2", "b"));
        watch.forget("t1");
        assert!(watch.first_ask("t1", "b"));
    }
}
