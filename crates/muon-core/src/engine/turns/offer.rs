//! Turn offers (protocol §9.4, §9.9, §10.7): what the host tells people's
//! devices about turns waiting for them, and a client's record of the
//! schedules its person pays for.
//!
//! The hub decides which offers to claim without asking (`runners/offers.rs`):
//! a message its person sent, or a schedule in [`ScheduleRecords`] while
//! `multiplayer.runMySchedules` is on. Anything else is the person's to accept.

use std::collections::BTreeSet;
use std::path::PathBuf;
use std::sync::Mutex;

use super::TurnOffer;
use crate::protocol::{AgentId, MemberId};
use crate::store::write_atomic;

/// What the host asks the Chamber host loop (WP2) to tell people's devices.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TurnNews {
    /// Send `turnOffer` to `member`'s online devices.
    Offer { member: MemberId, offer: TurnOffer },
    /// Send `turnOfferGone` to `member`'s devices: someone claimed or took
    /// over the turn, or it ended before anyone did.
    OfferGone {
        member: MemberId,
        agent_id: AgentId,
        turn: u32,
        claimed_by: Option<MemberId>,
    },
}

/// The scheduled threads this device's person created or confirmed on
/// shared hosts. Their offers are claimed without asking; any other
/// schedule's offer is the person's to accept. Kept across launches,
/// because schedules fire hours later.
pub(crate) struct ScheduleRecords {
    threads: Mutex<BTreeSet<AgentId>>,
    path: PathBuf,
}

impl ScheduleRecords {
    /// The records kept in `path`; none if it's missing or unreadable.
    pub fn open(path: PathBuf) -> Self {
        let threads = std::fs::read(&path)
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default();
        Self {
            threads: Mutex::new(threads),
            path,
        }
    }

    /// This person created or confirmed the scheduled thread `thread`.
    pub fn remember(&self, thread: &str) {
        let mut threads = self.threads.lock().expect("schedules lock");
        if threads.insert(thread.to_owned()) {
            self.save(&threads);
        }
    }

    /// Someone else changed the schedule, and so pays for it now.
    pub fn forget(&self, thread: &str) {
        let mut threads = self.threads.lock().expect("schedules lock");
        if threads.remove(thread) {
            self.save(&threads);
        }
    }

    pub fn contains(&self, thread: &str) -> bool {
        self.threads
            .lock()
            .expect("schedules lock")
            .contains(thread)
    }

    fn save(&self, threads: &BTreeSet<AgentId>) {
        let saved = serde_json::to_vec_pretty(threads)
            .map_err(anyhow::Error::from)
            .and_then(|bytes| write_atomic(&self.path, &bytes, 0o600));
        if let Err(e) = saved {
            tracing::warn!("couldn't save the shared schedules: {e:#}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn schedule_records_survive_a_relaunch() {
        let home = tempfile::tempdir().unwrap();
        let path = home.path().join("shared-schedules.json");
        let records = ScheduleRecords::open(path.clone());
        assert!(!records.contains("t_9"));
        records.remember("t_9");
        assert!(records.contains("t_9"));

        let reopened = ScheduleRecords::open(path.clone());
        assert!(reopened.contains("t_9"));
        reopened.forget("t_9");
        assert!(!ScheduleRecords::open(path).contains("t_9"));
    }
}
