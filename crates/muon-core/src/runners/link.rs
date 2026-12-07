//! The hub's connection to one runner: its transport, cursor, status, the
//! threads mirrored from it, and (when it doesn't share our disk) its mirror.
//! A shared host's link also knows who you are there and its projects.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};

use tokio::sync::Notify;
use tokio_util::sync::CancellationToken;

use super::auth::Identity;
use super::mirror::{Mirror, ProjectItems};
use super::shared::{HostDirectory, SharedTransport};
use super::transport::Transport;
use crate::chamber::PublicKey;
use crate::chamber::wire::HostAbout;
use crate::protocol::{
    AgentId, LOCAL_RUNNER, MemberInfo, Millis, ProjectEnvelope, Role, RunnerId, RunnerKind,
    RunnerState, RunnerSummary, SharedProjectRef,
};

/// What a link knows about the people and projects on its runner.
#[derive(Default)]
pub(super) struct People {
    /// Who this device is there; `None` on a runner of your own.
    pub you: Option<MemberInfo>,
    pub directory: HostDirectory,
    /// Its project items, oldest first, for the UI's snapshot.
    pub items: Vec<ProjectEnvelope>,
    /// The last project item applied. Kept apart from `cursor`: a shared
    /// host's threads are fetched again at each launch, its items aren't.
    pub items_cursor: u64,
}

/// A shared host's side of a link.
pub(super) struct Shared {
    pub transport: Arc<dyn SharedTransport>,
    pub items: ProjectItems,
}

pub(super) struct Link {
    pub id: RunnerId,
    pub name: String,
    /// Empty for the local runner.
    pub url: String,
    pub transport: Arc<dyn Transport>,
    /// `None` when the runner shares our disk: its own logs are on it.
    pub mirror: Option<Mirror>,
    /// The last stream position applied.
    pub cursor: AtomicU64,
    status: Mutex<(RunnerState, Option<String>)>,
    /// Threads mirrored from this runner (remote runners only).
    pub threads: Mutex<HashSet<AgentId>>,
    /// Threads whose code is being pulled, and whether to pull again after.
    pub pulling: Mutex<HashMap<AgentId, bool>>,
    /// Stops the connection when the runner is removed or Muon quits.
    pub stop: CancellationToken,
    /// Connects again now: wakes a connection waiting to retry, or starts a
    /// live one over from the cursor.
    pub retry: Notify,
    /// This device was let in to another of a shared host's projects: the
    /// next connection replays the stream from its start, which so far left
    /// that project out. Only the connection resets the cursor, so a frame it
    /// applies meanwhile can't move it past the project's past again.
    pub start_over: AtomicBool,
    pub people: Mutex<People>,
    /// Set for a host someone shared projects from.
    pub shared: Option<Shared>,
    /// Threads this device just sent a message to or started, and when:
    /// the turn offers it claims without asking (protocol §10.7).
    pub sent: Mutex<HashMap<AgentId, Millis>>,
    /// `createThread` calls on their way: the new thread's offer may come first.
    pub creating: AtomicUsize,
    /// A shared host's key, pinned when joining.
    pub host_key: Option<PublicKey>,
    /// A Chamber host this device joined with an owner invite: a runner of
    /// your own, though it's reached like a shared host.
    pub owned: bool,
    /// What the host said about itself: its runner profile and sandbox.
    pub about: Mutex<HostAbout>,
}

impl Link {
    pub fn new(
        id: RunnerId,
        name: String,
        url: String,
        transport: Arc<dyn Transport>,
        mirror: Option<Mirror>,
    ) -> Self {
        let state = if transport.shares_disk() {
            RunnerState::Connected
        } else {
            RunnerState::Connecting
        };
        Self {
            id,
            name,
            url,
            transport,
            mirror,
            cursor: AtomicU64::new(0),
            status: Mutex::new((state, None)),
            threads: Mutex::default(),
            pulling: Mutex::default(),
            stop: CancellationToken::new(),
            retry: Notify::new(),
            start_over: AtomicBool::new(false),
            people: Mutex::default(),
            shared: None,
            sent: Mutex::default(),
            creating: AtomicUsize::new(0),
            host_key: None,
            owned: false,
            about: Mutex::default(),
        }
    }

