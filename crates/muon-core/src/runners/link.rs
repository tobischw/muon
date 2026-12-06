//! The hub's connection to one runner: its transport, cursor, status, the
//! threads mirrored from it, and (when it doesn't share our disk) its mirror.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};

use tokio::sync::Notify;
use tokio_util::sync::CancellationToken;

use super::mirror::Mirror;
use super::transport::Transport;
use crate::protocol::{AgentId, LOCAL_RUNNER, RunnerId, RunnerKind, RunnerState, RunnerSummary};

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
    /// Wakes a connection waiting to retry.
    pub retry: Notify,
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
        }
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
        RunnerSummary {
            id: self.id.clone(),
            name: self.name.clone(),
            url: self.url.clone(),
            local: self.is_local(),
            is_default: self.id == default,
            state,
            error,
            kind: RunnerKind::Own,
            you: None,
        }
    }

    pub fn mirrors(&self, thread: &str) -> bool {
        self.threads.lock().expect("threads lock").contains(thread)
    }
}
