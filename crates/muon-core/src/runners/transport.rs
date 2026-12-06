//! How the hub reaches a runner. The in-process transport and the HTTP one
//! implement the same trait; the hub only asks whether the runner shares
//! this machine's disk (docs/remote-runners.md §2).

use anyhow::{Result, bail};
use async_trait::async_trait;
use futures::stream::BoxStream;
use serde_json::Value;

use super::wire::{Command, Frame, Hello};
use crate::protocol::{AgentId, ProjectId};

/// A runner's stream from a cursor on: first what it recorded after the
/// cursor, then live frames. It ends (or errs) when the connection drops.
pub type Subscription = BoxStream<'static, Result<Frame>>;

/// Why a runner couldn't be used, when the hub acts on the reason.
#[derive(Debug, thiserror::Error)]
pub enum LinkError {
    #[error("The runner refused the token")]
    Refused,
    #[error("{0}")]
    Unreachable(String),
    /// A bundle built on commits the runner doesn't have; send a full one.
    #[error("The runner lacks the commits this bundle builds on")]
    MissingPrerequisites,
    /// A shared host presented a key other than the one pinned when joining
    /// (docs/multiplayer/protocol.md §2.6). Never retried on its own.
    #[error("This isn't the computer you joined")]
    HostKeyChanged,
    /// A shared host removed this member or revoked this device (close 4003).
    #[error("You were removed")]
    Removed,
    /// An admin of a shared host disconnected this member (close 4005).
    /// Tried again only when the person reconnects.
    #[error("You were disconnected")]
    Disconnected,
    /// This device's company sign-in ran out (docs/multiplayer/sso.md §6).
    /// Tried again with backoff, so it's back as soon as the person signs in.
    #[error("Sign in again")]
    SignInAgain,
}

#[async_trait]
pub trait Transport: Send + Sync {
    async fn hello(&self) -> Result<Hello>;

    async fn call(&self, command: Command) -> Result<Value>;

    async fn subscribe(&self, after: u64) -> Result<Subscription>;

    /// Whether the runner works on this machine's disk. Then its logs and
    /// repositories are the desktop's own, and nothing is mirrored or synced.
    fn shares_disk(&self) -> bool;

    /// Hand the runner a git bundle of a project's HEAD; answers the commit it holds.
    async fn push_bundle(
        &self,
        project: &ProjectId,
        name: &str,
        bundle: Vec<u8>,
    ) -> Result<String> {
        let _ = (project, name, bundle);
        bail!("This runner shares the desktop's disk")
    }

    /// A bundle of a thread's branch and checkpoints, without the commits in
    /// `have`; `None` when there's nothing new.
    async fn pull_bundle(&self, thread: &AgentId, have: Vec<String>) -> Result<Option<Vec<u8>>> {
        let _ = (thread, have);
        bail!("This runner shares the desktop's disk")
    }
}
