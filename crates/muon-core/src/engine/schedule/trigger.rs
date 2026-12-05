//! Whether a schedule's trigger is met, given what each thread it waits for
//! is doing and the time. Pure, so every rule is tested on its own.

use crate::protocol::{AgentId, Millis, ScheduleCondition, WaitFor};

use super::clock;

/// A time that passed more than this long before Muon noticed (it was closed,
/// or the computer slept) asks the user instead of starting on its own.
pub(crate) const STALE_AFTER: Millis = 60 * 60 * 1000;

/// Where a thread the schedule waits for is, for the trigger.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum DepState {
    /// Working, waiting on the user, or between steps.
    Running,
    /// Idle after a finished turn with no subagent running, or moved to Done.
    Done,
    Failed,
    /// Stopped by the user, or interrupted when Muon closed.
    Stopped,
    /// Itself a scheduled thread that hasn't started.
    Scheduled,
    Deleted,
}

impl DepState {
    /// The word the agent and the user read.
    pub fn label(self) -> &'static str {
        match self {
            Self::Running => "running",
            Self::Done => "done",
            Self::Failed => "failed",
            Self::Stopped => "stopped",
            Self::Scheduled => "scheduled",
            Self::Deleted => "deleted",
        }
    }
}

#[derive(Debug, Clone)]
pub(crate) struct Dep {
    pub id: AgentId,
    pub title: String,
    pub state: DepState,
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Verdict {
    /// Every condition holds: start now. `reason` says why, e.g. "UI refactor finished".
    Ready {
        reason: String,
    },
    Waiting,
    /// Needs the user. `hold`: keep waiting for them even once the trigger
    /// would be met (a time that passed while Muon was closed).
    Blocked {
        reason: String,
        hold: bool,
    },
}

/// What the scheduler learns from one look at a schedule.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Evaluation {
    pub verdict: Verdict,
    /// Threads it waited for that were deleted: dropped from the trigger, with a notice.
    pub deleted: Vec<AgentId>,
}

/// Look at `trigger` now. `dep` describes a thread it waits for; `last_check`
/// is when the scheduler last looked (0 at launch), to tell a time that came
/// while Muon watched from one it slept through.
pub(crate) fn evaluate(
    trigger: &[ScheduleCondition],
    dep: impl Fn(&str) -> Dep,
    now: Millis,
    last_check: Millis,
) -> Evaluation {
    let mut deleted = Vec::new();
    let mut ready = Vec::new();
    let mut waiting = false;
    for condition in trigger {
        let verdict = match condition {
            ScheduleCondition::AfterThreads { thread_ids, when } => {
                let deps: Vec<Dep> = thread_ids.iter().map(|id| dep(id)).collect();
                deleted.extend(
                    deps.iter()
                        .filter(|d| d.state == DepState::Deleted)
                        .map(|d| d.id.clone()),
                );
                after_threads(&deps, *when)
            }
            ScheduleCondition::At { time } => at(*time, now, last_check),
        };
        match verdict {
            Verdict::Ready { reason } => ready.push(reason),
            Verdict::Waiting => waiting = true,
            blocked @ Verdict::Blocked { .. } => {
                return Evaluation {
                    verdict: blocked,
                    deleted,
                };
            }
        }
    }
    let verdict = if waiting || ready.is_empty() {
        Verdict::Waiting
    } else {
        Verdict::Ready {
            reason: ready.join(", and "),
        }
    };
    Evaluation { verdict, deleted }
}

