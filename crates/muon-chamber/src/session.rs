//! One authenticated, encrypted Chamber connection
//! (docs/multiplayer/protocol.md §3): the Noise transport over a [`Pipe`]
//! of binary messages, with framing, blobs, size limits and pings. Either
//! end is a [`NoiseSession`]; `server` and `client` make them.

use std::time::Duration;

use anyhow::{Result, anyhow, bail};
use async_trait::async_trait;
use futures::{SinkExt, StreamExt};
use serde_json::{Value, json};
use snow::TransportState;
use tokio::io::{AsyncRead, AsyncWrite};
use tokio::sync::mpsc;
use tokio::time::{Instant, sleep_until};
use tokio_tungstenite::WebSocketStream;
use tokio_tungstenite::tungstenite::Message as WsMessage;
use tokio_tungstenite::tungstenite::error::{CapacityError, Error as WsError};
use tokio_tungstenite::tungstenite::protocol::CloseFrame;
use tokio_tungstenite::tungstenite::protocol::WebSocketConfig;

use super::frame::{self, Assembled, Assembler, BlobStart, FrameError, MAX_JSON, MAX_NOISE};
use super::noise::Handshake;
use super::{BlobPurpose, Incoming, Message, PublicKey, Session};
use crate::protocol::now_ms;

/// WebSocket close codes (§12.8).
pub mod close {
    pub const NORMAL: u16 = 1000;
    pub const PROTOCOL_ERROR: u16 = 1002;
    /// A text frame, which Chamber never sends.
    pub const UNSUPPORTED_DATA: u16 = 1003;
    /// The connection dropped without a close frame, or went silent.
    pub const ABNORMAL: u16 = 1006;
    pub const TOO_LARGE: u16 = 1009;
    pub const AUTH_FAILED: u16 = 4001;
    pub const REVOKED: u16 = 4003;
    pub const DENIED: u16 = 4004;
    /// An admin closed this member's sessions; they're still a member, and
    /// reconnect when they choose to, never on their own.
    pub const DISCONNECTED: u16 = 4005;
    pub const RATE_LIMITED: u16 = 4008;
    pub const REPLACED: u16 = 4009;
    pub const VERSION: u16 = 4010;
    pub const SHUTTING_DOWN: u16 = 4011;
    /// Client-side only: the host's key isn't the pinned one.
    pub const HOST_KEY_MISMATCH: u16 = 4012;
    /// A device that isn't a member wasn't let in in time: it didn't
    /// redeem an invite soon enough, or its wait in the waiting room ran out.
    pub const NOT_LET_IN: u16 = 4013;
}

/// Send a ping after this much silence, and close if nothing comes back
/// within as long again (§3.5).
pub const PING_AFTER: Duration = Duration::from_secs(20);
pub const PONG_DEADLINE: Duration = Duration::from_secs(20);
/// Plaintexts queued for the socket per direction: room for the largest
/// JSON message at once (16 MiB in 65 518-byte parts), so a message is
/// queued whole or not at all.
const QUEUE: usize = 320;

/// How a session ended: its close code and why.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{reason}")]
pub struct SessionClosed {
    pub code: u16,
    pub reason: String,
}

impl SessionClosed {
    pub fn new(code: u16, reason: impl Into<String>) -> Self {
        Self {
            code,
            reason: reason.into(),
        }
    }
}

/// One item on a pipe.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Wire {
    Binary(Vec<u8>),
    /// A text frame: never valid in Chamber.
    Text,
    Close(u16, String),
}

/// Binary messages in both directions: a WebSocket, or two in-memory ends.
pub struct Pipe {
    tx: mpsc::Sender<Wire>,
    rx: mpsc::Receiver<Wire>,
}

/// The WebSocket limits: one Noise message per binary message.
pub fn websocket_config() -> WebSocketConfig {
    WebSocketConfig::default()
        .max_message_size(Some(MAX_NOISE))
        .max_frame_size(Some(MAX_NOISE))
}

