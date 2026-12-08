//! Merge and Update go through the thread's agent. Merge asks it to get the
//! branch ready (commit, bring the project's branch in, resolve conflicts,
//! run the checks) and records a pending request (`MergeRequested`). When
//! that turn ends, Muon merges the branch itself if it's clean, so the one
//! write to the user's checkout stays in Muon's own code, with their hooks.
//! Otherwise the request ends saying what's left. A new message, a stop or
//! Cancel drops it, and a restart re-checks it once. Update only asks:
//! nothing reaches the checkout.

use std::sync::Arc;

use anyhow::{Result, anyhow, bail};

use super::{MergeWatch, has_own_branch};
use crate::chamber::{ChamberError, ErrorCode};
use crate::engine::agent::{Agent, UserMessage};
use crate::engine::{Engine, Inner};
use crate::git::merging;
use crate::preferences::keys;
use crate::protocol::{
    AgentEvent, AgentId, AgentStatus, MemberId, MergeDropped, MergeOutcome, MergeRequestEnd,
    MergeState, MessageMode,
};

/// The most of the agent's "Not ready:" line the request's end keeps.
const NOT_READY_CHARS: usize = 200;

/// A merge the user asked for, waiting for the agent's turn to end.
#[derive(Debug, Clone)]
pub(super) struct Request {
    /// The branch it merges into, as it was when the user clicked.
    target: String,
    /// Who clicked, in a shared project.
    by: Option<MemberId>,
    /// The request's message while it waits behind another turn, so Cancel
    /// can withdraw it.
    queued: Option<String>,
}

impl Request {
    pub(super) fn new(target: String, by: Option<MemberId>) -> Self {
        Self {
            target,
            by,
            queued: None,
        }
    }
}

impl MergeWatch {
    /// Records `request` unless `thread` has one pending already: whether it did.
    fn add_request(&self, thread: &str, request: Request) -> bool {
        let mut requests = self.requests.lock().expect("merge watch lock");
        if requests.contains_key(thread) {
            return false;
        }
        requests.insert(thread.to_owned(), request);
        true
    }

    fn set_queued(&self, thread: &str, message_id: String) {
        let mut requests = self.requests.lock().expect("merge watch lock");
        if let Some(request) = requests.get_mut(thread) {
            request.queued = Some(message_id);
        }
    }

    /// Ends `thread`'s pending request here: whoever takes it says how it ended.
    fn take_request(&self, thread: &str) -> Option<Request> {
        let mut requests = self.requests.lock().expect("merge watch lock");
        requests.remove(thread)
    }

    fn take_all(&self) -> Vec<(AgentId, Request)> {
        let mut requests = self.requests.lock().expect("merge watch lock");
        requests.drain().collect()
    }
}

impl Engine {
    /// Merge: ask the thread's agent to get its branch ready, and merge it
    /// into the project's checkout once that turn ends cleanly. The request
    /// waits behind whatever the agent is doing. Clicking again while one
    /// is pending changes nothing.
    pub async fn merge(&self, agent_id: &str) -> Result<MergeOutcome> {
        let thread = self.inner.thread_of(agent_id)?;
        self.inner.request_merge(&thread).await
    }

    /// Cancel on "Preparing the merge…": nothing will be merged, and a
    /// request still waiting for its turn is withdrawn. The agent isn't
    /// stopped if it already started.
    pub fn cancel_merge(&self, agent_id: &str) -> Result<()> {
        let thread = self.inner.thread_of(agent_id)?;
        if let Some(request) = self.inner.merges.take_request(&thread.info.id) {
            if let Some(message_id) = request.queued
                && thread.withdraw(&message_id)
            {
                thread.emit(
                    &self.inner.emitter,
                    AgentEvent::MessageCancelled { message_id },
                );
            }
            self.inner
                .end_request(&thread, dropped(MergeDropped::Cancelled));
        }
        Ok(())
    }

    /// Update: ask the thread's agent to bring the project branch's new
    /// commits into its branch, in its own worktree, merging or rebasing as
    /// the settings say, and to resolve any conflicts. The project's
    /// checkout isn't touched.
    pub async fn update_thread(&self, agent_id: &str) -> Result<MergeOutcome> {
        let thread = self.inner.thread_of(agent_id)?;
        self.inner.request_update(&thread).await
    }
}

impl Inner {
    async fn request_merge(&self, thread: &Agent) -> Result<MergeOutcome> {
        let project = &thread.info.project_id;
        let by = self.author(project);
        self.check_may_merge(project, by.as_ref())?;
        let (target, state) = self.thread_target(thread).await?;
        if state.ahead == 0 && !state.uncommitted {
            bail!("Everything in this thread is on {}", target.branch);
        }
        let message = self.sent_by(project, by.clone(), merge_request(&target.branch))?;
        // Recorded before the message goes out: an idle agent starts at once.
        let id = &thread.info.id;
        let request = Request::new(target.branch.clone(), by.clone());
        if !self.merges.add_request(id, request) {
            return Ok(MergeOutcome::Asked);
        }
        let target = target.branch;
        thread.emit(&self.emitter, AgentEvent::MergeRequested { target, by });
        match self.deliver(thread, message, MessageMode::Queue) {
            Ok(queued) => {
                if let Some(message_id) = queued {
                    self.merges.set_queued(id, message_id);
                }
                Ok(MergeOutcome::Asked)
            }
            Err(error) => {
                if self.merges.take_request(id).is_some() {
                    self.end_request(thread, dropped(MergeDropped::Stopped));
                }
                Err(error)
            }
        }
    }