fn after_threads(deps: &[Dep], when: WaitFor) -> Verdict {
    let live: Vec<&Dep> = deps
        .iter()
        .filter(|d| d.state != DepState::Deleted)
        .collect();
    if live.is_empty() {
        return blocked("Every thread it waited for was deleted");
    }
    let done: Vec<&Dep> = live
        .iter()
        .copied()
        .filter(|d| d.state == DepState::Done)
        .collect();
    let ended_badly: Vec<&Dep> = live
        .iter()
        .copied()
        .filter(|d| matches!(d.state, DepState::Failed | DepState::Stopped))
        .collect();
    match when {
        WaitFor::AllDone => {
            if let Some(first) = ended_badly.first() {
                return blocked(&format!("{} {}", quoted(first), ended(first.state)));
            }
            if done.len() == live.len() {
                return Verdict::Ready {
                    reason: finished(&done),
                };
            }
        }
        WaitFor::AnyDone => {
            if !done.is_empty() {
                return Verdict::Ready {
                    reason: finished(&done),
                };
            }
            if ended_badly.len() == live.len() {
                return blocked(&format!(
                    "None of the threads it waited for finished: {}",
                    ended_badly
                        .iter()
                        .map(|d| format!("{} {}", quoted(d), ended(d.state)))
                        .collect::<Vec<_>>()
                        .join(", ")
                ));
            }
        }
    }
    Verdict::Waiting
}

fn at(time: Millis, now: Millis, last_check: Millis) -> Verdict {
    if now < time {
        return Verdict::Waiting;
    }
    let slept_through = time > last_check && now.saturating_sub(time) > STALE_AFTER;
    if slept_through {
        return Verdict::Blocked {
            reason: format!(
                "Its time, {}, passed while Muon was closed",
                clock::format_time(time)
            ),
            hold: true,
        };
    }
    Verdict::Ready {
        reason: format!("it's {}", clock::format_time(time)),
    }
}

fn blocked(reason: &str) -> Verdict {
    Verdict::Blocked {
        reason: reason.to_owned(),
        hold: false,
    }
}

fn ended(state: DepState) -> &'static str {
    match state {
        DepState::Failed => "failed",
        _ => "was stopped",
    }
}

fn quoted(dep: &Dep) -> String {
    format!("“{}”", dep.title)
}

