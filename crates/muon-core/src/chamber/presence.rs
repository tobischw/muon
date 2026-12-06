//! Presence (docs/multiplayer/protocol.md §7): who's here on a shared host
//! and where they're looking. It lives in the host's memory only: never in
//! the log or the audit log, and gone when the host stops.
//!
//! The host keeps one entry per device ([`PresenceBook`]), placed in the
//! project its view is in, and [`seen_by`] decides what each member may
//! see of it. A client folds what it hears into the whole list ([`Heard`]),
//! which the hub hands the UI.

use std::collections::{BTreeMap, HashMap};
use std::sync::Mutex;
use std::time::Duration;

use serde::Deserialize;
use tokio::time::Instant;

use super::limits::{Limiter, defaults};
use super::{DeviceId, Directory, MemberId, ProjectId};
use crate::protocol::{AgentId, Millis, PresenceEntry, PresencePlace};

/// How long a device may stay silent before it's gone (§7).
pub const SILENCE: Duration = Duration::from_secs(30);

/// Devices a client keeps of one host's presence: a host is untrusted
/// (§10.7), and no project has more people than this.
const MAX_HEARD: usize = 1024;

/// What a device says about itself (`presence`, §7). No view is idle: here,
/// but not looking at anything.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Report {
    #[serde(default)]
    pub view: Option<PresencePlace>,
    #[serde(default)]
    pub focus: Option<PresencePlace>,
    #[serde(default)]
    pub typing: Option<AgentId>,
}

/// A device's entry, with the project its view is in, which decides who sees it.
#[derive(Debug, Clone, PartialEq)]
pub struct Placed {
    pub entry: PresenceEntry,
    pub project: Option<ProjectId>,
}

/// An update the book took: the device's entry before it, if it had one, and now.
#[derive(Debug)]
pub struct Changed {
    pub before: Option<Placed>,
    pub after: Placed,
}

struct Kept {
    placed: Placed,
    heard: Instant,
}

/// Every device's presence on one host.
pub struct PresenceBook {
    kept: Mutex<HashMap<DeviceId, Kept>>,
    rates: Mutex<Limiter<DeviceId>>,
}

impl Default for PresenceBook {
    fn default() -> Self {
        Self {
            kept: Mutex::default(),
            rates: Mutex::new(Limiter::new([defaults::presence()])),
        }
    }
}

impl PresenceBook {
    /// `member`'s `device` reported `report`, which the host placed in
    /// `project`, at `at`. `None` when the device is over its rate: the
    /// update is dropped, not refused (§10.5).
    pub fn heard(
        &self,
        member: &MemberId,
        device: &DeviceId,
        report: Report,
        project: Option<ProjectId>,
        at: Millis,
    ) -> Option<Changed> {
        if self.rates.lock().expect("rates lock").take(device).is_err() {
            return None;
        }
        let after = Placed {
            entry: PresenceEntry {
                member: member.clone(),
                device: device.clone(),
                view: report.view,
                focus: report.focus,
                typing: report.typing,
                at,
            },
            project,
        };
        let kept = Kept {
            placed: after.clone(),
            heard: Instant::now(),
        };
        let before = self
            .kept
            .lock()
            .expect("presence lock")
            .insert(device.clone(), kept)
            .map(|k| k.placed);
        Some(Changed { before, after })
    }

    /// `device` left: its entry, if it had one.
    pub fn forget(&self, device: &DeviceId) -> Option<Placed> {
        let mut kept = self.kept.lock().expect("presence lock");
        kept.remove(device).map(|k| k.placed)
    }

    /// Drop the devices silent for [`SILENCE`]; answers their last entries.
    pub fn expire(&self) -> Vec<Placed> {
        let mut kept = self.kept.lock().expect("presence lock");
        let silent: Vec<DeviceId> = kept
            .iter()
            .filter(|(_, k)| k.heard.elapsed() >= SILENCE)
            .map(|(device, _)| device.clone())
            .collect();
        silent
            .iter()
            .filter_map(|device| kept.remove(device).map(|k| k.placed))
            .collect()
    }

    pub fn all(&self) -> Vec<Placed> {
        let kept = self.kept.lock().expect("presence lock");
        kept.values().map(|k| k.placed.clone()).collect()
    }
}

/// What `viewer` may see of `placed` (§7, §4.4): all of it when they're in
/// the project it's in; only that the person is here when they share
/// another project; nothing otherwise, and nothing of their own devices.
pub fn seen_by(
    placed: &Placed,
    viewer: &MemberId,
    directory: &dyn Directory,
) -> Option<PresenceEntry> {
    let entry = &placed.entry;
    if &entry.member == viewer {
        return None;
    }
    let in_project = placed
        .project
        .as_deref()
        .is_some_and(|project| directory.role(viewer, project).is_some());
    if in_project {
        return Some(entry.clone());
    }
    // Each side's own list: the owner's names only projects they were added to.
    let in_one_of = |listed: &MemberId, other: &MemberId| {
        directory
            .projects_of(listed)
            .iter()
            .any(|p| directory.role(other, p).is_some())
    };
    let together = in_one_of(viewer, &entry.member) || in_one_of(&entry.member, viewer);
    together.then(|| PresenceEntry {
        view: None,
        focus: None,
        typing: None,
        ..entry.clone()
    })
}