impl Pipe {
    /// Two connected ends, for tests and for hosts in the same process.
    pub fn pair() -> (Pipe, Pipe) {
        let (a_tx, b_rx) = mpsc::channel(QUEUE);
        let (b_tx, a_rx) = mpsc::channel(QUEUE);
        (Pipe { tx: a_tx, rx: a_rx }, Pipe { tx: b_tx, rx: b_rx })
    }

    /// Drive `socket` from two tasks, one reading and one writing. They
    /// end when the pipe is dropped or the socket closes.
    pub fn websocket<S>(socket: WebSocketStream<S>) -> Pipe
    where
        S: AsyncRead + AsyncWrite + Unpin + Send + 'static,
    {
        let (mut sink, mut stream) = socket.split();
        let (out_tx, mut out_rx) = mpsc::channel::<Wire>(QUEUE);
        let (in_tx, in_rx) = mpsc::channel::<Wire>(QUEUE);
        let closer = in_tx.clone();
        tokio::spawn(async move {
            while let Some(item) = out_rx.recv().await {
                let message = match item {
                    Wire::Binary(bytes) => WsMessage::Binary(bytes.into()),
                    Wire::Text => continue,
                    Wire::Close(code, reason) => {
                        let frame = CloseFrame {
                            code: code.into(),
                            reason: reason.into(),
                        };
                        let _ = sink.send(WsMessage::Close(Some(frame))).await;
                        return;
                    }
                };
                if sink.send(message).await.is_err() {
                    let _ = closer.try_send(Wire::Close(
                        close::ABNORMAL,
                        "The connection dropped".into(),
                    ));
                    return;
                }
            }
            let _ = sink.send(WsMessage::Close(None)).await;
        });
        tokio::spawn(async move {
            while let Some(message) = stream.next().await {
                let item = match message {
                    Ok(WsMessage::Binary(bytes)) => Wire::Binary(bytes.into()),
                    Ok(WsMessage::Text(_)) => Wire::Text,
                    Ok(WsMessage::Close(frame)) => {
                        let (code, reason) = frame.map_or((close::NORMAL, String::new()), |f| {
                            (f.code.into(), f.reason.to_string())
                        });
                        let _ = in_tx.send(Wire::Close(code, reason)).await;
                        return;
                    }
                    Ok(_) => continue,
                    Err(WsError::Capacity(CapacityError::MessageTooLong { .. })) => {
                        let _ = in_tx
                            .send(Wire::Close(
                                close::TOO_LARGE,
                                "A message over the limit".into(),
                            ))
                            .await;
                        return;
                    }
                    Err(e) => Wire::Close(close::ABNORMAL, format!("The connection dropped: {e}")),
                };
                let last = matches!(item, Wire::Close(..));
                if in_tx.send(item).await.is_err() || last {
                    return;
                }
            }
            let _ = in_tx
                .send(Wire::Close(
                    close::ABNORMAL,
                    "The connection dropped".into(),
                ))
                .await;
        });
        Pipe {
            tx: out_tx,
            rx: in_rx,
        }
    }

    pub(super) async fn send_binary(&mut self, bytes: Vec<u8>) -> Result<()> {
        self.tx.send(Wire::Binary(bytes)).await.map_err(|_| {
            anyhow!(SessionClosed::new(
                close::ABNORMAL,
                "The connection dropped"
            ))
        })
    }

    /// The next binary message; anything else ends the session.
    pub(super) async fn recv_binary(&mut self) -> Result<Vec<u8>> {
        match self.rx.recv().await {
            Some(Wire::Binary(bytes)) => Ok(bytes),
            Some(Wire::Text) => {
                self.close(close::UNSUPPORTED_DATA, "Text frames aren't Chamber")
                    .await;
                bail!(SessionClosed::new(close::UNSUPPORTED_DATA, "A text frame"))
            }
            Some(Wire::Close(code, reason)) => bail!(SessionClosed::new(code, reason)),
            None => bail!(SessionClosed::new(
                close::ABNORMAL,
                "The connection dropped"
            )),
        }
    }

