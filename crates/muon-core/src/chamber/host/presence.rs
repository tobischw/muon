//! The host's side of presence (protocol §7): placing what each device
//! reports in a project, telling each member what they may see of it,
//! `presenceAll` after `subscribe`, and `presenceGone` when a device leaves
//! or goes quiet. A desktop's own window reports and hears presence without
//! a session, as the owner.

use std::sync::Weak;
use std::time::Duration;

use serde_json::json;

use super::{ChamberHost, Out};
use crate::chamber::presence::{Placed, Report, seen_by};
use crate::chamber::{DeviceId, Directory, MemberId, Message, ProjectId};
use crate::protocol::{EngineEvent, LOCAL_RUNNER, PresencePlace, now_ms};

/// How often silent devices are looked for.
const EXPIRE_EVERY: Duration = Duration::from_secs(1);

impl ChamberHost {
    /// `member`'s `device` says where it's looking. Over the device's rate,
    /// the update is dropped.
    pub(super) fn hear_presence(&self, member: &MemberId, device: &DeviceId, report: Report) {
        let (report, project) = self.place(member, report);
        if let Some(changed) = self
            .presence
            .heard(member, device, report, project, now_ms())
        {
            self.fan_out(changed.before.as_ref(), Some(&changed.after));
        }
    }

    /// Where the owner is looking in their own window, on a desktop that
    /// shares. It counts as one more device of theirs.
    pub fn report_owner_presence(&self, report: Report) {
        let owner = self.owner().id;
        self.hear_presence(&owner, &self.window_device(), report);
    }

    /// `device` closed a session: gone, unless another of its sessions is open.
    pub(super) fn presence_closed(&self, device: &DeviceId) {
        let open = self
            .sessions
            .lock()
            .expect("sessions lock")
            .values()
            .any(|s| &s.device == device);
        if open {
            return;
        }
        if let Some(gone) = self.presence.forget(device) {
            self.fan_out(Some(&gone), None);
        }
    }

    /// `presenceAll`: everyone `member` may see now.
    pub(super) fn presence_all(&self, member: &MemberId) -> Message {
        let entries: Vec<_> = self
            .presence
            .all()
            .iter()
            .filter_map(|placed| seen_by(placed, member, &*self.directory))
            .collect();
        json!({ "t": "presenceAll", "entries": entries })
    }

    /// Forget devices silent for too long.
    fn expire_presence(&self) {
        for gone in self.presence.expire() {
            self.fan_out(Some(&gone), None);
        }
    }

    /// The report as kept: its view in a shared project `member` is in,
    /// with that project named, and its focus and typing only in the same
    /// project. A view anywhere else is no view: the device is idle here.
    fn place(&self, member: &MemberId, mut report: Report) -> (Report, Option<ProjectId>) {
        let project = report
            .view
            .as_ref()
            .and_then(|view| self.project_of_place(view))
            .filter(|p| self.shared.is_shared(p) && self.directory.role(member, p).is_some());
        let Some(project) = project else {
            return (Report::default(), None);
        };
        let inside = |place: &PresencePlace| self.project_of_place(place) == Some(project.clone());
        report.focus = report.focus.filter(inside);
        report.typing = report
            .typing
            .filter(|thread| self.journal.project_of(thread) == Some(project.clone()));
        for place in report.view.iter_mut().chain(report.focus.iter_mut()) {
            place.project = Some(project.clone());
        }
        (report, Some(project))
    }

    /// A thread's project, or the project a place names without a thread.
    fn project_of_place(&self, place: &PresencePlace) -> Option<ProjectId> {
        match &place.thread {
            Some(thread) => self.journal.project_of(thread),
            None => place.project.clone(),
        }
    }

    /// Tell each member's sessions what changed for them: the new entry as
    /// they may see it, or that it's gone for them. Then the owner's window.
    fn fan_out(&self, before: Option<&Placed>, after: Option<&Placed>) {
        let Some(device) = after.or(before).map(|p| p.entry.device.clone()) else {
            return;
        };
        let sessions: Vec<_> = {
            let sessions = self.sessions.lock().expect("sessions lock");
            sessions
                .values()
                .filter_map(|s| Some((s.member.clone()?, s.out.clone())))
                .collect()
        };
        for (member, out) in sessions {
            let was = before.and_then(|p| seen_by(p, &member, &*self.directory));
            let now = after.and_then(|p| seen_by(p, &member, &*self.directory));
            let message = match (was, now) {
                (_, Some(entry)) => {
                    let mut message = json!(entry);
                    message["t"] = json!("presence");
                    message
                }
                (Some(_), None) => json!({ "t": "presenceGone", "device": device }),
                (None, None) => continue,
            };
            let _ = out.send(Out::Presence(message));
        }
        self.tell_window();
        self.watch_what_people_see();
    }

    /// The threads people look at are watched for changes on disk, which
    /// reach the members who may see them as `filesChanged`: a member's
    /// Muon can't watch this computer's folders.
    fn watch_what_people_see(&self) {
        let threads = self
            .presence
            .all()
            .into_iter()
            .filter_map(|placed| placed.entry.view?.thread)
            .collect();
        self.engine.watch_files_for_members(threads);
    }

    /// The owner sees everyone else's presence in their own window.
    fn tell_window(&self) {
        if !self.window {
            return;
        }
        let own = self.window_device();
        let entries = self
            .presence
            .all()
            .into_iter()
            .map(|placed| placed.entry)
            .filter(|entry| entry.device != own)
            .collect();
        self.engine.announce(EngineEvent::Presence {
            runner: LOCAL_RUNNER.into(),
            entries,
        });
    }

    /// The device the owner's window counts as: the host's own key.
    fn window_device(&self) -> DeviceId {
        self.key.public().device_id()
    }
}

/// Forget silent devices while the host is open.
pub(super) async fn expire_silent(host: Weak<ChamberHost>) {
    let mut every = tokio::time::interval(EXPIRE_EVERY);
    loop {
        every.tick().await;
        let Some(host) = host.upgrade() else { return };
        host.expire_presence();
    }
}
