//! Chamber 0.1, the protocol for shared projects (docs/multiplayer/protocol.md):
//! who a device is and what it may do ([`Directory`]), one encrypted
//! connection ([`Session`]), and the errors every command can answer with.
//!
//! This is the contract the work packages of docs/multiplayer/plan.md build
//! against. Keys, invites, members, the audit log, the Noise session,
//! framing, the WebSocket server and client and rate limits live in
//! submodules here. The host side, which serves projects from Muon's
//! engine, is muon-core's.

use muon_io::{http_guard, net};
use muon_protocol as protocol;

pub mod audit;
pub mod client;
pub mod frame;
pub mod invites;
pub mod keys;
pub mod limits;
pub mod link;
pub mod members;
pub mod noise;
pub mod picture;
pub mod plain;
pub mod presence;
pub mod relay;
pub mod server;
pub mod session;
pub mod sso;
pub mod wire;

use std::collections::BTreeMap;

use anyhow::Result;
use async_trait::async_trait;
use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use bytes::Bytes;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::Value;

pub use crate::protocol::{DeviceId, InviteId, MemberId, MemberInfo, ProjectId, Role};

/// A host's id: `h_` and the first 26 base32 characters of the SHA-256 of
/// its Ed25519 public key (§2.1).
pub type HostId = String;

/// An Ed25519 public key: a device's or a host's identity. Base64url
/// without padding in JSON (§12.1).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct PublicKey(pub [u8; 32]);

impl Serialize for PublicKey {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&URL_SAFE_NO_PAD.encode(self.0))
    }
}

impl<'de> Deserialize<'de> for PublicKey {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = String::deserialize(deserializer)?;
        let bytes = URL_SAFE_NO_PAD
            .decode(text)
            .map_err(serde::de::Error::custom)?;
        let key = <[u8; 32]>::try_from(bytes)
            .map_err(|_| serde::de::Error::custom("an Ed25519 public key is 32 bytes"))?;
        Ok(Self(key))
    }
}

/// A person on a host, whatever project is at hand. Their role differs per
/// project; [`Directory::role`] gives it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Member {
    pub id: MemberId,
    /// What the inviter called them; shown first (§2.2).
    pub label: String,
    /// What they call themselves.
    pub name: String,
    /// Index into the UI's person palette, derived from `id`.
    pub color: u8,
    /// Their picture's hash, when they set one (core's `avatar`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub avatar: Option<String>,
}

/// Who a device is and what they may do. WP1 implements it (`Members`,
/// kept in `members.json`); WP2 reads it fresh for every command.
pub trait Directory: Send + Sync {
    /// The member an admitted device belongs to; `None` for a stranger, a
    /// device still waiting, or a revoked one.
    fn member_of(&self, device: &DeviceId) -> Option<Member>;
    /// Their role in `project`; `None` when they aren't in it.
    fn role(&self, member: &MemberId, project: &str) -> Option<Role>;
    /// The projects they're in.
    fn projects_of(&self, member: &MemberId) -> Vec<ProjectId>;
    /// The lowest role that may use a terminal in `project` (§4.2 `shell`,
    /// §4.5): the owner, unless the project's policy lets admins in and the
    /// host is sandboxed.
    fn shell_role(&self, _project: &str) -> Role {
        Role::Owner
    }
}

/// One message of the catalogue in §12.6 (`{ "t": … }`), as JSON. The
/// session frames and encrypts it; `chamber::wire` gives the catalogue types.
pub type Message = Value;

/// What a blob is for, announced in its `blobStart` (§3.4).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum BlobPurpose {
    /// A file sent with a message.
    Attachment,
    /// A git bundle (`fetchBranch`).
    Bundle,
    /// A turn's context (`claimTurn`, `takeOverTurn`).
    Context,
    /// An image or file a turn's history or `readAsset` refers to.
    Asset,
    /// A member's picture (`setAvatar`, `readAvatar`).
    Avatar,
}

/// What a session received.
#[derive(Debug, Clone, PartialEq)]
pub enum Incoming {
    Message(Message),
    /// Every chunk of blob `id` arrived and its hash matched.
    Blob {
        id: u32,
        purpose: BlobPurpose,
        bytes: Bytes,
    },
}

/// One authenticated, encrypted connection, either end. WP1 implements it;
/// WP2's host and WP5's client use it.
#[async_trait]
pub trait Session: Send {
    /// The Ed25519 identity the other end proved in the handshake.
    fn peer(&self) -> &PublicKey;
    /// The Noise handshake hash, for the verification code (§2.5).
    fn handshake_hash(&self) -> [u8; 32];
    async fn send(&mut self, message: &Message) -> Result<()>;
    /// Send `bytes` as blob `id`: its `blobStart`, then its chunks.
    async fn send_blob(&mut self, id: u32, purpose: BlobPurpose, bytes: &[u8]) -> Result<()>;
    /// The next message, or the next finished blob. Cancel-safe: a host
    /// waits on it beside other work.
    async fn recv(&mut self) -> Result<Incoming>;
    /// End the session with a close code (§12.8): 4003 for a removed member
    /// or revoked device, 4004 for someone denied at the waiting room.
    async fn close(&mut self, code: u16) -> Result<()> {
        let _ = code;
        Ok(())
    }
}

/// Who is in a shared project, for the engine: the collaborators section
/// of a thread's system prompt, fences and the permission floor.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Roster {
    /// The host's operator. Their turns run on the host's keys and are
    /// never shared-input.
    pub owner: MemberId,
    /// Everyone in the project, the owner included.
    pub members: Vec<MemberInfo>,
}

/// A change to a shared project's roster, which agents hear about as a
/// note at their next step (protocol §8.3).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RosterChange {
    Joined(MemberInfo),
    Left(MemberId),
    Removed(MemberId),
    RoleChanged { member: MemberId, role: Role },
}

/// The error codes of §12.7. Errors cross the wire as a code, a message
/// safe to show, and details.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ErrorCode {
    Invalid,
    Unsupported,
    NotFound,
    Forbidden,
    Conflict,
    Stale,
    TooLarge,
    RateLimited,
    QuotaExceeded,
    InviteInvalid,
    InviteExpired,
    InviteUsedUp,
    InviteRevoked,
    AlreadyMember,
    NotAdmitted,
    NoLease,
    Unreachable,
    Internal,
}

/// A command's failure, with its code. Raised as an `anyhow::Error` and
/// found again with `downcast_ref` where it's answered.
#[derive(Debug, Clone, PartialEq, thiserror::Error)]
#[error("{message}")]
pub struct ChamberError {
    pub code: ErrorCode,
    pub message: String,
    /// E.g. `answeredBy`, `heldBy` or `retryAfterMs`.
    pub details: BTreeMap<String, Value>,
}

impl ChamberError {
    pub fn new(code: ErrorCode, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
            details: BTreeMap::new(),
        }
    }

    /// For what this host doesn't do (yet).
    pub fn unsupported(what: &str) -> Self {
        Self::new(
            ErrorCode::Unsupported,
            format!("{what} isn't supported yet."),
        )
    }
}
