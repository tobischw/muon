//! The message catalogue (docs/multiplayer/protocol.md §12.4–§12.6), as
//! types. A [`Session`](super::Session) carries [`Message`](super::Message)s,
//! JSON values tagged by `t`; these turn them into something to match on.
//! Pings, pongs and `blobStart` are the session's own and never show up here.

use anyhow::{Context, Result};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::{ChamberError, DeviceId, ErrorCode, HostId, MemberId, Message, ProjectId, Role};
use crate::protocol::runner::Command;
use crate::protocol::turn::LeaseId;
use crate::protocol::{
    AgentId, EngineEvent, Envelope, Millis, PresenceEntry, PresencePlace, ProjectEvent,
    StreamedKind, TurnOfferReason,
};

/// What a client sends.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "t", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum ClientMessage {
    /// Redeem an invite, given as its link or its code (§2.4).
    Redeem {
        id: u64,
        invite: String,
        name: String,
    },
    /// The stream from after cursor `after` on (§3.6).
    Subscribe {
        id: u64,
        after: u64,
    },
    Unsubscribe {
        id: u64,
    },
    Call {
        id: u64,
        cmd: Command,
    },
    Presence {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        view: Option<PresencePlace>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        focus: Option<PresencePlace>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        typing: Option<AgentId>,
    },
    /// One-way: a loop owner's live text or thinking (§9.4).
    Stream {
        lease: LeaseId,
        kind: StreamedKind,
        delta: String,
    },
    Leave {
        id: u64,
        project: ProjectId,
    },
    /// This member's picture is the blob just sent (purpose `avatar`), or
    /// none without one.
    SetAvatar {
        id: u64,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        blob: Option<u32>,
    },
    /// The picture named `hash`, answered as a blob.
    ReadAvatar {
        id: u64,
        hash: String,
    },
}

/// What a host sends.
// Envelopes are most items; boxing them would allocate per event.
#[allow(clippy::large_enum_variant)]
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "t", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum HostMessage {
    Welcome(Welcome),
    /// A waiting device was let in.
    Admitted {
        member: WelcomeMember,
    },
    Result {
        id: u64,
        #[serde(default)]
        value: Value,
    },
    Error(ErrorMessage),
    Event {
        n: u64,
        envelope: Envelope,
    },
    /// A project item; the stream position `n` is its sequence number,
    /// so the message carries no `seq` of its own (§12.5).
    #[serde(rename_all = "camelCase")]
    Project {
        n: u64,
        project_id: ProjectId,
        at: Millis,
        #[serde(default)]
        by: Option<MemberId>,
        event: ProjectEvent,
    },
    /// Live only: process output, usage, lease and budget news.
    Engine {
        event: EngineEvent,
    },
    /// Caught up to `n`.
    Live {
        n: u64,
    },
    /// The client's cursor is past the host's stream: start over from 0.
    Reset {
        end: u64,
    },
    Presence(PresenceEntry),
    PresenceAll {
        entries: Vec<PresenceEntry>,
    },
    PresenceGone {
        device: DeviceId,
    },
    TurnOffer {
        agent_id: AgentId,
        turn: u32,
        reason: TurnOfferReason,
    },
    TurnOfferGone {
        agent_id: AgentId,
        turn: u32,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        claimed_by: Option<MemberId>,
    },
    /// Something the person should hear, often before a close: `removed`,
    /// `unshared`, `disconnected`, `roleChanged`, `hostShuttingDown`. One
    /// about a project names it, and who did it when someone did.
    Notice {
        code: String,
        message: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        project: Option<ProjectId>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        project_name: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        by_name: Option<String>,
    },
}

/// The first message of every session (§12.4).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Welcome {
    pub protocol: String,
    pub caps: Vec<String>,
    pub host: WelcomeHost,
    pub you: You,
    pub stream_end: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WelcomeHost {
    pub id: HostId,
    pub name: String,
    #[serde(default, flatten)]
    pub about: HostAbout,
    /// The provider the host signs people in with (§2.10), when it does.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sso: Option<HostSso>,
}

/// Which company provider a host takes sign-ins from. A client only
/// compares it with its team profile's; it never signs in where a host says.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HostSso {
    pub issuer: String,
}

/// What a host says about itself in `welcome` (§12.4), for the computer
/// indicator (ux.md §2): both optional, and only ever shown, never trusted.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HostAbout {
    /// The runner profile it was set up with, by title: "Team server".
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub profile: Option<String>,
    /// It runs in a container or VM used for nothing else.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub sandboxed: bool,
}

/// Where the connecting device stands.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "camelCase")]
pub enum You {
    Member {
        device: DeviceId,
        member: WelcomeMember,
    },
    /// It may only `redeem`, `requestJoin`, `signIn` or close.
    Stranger {
        /// It signed in with the company's provider, and that ran out.
        #[serde(
            default,
            rename = "signInAgain",
            skip_serializing_if = "std::ops::Not::not"
        )]
        sign_in_again: bool,
    },
    Waiting {
        code: String,
        expires: Millis,
    },
}

/// A member with the projects they're in, as they see themselves.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WelcomeMember {
    pub id: MemberId,
    pub label: String,
    pub name: String,
    pub color: u8,
    /// Their picture's hash, as the host keeps it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub avatar: Option<String>,
    pub projects: Vec<MemberProject>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MemberProject {
    pub id: ProjectId,
    pub name: String,
    pub role: Role,
}