    async fn request_update(&self, thread: &Agent) -> Result<MergeOutcome> {
        let project = &thread.info.project_id;
        let by = self.author(project);
        self.check_may_merge(project, by.as_ref())?;
        let (target, state) = self.thread_target(thread).await?;
        if state.behind == 0 {
            return Ok(MergeOutcome::Done { head: state.head });
        }
        let rebase = self.prefs().str(keys::UPDATE_WITH) == "rebase";
        let text = update_request(&target.branch, rebase);
        let message = self.sent_by(project, by, text)?;
        self.deliver(thread, message, MessageMode::Queue)?;
        Ok(MergeOutcome::Asked)
    }

    /// The branch the thread's work merges into, and the thread against it.
    async fn thread_target(&self, thread: &Agent) -> Result<(merging::Target, MergeState)> {
        if !has_own_branch(thread) {
            bail!("This thread isn't on its own branch");
        }
        let (target, state) = self
            .merge_state(thread)
            .await
            .ok_or_else(|| anyhow!("The project's checkout isn't on a branch"))?;
        Ok((target, state))
    }

    /// In a shared project, merging and updating take an approver.
    fn check_may_merge(&self, project: &str, by: Option<&MemberId>) -> Result<()> {
        if self.may_merge(project, by) {
            return Ok(());
        }
        let refusal = ChamberError::new(ErrorCode::Forbidden, "Only approvers can merge here");
        Err(refusal.into())
    }

    /// `text` as a message from `by`, who pays for its turn in a shared project.
    fn sent_by(&self, project: &str, by: Option<MemberId>, text: String) -> Result<UserMessage> {
        if let Some(member) = &by
            && self.over_budget(project, member)
        {
            let quota = ChamberError::new(
                ErrorCode::QuotaExceeded,
                "Your daily budget here is used up",
            );
            return Err(quota.into());
        }
        let mut message = UserMessage::from(text);
        message.by = by;
        Ok(message)
    }

    /// Someone sent `thread` a message: a pending merge is off.
    pub(in crate::engine) fn merge_overtaken(&self, thread: &Agent) {
        if self.merges.take_request(&thread.info.id).is_some() {
            self.end_request(thread, dropped(MergeDropped::NewMessage));
        }
    }

    /// `thread`'s turn ended with nothing more queued: finish its pending
    /// merge request, if it has one. Whether it had one.
    pub(super) async fn finish_merge_request(self: &Arc<Self>, thread: &Agent) -> bool {
        let Some(request) = self.merges.take_request(&thread.info.id) else {
            return false;
        };
        let end = match thread.status() {
            AgentStatus::Idle => self.merge_if_ready(thread, &request).await,
            _ => {
                self.check_merge(thread).await;
                dropped(MergeDropped::Stopped)
            }
        };
        self.end_request(thread, end);
        true
    }

    /// Merge requests still pending when Muon last closed: one whose turn
    /// was cut off is dropped, and one whose turn had ended is checked once
    /// and merged if it's ready.
    pub(in crate::engine) fn resume_merge_requests(
        self: &Arc<Self>,
        interrupted: &[(AgentId, AgentId)],
    ) {
        for (id, request) in self.merges.take_all() {
            let Ok(thread) = self.agent(&id) else {
                continue;
            };
            if interrupted.iter().any(|(t, _)| *t == id) {
                self.end_request(&thread, dropped(MergeDropped::Stopped));
                continue;
            }
            let inner = Arc::clone(self);
            tokio::spawn(async move {
                let end = inner.merge_if_ready(&thread, &request).await;
                inner.end_request(&thread, end);
            });
        }
    }

    /// The request's turn ended well: merge if the branch is ahead, nothing
    /// conflicts, nothing is uncommitted, the agent didn't say it isn't ready,
    /// and whoever clicked may still merge here.
    async fn merge_if_ready(
        self: &Arc<Self>,
        thread: &Agent,
        request: &Request,
    ) -> MergeRequestEnd {
        let not_ready = not_ready(&thread.conversation.lock().await.last_reply());
        let Some((target, state)) = self.check_merge_against(thread).await else {
            return left(
                not_ready,
                Some("The project's checkout isn't on a branch".into()),
            );
        };
        if target.branch != request.target {
            let moved = format!(
                "Your checkout is on {} now, not {}",
                target.branch, request.target
            );
            return left(not_ready, Some(moved));
        }
        let clean = state.ahead > 0 && state.conflicts.unwrap_or(0) == 0 && !state.uncommitted;
        if !clean || not_ready.is_some() {
            return left(not_ready, None);
        }
        if !self.may_merge(&thread.info.project_id, request.by.as_ref()) {
            return left(None, Some("Only approvers can merge here".into()));
        }
        match self.merge_into_target(thread).await {
            Ok(head) => MergeRequestEnd::Merged { head },
            Err(error) => left(None, Some(format!("{error:#}"))),
        }
    }