    pub(super) async fn close(&mut self, code: u16, reason: &str) {
        let _ = self.tx.send(Wire::Close(code, reason.to_owned())).await;
    }
}

/// A session after its handshake. Implements [`Session`]; `recv` must be
/// called for pings to be answered and sent. Every await is cancel-safe:
/// a message is queued whole or not at all, so `send` and `recv` can race
/// in a `select!`.
pub struct NoiseSession {
    pipe: Pipe,
    noise: TransportState,
    peer: PublicKey,
    peer_name: Option<String>,
    peer_software: String,
    hash: [u8; 32],
    version: String,
    caps: Vec<String>,
    assembler: Assembler,
    heard: Instant,
    pinged: Option<Instant>,
    /// A ping to answer, sent at the next `recv`.
    owed_pong: Option<Value>,
    closed: Option<SessionClosed>,
}

impl NoiseSession {
    pub fn new(pipe: Pipe, handshake: Handshake) -> Self {
        Self {
            pipe,
            noise: handshake.transport,
            peer: handshake.peer.identity,
            peer_name: handshake.peer.name,
            peer_software: handshake.peer.software,
            hash: handshake.hash,
            version: handshake.version,
            caps: handshake.caps,
            assembler: Assembler::default(),
            heard: Instant::now(),
            pinged: None,
            owed_pong: None,
            closed: None,
        }
    }

    /// The name the host gave in its handshake; a suggestion (§2.6).
    pub fn peer_name(&self) -> Option<&str> {
        self.peer_name.as_deref()
    }

    pub fn peer_software(&self) -> &str {
        &self.peer_software
    }

    /// The protocol version both ends speak.
    pub fn version(&self) -> &str {
        &self.version
    }

    /// The capabilities both ends have.
    pub fn caps(&self) -> &[String] {
        &self.caps
    }

    /// End the session with `code` (§12.8) and why. Later calls fail.
    pub async fn close_with(&mut self, code: u16, reason: &str) {
        if self.closed.is_none() {
            self.pipe.close(code, reason).await;
            self.closed = Some(SessionClosed::new(code, reason));
        }
    }

    fn check_open(&self) -> Result<()> {
        match &self.closed {
            Some(closed) => Err(closed.clone().into()),
            None => Ok(()),
        }
    }

    /// Queue `plaintexts` as one unit: room for all of them first, then
    /// encrypt and queue without awaiting, so nonces and parts never gap.
    async fn queue(&mut self, plaintexts: Vec<Vec<u8>>) -> Result<()> {
        self.check_open()?;
        let permits = self
            .pipe
            .tx
            .reserve_many(plaintexts.len())
            .await
            .map_err(|_| {
                anyhow!(SessionClosed::new(
                    close::ABNORMAL,
                    "The connection dropped"
                ))
            })?;
        let mut buffer = vec![0u8; MAX_NOISE];
        for (permit, plaintext) in permits.zip(plaintexts) {
            let n = self.noise.write_message(&plaintext, &mut buffer)?;
            permit.send(Wire::Binary(buffer[..n].to_vec()));
        }
        Ok(())
    }

    /// End the session for `error`, answering with the right close code.
    async fn fail(&mut self, code: u16, reason: String) -> anyhow::Error {
        self.close_with(code, &reason).await;
        SessionClosed::new(code, reason).into()
    }