/// What `redeem` answers.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Redeemed {
    /// `waiting`.
    pub status: String,
    pub code: String,
    pub expires: Millis,
}

/// A failed request, or a refused blob (§12.6).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ErrorMessage {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub blob: Option<u32>,
    pub code: ErrorCode,
    pub message: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub details: Option<Value>,
}

impl ErrorMessage {
    /// The answer to request `id` that failed with `error`: its code if it
    /// is a [`ChamberError`], else `internal` with its message.
    pub fn answering(id: u64, error: &anyhow::Error) -> Self {
        let chamber = error.downcast_ref::<ChamberError>();
        Self {
            id: Some(id),
            blob: None,
            code: chamber.map_or(ErrorCode::Internal, |e| e.code),
            message: chamber.map_or_else(|| format!("{error:#}"), |e| e.message.clone()),
            details: chamber
                .filter(|e| !e.details.is_empty())
                .map(|e| serde_json::to_value(&e.details).unwrap_or_default()),
        }
    }

    /// Back into the error it reported, for the caller of the request.
    pub fn into_error(self) -> ChamberError {
        let details = match self.details {
            Some(Value::Object(map)) => map.into_iter().collect(),
            _ => Default::default(),
        };
        ChamberError {
            code: self.code,
            message: self.message,
            details,
        }
    }
}

/// A blob an answer refers to, such as `fetchBranch`'s bundle: the blob
/// arrives first, then the result `{ "blob": id }`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct BlobRef {
    pub blob: u32,
}

/// A catalogue type as the session's message.
pub fn encode<T: Serialize>(message: &T) -> Message {
    serde_json::to_value(message).expect("catalogue types serialize")
}

/// A session's message as a catalogue type.
pub fn decode<T: DeserializeOwned>(message: Message) -> Result<T> {
    let kind = message["t"].as_str().unwrap_or("?").to_owned();
    serde_json::from_value(message).with_context(|| format!("a malformed {kind:?} message"))
}

/// A request's `id`, for answering one whose type isn't known with
/// `unsupported` (§3.3); messages without one are ignored.
pub fn request_id(message: &Message) -> Option<u64> {
    message.get("id").and_then(Value::as_u64)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn messages_match_the_catalogue() {
        let welcome = json!({ "t": "welcome", "protocol": "0.1", "caps": ["blobs"],
            "host": { "id": "h_7q2mx4kdhw3ra5ntj6bzyfe2lu", "name": "Tobi's Mac" },
            "you": { "status": "member", "device": "d_k3m9xq2w7hpe4nva5tz6bjy3lc",
                     "member": { "id": "m_4kqzv7hx2w6pe3na", "label": "Ana", "name": "Ana Lopes",
                                 "color": 3, "projects": [{ "id": "p_shop", "name": "shop-app",
                                                           "role": "collaborator" }] } },
            "streamEnd": 18233 });
        let HostMessage::Welcome(parsed) = decode(welcome.clone()).unwrap() else {
            panic!("not a welcome");
        };
        assert!(matches!(parsed.you, You::Member { .. }));
        assert_eq!(encode(&HostMessage::Welcome(parsed)), welcome);

        let redeem = json!({ "t": "redeem", "id": 1, "invite": "c1.x", "name": "Gisela" });
        assert!(matches!(
            decode(redeem).unwrap(),
            ClientMessage::Redeem { id: 1, .. }
        ));
        let call = json!({ "t": "call", "id": 7, "cmd": { "method": "listThreads" } });
        assert!(matches!(
            decode(call).unwrap(),
            ClientMessage::Call { id: 7, .. }
        ));
        let stream = json!({ "t": "stream", "lease": "l_1", "kind": "text", "delta": "hi" });
        assert!(matches!(
            decode(stream).unwrap(),
            ClientMessage::Stream { .. }
        ));
        let waiting = json!({ "status": "waiting", "code": "482 913", "expires": 1 });
        assert!(matches!(
            serde_json::from_value(waiting).unwrap(),
            You::Waiting { .. }
        ));
        assert_eq!(request_id(&json!({ "t": "unknown", "id": 4 })), Some(4));
        assert!(decode::<ClientMessage>(json!({ "t": "unknown" })).is_err());
    }

    #[test]
    fn errors_keep_their_code_and_details() {
        let mut conflict = ChamberError::new(ErrorCode::Conflict, "No longer pending.");
        conflict
            .details
            .insert("answeredBy".into(), json!("m_tobixq2w7hpe4nva"));
        let answer = ErrorMessage::answering(40, &conflict.clone().into());
        let sent = encode(&HostMessage::Error(answer));
        assert_eq!(sent["code"], "conflict");
        assert_eq!(sent["details"]["answeredBy"], "m_tobixq2w7hpe4nva");
        let HostMessage::Error(back) = decode(sent).unwrap() else {
            panic!("not an error");
        };
        assert_eq!(back.into_error(), conflict);
        let internal = ErrorMessage::answering(1, &anyhow::anyhow!("boom"));
        assert_eq!(internal.code, ErrorCode::Internal);
    }
}
