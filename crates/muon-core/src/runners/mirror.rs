//! The desktop's copy of a remote runner's stream, so its threads show
//! while it's unreachable or the desktop was closed (docs/remote-runners.md
//! §6). Kept in `~/.muon/runners/<id>/` with the layout of `~/.muon`, each
//! envelope's `seq` replaced by its stream position `n`.
//!
//! A shared host's threads aren't kept: members keep no copies unless the
//! project allows it (docs/multiplayer/plan.md §6, question 7). Only its
//! project items are, in [`ProjectItems`], so its projects stay in the
//! sidebar while it's offline.

use std::collections::BTreeMap;
use std::io::Write;
use std::path::PathBuf;

use anyhow::Result;

use crate::protocol::{AgentId, Envelope, ProjectEnvelope, ProjectId};
use crate::store::{Store, write_atomic};

pub(super) struct Mirror {
    dir: PathBuf,
    store: Store,
}

impl Mirror {
    pub fn open(dir: PathBuf) -> Result<Self> {
        let store = Store::open(dir.clone())?;
        Ok(Self { dir, store })
    }

    /// Everything mirrored, in stream order, and the cursor to resume at:
    /// the last `n` recorded, or the saved cursor if a delete moved it further.
    pub fn load(&self) -> (Vec<Envelope>, u64) {
        // Merged deltas keep their first `n`; the history knows the last.
        let history = self.store.events();
        let recorded = history.max_seq();
        let events = history.events().to_vec();
        let saved = std::fs::read_to_string(self.dir.join("cursor"))
            .ok()
            .and_then(|t| t.trim().parse().ok())
            .unwrap_or(0);
        (events, recorded.max(saved))
    }

    pub fn record(&self, thread: &AgentId, n: u64, envelope: &Envelope) {
        let mut recorded = envelope.clone();
        recorded.seq = n;
        if let Err(e) = self.store.append_event(thread, &recorded) {
            tracing::error!("couldn't mirror an event of {thread}: {e:#}");
        }
    }

    /// Drop a thread's mirror. Its events took the stream to `n`, which no
    /// longer shows in the logs, so the cursor is saved.
    pub fn forget(&self, thread: &AgentId, n: u64) {
        if let Err(e) = self.store.delete_thread(thread) {
            tracing::warn!("couldn't drop the mirror of {thread}: {e:#}");
        }
        self.save_cursor(n);
    }

    pub fn save_cursor(&self, n: u64) {
        let path = self.dir.join("cursor");
        if let Err(e) = write_atomic(&path, n.to_string().as_bytes(), 0o600) {
            tracing::warn!("couldn't save the runner cursor: {e:#}");
        }
    }

    pub fn flush(&self) {
        self.store.flush();
    }

    /// The commit of each project's HEAD last sent to the runner.
    pub fn sent_bases(&self) -> BTreeMap<ProjectId, String> {
        std::fs::read(self.dir.join("bases.json"))
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default()
    }

    pub fn save_sent_base(&self, project: &ProjectId, sha: &str) {
        let mut bases = self.sent_bases();
        bases.insert(project.clone(), sha.to_owned());
        let written = serde_json::to_vec(&bases)
            .map_err(anyhow::Error::from)
            .and_then(|bytes| write_atomic(&self.dir.join("bases.json"), &bytes, 0o600));
        if let Err(e) = written {
            tracing::warn!("couldn't save the commits sent to the runner: {e:#}");
        }
    }
}

/// A shared host's project items, in `~/.muon/runners/<id>/projects.jsonl`,
/// each `seq` replaced by its stream position `n`.
pub(super) struct ProjectItems {
    path: PathBuf,
}

impl ProjectItems {
    pub fn open(dir: PathBuf) -> Result<Self> {
        std::fs::create_dir_all(&dir)?;
        Ok(Self {
            path: dir.join("projects.jsonl"),
        })
    }

    /// Everything recorded, oldest first. A line that doesn't parse ends it.
    pub fn load(&self) -> Vec<ProjectEnvelope> {
        let text = std::fs::read_to_string(&self.path).unwrap_or_default();
        text.lines()
            .map_while(|line| serde_json::from_str(line).ok())
            .collect()
    }

    pub fn record(&self, n: u64, envelope: &ProjectEnvelope) {
        let mut recorded = envelope.clone();
        recorded.seq = n;
        let written = serde_json::to_string(&recorded)
            .map_err(anyhow::Error::from)
            .and_then(|line| {
                let mut file = std::fs::OpenOptions::new()
                    .create(true)
                    .append(true)
                    .open(&self.path)?;
                writeln!(file, "{line}")?;
                Ok(())
            });
        if let Err(e) = written {
            tracing::warn!("couldn't keep a shared project's item: {e:#}");
        }
    }
}
