//! Merge and Update go through the thread's agent. Merge asks it to do the
//! whole job: commit, bring the project's branch in and resolve conflicts,
//! run the checks, then merge its branch into the project's checkout, the
//! way Muon's own merge did, and records a pending request
//! (`MergeRequested`). While that turn runs, the few git commands the merge
//! needs in the checkout run without asking ([`Inner::merge_allows`]). When
//! the turn ends, Muon checks whether the branch is on the target now and
//! records how it went. A new message, a stop or Cancel drops the request,
//! and a restart checks it once. Update only asks: nothing reaches the
//! checkout.

use std::path::Path;
use std::sync::Arc;

use anyhow::{Result, anyhow, bail};

use super::{MergeWatch, has_own_branch};
use crate::chamber::{ChamberError, ErrorCode};
use crate::engine::agent::{Agent, UserMessage};
use crate::engine::{Engine, Inner};
use crate::git::{self, merging};
use crate::permissions;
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

    fn request(&self, thread: &str) -> Option<Request> {
        let requests = self.requests.lock().expect("merge watch lock");
        requests.get(thread).cloned()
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

    /// Cancel on "Merging…": a request still waiting for its turn is
    /// withdrawn, and one already running is stopped, since that turn's
    /// job is the merge.
    pub fn cancel_merge(&self, agent_id: &str) -> Result<()> {
        let thread = self.inner.thread_of(agent_id)?;
        let Some(request) = self.inner.merges.take_request(&thread.info.id) else {
            return Ok(());
        };
        self.inner
            .end_request(&thread, dropped(MergeDropped::Cancelled));
        match request.queued {
            Some(message_id) if thread.withdraw(&message_id) => {
                thread.emit(
                    &self.inner.emitter,
                    AgentEvent::MessageCancelled { message_id },
                );
                Ok(())
            }
            _ => self.cancel(&thread.info.id),
        }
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
        let checkout = self.project(project)?.path;
        let branch = thread.info.branch.as_deref().unwrap_or_default();
        let text = merge_request(&target.branch, &checkout, branch);
        let message = self.sent_by(project, by.clone(), text)?;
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

    /// Whether `command`, run by `agent`, is one of the git commands its
    /// merge needs in the project's checkout: only for the thread's own
    /// agent, once the request's turn has started (not while it waits
    /// behind another), and while whoever clicked may still merge. Any other
    /// command, or any command another time, is judged as usual.
    pub(in crate::engine) fn merge_allows(&self, agent: &Agent, command: &str) -> bool {
        let Some(request) = self.merges.request(&agent.info.id) else {
            return false;
        };
        let waiting = request
            .queued
            .as_ref()
            .is_some_and(|id| agent.is_waiting(id));
        let project = &agent.info.project_id;
        let (Some(branch), Ok(project_info)) =
            (agent.info.branch.as_deref(), self.project(project))
        else {
            return false;
        };
        !waiting
            && self.may_merge(project, request.by.as_ref())
            && permissions::is_one_of(command, &checkout_commands(&project_info.path, branch))
    }

    /// `thread`'s turn ended with nothing more queued: finish its pending
    /// merge request, if it has one. Whether it had one.
    pub(super) async fn finish_merge_request(self: &Arc<Self>, thread: &Agent) -> bool {
        let Some(request) = self.merges.take_request(&thread.info.id) else {
            return false;
        };
        let cut_off = thread.status() != AgentStatus::Idle;
        let end = self.request_end(thread, &request, cut_off).await;
        self.end_request(thread, end);
        true
    }

    /// Merge requests still pending when Muon last closed are checked once:
    /// merged if the branch is on the target, dropped if their turn was cut
    /// off, and otherwise left saying why.
    pub(in crate::engine) fn resume_merge_requests(
        self: &Arc<Self>,
        interrupted: &[(AgentId, AgentId)],
    ) {
        for (id, request) in self.merges.take_all() {
            let Ok(thread) = self.agent(&id) else {
                continue;
            };
            let cut_off = interrupted.iter().any(|(t, _)| *t == id);
            let inner = Arc::clone(self);
            tokio::spawn(async move {
                let end = inner.request_end(&thread, &request, cut_off).await;
                inner.end_request(&thread, end);
            });
        }
    }

    /// How a request whose turn is over went: merged when the branch is on
    /// the target now, however the turn ended (the agent may have merged
    /// before it stopped); otherwise dropped if the turn was cut off, or
    /// left saying what's in the way.
    async fn request_end(
        self: &Arc<Self>,
        thread: &Agent,
        request: &Request,
        cut_off: bool,
    ) -> MergeRequestEnd {
        if let Some(head) = self.merged_into(thread, &request.target).await {
            self.after_thread_merged(thread, &request.target).await;
            return MergeRequestEnd::Merged { head };
        }
        if cut_off {
            self.check_merge(thread).await;
            return dropped(MergeDropped::Stopped);
        }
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
        if not_ready.is_some() || state.conflicts.unwrap_or(0) > 0 || state.uncommitted {
            return left(not_ready, None);
        }
        let not_merged = format!("The agent didn't merge it into {}", request.target);
        left(None, Some(not_merged))
    }

    /// The commit `target` is on, when `thread`'s branch is in its history
    /// and nothing in its worktree is left uncommitted.
    async fn merged_into(&self, thread: &Agent, target: &str) -> Option<String> {
        let branch = thread.info.branch.as_deref()?;
        let project = self.project(&thread.info.project_id).ok()?;
        let repo = Path::new(&project.path);
        let head = git::rev_parse(repo, branch).await.ok()?;
        let worktree = thread.cwd();
        // A thread in Done may have no worktree folder: then nothing is uncommitted.
        if worktree.exists() && !git::is_clean(&worktree).await.unwrap_or(false) {
            return None;
        }
        if !merging::is_ancestor(repo, &head, target).await {
            return None;
        }
        git::rev_parse(repo, target).await.ok()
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

/// What the agent is asked on Merge: the whole job, the merge into the
/// checkout included, done the way Muon's own merge was (`git merge --no-ff`,
/// "Merge <branch>") so history looks the same. Each boundary says why.
fn merge_request(target: &str, checkout: &str, branch: &str) -> String {
    let git = format!("git -C {}", shell_word(checkout));
    format!(
        "Merge this branch into `{target}` yourself. The user clicked Merge, so this is them asking \
         you to merge into their checkout at {checkout}.\n\
         \n\
         1. Commit any uncommitted work here.\n\
         2. Merge `{target}` into your branch here in your worktree and resolve any conflicts.\n\
         3. Run the project's checks if you know them, and fix what fails.\n\
         4. Run `{git} branch --show-current`. Merge only if it prints `{target}`: the user picked \
         that branch.\n\
         5. Run `{git} status --porcelain --untracked-files=no`. Merge only if it prints nothing: \
         anything it lists is the user's own work. Never commit, stash, discard or overwrite it; \
         stop and say so.\n\
         6. Run `{git} merge --no-ff -m \"Merge {branch}\" {branch}`, the way Muon merges. If it \
         conflicts, run `{git} merge --abort` so their checkout isn't left half-merged, and fix it \
         on your branch instead.\n\
         7. Reply with the merge commit from `{git} rev-parse HEAD`.\n\
         \n\
         Don't force anything, rewrite history or touch any other branch: they're the user's. If \
         you can't merge, say \"Not ready:\" and why."
    )
}

/// The git commands `merge_request` gives the agent for the checkout, as
/// the words that run: allowed without asking during its turn.
fn checkout_commands(checkout: &str, branch: &str) -> Vec<Vec<String>> {
    let message = format!("Merge {branch}");
    let tails: [&[&str]; 5] = [
        &["branch", "--show-current"],
        &["status", "--porcelain", "--untracked-files=no"],
        &["merge", "--no-ff", "-m", &message, branch],
        &["merge", "--abort"],
        &["rev-parse", "HEAD"],
    ];
    tails
        .iter()
        .map(|tail| {
            let head = ["git", "-C", checkout];
            head.iter()
                .chain(tail.iter())
                .map(|w| (*w).to_owned())
                .collect()
        })
        .collect()
}

/// `word` as one shell word: as it is when that's safe, else single-quoted.
fn shell_word(word: &str) -> String {
    let plain = |c: char| c.is_ascii_alphanumeric() || "-_./:@+,".contains(c);
    if !word.is_empty() && word.chars().all(plain) {
        word.to_owned()
    } else {
        format!("'{}'", word.replace('\'', "'\\''"))
    }
}

/// What the agent is asked on Update.
/// Rebasing rewrites the thread's commits, which the system prompt otherwise
/// rules out, so that message says it's the user's choice and for which branch.
fn update_request(target: &str, rebase: bool) -> String {
    let how = match rebase {
        true => format!(
            "the user chose rebasing for this branch, so rebase your branch onto `{target}` \
             (only your branch, never `{target}` or any other); rewriting its history this once is \
             what they asked for. Do it"
        ),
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_merge_request_spells_out_the_safe_way_and_its_commands_are_allowed() {
        let merge = merge_request("develop", "/Users/me/My App", "muon/fix-ab12");
        assert!(merge.starts_with("Merge this branch into `develop` yourself."));
        assert!(
            merge.contains(
                "this is them asking you to merge into their checkout at /Users/me/My App"
            )
        );
        assert!(merge.contains("Commit any uncommitted work here"));
        assert!(merge.contains("Merge `develop` into your branch here in your worktree"));
        assert!(merge.contains("Never commit, stash, discard or overwrite it"));
        assert!(merge.contains("Don't force anything, rewrite history or touch any other branch"));
        assert!(merge.contains("\"Not ready:\""));
        // Every command it names in the checkout is one the turn allows, as quoted.
        let allowed = checkout_commands("/Users/me/My App", "muon/fix-ab12");
        let named: Vec<&str> = merge
            .split('`')
            .skip(1)
            .step_by(2)
            .filter(|c| c.starts_with("git -C"))
            .collect();
        assert_eq!(named.len(), 5);
        for command in named {
            assert!(permissions::is_one_of(command, &allowed), "{command}");
        }
        assert!(merge.contains(
            "git -C '/Users/me/My App' merge --no-ff -m \"Merge muon/fix-ab12\" muon/fix-ab12"
        ));
        assert!(!permissions::is_one_of(
            "git -C '/Users/me/My App' merge --no-ff main",
            &allowed
        ));
        assert!(!permissions::is_one_of(
            "git -C '/Users/me/My App' reset --hard",
            &allowed
        ));
        assert_eq!(shell_word("/tmp/repo"), "/tmp/repo");
        assert_eq!(shell_word("/tmp/it's"), "'/tmp/it'\\''s'");
        let update = update_request("main", false);
        assert!(update.contains("merge `main` into your branch here in your worktree"));
        assert!(update.contains("resolve any conflicts"));
        let rebase = update_request("main", true);
        assert!(rebase.starts_with(
            "Bring in `main`'s new commits: the user chose rebasing for this branch, so rebase your \
             branch onto `main` (only your branch, never `main` or any other); rewriting its history \
             this once is what they asked for. Do it here in your worktree"
        ));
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
}