/// "UI refactor finished", "UI refactor and Theme fixes finished", "3 threads finished".
fn finished(done: &[&Dep]) -> String {
    match done {
        [one] => format!("{} finished", one.title),
        [a, b] => format!("{} and {} finished", a.title, b.title),
        many => format!("{} threads finished", many.len()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: Millis = 10 * STALE_AFTER;

    fn deps(states: &[(&'static str, DepState)]) -> impl Fn(&str) -> Dep {
        let states = states.to_vec();
        move |id: &str| {
            let state = states
                .iter()
                .find(|(i, _)| *i == id)
                .map_or(DepState::Deleted, |(_, s)| *s);
            Dep {
                id: id.to_owned(),
                title: format!("T{id}"),
                state,
            }
        }
    }

    fn after(ids: &[&str], when: WaitFor) -> ScheduleCondition {
        ScheduleCondition::AfterThreads {
            thread_ids: ids.iter().map(|s| s.to_string()).collect(),
            when,
        }
    }

    fn verdict(trigger: &[ScheduleCondition], states: &[(&'static str, DepState)]) -> Verdict {
        evaluate(trigger, deps(states), NOW, NOW - 1000).verdict
    }

    #[test]
    fn all_done_waits_for_every_thread() {
        let trigger = [after(&["a", "b"], WaitFor::AllDone)];
        let running = [("a", DepState::Done), ("b", DepState::Running)];
        assert_eq!(verdict(&trigger, &running), Verdict::Waiting);
        let both = [("a", DepState::Done), ("b", DepState::Done)];
        assert_eq!(
            verdict(&trigger, &both),
            Verdict::Ready {
                reason: "Ta and Tb finished".into()
            }
        );
        let queued = [("a", DepState::Done), ("b", DepState::Scheduled)];
        assert_eq!(verdict(&trigger, &queued), Verdict::Waiting);
    }

    #[test]
    fn any_done_starts_after_the_first() {
        let trigger = [after(&["a", "b"], WaitFor::AnyDone)];
        let one = [("a", DepState::Running), ("b", DepState::Done)];
        assert_eq!(
            verdict(&trigger, &one),
            Verdict::Ready {
                reason: "Tb finished".into()
            }
        );
        // One failing doesn't block while another may still finish.
        let failing = [("a", DepState::Failed), ("b", DepState::Running)];
        assert_eq!(verdict(&trigger, &failing), Verdict::Waiting);
        let all_failed = [("a", DepState::Failed), ("b", DepState::Stopped)];
        assert!(matches!(
            verdict(&trigger, &all_failed),
            Verdict::Blocked { hold: false, .. }
        ));
    }

    #[test]
    fn a_failed_or_stopped_dependency_blocks_all_done() {
        let trigger = [after(&["a", "b"], WaitFor::AllDone)];
        let failed = [("a", DepState::Done), ("b", DepState::Failed)];
        assert_eq!(
            verdict(&trigger, &failed),
            Verdict::Blocked {
                reason: "“Tb” failed".into(),
                hold: false
            }
        );
        let stopped = [("a", DepState::Stopped), ("b", DepState::Running)];
        assert_eq!(
            verdict(&trigger, &stopped),
            Verdict::Blocked {
                reason: "“Ta” was stopped".into(),
                hold: false
            }
        );
    }

    #[test]
    fn deleted_dependencies_are_dropped() {
        let trigger = [after(&["a", "gone"], WaitFor::AllDone)];
        let evaluation = evaluate(&trigger, deps(&[("a", DepState::Done)]), NOW, NOW);
        assert_eq!(evaluation.deleted, vec!["gone".to_string()]);
        assert_eq!(
            evaluation.verdict,
            Verdict::Ready {
                reason: "Ta finished".into()
            }
        );

        let evaluation = evaluate(&trigger, deps(&[]), NOW, NOW);
        assert_eq!(evaluation.deleted.len(), 2);
        assert!(matches!(evaluation.verdict, Verdict::Blocked { .. }));
    }

    #[test]
    fn a_time_starts_it_once_it_comes() {
        let trigger = [ScheduleCondition::At { time: NOW + 1 }];
        assert_eq!(verdict(&trigger, &[]), Verdict::Waiting);
        let trigger = [ScheduleCondition::At { time: NOW - 5000 }];
        assert!(matches!(verdict(&trigger, &[]), Verdict::Ready { .. }));
    }

    #[test]
    fn a_time_slept_through_asks_the_user() {
        let long_ago = NOW - 2 * STALE_AFTER;
        let trigger = [ScheduleCondition::At { time: long_ago }];
        // Muon just launched: it never saw that time come.
        let evaluation = evaluate(&trigger, deps(&[]), NOW, 0);
        assert!(matches!(
            evaluation.verdict,
            Verdict::Blocked { hold: true, .. }
        ));
        // It watched the time pass, waiting for a thread: no reason to ask.
        let both = [
            ScheduleCondition::At { time: long_ago },
            after(&["a"], WaitFor::AllDone),
        ];
        let evaluation = evaluate(&both, deps(&[("a", DepState::Done)]), NOW, NOW - 1000);
        assert!(matches!(evaluation.verdict, Verdict::Ready { .. }));
    }

    #[test]
    fn every_condition_must_hold() {
        let trigger = [
            after(&["a"], WaitFor::AllDone),
            ScheduleCondition::At { time: NOW + 60_000 },
        ];
        assert_eq!(
            verdict(&trigger, &[("a", DepState::Done)]),
            Verdict::Waiting
        );
        let trigger = [
            after(&["a"], WaitFor::AllDone),
            ScheduleCondition::At { time: NOW - 60_000 },
        ];
        let Verdict::Ready { reason } = verdict(&trigger, &[("a", DepState::Done)]) else {
            panic!("not ready")
        };
        assert!(reason.starts_with("Ta finished, and it's "));
    }
}