    /// A link to a host someone shared projects from.
    pub fn shared(id: RunnerId, name: String, url: String, key: PublicKey, shared: Shared) -> Self {
        let transport: Arc<dyn Transport> = shared.transport.clone();
        Self {
            shared: Some(shared),
            host_key: Some(key),
            ..Self::new(id, name, url, transport, None)
        }
    }

    pub fn is_shared(&self) -> bool {
        self.shared.is_some()
    }

    pub fn you(&self) -> Option<MemberInfo> {
        self.people.lock().expect("people lock").you.clone()
    }

    /// A shared host said who this device is: keep it, with the label and
    /// color its project items give that member, and the picture it has now.
    pub fn welcome(&self, identity: &Identity) {
        let mut people = self.people.lock().expect("people lock");
        let known = people
            .directory
            .projects
            .values()
            .find_map(|p| p.members.get(&identity.id))
            .cloned()
            .map(|known| MemberInfo {
                avatar: identity.avatar.clone(),
                ..known
            });
        let you = known.unwrap_or_else(|| MemberInfo {
            id: identity.id.clone(),
            label: identity.name.clone(),
            name: identity.name.clone(),
            color: 0,
            role: identity.role,
            avatar: identity.avatar.clone(),
        });
        people.you = Some(you);
    }

    /// The name of a shared host's owner, as its project items give it.
    pub fn owner_name(&self) -> Option<String> {
        let people = self.people.lock().expect("people lock");
        people
            .directory
            .projects
            .values()
            .flat_map(|p| p.members.values())
            .find(|m| m.role == Role::Owner)
            .map(|m| m.label.clone())
    }

    /// The projects shared on this runner, by name.
    pub fn projects(&self) -> Vec<SharedProjectRef> {
        let people = self.people.lock().expect("people lock");
        people
            .directory
            .projects
            .iter()
            .map(|(id, p)| SharedProjectRef {
                id: id.clone(),
                name: p.name.clone(),
            })
            .collect()
    }

    /// Whether `project` is one this shared host shares with us.
    pub fn has_project(&self, project: &str) -> bool {
        self.people
            .lock()
            .expect("people lock")
            .directory
            .has(project)
    }

    pub fn is_local(&self) -> bool {
        self.id == LOCAL_RUNNER
    }

    pub fn cursor(&self) -> u64 {
        self.cursor.load(Ordering::SeqCst)
    }

    pub fn state(&self) -> RunnerState {
        self.status.lock().expect("status lock").0
    }

    /// Record a new state; `true` if it changed.
    pub fn set_state(&self, state: RunnerState, error: Option<String>) -> bool {
        let mut status = self.status.lock().expect("status lock");
        let changed = status.0 != state || status.1 != error;
        *status = (state, error);
        changed
    }

    pub fn summary(&self, default: &str) -> RunnerSummary {
        let (state, error) = self.status.lock().expect("status lock").clone();
        let about = self.about.lock().expect("about lock").clone();
        RunnerSummary {
            id: self.id.clone(),
            name: self.name.clone(),
            url: self.url.clone(),
            local: self.is_local(),
            is_default: self.id == default,
            state,
            error,
            kind: if self.is_shared() && !self.owned {
                RunnerKind::Shared
            } else {
                RunnerKind::Own
            },
            you: self.you(),
            projects: self.projects(),
            profile: about.profile,
            sandboxed: about.sandboxed.then_some(true),
        }
    }

    pub fn mirrors(&self, thread: &str) -> bool {
        self.threads.lock().expect("threads lock").contains(thread)
    }
}