    /// One plaintext in, maybe something complete out.
    async fn take(&mut self, ciphertext: Vec<u8>) -> Result<Option<Incoming>> {
        let mut plaintext = vec![0u8; MAX_NOISE];
        let Ok(n) = self.noise.read_message(&ciphertext, &mut plaintext) else {
            let reason = "A message didn't decrypt: replayed, reordered or changed".into();
            return Err(self.fail(close::PROTOCOL_ERROR, reason).await);
        };
        self.heard = Instant::now();
        self.pinged = None;
        let assembled = match self.assembler.push(&plaintext[..n]) {
            Ok(assembled) => assembled,
            Err(FrameError::TooLarge(reason)) => {
                return Err(self.fail(close::TOO_LARGE, reason).await);
            }
            Err(FrameError::Invalid(reason)) => {
                return Err(self.fail(close::PROTOCOL_ERROR, reason).await);
            }
        };
        match assembled {
            None => Ok(None),
            Some(Assembled::Blob { id, purpose, bytes }) => {
                Ok(Some(Incoming::Blob { id, purpose, bytes }))
            }
            Some(Assembled::Json(bytes)) => {
                let Ok(message) = serde_json::from_slice::<Value>(&bytes) else {
                    return Err(self
                        .fail(close::PROTOCOL_ERROR, "A message isn't JSON".into())
                        .await);
                };
                match message["t"].as_str() {
                    Some("ping") => {
                        self.owed_pong = Some(json!({ "t": "pong", "at": message["at"] }));
                        Ok(None)
                    }
                    Some("pong") => Ok(None),
                    Some("blobStart") => {
                        let start = serde_json::from_value::<BlobStart>(message);
                        let announced = match start {
                            Ok(start) => self.assembler.announce(start),
                            Err(e) => Err(FrameError::Invalid(format!("A bad blobStart: {e}"))),
                        };
                        match announced {
                            Ok(()) => Ok(None),
                            Err(FrameError::TooLarge(reason)) => {
                                Err(self.fail(close::TOO_LARGE, reason).await)
                            }
                            Err(FrameError::Invalid(reason)) => {
                                Err(self.fail(close::PROTOCOL_ERROR, reason).await)
                            }
                        }
                    }
                    _ => Ok(Some(Incoming::Message(message))),
                }
            }
        }
    }
}

#[async_trait]
impl Session for NoiseSession {
    fn peer(&self) -> &PublicKey {
        &self.peer
    }

    fn handshake_hash(&self) -> [u8; 32] {
        self.hash
    }

    async fn close(&mut self, code: u16) -> Result<()> {
        self.close_with(code, "").await;
        Ok(())
    }

    async fn send(&mut self, message: &Message) -> Result<()> {
        let json = serde_json::to_vec(message)?;
        if json.len() > MAX_JSON {
            bail!(super::ChamberError::new(
                super::ErrorCode::TooLarge,
                "A message over 16 MiB"
            ));
        }
        self.queue(frame::json_parts(&json)).await
    }

    /// Cancelling it midway abandons the blob; the other end drops it with
    /// the session or when its limit is reached.
    async fn send_blob(&mut self, id: u32, purpose: BlobPurpose, bytes: &[u8]) -> Result<()> {
        if bytes.len() as u64 > frame::blob_limit(purpose) {
            bail!(super::ChamberError::new(
                super::ErrorCode::TooLarge,
                "A blob over its limit"
            ));
        }
        let mut start = serde_json::to_value(BlobStart::of(id, purpose, bytes))?;
        start["t"] = "blobStart".into();
        self.send(&start).await?;
        for chunk in frame::blob_chunks(id, bytes) {
            self.queue(vec![chunk]).await?;
        }
        Ok(())
    }

