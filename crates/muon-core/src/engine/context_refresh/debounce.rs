//! When a project's context refresh runs: changes that arrive close together
//! make one refresh, and only one context agent runs per project at a time.
//! Pure, with time passed in, so it's tested without waiting.

use std::time::Duration;

use crate::protocol::{AgentId, Millis};

/// Wait this long after the latest change before refreshing...
pub const QUIET: Duration = Duration::from_secs(120);
/// ...but no longer than this after the first one, so a steady stream of changes still refreshes.
pub const MAX_WAIT: Duration = Duration::from_secs(10 * 60);

#[derive(Debug, Clone, Copy)]
pub struct Timing {
    pub quiet: Duration,
    pub max_wait: Duration,
}

impl Default for Timing {
    fn default() -> Self {
        Self {
            quiet: QUIET,
            max_wait: MAX_WAIT,
        }
    }
}

/// A major change waiting for a refresh.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Change {
    /// Fits "Updated after …": "merging `muon/fix-tabs`".
    pub reason: String,
    /// The thread that made it, which needs no note about it.
    pub source: Option<AgentId>,
}

#[derive(Debug)]
struct Burst {
    first_at: Millis,
    last_at: Millis,
    changes: Vec<Change>,
}

#[derive(Debug, Default)]
pub struct Debouncer {
    burst: Option<Burst>,
    /// Context agents running for the project, automatic or not.
    running: usize,
}

impl Debouncer {
    pub fn change(&mut self, now: Millis, change: Change) {
        let burst = self.burst.get_or_insert(Burst {
            first_at: now,
            last_at: now,
            changes: Vec::new(),
        });
        burst.last_at = now;
        if !burst.changes.contains(&change) {
            burst.changes.push(change);
        }
    }

    /// When the waiting changes are due; `None` when nothing waits, or a
    /// context agent is running (its end reschedules them).
    pub fn due_at(&self, timing: Timing) -> Option<Millis> {
        let burst = self.burst.as_ref().filter(|_| self.running == 0)?;
        let quiet = burst.last_at + timing.quiet.as_millis() as Millis;
        let cap = burst.first_at + timing.max_wait.as_millis() as Millis;
        Some(quiet.min(cap))
    }

    /// The waiting changes, if they're due now; the refresh then counts as running.
    pub fn start_if_due(&mut self, now: Millis, timing: Timing) -> Option<Vec<Change>> {
        if self.due_at(timing)? > now {
            return None;
        }
        self.running += 1;
        self.burst.take().map(|b| b.changes)
    }

    /// Start a refresh now (the user asked), taking whatever was waiting. `None` while one runs.
    pub fn start_now(&mut self) -> Option<Vec<Change>> {
        if self.running > 0 {
            return None;
        }
        self.running += 1;
        Some(self.burst.take().map(|b| b.changes).unwrap_or_default())
    }

    /// A context agent started outside the schedule (a build).
    pub fn started(&mut self) {
        self.running += 1;
    }

    /// A context agent ended. True when changes are waiting to be scheduled.
    pub fn finished(&mut self) -> bool {
        self.running = self.running.saturating_sub(1);
        self.running == 0 && self.burst.is_some()
    }

    pub fn is_running(&self) -> bool {
        self.running > 0
    }

    /// How many changes wait for the next refresh.
    #[cfg(test)]
    pub fn waiting(&self) -> usize {
        self.burst.as_ref().map_or(0, |burst| burst.changes.len())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const T: Timing = Timing {
        quiet: Duration::from_secs(120),
        max_wait: Duration::from_secs(600),
    };
    const MIN: Millis = 60_000;

    fn change(reason: &str) -> Change {
        Change {
            reason: reason.into(),
            source: None,
        }
    }

    #[test]
    fn changes_close_together_make_one_refresh() {
        let mut d = Debouncer::default();
        d.change(0, change("merging `a`"));
        d.change(MIN, change("merging `b`"));
        assert_eq!(d.due_at(T), Some(3 * MIN), "quiet period restarts");
        assert_eq!(d.start_if_due(2 * MIN, T), None);
        let changes = d.start_if_due(3 * MIN, T).unwrap();
        assert_eq!(changes, vec![change("merging `a`"), change("merging `b`")]);
        assert_eq!(d.due_at(T), None);
        assert!(!d.finished(), "nothing left to do");
    }

    #[test]
    fn a_steady_stream_still_refreshes_after_the_max_wait() {
        let mut d = Debouncer::default();
        for minute in 0..12 {
            d.change(minute * MIN, change(&format!("c{minute}")));
        }
        assert_eq!(d.due_at(T), Some(10 * MIN));
        assert_eq!(d.start_if_due(10 * MIN, T).unwrap().len(), 12);
    }

    #[test]
    fn the_same_change_twice_is_listed_once() {
        let mut d = Debouncer::default();
        d.change(0, change("new commits on `main`"));
        d.change(1, change("new commits on `main`"));
        assert_eq!(d.start_if_due(10 * MIN, T).unwrap().len(), 1);
    }

    #[test]
    fn changes_during_a_run_wait_for_it_and_then_run_once() {
        let mut d = Debouncer::default();
        d.change(0, change("a"));
        d.start_if_due(2 * MIN, T).unwrap();
        d.change(3 * MIN, change("b"));
        d.change(4 * MIN, change("c"));
        assert_eq!(d.due_at(T), None, "one refresh per project at a time");
        assert_eq!(d.start_if_due(60 * MIN, T), None);
        assert!(d.finished(), "the queued changes need scheduling");
        assert_eq!(
            d.start_if_due(6 * MIN, T).unwrap(),
            vec![change("b"), change("c")]
        );
    }

    #[test]
    fn builds_block_refreshes_too() {
        let mut d = Debouncer::default();
        d.started();
        d.change(0, change("a"));
        assert_eq!(d.due_at(T), None);
        assert_eq!(d.start_now(), None);
        assert!(d.finished());
        assert_eq!(d.start_now().unwrap(), vec![change("a")]);
        assert!(d.is_running());
    }
}