/// What a client heard of one host's presence, as the whole list.
#[derive(Debug, Default)]
pub struct Heard(BTreeMap<DeviceId, PresenceEntry>);

impl Heard {
    /// `presence`: one device's entry, new or changed.
    pub fn put(&mut self, entry: PresenceEntry) {
        if self.0.len() < MAX_HEARD || self.0.contains_key(&entry.device) {
            self.0.insert(entry.device.clone(), entry);
        }
    }

    /// `presenceAll`: everyone, in place of what was heard before.
    pub fn replace(&mut self, entries: Vec<PresenceEntry>) {
        self.0.clear();
        for entry in entries {
            self.put(entry);
        }
    }

    /// `presenceGone`.
    pub fn remove(&mut self, device: &DeviceId) {
        self.0.remove(device);
    }

    pub fn list(&self) -> Vec<PresenceEntry> {
        self.0.values().cloned().collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::chamber::{Member, Role};
    use crate::protocol::PresenceKind;

    /// Ana is in shop and blog, Kim in shop, Sam in blog, Lee in neither.
    struct Book;

    impl Directory for Book {
        fn member_of(&self, _: &DeviceId) -> Option<Member> {
            None
        }

        fn role(&self, member: &MemberId, project: &str) -> Option<Role> {
            self.projects_of(member)
                .contains(&project.to_owned())
                .then_some(Role::Viewer)
        }

        fn projects_of(&self, member: &MemberId) -> Vec<ProjectId> {
            let projects: &[&str] = match member.as_str() {
                "ana" => &["shop", "blog"],
                "kim" => &["shop"],
                "sam" => &["blog"],
                _ => &[],
            };
            projects.iter().map(|p| (*p).to_owned()).collect()
        }
    }

    fn report(project: &str) -> Report {
        Report {
            view: Some(PresencePlace {
                kind: PresenceKind::Diff,
                project: Some(project.into()),
                thread: Some("t_1".into()),
                path: None,
                selection: Vec::new(),
                item_at: None,
            }),
            focus: None,
            typing: Some("t_1".into()),
        }
    }

    fn placed(member: &str, project: &str) -> Placed {
        let book = PresenceBook::default();
        let changed = book
            .heard(
                &member.into(),
                &"d_1".into(),
                report(project),
                Some(project.into()),
                1,
            )
            .unwrap();
        changed.after
    }

    #[test]
    fn members_of_the_project_see_where_someone_looks() {
        let ana = placed("ana", "shop");
        let seen = seen_by(&ana, &"kim".into(), &Book).unwrap();
        assert_eq!(seen, ana.entry);
    }

    #[test]
    fn members_of_another_shared_project_see_only_that_they_are_here() {
        let ana = placed("ana", "shop");
        let seen = seen_by(&ana, &"sam".into(), &Book).unwrap();
        assert_eq!((seen.view, seen.typing), (None, None));
        assert_eq!(seen.member, "ana");
    }

    #[test]
    fn nobody_else_sees_anything_and_nobody_sees_themselves() {
        let ana = placed("ana", "shop");
        assert_eq!(seen_by(&ana, &"lee".into(), &Book), None);
        assert_eq!(seen_by(&ana, &"ana".into(), &Book), None);
    }

    #[tokio::test(start_paused = true)]
    async fn extra_updates_are_dropped_and_silent_devices_expire() {
        let book = PresenceBook::default();
        let (ana, device) = ("ana".to_owned(), "d_1".to_owned());
        let taken = (0..15)
            .filter(|_| book.heard(&ana, &device, report("shop"), None, 1).is_some())
            .count();
        assert_eq!(taken, 10);

        tokio::time::advance(SILENCE - Duration::from_secs(1)).await;
        assert!(book.expire().is_empty());
        tokio::time::advance(Duration::from_secs(1)).await;
        let gone = book.expire();
        assert_eq!(gone.len(), 1);
        assert_eq!(gone[0].entry.device, device);
        assert!(book.all().is_empty());
    }

    #[test]
    fn a_client_folds_what_it_hears_into_the_whole_list() {
        let entry = |device: &str, at| PresenceEntry {
            member: "ana".into(),
            device: device.into(),
            view: None,
            focus: None,
            typing: None,
            at,
        };
        let mut heard = Heard::default();
        heard.replace(vec![entry("d_1", 1), entry("d_2", 1)]);
        heard.put(entry("d_1", 2));
        heard.remove(&"d_2".into());
        assert_eq!(heard.list(), vec![entry("d_1", 2)]);

        // A host can't make it hold more than a project's worth.
        heard.replace((0..2000).map(|i| entry(&format!("d_{i}"), 1)).collect());
        assert_eq!(heard.list().len(), MAX_HEARD);
    }
}
