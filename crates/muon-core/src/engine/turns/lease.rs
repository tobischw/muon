//! Who may run a remote turn right now, and who is connected to run one
//! (protocol §9.4, §9.7).
//!
//! A lease is a secret the host hands to the device that claimed a turn:
//! holding it is what lets a session send that turn's steps and tool calls.
//! It stays valid while its holder is connected, and for [`LEASE_GRACE`]
//! after their last device drops, so a reconnect carries on where it left off.

use std::collections::{HashMap, HashSet};
use std::time::Duration;

use super::LeaseId;
use crate::chamber::{ChamberError, ErrorCode};
use crate::protocol::{AgentId, DeviceId, MemberId};

/// How long a turn's lease outlives its holder's connection, and how long a
/// client keeps retrying a host that went away (protocol §12.10).
pub(crate) const LEASE_GRACE: Duration = Duration::from_secs(120);

/// One turn's lease.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Lease {
    pub id: LeaseId,
    /// The thread whose turn it is.
    pub agent_id: AgentId,
    pub turn: u32,
    /// The loop owner: whose Muon runs the turn, on their account.
    pub holder: MemberId,
}

/// Every lease the host gave out, at most one per thread.
#[derive(Debug, Default)]
pub(crate) struct Leases {
    by_id: HashMap<LeaseId, Lease>,
}

impl Leases {
    /// Give `holder` the lease on `agent_id`'s turn, ending any earlier one.
    pub fn grant(&mut self, agent_id: &str, turn: u32, holder: &MemberId) -> LeaseId {
        self.revoke(agent_id);
        // Unguessable: the lease is the only proof of who runs the turn.
        let id = format!("l_{}", uuid::Uuid::new_v4().simple());
        let lease = Lease {
            id: id.clone(),
            agent_id: agent_id.to_owned(),
            turn,
            holder: holder.clone(),
        };
        self.by_id.insert(id.clone(), lease);
        id
    }

    /// The thread lease `id` is for, whoever holds it: for the host's role
    /// check, which comes before the lease check (WP2).
    pub fn thread_of(&self, id: &str) -> Option<AgentId> {
        self.by_id.get(id).map(|lease| lease.agent_id.clone())
    }

    /// The lease `id`, if `member` holds it. A lapsed, revoked or someone
    /// else's lease is `no_lease`, the same answer for each, so a guess
    /// learns nothing.
    pub fn check(&self, id: &str, member: &MemberId) -> Result<&Lease, ChamberError> {
        self.by_id
            .get(id)
            .filter(|lease| &lease.holder == member)
            .ok_or_else(no_lease)
    }

    /// The lease on `agent_id`'s turn, whoever holds it.
    pub fn of_thread(&self, agent_id: &str) -> Option<&Lease> {
        self.by_id.values().find(|lease| lease.agent_id == agent_id)
    }

    /// End the lease on `agent_id`'s turn; later commands with it get `no_lease`.
    pub fn revoke(&mut self, agent_id: &str) -> Option<Lease> {
        let id = self.of_thread(agent_id)?.id.clone();
        self.by_id.remove(&id)
    }

    /// The threads whose turns `member` holds.
    pub fn held_by(&self, member: &MemberId) -> Vec<AgentId> {
        let mut held: Vec<AgentId> = self
            .by_id
            .values()
            .filter(|lease| &lease.holder == member)
            .map(|lease| lease.agent_id.clone())
            .collect();
        held.sort();
        held
    }
}

pub(crate) fn no_lease() -> ChamberError {
    ChamberError::new(
        ErrorCode::NoLease,
        "This turn's lease has lapsed or belongs to another session.",
    )
}

/// Which members have a device connected to the host. Offers go only to
/// people who are online, and a lease's grace starts when its holder's
/// last device drops.
#[derive(Debug, Default)]
pub(crate) struct Online {
    devices: HashMap<MemberId, HashSet<DeviceId>>,
}

impl Online {
    /// A device connected. True if that brought its member online.
    pub fn connect(&mut self, member: &MemberId, device: &DeviceId) -> bool {
        let devices = self.devices.entry(member.clone()).or_default();
        let was_offline = devices.is_empty();
        devices.insert(device.clone());
        was_offline
    }

    /// A device's session ended. True if that was its member's last one.
    pub fn disconnect(&mut self, member: &MemberId, device: &DeviceId) -> bool {
        let Some(devices) = self.devices.get_mut(member) else {
            return false;
        };
        let removed = devices.remove(device);
        if devices.is_empty() {
            self.devices.remove(member);
            return removed;
        }
        false
    }

    pub fn is_online(&self, member: &MemberId) -> bool {
        self.devices.contains_key(member)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ana() -> MemberId {
        "m_ana".into()
    }

    #[test]
    fn only_the_holder_of_a_current_lease_passes_the_check() {
        let mut leases = Leases::default();
        let first = leases.grant("t_1", 1, &ana());
        assert_eq!(leases.check(&first, &ana()).unwrap().turn, 1);
        assert_eq!(
            leases.check(&first, &"m_sam".into()).unwrap_err().code,
            ErrorCode::NoLease
        );
        assert_eq!(
            leases.check("l_guess", &ana()).unwrap_err().code,
            ErrorCode::NoLease
        );

        // A new lease on the same thread ends the old one.
        let second = leases.grant("t_1", 1, &"m_sam".into());
        assert_ne!(first, second);
        assert!(leases.check(&first, &ana()).is_err());
        assert_eq!(leases.of_thread("t_1").unwrap().holder, "m_sam");

        leases.revoke("t_1");
        assert!(leases.check(&second, &"m_sam".into()).is_err());
        assert!(leases.of_thread("t_1").is_none());
    }

    #[test]
    fn leases_are_unguessable_and_listed_per_holder() {
        let mut leases = Leases::default();
        let a = leases.grant("t_2", 1, &ana());
        let b = leases.grant("t_1", 3, &ana());
        assert!(a.len() > 30 && b.len() > 30);
        leases.grant("t_3", 1, &"m_sam".into());
        assert_eq!(leases.held_by(&ana()), vec!["t_1", "t_2"]);
    }

    #[test]
    fn a_member_is_online_while_any_of_their_devices_is() {
        let mut online = Online::default();
        assert!(online.connect(&ana(), &"d_mac".into()));
        assert!(!online.connect(&ana(), &"d_phone".into()));
        assert!(!online.disconnect(&ana(), &"d_mac".into()));
        assert!(online.is_online(&ana()));
        assert!(online.disconnect(&ana(), &"d_phone".into()));
        assert!(!online.is_online(&ana()));
        // A device that never connected changes nothing.
        assert!(!online.disconnect(&ana(), &"d_other".into()));
    }
}
