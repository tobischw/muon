//! How long an agent's turn has run, told to it at a few milestones: 30
//! minutes, then each time that doubles. Muon sets no time limit on a turn,
//! so this is a clock, not a countdown. It lets long work be paced, and it
//! says there's no limit, so a long turn isn't taken as a reason to stop.
//!
//! The note joins the newest user message, which hasn't been sent yet, so
//! the history stays append-only and the prompt cache holds. A turn shorter
//! than the first milestone (every scripted run) never gets one.

use std::time::{Duration, Instant};

const FIRST_MILESTONE: Duration = Duration::from_secs(30 * 60);

/// When the agent's current turn started, and the last milestone it was told.
#[derive(Default)]
pub(crate) struct TurnClock {
    started: Option<Instant>,
    told: Option<Duration>,
}

impl TurnClock {
    pub(crate) fn start(&mut self) {
        *self = Self {
            started: Some(Instant::now()),
            told: None,
        };
    }

    /// The note for a milestone passed since the last one told, if any.
    pub(crate) fn note(&mut self) -> Option<String> {
        let reached = milestone(self.started?.elapsed())?;
        if self.told.is_some_and(|told| told >= reached) {
            return None;
        }
        self.told = Some(reached);
        Some(note(reached))
    }

    /// Look started `ago`.
    #[cfg(test)]
    pub(crate) fn pretend_started(&mut self, ago: Duration) {
        self.started = Some(Instant::now() - ago);
    }
}

/// The latest milestone `elapsed` has passed.
fn milestone(elapsed: Duration) -> Option<Duration> {
    if elapsed < FIRST_MILESTONE {
        return None;
    }
    let mut reached = FIRST_MILESTONE;
    while elapsed >= reached * 2 {
        reached *= 2;
    }
    Some(reached)
}

fn note(milestone: Duration) -> String {
    format!(
        "[Muon] This turn started {} ago. There's no time limit: take the time the task needs.",
        spoken(milestone)
    )
}

/// `30 minutes`, `1 hour`, `4 hours`.
fn spoken(duration: Duration) -> String {
    let minutes = duration.as_secs() / 60;
    match minutes {
        m if m < 60 => format!("{m} minutes"),
        60..=119 => "1 hour".into(),
        m => format!("{} hours", m / 60),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MINUTE: Duration = Duration::from_secs(60);

    #[test]
    fn milestones_start_at_half_an_hour_and_double() {
        assert_eq!(milestone(29 * MINUTE), None);
        assert_eq!(milestone(30 * MINUTE), Some(30 * MINUTE));
        assert_eq!(milestone(59 * MINUTE), Some(30 * MINUTE));
        assert_eq!(milestone(61 * MINUTE), Some(60 * MINUTE));
        assert_eq!(milestone(5 * 60 * MINUTE), Some(4 * 60 * MINUTE));
    }

    #[test]
    fn each_milestone_is_told_once() {
        let mut clock = TurnClock::default();
        assert_eq!(clock.note(), None, "not started");
        clock.start();
        assert_eq!(clock.note(), None, "just started");
        clock.pretend_started(31 * MINUTE);
        assert_eq!(
            clock.note().as_deref(),
            Some(
                "[Muon] This turn started 30 minutes ago. There's no time limit: take the time the task needs."
            )
        );
        assert_eq!(clock.note(), None, "told already");
        clock.pretend_started(2 * 60 * MINUTE);
        assert!(clock.note().unwrap().contains("started 2 hours ago"));
        clock.start();
        assert_eq!(clock.note(), None, "a new turn starts over");
    }
}
