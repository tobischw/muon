//! How the hub reaches a runner or a shared host: the transports the
//! in-process runner, the HTTP one and the Chamber client implement, and the
//! connector that opens sessions with shared hosts (docs/remote-runners.md
//! §2, docs/multiplayer/protocol.md §2).

use std::sync::Arc;

use anyhow::{Result, bail};
use async_trait::async_trait;
use bytes::Bytes;
use futures::future::BoxFuture;
use futures::stream::BoxStream;
use serde_json::Value;

use crate::chamber::presence::Report;
use crate::chamber::wire::HostAbout;
use crate::chamber::{ChamberError, PublicKey};
use crate::protocol::runner::{Command, Frame, Hello};
use crate::protocol::turn::StreamDelta;
use crate::protocol::{AgentId, MemberInfo, Millis, ProjectId, TeamDirectory, TeamSso};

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

/// A session with a shared host, beyond what a runner's transport does.
#[async_trait]
pub trait SharedTransport: Transport {
    /// Leave `project`: the host stops sending its items (`leave`, §12.6).
    async fn leave(&self, project: &ProjectId) -> Result<()>;
    /// A blob the host announced in an answer, such as a turn's context.
    async fn blob(&self, id: u32) -> Result<Bytes>;
    /// One-way: where this device is looking (`presence`, §7).
    fn presence(&self, report: &Report);
    /// One-way: a live delta for the turn `lease` holds (`stream`, §9.6).
    fn stream(&self, lease: &str, delta: StreamDelta);
    /// What the host said about itself when this session opened.
    fn about(&self) -> HostAbout {
        HostAbout::default()
    }
    /// Sign this device out of a host it signed in to with the company's
    /// provider (`signOut`, docs/multiplayer/sso.md).
    async fn sign_out(&self) -> Result<()> {
        Err(ChamberError::unsupported("Signing out").into())
    }
    /// Make this member's picture `picture` (made by core's `avatar`), or
    /// none, on the live session; answers the hash the host keeps it by
    /// (`setAvatar`).
    async fn set_avatar(&self, _picture: Option<Bytes>) -> Result<Option<String>> {
        Err(ChamberError::unsupported("Pictures").into())
    }
    /// The picture named `hash`, as the host sends it, on the live session
    /// (`readAvatar`). Nothing about it is checked yet.
    async fn avatar(&self, _hash: &str) -> Result<Bytes> {
        Err(ChamberError::unsupported("Pictures").into())
    }
}

/// Shows a URL in the system browser: the provider's sign-in page.
pub type OpenUrl = Box<dyn FnOnce(&str) -> Result<()> + Send>;

/// The host a device joined, as the desktop keeps it: where it is, the key
/// it must present every time, and the name the person accepted (§2.6).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PinnedHost {
    pub url: String,
    pub key: PublicKey,
    pub name: String,
}

/// An invite redeemed, waiting in the host's waiting room (§2.5).
pub struct Waiting {
    pub host: PinnedHost,
    /// The six-digit code, as `482 913`.
    pub code: String,
    pub expires: Millis,
    /// Resolves once an admin admits or denies this device, or the entry lapses.
    pub admission: BoxFuture<'static, Result<Admission>>,
}

/// Let in: who this device is on the host now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Admission {
    pub you: MemberInfo,
}

/// How the hub opens sessions with shared hosts. WP1's Chamber client
/// implements it; the device key is the connector's, never the hub's.
#[async_trait]
pub trait Connector: Send + Sync {
    /// A transport to a host this device joined. It refuses a host that
    /// presents any key but `host.key` (§2.6).
    fn open(&self, host: &PinnedHost) -> Result<Arc<dyn SharedTransport>>;
    /// Redeem `invite` (a `muon://join` link, or a code with the host's
    /// `address`) as `name`, and wait to be let in. A code trusts the key
    /// the host presents on first use, unless `pinned` says which it must.
    async fn join(
        &self,
        invite: &str,
        address: Option<&str>,
        pinned: Option<PublicKey>,
        name: &str,
    ) -> Result<Waiting>;
    /// What `host`, a team server, lists for this device (`listJoinable`).
    async fn directory(&self, _host: &PinnedHost) -> Result<TeamDirectory> {
        Err(ChamberError::unsupported("Team servers").into())
    }
    /// Ask `host` to let this device into `project`, or with `None` into
    /// the host itself, as `name`; then wait like an invite (`requestJoin`).
    async fn request_join(
        &self,
        _host: &PinnedHost,
        _project: Option<&ProjectId>,
        _name: &str,
    ) -> Result<Waiting> {
        Err(ChamberError::unsupported("Team servers").into())
    }
    /// Sign in to `host`, a team server, with the team's provider `sso`:
    /// `open` shows the provider's page in the browser. Answers who this
    /// device is on the host once it has checked (docs/multiplayer/sso.md).
    async fn sign_in(
        &self,
        _host: &PinnedHost,
        _sso: &TeamSso,
        _open: OpenUrl,
    ) -> Result<Admission> {
        Err(ChamberError::unsupported("Company sign-in").into())
    }
    /// Open `project` on `host`, which a sign-in rule lets this device into
    /// at once (`requestJoin` answered `member`).
    async fn open_project(&self, _host: &PinnedHost, _project: &ProjectId) -> Result<Admission> {
        Err(ChamberError::unsupported("Company sign-in").into())
    }
}
