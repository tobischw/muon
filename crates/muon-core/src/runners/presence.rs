//! This device's presence on the hosts it shares projects with (protocol
//! §7): where the person is looking goes to the host of that project, and
//! the hosts they looked at before hear once that they're idle there.

use std::sync::atomic::Ordering;

use super::hub::{Hub, HubInner};
use super::link::Link;
use crate::chamber::presence::Report;
use crate::protocol::EngineEvent;

impl Hub {
    /// Where the person is looking now. The UI sends it when it changes and
    /// again under every 30 seconds while the window is focused.
    pub fn report_presence(&self, report: &Report) {
        let project = report.view.as_ref().and_then(|v| v.project.as_deref());
        let target = project.and_then(|p| self.inner.shared_link_of(p));
        let links: Vec<_> = self
            .inner
            .links
            .read()
            .expect("links lock")
            .values()
            .filter(|l| l.is_shared())
            .cloned()
            .collect();
        for link in links {
            let shared = link.shared.as_ref().expect("a shared link");
            let here = target.as_ref().is_some_and(|t| t.id == link.id);
            if here {
                link.looking.store(true, Ordering::Relaxed);
                shared.transport.presence(report);
            } else if link.looking.swap(false, Ordering::Relaxed) {
                shared.transport.presence(&Report::default());
            }
        }
    }
}

impl HubInner {
    /// A shared host went away: nobody shows as there until it's back.
    pub(super) fn forget_presence(&self, link: &Link) {
        if !link.is_shared() {
            return;
        }
        link.looking.store(false, Ordering::Relaxed);
        self.emitter.engine_event(EngineEvent::Presence {
            runner: link.id.clone(),
            entries: Vec::new(),
        });
    }
}