    async fn recv(&mut self) -> Result<Incoming> {
        loop {
            self.check_open()?;
            if let Some(pong) = self.owed_pong.clone() {
                self.send(&pong).await?;
                self.owed_pong = None;
            }
            let deadline = match self.pinged {
                Some(at) => at + PONG_DEADLINE,
                None => self.heard + PING_AFTER,
            };
            let item = tokio::select! {
                item = self.pipe.rx.recv() => Some(item),
                () = sleep_until(deadline) => None,
            };
            let Some(item) = item else {
                if self.pinged.is_some() {
                    let reason = "The other end stopped answering".into();
                    return Err(self.fail(close::ABNORMAL, reason).await);
                }
                self.send(&json!({ "t": "ping", "at": now_ms() })).await?;
                self.pinged = Some(Instant::now());
                continue;
            };
            match item {
                Some(Wire::Binary(ciphertext)) => {
                    if let Some(incoming) = self.take(ciphertext).await? {
                        return Ok(incoming);
                    }
                }
                Some(Wire::Text) => {
                    return Err(self
                        .fail(close::UNSUPPORTED_DATA, "Text frames aren't Chamber".into())
                        .await);
                }
                Some(Wire::Close(code, reason)) => {
                    let closed = SessionClosed::new(code, reason);
                    self.closed = Some(closed.clone());
                    return Err(closed.into());
                }
                None => {
                    let closed = SessionClosed::new(close::ABNORMAL, "The connection dropped");
                    self.closed = Some(closed.clone());
                    return Err(closed.into());
                }
            }
        }
    }
}

#[cfg(test)]
pub(super) mod tests {
    use std::sync::Arc;

    use bytes::Bytes;

    use super::*;
    use crate::keys::KeyPair;
    use crate::noise::{Expect, LocalIdentity, initiate, respond};

    /// A client and a host session over an in-memory pipe. Without
    /// `forward`, what the client sends after the handshake doesn't reach
    /// the host: the test reads it from `sent` and delivers it, or anything
    /// else, with `inject`.
    pub(crate) struct Tapped {
        pub client: NoiseSession,
        pub host: NoiseSession,
        pub sent: mpsc::UnboundedReceiver<Vec<u8>>,
        pub inject: mpsc::Sender<Wire>,
    }

    pub(crate) async fn connected() -> (NoiseSession, NoiseSession) {
        let tapped = tapped(true).await;
        (tapped.client, tapped.host)
    }

    pub(crate) async fn tapped(forward: bool) -> Tapped {
        let host_id = LocalIdentity::host(Arc::new(KeyPair::generate().unwrap()), "Host", "test");
        let device = LocalIdentity::device(Arc::new(KeyPair::generate().unwrap()), "test");
        let (mut client_pipe, mut relay_client) = Pipe::pair();
        let (mut relay_host, mut host_pipe) = Pipe::pair();
        let (sent_tx, sent) = mpsc::unbounded_channel();
        let inject = relay_host.tx.clone();
        tokio::spawn(async move {
            let mut handshake = 2;
            loop {
                tokio::select! {
                    item = relay_client.rx.recv() => {
                        let Some(item) = item else { return };
                        let pass = match &item {
                            Wire::Binary(_) if handshake > 0 => {
                                handshake -= 1;
                                true
                            }
                            Wire::Binary(bytes) => {
                                let _ = sent_tx.send(bytes.clone());
                                forward
                            }
                            _ => true,
                        };
                        if pass && relay_host.tx.send(item).await.is_err() {
                            return;
                        }
                    }
                    item = relay_host.rx.recv() => {
                        let Some(item) = item else { return };
                        if relay_client.tx.send(item).await.is_err() {
                            return;
                        }
                    }
                }
            }
        });
        let expect = Expect::Pinned(*host_id.key.public());
        let (client, host) = tokio::join!(
            initiate(&mut client_pipe, &device, expect),
            respond(&mut host_pipe, &host_id)
        );
        Tapped {
            client: NoiseSession::new(client_pipe, client.unwrap()),
            host: NoiseSession::new(host_pipe, host.unwrap()),
            sent,
            inject,
        }
    }

    fn closed_code(error: &anyhow::Error) -> u16 {
        error.downcast_ref::<SessionClosed>().expect("closed").code
    }

