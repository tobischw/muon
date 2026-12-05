//! When to compact: the prompt size that triggers it at this moment, and why.
//!
//! The threshold is the safety net. With smart compaction on, good moments
//! lower it: before a turn starts rather than in its middle, after a pause
//! that outlived the prompt cache (the next request misses the cache anyway,
//! so rewriting the history costs nothing extra), and after a phase of work
//! (several tasks finished since the last compaction).

use std::time::Duration;

use crate::protocol::CompactionReason;

/// Good moments compact once the prompt is past this share of the
/// threshold (3/5).
const SOFT_SHARE: (u64, u64) = (3, 5);
/// At the start of a turn, past this share of the threshold (17/20) the
/// turn would likely cross it, so compacting first keeps the turn whole.
const TURN_START_SHARE: (u64, u64) = (17, 20);
/// Finished tasks since the last compaction that make a phase.
pub(crate) const PHASE_TASKS: usize = 3;

/// Where things stand before a request.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct Moment {
    /// The request answers a new user message (no tool round in between).
    pub turn_start: bool,
    /// Since the agent's last model reply, if it had one.
    pub idle: Option<Duration>,
    /// How long the provider keeps the prompt cached.
    pub cache_ttl: Duration,
    /// Tasks finished since the last compaction.
    pub tasks_done: usize,
}

fn share(threshold: u64, (part, of): (u64, u64)) -> u64 {
    threshold * part / of
}

/// The lower threshold good moments use.
pub(crate) fn soft(threshold: u64) -> u64 {
    share(threshold, SOFT_SHARE)
}

/// The prompt size to compact at now, and why. With `smart` off, always
/// the threshold.
pub(crate) fn trigger(threshold: u64, smart: bool, moment: &Moment) -> (u64, CompactionReason) {
    if !smart {
        return (threshold, CompactionReason::Threshold);
    }
    let cache_expired = moment.idle.is_some_and(|idle| idle > moment.cache_ttl);
    if moment.turn_start && cache_expired {
        return (soft(threshold), CompactionReason::Idle);
    }
    if moment.tasks_done >= PHASE_TASKS {
        return (soft(threshold), CompactionReason::PhaseDone);
    }
    if moment.turn_start {
        return (
            share(threshold, TURN_START_SHARE),
            CompactionReason::TurnStart,
        );
    }
    (threshold, CompactionReason::Threshold)
}

/// How long `context.cacheDuration` keeps a prompt cached.
pub(crate) fn cache_ttl(setting: &str) -> Duration {
    match setting {
        "1h" => Duration::from_secs(60 * 60),
        _ => Duration::from_secs(5 * 60),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const THRESHOLD: u64 = 150_000;

    fn moment() -> Moment {
        Moment {
            cache_ttl: cache_ttl("5m"),
            ..Moment::default()
        }
    }

    #[test]
    fn mid_turn_only_the_threshold_counts() {
        let busy = Moment {
            idle: Some(Duration::from_secs(3600)),
            ..moment()
        };
        assert_eq!(
            trigger(THRESHOLD, true, &busy),
            (THRESHOLD, CompactionReason::Threshold),
            "a long tool call isn't a pause"
        );
    }

    #[test]
    fn a_pause_past_the_cache_compacts_at_the_soft_threshold() {
        let after_lunch = Moment {
            turn_start: true,
            idle: Some(Duration::from_secs(301)),
            ..moment()
        };
        assert_eq!(
            trigger(THRESHOLD, true, &after_lunch),
            (90_000, CompactionReason::Idle)
        );
        let one_hour_cache = Moment {
            cache_ttl: cache_ttl("1h"),
            ..after_lunch
        };
        assert_eq!(
            trigger(THRESHOLD, true, &one_hour_cache).1,
            CompactionReason::TurnStart,
            "the 1h cache is still warm"
        );
    }

    #[test]
    fn turn_starts_come_before_the_middle_of_a_turn() {
        let start = Moment {
            turn_start: true,
            idle: Some(Duration::from_secs(10)),
            ..moment()
        };
        assert_eq!(
            trigger(THRESHOLD, true, &start),
            (127_500, CompactionReason::TurnStart)
        );
        assert!(trigger(THRESHOLD, true, &start).0 < trigger(THRESHOLD, true, &moment()).0);
    }

    #[test]
    fn a_finished_phase_compacts_at_the_soft_threshold() {
        let phase = Moment {
            tasks_done: PHASE_TASKS,
            ..moment()
        };
        assert_eq!(
            trigger(THRESHOLD, true, &phase),
            (90_000, CompactionReason::PhaseDone)
        );
        let two = Moment {
            tasks_done: 2,
            ..moment()
        };
        assert_eq!(
            trigger(THRESHOLD, true, &two).1,
            CompactionReason::Threshold
        );
    }

    #[test]
    fn off_means_only_the_threshold() {
        let everything = Moment {
            turn_start: true,
            idle: Some(Duration::from_secs(9999)),
            tasks_done: 10,
            ..moment()
        };
        assert_eq!(
            trigger(THRESHOLD, false, &everything),
            (THRESHOLD, CompactionReason::Threshold)
        );
    }
}
