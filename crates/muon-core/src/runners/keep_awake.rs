//! Keeping a sharing Mac awake (`multiplayer.keepAwake`): idle sleep would
//! cut off the people connected to it and stop the agents working in what
//! it shares.
//!
//! While anything is shared, a loop looks every few seconds at who's
//! connected and what's running, and holds a power assertion against idle
//! sleep while that calls for it. Looking is cheaper than following
//! sessions, agents and the setting separately, and idle sleep takes
//! minutes to come, so a few seconds late is never late.

use std::process::Stdio;
use std::sync::Arc;
use std::time::Duration;

use tokio::process::{Child, Command};
use tokio_util::sync::CancellationToken;

use super::host::Host;
use crate::preferences::keys;

/// How often the loop looks again.
const LOOK_EVERY: Duration = Duration::from_secs(5);

/// What decides it, as one look found it.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(super) struct Activity {
    /// `multiplayer.keepAwake`.
    pub setting: bool,
    /// A project is shared.
    pub sharing: bool,
    /// A member has a session open.
    pub members_connected: bool,
    /// An agent in a shared project is thinking or running a tool: a
    /// member's turn, or the owner's own agents.
    pub agents_running: bool,
}

impl Activity {
    pub(super) fn of(host: &Host) -> Self {
        let chamber = host.chamber();
        Self {
            setting: host.engine().preference_on(keys::MULTIPLAYER_KEEP_AWAKE),
            sharing: chamber.is_sharing(),
            members_connected: chamber.members_connected(),
            agents_running: host.engine().shared_agents_running(),
        }
    }

    /// Whether to hold off idle sleep. A thread waiting on a person doesn't
    /// count by itself, or one unanswered question could keep a laptop up
    /// all night.
    pub(super) fn keeps_awake(self) -> bool {
        self.setting && self.sharing && (self.members_connected || self.agents_running)
    }
}

/// Hold off idle sleep while `host`'s activity calls for it, until `stop`.
pub(super) fn keep_awake(host: Arc<Host>, stop: CancellationToken) {
    tokio::spawn(async move {
        let mut assertion = Caffeinate::default();
        loop {
            assertion.hold(Activity::of(&host).keeps_awake());
            tokio::select! {
                () = stop.cancelled() => return,
                () = tokio::time::sleep(LOOK_EVERY) => {}
            }
        }
    });
}

/// An assertion against idle sleep, held by `caffeinate -i -w <Muon>` as a
/// child process: `-i` holds off idle system sleep only, so the display
/// still sleeps, and `-w` ends it when Muon exits, even by crashing. That
/// ties it to the app without IOKit bindings, which the app doesn't have.
/// Dropping it ends the process.
#[derive(Default)]
struct Caffeinate(Option<Child>);

impl Caffeinate {
    /// Hold the assertion, or let it go. One that ended on its own (killed
    /// from outside) is started again.
    fn hold(&mut self, wanted: bool) {
        let running = self
            .0
            .as_mut()
            .is_some_and(|child| matches!(child.try_wait(), Ok(None)));
        if !wanted || !running {
            self.0 = None;
        }
        if wanted && self.0.is_none() {
            self.0 = caffeinate();
        }
    }
}

fn caffeinate() -> Option<Child> {
    if !cfg!(target_os = "macos") {
        return None;
    }
    Command::new("/usr/bin/caffeinate")
        .args(["-i", "-w", &std::process::id().to_string()])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .kill_on_drop(true)
        .spawn()
        .inspect_err(|e| tracing::warn!("couldn't keep this Mac awake: {e}"))
        .ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn awake_while_people_are_connected_or_agents_work_in_something_shared() {
        let sharing = Activity {
            setting: true,
            sharing: true,
            ..Activity::default()
        };
        assert!(!sharing.keeps_awake(), "nobody here, nothing running");
        let connected = Activity {
            members_connected: true,
            ..sharing
        };
        assert!(connected.keeps_awake());
        let running = Activity {
            agents_running: true,
            ..sharing
        };
        assert!(running.keeps_awake());
        assert!(
            Activity {
                members_connected: true,
                ..running
            }
            .keeps_awake()
        );
    }

    #[test]
    fn never_awake_with_the_setting_off_or_nothing_shared() {
        let busy = Activity {
            setting: true,
            sharing: true,
            members_connected: true,
            agents_running: true,
        };
        assert!(
            !Activity {
                setting: false,
                ..busy
            }
            .keeps_awake()
        );
        assert!(
            !Activity {
                sharing: false,
                ..busy
            }
            .keeps_awake()
        );
    }
}