    #[tokio::test]
    async fn messages_and_blobs_cross_in_order() {
        let (mut client, mut host) = connected().await;
        // Each end proved its own identity to the other.
        assert_ne!(client.peer(), host.peer());
        assert_eq!(client.handshake_hash(), host.handshake_hash());
        assert_eq!(client.peer_name(), Some("Host"));

        let big = json!({ "t": "call", "id": 1, "text": "y".repeat(300_000) });
        client.send(&big).await.unwrap();
        client
            .send_blob(3, BlobPurpose::Attachment, b"png bytes")
            .await
            .unwrap();
        client.send(&json!({ "t": "call", "id": 2 })).await.unwrap();
        assert_eq!(host.recv().await.unwrap(), Incoming::Message(big));
        assert_eq!(
            host.recv().await.unwrap(),
            Incoming::Blob {
                id: 3,
                purpose: BlobPurpose::Attachment,
                bytes: Bytes::from_static(b"png bytes"),
            }
        );
        assert_eq!(
            host.recv().await.unwrap(),
            Incoming::Message(json!({ "t": "call", "id": 2 }))
        );
        host.send(&json!({ "t": "result", "id": 1 })).await.unwrap();
        assert!(matches!(client.recv().await.unwrap(), Incoming::Message(_)));
    }

    #[tokio::test]
    async fn a_replayed_reordered_or_flipped_message_ends_the_session() {
        for attack in ["replay", "reorder", "flip"] {
            let mut tapped = tapped(false).await;
            let mut sent = Vec::new();
            for id in 1..=2 {
                tapped
                    .client
                    .send(&json!({ "t": "call", "id": id }))
                    .await
                    .unwrap();
                sent.push(tapped.sent.recv().await.unwrap());
            }
            let deliveries = match attack {
                "replay" => vec![sent[0].clone(), sent[0].clone()],
                "reorder" => vec![sent[1].clone()],
                _ => {
                    let mut flipped = sent[0].clone();
                    flipped[3] ^= 1;
                    vec![flipped]
                }
            };
            let honest = deliveries.len() - 1;
            for ciphertext in deliveries {
                tapped.inject.send(Wire::Binary(ciphertext)).await.unwrap();
            }
            for _ in 0..honest {
                assert!(matches!(
                    tapped.host.recv().await.unwrap(),
                    Incoming::Message(_)
                ));
            }
            let ended = tapped.host.recv().await.unwrap_err();
            assert_eq!(closed_code(&ended), close::PROTOCOL_ERROR, "{attack}");
            assert!(tapped.host.recv().await.is_err(), "stays closed");
            assert!(tapped.host.send(&json!({ "t": "x" })).await.is_err());
        }
    }

    #[tokio::test]
    async fn text_frames_are_refused_and_oversize_closes_with_1009() {
        let mut tapped = tapped(false).await;
        tapped.inject.send(Wire::Text).await.unwrap();
        let ended = tapped.host.recv().await.unwrap_err();
        assert_eq!(closed_code(&ended), close::UNSUPPORTED_DATA);

        let (mut client, mut host) = connected().await;
        let start = json!({ "t": "blobStart", "blob": 1, "size": (64u64 << 20) + 1,
                             "sha256": "", "purpose": "attachment" });
        client.send(&start).await.unwrap();
        let ended = host.recv().await.unwrap_err();
        assert_eq!(closed_code(&ended), close::TOO_LARGE);

        let (mut client, _host) = connected().await;
        let huge = json!({ "t": "call", "text": "z".repeat(MAX_JSON) });
        assert!(client.send(&huge).await.is_err());
    }

    #[tokio::test(start_paused = true)]
    async fn idle_sessions_ping_and_close_on_a_missing_pong() {
        // Both ends listening: pings and pongs keep it open.
        let (mut client, mut host) = connected().await;
        let listening = tokio::spawn(async move {
            let _ = host.recv().await;
        });
        let quiet = tokio::time::timeout(Duration::from_secs(120), client.recv()).await;
        assert!(quiet.is_err(), "still open after two minutes");
        listening.abort();

        // The other end never answers: closed after the ping and the deadline.
        let (mut client, _host) = connected().await;
        let started = Instant::now();
        let ended = client.recv().await.unwrap_err();
        assert_eq!(closed_code(&ended), close::ABNORMAL);
        assert_eq!(started.elapsed(), PING_AFTER + PONG_DEADLINE);
    }
}
