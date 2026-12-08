//! Starting a scheduled thread: point its worktree at what it builds on,
//! leave it a note about what it waited for, and queue its prompt.

use std::path::Path;
use std::sync::Arc;

use anyhow::Result;

use super::trigger::DepState;
use super::{Inner, clock, dependency_ids, pending_mut};
use crate::engine::agent::{Agent, UserMessage};
use crate::engine::problems;
use crate::git;
use crate::protocol::{AgentEvent, AgentId, ScheduleCondition, ScheduleState};

/// How much of each dependency's last report the note quotes.
const MAX_REPORT_CHARS: usize = 1_500;

/// A thread the scheduled one waited for, as the note describes it.
struct Finished {
    id: AgentId,
    title: String,
    state: DepState,
    branch: Option<String>,
    report: String,
}

/// Where the worktree starts, for the note.
enum Base {
    /// Not a worktree of its own: it works in the project folder.
    InPlace,
    /// The unmerged branch of the one finished dependency that has one.
    Dependency { title: String, branch: String },
    /// The project's checkout as it is now. `unmerged` names finished
    /// dependencies with unmerged branches when there were several.
    Checkout {
        branch: Option<String>,
        unmerged: Vec<String>,
    },
    /// It has work of its own (somehow), so it was left alone.
    Kept,
}

impl Inner {
    /// Start a scheduled thread now. Does nothing if it already started.
    pub(super) async fn fire(self: &Arc<Self>, thread: &Arc<Agent>, reason: String) -> Result<()> {
        let schedule = {
            let mut conversation = thread.conversation.lock().await;
            let Some(schedule) = pending_mut(&mut conversation) else {
                return Ok(());
            };
            schedule.state = ScheduleState::Fired;
            schedule.blocked_reason = None;
            schedule.clone()
        };
        self.schedules.forget(&thread.info.id);
        let finished = self.reports(&schedule.trigger).await;
        let base = self.rebase_worktree(thread, &finished).await;
        thread.emit(&self.emitter, AgentEvent::ScheduleFired { reason });
        self.save(thread).await;
        self.leave_note(&thread.info.id, note(&schedule.trigger, &finished, &base));
        // The run is its payer's turn: in a shared project, their Muon runs it.
        let message = UserMessage {
            by: schedule.payer,
            ..UserMessage::from(schedule.prompt)
        };
        thread.queue_message(message, None)
    }

    /// Each thread the trigger waited for, with its last report.
    async fn reports(&self, trigger: &[ScheduleCondition]) -> Vec<Finished> {
        let mut finished = Vec::new();
        for id in dependency_ids(trigger) {
            let Ok(dep) = self.agent(&id) else { continue };
            let state = self.dep_state(&dep).await;
            let report = dep.conversation.lock().await.last_reply();
            finished.push(Finished {
                id,
                title: dep.title(),
                state,
                branch: dep.info.branch.clone(),
                report,
            });
        }
        finished
    }

    /// Point the (untouched) worktree at what the thread builds on: the
    /// branch of the one finished dependency with commits the project's
    /// checkout doesn't have, else the checkout as it is now (which holds
    /// whatever was merged meanwhile). See docs/scheduled-threads.md.
    async fn rebase_worktree(&self, thread: &Agent, finished: &[Finished]) -> Base {
        if thread.info.branch.is_none() {
            return Base::InPlace;
        }
        let Ok(project) = self.project(&thread.info.project_id) else {
            return Base::Kept;
        };
        let repo = Path::new(&project.path);
        let Ok(head) = git::head(repo).await else {
            return Base::Kept;
        };
        let mut unmerged = Vec::new();
        for dep in finished.iter().filter(|d| d.state == DepState::Done) {
            let Some(branch) = &dep.branch else { continue };
            if git::commit_count(repo, &head, branch).await.unwrap_or(0) > 0 {
                unmerged.push((dep, branch));
            }
        }
        let (target, base) = match unmerged.as_slice() {
            [(dep, branch)] => match git::rev_parse(repo, branch).await {
                Ok(sha) => (
                    sha,
                    Base::Dependency {
                        title: dep.title.clone(),
                        branch: (*branch).clone(),
                    },
                ),
                Err(_) => return Base::Kept,
            },
            several => (
                head,
                Base::Checkout {
                    branch: git::current_branch(repo).await,
                    unmerged: if several.len() > 1 {
                        several.iter().map(|(d, _)| d.title.clone()).collect()
                    } else {
                        Vec::new()
                    },
                },
            ),
        };
        let cwd = thread.cwd();
        let mut conversation = thread.conversation.lock().await;
        let untouched = match &conversation.base_sha {
            Some(start) => {
                git::is_clean(&cwd).await.unwrap_or(false)
                    && git::commit_count(&cwd, start, "HEAD").await.ok() == Some(0)
            }
            None => false,
        };
        if !untouched {
            return Base::Kept;
        }
        if let Err(e) = git::reset_hard(&cwd, &target).await {
            tracing::warn!("couldn't move {}'s worktree: {e:#}", thread.info.id);
            return Base::Kept;
        }
        conversation.base_sha = Some(target);
        base
    }
}