    fn end_request(&self, thread: &Agent, end: MergeRequestEnd) {
        thread.emit(&self.emitter, AgentEvent::MergeRequestEnded { end });
    }
}

fn left(not_ready: Option<String>, error: Option<String>) -> MergeRequestEnd {
    MergeRequestEnd::Left { not_ready, error }
}

fn dropped(reason: MergeDropped) -> MergeRequestEnd {
    MergeRequestEnd::Dropped { reason }
}

/// What the agent is asked on Merge.
fn merge_request(target: &str) -> String {
    format!(
        "Get this ready to merge into `{target}`: commit any uncommitted work, merge `{target}` \
         into your branch here in your worktree, resolve any conflicts, and run the project's \
         checks if you know them, fixing what fails. Don't touch the project's own checkout: \
         Muon merges once you're done. If something is still in the way, say \"Not ready:\" and what."
    )
}

/// What the agent is asked on Update.
fn update_request(target: &str, rebase: bool) -> String {
    let how = match rebase {
        true => format!("rebase your branch onto `{target}`"),
        false => format!("merge `{target}` into your branch"),
    };
    format!(
        "Bring in `{target}`'s new commits: {how} here in your worktree, resolve any conflicts, \
         and run the project's checks if you know them, fixing what fails. Don't touch the \
         project's own checkout."
    )
}

/// What the agent's reply says is still in the way: the rest of its "Not
/// ready:" line (or the line after, when that's all the line says).
fn not_ready(reply: &str) -> Option<String> {
    const MARK: &str = "not ready:";
    let mut lines = reply.lines().map(|line| line.replace('*', ""));
    let rest = lines.find_map(|line| {
        let line = line.trim_start_matches(['#', '>', '-', ' ']).trim();
        let starts = line.len() >= MARK.len()
            && line.is_char_boundary(MARK.len())
            && line[..MARK.len()].eq_ignore_ascii_case(MARK);
        starts.then(|| line[MARK.len()..].trim().to_owned())
    })?;
    let why = match rest.is_empty() {
        true => lines.map(|l| l.trim().to_owned()).find(|l| !l.is_empty()),
        false => Some(rest),
    };
    Some(
        why.unwrap_or_default()
            .chars()
            .take(NOT_READY_CHARS)
            .collect(),
    )
}

/// What a merge into `target` would conflict in, as the bar says it.
pub(super) fn conflicts_with(target: &str, files: usize) -> String {
    match files {
        1 => format!("Conflicts with {target} in 1 file"),
        n => format!("Conflicts with {target} in {n} files"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_requests_name_the_branch_and_stay_out_of_the_checkout() {
        let merge = merge_request("develop");
        assert!(merge.starts_with("Get this ready to merge into `develop`:"));
        assert!(merge.contains("merge `develop` into your branch here in your worktree"));
        assert!(merge.contains("commit any uncommitted work"));
        assert!(merge.contains("Don't touch the project's own checkout"));
        assert!(merge.contains("\"Not ready:\""));
        let update = update_request("main", false);
        assert!(update.contains("merge `main` into your branch here in your worktree"));
        assert!(update.contains("resolve any conflicts"));
        assert!(update_request("main", true).contains("rebase your branch onto `main`"));
    }

    #[test]
    fn the_agent_says_what_isnt_ready() {
        assert_eq!(not_ready("Done. Ready to merge."), None);
        assert_eq!(
            not_ready("Merged main in.\n\nNot ready: the auth tests fail.").as_deref(),
            Some("the auth tests fail.")
        );
        assert_eq!(
            not_ready("**Not ready:** two tests fail").as_deref(),
            Some("two tests fail")
        );
        assert_eq!(
            not_ready("NOT READY:\n\n- `cargo test` fails in auth").as_deref(),
            Some("- `cargo test` fails in auth")
        );
        assert_eq!(not_ready("not ready:").as_deref(), Some(""));
        assert_eq!(
            not_ready(&format!("Not ready: {}", "x".repeat(500))).map(|s| s.len()),
            Some(200)
        );
    }

    #[test]
    fn a_pending_request_is_one_per_thread_until_taken() {
        let watch = MergeWatch::default();
        assert!(watch.add_request("t1", Request::new("main".into(), None)));
        watch.set_queued("t1", "m1".into());
        assert!(!watch.add_request("t1", Request::new("main".into(), None)));
        let taken = watch.take_request("t1").unwrap();
        assert_eq!(taken.queued.as_deref(), Some("m1"));
        assert!(watch.take_request("t1").is_none(), "only one end");
        watch.add_request("t2", Request::new("main".into(), None));
        assert_eq!(watch.take_all().len(), 1);
        assert!(watch.take_request("t2").is_none());
    }

    #[test]
    fn conflicts_read_as_the_bar_says_them() {
        assert_eq!(conflicts_with("main", 1), "Conflicts with main in 1 file");
        assert_eq!(conflicts_with("main", 2), "Conflicts with main in 2 files");
    }
}