/// What the thread is told when it starts, after its prompt.
fn note(trigger: &[ScheduleCondition], finished: &[Finished], base: &Base) -> String {
    let mut lines = vec![
        "[Scheduled thread] The user scheduled this task to start later; it starts now.".to_owned(),
    ];
    for condition in trigger {
        if let ScheduleCondition::At { time } = condition {
            lines.push(format!("It was set for {}.", clock::format_local(*time)));
        }
    }
    for dep in finished {
        let branch = dep
            .branch
            .as_deref()
            .map(|b| format!(", branch `{b}`"))
            .unwrap_or_default();
        lines.push(String::new());
        lines.push(format!(
            "It waited for the thread “{}” ({}{branch}, id {}). Its last report:",
            dep.title,
            dep.state.label(),
            dep.id
        ));
        lines.push(quote(&dep.report));
    }
    lines.push(String::new());
    lines.push(match base {
        Base::InPlace => "You work in the project folder itself.".to_owned(),
        Base::Dependency { title, branch } => format!(
            "Your worktree starts from `{branch}`, the branch of “{title}”, so its changes are here."
        ),
        Base::Checkout { branch, unmerged } => {
            let from = branch
                .as_deref()
                .map_or("the project's checkout".to_owned(), |b| format!("`{b}`"));
            let mut line = format!("Your worktree starts from {from} as it is now.");
            if !unmerged.is_empty() {
                line.push_str(&format!(
                    " Several threads it waited for have unmerged branches ({}); their \
                     changes aren't here. Say so if the task needs them.",
                    unmerged.join(", ")
                ));
            }
            line
        }
        Base::Kept => "Your worktree was kept as it was.".to_owned(),
    });
    lines.push(problems::UNATTENDED_NOTE.to_owned());
    lines.join("\n")
}

/// `report` as a quote, shortened to its start and end when long.
fn quote(report: &str) -> String {
    let report = report.trim();
    if report.is_empty() {
        return "> (no report)".into();
    }
    let report = crate::tools::truncate_middle(report, MAX_REPORT_CHARS);
    report
        .lines()
        .map(|l| format!("> {l}"))
        .collect::<Vec<_>>()
        .join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::WaitFor;

    #[test]
    fn the_note_quotes_each_report_and_says_where_it_starts() {
        let trigger = [ScheduleCondition::AfterThreads {
            thread_ids: vec!["t_1".into()],
            when: WaitFor::AllDone,
        }];
        let finished = [Finished {
            id: "t_1".into(),
            title: "UI refactor".into(),
            state: DepState::Done,
            branch: Some("muon/ui-refactor-0001".into()),
            report: "Refactored the sidebar.\nAll tests pass.".into(),
        }];
        let base = Base::Dependency {
            title: "UI refactor".into(),
            branch: "muon/ui-refactor-0001".into(),
        };
        let note = note(&trigger, &finished, &base);
        assert!(note.contains("“UI refactor” (done, branch `muon/ui-refactor-0001`, id t_1)"));
        assert!(note.contains("> Refactored the sidebar.\n> All tests pass."));
        assert!(note.contains("starts from `muon/ui-refactor-0001`"));
        assert!(note.ends_with(problems::UNATTENDED_NOTE));
    }
}
