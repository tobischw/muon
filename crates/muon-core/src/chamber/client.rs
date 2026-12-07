//! A client's end of Chamber (docs/multiplayer/protocol.md §3): connecting
//! to a host over a WebSocket, the Noise handshake with the host's key
//! pinned, and [`Chamber`], the transport the hub reaches a shared host
//! through. Reconnecting is the hub's job, as for runners.

use std::collections::{HashMap, VecDeque};
use std::net::IpAddr;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

use anyhow::{Context, Result, anyhow, bail};
use async_trait::async_trait;
use bytes::Bytes;
use futures::FutureExt;
use futures::StreamExt;
use reqwest::Url;
use serde_json::{Value, json};
use tokio::io::{AsyncRead, AsyncWrite};
use tokio::net::TcpStream;
use tokio::sync::{Notify, mpsc, oneshot};
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::error::Error as WsError;
use tokio_tungstenite::tungstenite::http::HeaderValue;

use super::invites::{self, Presented};
use super::keys::KeyPair;
use super::members::verification_code;
use super::noise::{Expect, LocalIdentity, initiate};
use super::picture;
use super::presence::{Heard, Report};
use super::server::SUBPROTOCOL;
use super::session::{NoiseSession, Pipe, SessionClosed, close, websocket_config};
use super::sso::browser::{self, Authorize};
use super::sso::provider::Provider;
use super::wire::{self, BlobRef, ClientMessage, HostAbout, HostMessage, WelcomeMember, You};
use super::{BlobPurpose, ChamberError, Incoming, PublicKey, Role, Session};
use crate::chamber::link::{
    Admission, Connector, LinkError, OpenUrl, PinnedHost, SharedTransport, Subscription, Transport,
    Waiting,
};
use crate::protocol::runner::{Command, Frame, Hello, Identity, PROTOCOL};
use crate::protocol::turn::{StreamDelta, TurnCommand};
use crate::protocol::{
    EngineEvent, HostNoticeKind, MemberInfo, ProjectEnvelope, ProjectId, TeamDirectory, TeamSso,
};

pub use super::wire::Welcome;

/// How long connecting, the handshake and `welcome` may take together.
const CONNECT_TIMEOUT: Duration = Duration::from_secs(15);
/// How long a call waits for a blob its answer named.
const BLOB_TIMEOUT: Duration = Duration::from_secs(120);
/// Finished blobs kept until someone takes them.
const KEPT_BLOBS: usize = 8;

/// Plain `http://` and `ws://` carry everything in the clear (Chamber's
/// inner session still protects its content, but not who connects where),
/// so they're only used where the network keeps them private: this
/// machine (an SSH tunnel) or a Tailscale address, whose traffic WireGuard
/// encrypts. Anything else needs `https://` or `wss://`. Shared with
/// runners' HTTP transport (§3.2).
pub async fn require_private_or_tls(url: &Url) -> Result<()> {
    if matches!(url.scheme(), "https" | "wss") {
        return Ok(());
    }
    let Some(host) = url.host_str() else {
        bail!("{url} has no host");
    };
    let host = host.trim_start_matches('[').trim_end_matches(']');
    let addresses: Vec<IpAddr> = match host.parse() {
        Ok(ip) => vec![ip],
        Err(_) if host == "localhost" => return Ok(()),
        Err(_) => {
            let port = url.port_or_known_default().unwrap_or(80);
            tokio::net::lookup_host((host, port))
                .await
                .map_err(|e| LinkError::Unreachable(format!("{host}: {e}")))?
                .map(|address| address.ip())
                .collect()
        }
    };
    if addresses.is_empty() || !addresses.iter().all(|ip| is_private_link(*ip)) {
        let secure = if url.scheme() == "ws" {
            "wss://"
        } else {
            "https://"
        };
        bail!(
            "{url} is plain {}:// on a network that can read it. Use {secure}, an SSH tunnel or Tailscale.",
            url.scheme()
        );
    }
    Ok(())
}

/// Whether traffic to `ip` in the clear stays private: loopback, or
/// Tailscale's ranges (100.64.0.0/10 and fd7a:115c:a1e0::/48).
fn is_private_link(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(ip) => {
            let [a, b, ..] = ip.octets();
            ip.is_loopback() || (a == 100 && b & 0xc0 == 64)
        }
        IpAddr::V6(ip) => {
            let tailscale = ip.segments()[..3] == [0xfd7a, 0x115c, 0xa1e0];
            ip.is_loopback()
                || tailscale
                || ip
                    .to_ipv4_mapped()
                    .is_some_and(|v4| is_private_link(v4.into()))
        }
    }
}

/// Where to connect, as whom, and which host key to accept.
#[derive(Debug, Clone)]
pub struct Target {
    /// `wss://…/chamber`, or `ws://` on loopback or Tailscale. It may be a
    /// relay's `wss://…/c/<host id>`: the host key is checked inside the
    /// session either way, so a relay can't stand in for the host.
    pub url: String,
    pub expect: Expect,
    pub device: Arc<KeyPair>,
    /// What this Muon calls itself in the handshake, such as `Muon 0.4.0`.
    pub software: String,
}

/// Open a session with a host: the WebSocket (no redirects followed), then
/// the handshake, which fails before identifying this device if the host
/// isn't the one expected.
pub async fn connect(target: &Target) -> Result<NoiseSession> {
    let url = Url::parse(&target.url).with_context(|| format!("{} isn't a URL", target.url))?;
    let stream = dial(&url).await?;
    let mut request = url
        .as_str()
        .into_client_request()
        .map_err(|e| anyhow!("{url} isn't a WebSocket address: {e}"))?;
    request.headers_mut().insert(
        "Sec-WebSocket-Protocol",
        HeaderValue::from_static(SUBPROTOCOL),
    );
    let mut pipe = upgrade(request, stream).await?;
    let identity = LocalIdentity::device(target.device.clone(), &target.software);
    let handshake = initiate(&mut pipe, &identity, target.expect).await?;
    Ok(NoiseSession::new(pipe, handshake))
}

/// A stream to a WebSocket's server, over TLS or not.
pub(crate) trait Stream: AsyncRead + AsyncWrite + Unpin + Send {}
impl<T: AsyncRead + AsyncWrite + Unpin + Send> Stream for T {}

/// A connection to `url`'s server, inside TLS for `wss://`; plain `ws://`
/// only where [`require_private_or_tls`] allows it. Shared with hosts
/// registering at relays.
pub(crate) async fn dial(url: &Url) -> Result<Box<dyn Stream>> {
    if !matches!(url.scheme(), "ws" | "wss") {
        bail!("A shared host's address starts with wss:// (or ws:// on this machine or Tailscale)");
    }
    require_private_or_tls(url).await?;
    let host = url.host_str().context("The address has no host")?;
    let host = host
        .trim_start_matches('[')
        .trim_end_matches(']')
        .to_owned();
    let port = url.port_or_known_default().unwrap_or(443);
    let unreachable = |e: &dyn std::fmt::Display| LinkError::Unreachable(format!("{url}: {e}"));
    let tcp = TcpStream::connect((host.as_str(), port))
        .await
        .map_err(|e| unreachable(&e))?;
    if url.scheme() == "ws" {
        return Ok(Box::new(tcp));
    }
    let name = rustls::pki_types::ServerName::try_from(host.clone())
        .map_err(|e| anyhow!("{host} isn't a host name: {e}"))?;
    let tls = tls()?
        .connect(name, tcp)
        .await
        .map_err(|e| unreachable(&e))?;
    Ok(Box::new(tls))
}

type WsRequest = tokio_tungstenite::tungstenite::handshake::client::Request;

async fn upgrade<S>(request: WsRequest, stream: S) -> Result<Pipe>
where
    S: AsyncRead + AsyncWrite + Unpin + Send + 'static,
{
    let (socket, response) =
        tokio_tungstenite::client_async_with_config(request, stream, Some(websocket_config()))
            .await
            .map_err(|e| match e {
                WsError::Http(response) if response.status().is_redirection() => {
                    anyhow!(LinkError::Unreachable(
                        "The host answered with a redirect, which Chamber never follows".into()
                    ))
                }
                WsError::Http(response) => anyhow!(LinkError::Unreachable(format!(
                    "The host answered {} instead of opening Chamber",
                    response.status()
                ))),
                other => anyhow!(LinkError::Unreachable(format!(
                    "The WebSocket failed: {other}"
                ))),
            })?;
    let agreed = response
        .headers()
        .get("Sec-WebSocket-Protocol")
        .is_some_and(|v| v.as_bytes() == SUBPROTOCOL.as_bytes());
    if !agreed {
        bail!(LinkError::Unreachable(
            "That address doesn't speak Chamber".into()
        ));
    }
    Ok(Pipe::websocket(socket))
}

/// TLS with the system's trust store, on aws-lc-rs.
fn tls() -> Result<tokio_rustls::TlsConnector> {
    static CONFIG: OnceLock<Result<Arc<rustls::ClientConfig>, String>> = OnceLock::new();
    let config = CONFIG.get_or_init(|| {
        use rustls_platform_verifier::BuilderVerifierExt;
        let provider = Arc::new(rustls::crypto::aws_lc_rs::default_provider());
        let mut config = rustls::ClientConfig::builder_with_provider(provider)
            .with_safe_default_protocol_versions()
            .and_then(|builder| builder.with_platform_verifier())
            .map_err(|e| e.to_string())?
            .with_no_client_auth();
        config.alpn_protocols = vec![b"http/1.1".to_vec()];
        Ok(Arc::new(config))
    });
    match config {
        Ok(config) => Ok(tokio_rustls::TlsConnector::from(config.clone())),
        Err(e) => bail!("TLS isn't available: {e}"),
    }
}

/// What a session's error means to the hub.
fn link_error(error: anyhow::Error) -> anyhow::Error {
    let Some(closed) = error.downcast_ref::<SessionClosed>() else {
        return error;
    };
    match closed.code {
        close::HOST_KEY_MISMATCH => LinkError::HostKeyChanged.into(),
        close::REVOKED => LinkError::Removed.into(),
        close::DISCONNECTED => LinkError::Disconnected.into(),
        close::AUTH_FAILED | close::DENIED => LinkError::Refused.into(),
        _ => LinkError::Unreachable(closed.reason.clone()).into(),
    }
}

/// Work for a connection's task.
enum Job {
    /// A request; the task gives it an `id`.
    Request {
        message: Value,
        reply: oneshot::Sender<Result<Value>>,
    },
    /// `subscribe`: items go to `frames` from now on.
    Subscribe {
        after: u64,
        frames: mpsc::UnboundedSender<Result<Frame>>,
        reply: oneshot::Sender<Result<Value>>,
    },
    OneWay(Value),
    Blob {
        id: u32,
        purpose: BlobPurpose,
        bytes: Bytes,
        reply: oneshot::Sender<Result<()>>,
    },
}

/// What the host said that answers no request, and how the session ended.
enum News {
    Message(Box<HostMessage>),
    Ended(anyhow::Error),
}

/// Blobs the host sent, until a caller takes them.
#[derive(Default)]
struct Blobs {
    kept: Mutex<VecDeque<(u32, Bytes)>>,
    arrived: Notify,
}

impl Blobs {
    fn put(&self, id: u32, bytes: Bytes) {
        let mut kept = self.kept.lock().expect("blobs lock");
        kept.retain(|(kept, _)| *kept != id);
        if kept.len() >= KEPT_BLOBS {
            kept.pop_front();
        }
        kept.push_back((id, bytes));
        self.arrived.notify_waiters();
    }

    async fn take(&self, id: u32) -> Result<Bytes> {
        let wait = async {
            loop {
                let arrived = self.arrived.notified();
                {
                    let mut kept = self.kept.lock().expect("blobs lock");
                    if let Some(at) = kept.iter().position(|(kept, _)| *kept == id) {
                        return kept.remove(at).map(|(_, bytes)| bytes).expect("found");
                    }
                }
                arrived.await;
            }
        };
        tokio::time::timeout(BLOB_TIMEOUT, wait)
            .await
            .map_err(|_| anyhow!("The host didn't send blob {id}"))
    }
}

/// One live session, driven by its own task, which answers each request
/// with its result and hands stream items to the subscription.
struct Connection {
    jobs: mpsc::UnboundedSender<Job>,
    welcome: Welcome,
    host_key: PublicKey,
    host_name: Option<String>,
    software: String,
    hash: [u8; 32],
    blobs: Arc<Blobs>,
    /// `admitted`, `notice` and other host messages that answer nothing.
    news: Mutex<Option<mpsc::UnboundedReceiver<News>>>,
}

impl Connection {
    async fn open(target: &Target) -> Result<Self> {
        let opening = async {
            let mut session = connect(target).await?;
            let first = session.recv().await?;
            let Incoming::Message(message) = first else {
                bail!("The host sent a blob before welcome");
            };
            match wire::decode(message)? {
                HostMessage::Welcome(welcome) => Ok((session, welcome)),
                // Turned away: the close that follows says how.
                HostMessage::Notice { .. } => {
                    session.recv().await?;
                    bail!("The host didn't start with welcome")
                }
                _ => bail!("The host didn't start with welcome"),
            }
        };
        let (session, welcome) = tokio::time::timeout(CONNECT_TIMEOUT, opening)
            .await
            .map_err(|_| LinkError::Unreachable("The host didn't answer in time".into()))?
            .map_err(link_error)?;
        let (jobs, queue) = mpsc::unbounded_channel();
        let (news_tx, news) = mpsc::unbounded_channel();
        let blobs = Arc::new(Blobs::default());
        let connection = Self {
            jobs,
            welcome,
            host_key: *session.peer(),
            host_name: session.peer_name().map(str::to_owned),
            software: session.peer_software().to_owned(),
            hash: session.handshake_hash(),
            blobs: blobs.clone(),
            news: Mutex::new(Some(news)),
        };
        tokio::spawn(drive(session, queue, blobs, news_tx));
        Ok(connection)
    }

    fn is_open(&self) -> bool {
        !self.jobs.is_closed()
    }

    async fn request(&self, message: Value) -> Result<Value> {
        let (reply, answer) = oneshot::channel();
        self.jobs
            .send(Job::Request { message, reply })
            .map_err(|_| lost())?;
        answer.await.map_err(|_| lost())?
    }

    async fn call(&self, command: &Command) -> Result<Value> {
        self.request(json!({ "t": "call", "cmd": command })).await
    }

    fn one_way(&self, message: Value) {
        let _ = self.jobs.send(Job::OneWay(message));
    }

    async fn subscribe(&self, after: u64) -> Result<Subscription> {
        let (frames, items) = mpsc::unbounded_channel();
        let (reply, answer) = oneshot::channel();
        self.jobs
            .send(Job::Subscribe {
                after,
                frames,
                reply,
            })
            .map_err(|_| lost())?;
        answer.await.map_err(|_| lost())??;
        Ok(tokio_stream_of(items))
    }

    async fn send_blob(&self, id: u32, purpose: BlobPurpose, bytes: Bytes) -> Result<()> {
        let (reply, done) = oneshot::channel();
        self.jobs
            .send(Job::Blob {
                id,
                purpose,
                bytes,
                reply,
            })
            .map_err(|_| lost())?;
        done.await.map_err(|_| lost())?
    }
}

fn lost() -> anyhow::Error {
    LinkError::Unreachable("The connection to the host dropped".into()).into()
}

fn tokio_stream_of(mut items: mpsc::UnboundedReceiver<Result<Frame>>) -> Subscription {
    futures::stream::poll_fn(move |cx| items.poll_recv(cx)).boxed()
}

/// The connection's task: send what callers queue, route what the host sends.
async fn drive(
    mut session: NoiseSession,
    mut queue: mpsc::UnboundedReceiver<Job>,
    blobs: Arc<Blobs>,
    news: mpsc::UnboundedSender<News>,
) {
    let mut next_id = 1u64;
    let mut pending: HashMap<u64, oneshot::Sender<Result<Value>>> = HashMap::new();
    let mut frames: Option<mpsc::UnboundedSender<Result<Frame>>> = None;
    let mut heard = Heard::default();
    let ended = loop {
        let woke = tokio::select! {
            job = queue.recv() => Ok(job),
            incoming = session.recv() => Err(incoming),
        };
        match woke {
            Ok(None) => {
                session.close_with(close::NORMAL, "").await;
                return;
            }
            Ok(Some(job)) => {
                let sent = match job {
                    Job::Request { mut message, reply } => {
                        message["id"] = next_id.into();
                        pending.insert(next_id, reply);
                        next_id += 1;
                        session.send(&message).await
                    }
                    Job::Subscribe {
                        after,
                        frames: to,
                        reply,
                    } => {
                        frames = Some(to);
                        pending.insert(next_id, reply);
                        let message = json!({ "t": "subscribe", "id": next_id, "after": after });
                        next_id += 1;
                        session.send(&message).await
                    }
                    Job::OneWay(message) => session.send(&message).await,
                    Job::Blob {
                        id,
                        purpose,
                        bytes,
                        reply,
                    } => match session.send_blob(id, purpose, &bytes).await {
                        Ok(()) => {
                            let _ = reply.send(Ok(()));
                            Ok(())
                        }
                        Err(e) => {
                            let _ = reply.send(Err(copy(&e)));
                            Err(e)
                        }
                    },
                };
                if let Err(e) = sent {
                    break e;
                }
            }
            Err(Ok(Incoming::Blob { id, bytes, .. })) => blobs.put(id, bytes),
            Err(Ok(Incoming::Message(message))) => {
                route(message, &mut pending, frames.as_ref(), &news, &mut heard);
            }
            Err(Err(e)) => break e,
        }
    };
    let error = link_error(ended);
    for (_, reply) in pending.drain() {
        let _ = reply.send(Err(copy(&error)));
    }
    if let Some(frames) = frames {
        let _ = frames.send(Err(copy(&error)));
    }
    let _ = news.send(News::Ended(error));
}

/// The same error again, keeping a [`LinkError`]'s kind, which the hub acts on.
fn copy(error: &anyhow::Error) -> anyhow::Error {
    match error.downcast_ref::<LinkError>() {
        Some(LinkError::Refused) => LinkError::Refused.into(),
        Some(LinkError::HostKeyChanged) => LinkError::HostKeyChanged.into(),
        Some(LinkError::Removed) => LinkError::Removed.into(),
        Some(LinkError::Disconnected) => LinkError::Disconnected.into(),
        Some(LinkError::SignInAgain) => LinkError::SignInAgain.into(),
        Some(LinkError::MissingPrerequisites) => LinkError::MissingPrerequisites.into(),
        Some(LinkError::Unreachable(why)) => LinkError::Unreachable(why.clone()).into(),
        None => anyhow!("{error:#}"),
    }
}

/// Hand one message from the host to whoever waits for it.
fn route(
    message: Value,
    pending: &mut HashMap<u64, oneshot::Sender<Result<Value>>>,
    frames: Option<&mpsc::UnboundedSender<Result<Frame>>>,
    news: &mpsc::UnboundedSender<News>,
    heard: &mut Heard,
) {
    let message = match wire::decode::<HostMessage>(message) {
        Ok(message) => message,
        Err(e) => return tracing::debug!("ignored a message from the host: {e:#}"),
    };
    let frame = match message {
        HostMessage::Result { id, value } => {
            if let Some(reply) = pending.remove(&id) {
                let _ = reply.send(Ok(value));
            }
            return;
        }
        HostMessage::Error(error) => {
            match error.id.and_then(|id| pending.remove(&id)) {
                Some(reply) => {
                    let _ = reply.send(Err(error.into_error().into()));
                }
                None => tracing::debug!("the host refused something: {}", error.message),
            }
            return;
        }
        HostMessage::Event { n, envelope } => Frame::Event { n, envelope },
        HostMessage::Project {
            n,
            project_id,
            at,
            by,
            event,
        } => Frame::Project {
            n,
            envelope: ProjectEnvelope {
                seq: n,
                project_id,
                at,
                by,
                event,
            },
        },
        HostMessage::Engine { event } => Frame::Engine { event },
        // The hub fills in which runner it came from.
        HostMessage::TurnOffer {
            agent_id,
            turn,
            reason,
        } => Frame::Engine {
            event: EngineEvent::TurnOffer {
                runner: String::new(),
                agent_id,
                turn,
                reason,
            },
        },
        // Presence goes to the hub as the whole list each time (§7).
        HostMessage::Presence(entry) => {
            heard.put(entry);
            heard_frame(heard)
        }
        HostMessage::PresenceAll { entries } => {
            heard.replace(entries);
            heard_frame(heard)
        }
        HostMessage::PresenceGone { device } => {
            heard.remove(&device);
            heard_frame(heard)
        }
        // Removed, unshared or disconnected: the window says so, in order
        // with the items before it and the close after.
        HostMessage::Notice {
            code,
            message,
            project,
            project_name,
            by_name,
        } => {
            let Some(kind) = host_notice_kind(&code) else {
                let notice = HostMessage::Notice {
                    code,
                    message,
                    project,
                    project_name,
                    by_name,
                };
                let _ = news.send(News::Message(Box::new(notice)));
                return;
            };
            Frame::Engine {
                event: EngineEvent::HostNotice {
                    runner: String::new(),
                    kind,
                    project_id: project,
                    project_name,
                    by: by_name,
                },
            }
        }
        HostMessage::Live { .. } => return,
        HostMessage::Reset { end } => {
            if let Some(frames) = frames {
                let reset = anyhow!("The host's stream was reset (it ends at {end}); start over");
                let _ = frames.send(Err(reset));
            }
            return;
        }
        other => {
            let _ = news.send(News::Message(Box::new(other)));
            return;
        }
    };
    if let Some(frames) = frames {
        let _ = frames.send(Ok(frame));
    }
}

/// A notice about this person's access, as the window hears it.
fn host_notice_kind(code: &str) -> Option<HostNoticeKind> {
    match code {
        "removed" => Some(HostNoticeKind::Removed),
        "unshared" => Some(HostNoticeKind::Unshared),
        "disconnected" => Some(HostNoticeKind::Disconnected),
        _ => None,
    }
}

/// Everyone's presence on the host, as the hub hands it on; it fills in
/// which runner it came from.
fn heard_frame(heard: &Heard) -> Frame {
    Frame::Engine {
        event: EngineEvent::Presence {
            runner: String::new(),
            entries: heard.list(),
        },
    }
}

/// The transport to a shared host this device joined. Each `hello` opens
/// a fresh session; calls and the subscription share it until it drops.
pub struct Chamber {
    target: Target,
    live: Mutex<Option<Arc<Connection>>>,
    /// Serializes opening, so concurrent callers share one session.
    opening: tokio::sync::Mutex<()>,
    next_blob: AtomicU32,
}

impl Chamber {
    pub fn new(target: Target) -> Self {
        Self {
            target,
            live: Mutex::new(None),
            opening: tokio::sync::Mutex::new(()),
            next_blob: AtomicU32::new(1),
        }
    }

    fn current(&self) -> Option<Arc<Connection>> {
        self.live
            .lock()
            .expect("live lock")
            .clone()
            .filter(|c| c.is_open())
    }

    /// The live session, opened if there's none.
    async fn connection(&self) -> Result<Arc<Connection>> {
        if let Some(live) = self.current() {
            return Ok(live);
        }
        let _opening = self.opening.lock().await;
        if let Some(live) = self.current() {
            return Ok(live);
        }
        self.reopen().await
    }

    async fn reopen(&self) -> Result<Arc<Connection>> {
        let fresh = Arc::new(Connection::open(&self.target).await?);
        *self.live.lock().expect("live lock") = Some(fresh.clone());
        Ok(fresh)
    }

    /// The host's `welcome` on the live session.
    pub async fn welcome(&self) -> Result<Welcome> {
        Ok(self.connection().await?.welcome.clone())
    }

    /// The key the host proved, for pinning after a rotation (§2.6).
    pub async fn host_key(&self) -> Result<PublicKey> {
        Ok(self.connection().await?.host_key)
    }

    /// Send `bytes` as a blob a following call names (an attachment, a
    /// saved file); answers its id.
    pub async fn send_blob(&self, purpose: BlobPurpose, bytes: Bytes) -> Result<u32> {
        let id = self.next_blob.fetch_add(1, Ordering::Relaxed);
        self.connection()
            .await?
            .send_blob(id, purpose, bytes)
            .await?;
        Ok(id)
    }
}

/// Who this device is on the host, as the hub's runner identity: its
/// member, under their label, with their highest role.
fn identity_of(member: &WelcomeMember) -> Identity {
    Identity {
        id: member.id.clone(),
        name: member.label.clone(),
        role: member
            .projects
            .iter()
            .map(|p| p.role)
            .max()
            .unwrap_or(Role::Viewer),
        avatar: member.avatar.clone().filter(|hash| picture::is_hash(hash)),
    }
}

#[async_trait]
impl Transport for Chamber {
    async fn hello(&self) -> Result<Hello> {
        let _opening = self.opening.lock().await;
        let connection = self.reopen().await?;
        let member = match &connection.welcome.you {
            You::Member { member, .. } => member,
            You::Stranger {
                sign_in_again: true,
            } => bail!(LinkError::SignInAgain),
            You::Stranger { .. } => bail!(LinkError::Removed),
            You::Waiting { .. } => {
                bail!(LinkError::Unreachable("Still waiting to be let in".into()))
            }
        };
        Ok(Hello {
            protocol: PROTOCOL,
            version: connection.software.clone(),
            identity: identity_of(member),
            stream_end: connection.welcome.stream_end,
        })
    }

    async fn call(&self, command: Command) -> Result<Value> {
        if let Command::Turn(TurnCommand::Stream { lease, delta }) = &command {
            self.stream(lease, delta.clone());
            return Ok(Value::Null);
        }
        self.connection().await?.call(&command).await
    }

    async fn subscribe(&self, after: u64) -> Result<Subscription> {
        self.connection().await?.subscribe(after).await
    }

    fn shares_disk(&self) -> bool {
        false
    }

    async fn push_bundle(&self, _: &ProjectId, _: &str, _: Vec<u8>) -> Result<String> {
        bail!("A shared project's code lives on its host; nothing is pushed to it")
    }

    async fn pull_bundle(
        &self,
        thread: &crate::protocol::AgentId,
        have: Vec<String>,
    ) -> Result<Option<Vec<u8>>> {
        let connection = self.connection().await?;
        let fetch = Command::FetchBranch {
            agent_id: thread.clone(),
            have,
        };
        let answer = connection.call(&fetch).await?;
        if answer.is_null() {
            return Ok(None);
        }
        let BlobRef { blob } = serde_json::from_value(answer)
            .context("The host's answer to fetchBranch names no blob")?;
        Ok(Some(connection.blobs.take(blob).await?.to_vec()))
    }
}

#[async_trait]
impl SharedTransport for Chamber {
    async fn leave(&self, project: &ProjectId) -> Result<()> {
        let connection = self.connection().await?;
        connection
            .request(json!({ "t": "leave", "project": project }))
            .await
            .map(drop)
    }

    async fn blob(&self, id: u32) -> Result<Bytes> {
        self.connection().await?.blobs.take(id).await
    }

    fn presence(&self, report: &Report) {
        if let Some(connection) = self.current() {
            connection.one_way(wire::encode(&ClientMessage::Presence {
                view: report.view.clone(),
                focus: report.focus.clone(),
                typing: report.typing.clone(),
            }));
        }
    }

    fn about(&self) -> HostAbout {
        self.current()
            .map(|connection| connection.welcome.host.about.clone())
            .unwrap_or_default()
    }

    async fn sign_out(&self) -> Result<()> {
        let connection = self.connection().await?;
        connection
            .request(json!({ "t": "signOut" }))
            .await
            .map(drop)
    }

    async fn set_avatar(&self, picture: Option<Bytes>) -> Result<Option<String>> {
        let connection = self.current().ok_or_else(lost)?;
        if !connection.welcome.caps.iter().any(|c| c == "avatars") {
            bail!(ChamberError::unsupported("Pictures"));
        }
        let message = match picture {
            Some(bytes) => {
                let id = self.next_blob.fetch_add(1, Ordering::Relaxed);
                connection.send_blob(id, BlobPurpose::Avatar, bytes).await?;
                json!({ "t": "setAvatar", "blob": id })
            }
            None => json!({ "t": "setAvatar" }),
        };
        let answer = connection.request(message).await?;
        Ok(answer
            .get("avatar")
            .and_then(Value::as_str)
            .filter(|hash| picture::is_hash(hash))
            .map(str::to_owned))
    }

    async fn avatar(&self, hash: &str) -> Result<Bytes> {
        let connection = self.current().ok_or_else(lost)?;
        let answer = connection
            .request(json!({ "t": "readAvatar", "hash": hash }))
            .await?;
        let BlobRef { blob } = serde_json::from_value(answer)
            .context("The host's answer to readAvatar names no blob")?;
        connection.blobs.take(blob).await
    }

    fn stream(&self, lease: &str, delta: StreamDelta) {
        if let Some(connection) = self.current() {
            connection.one_way(json!({
                "t": "stream",
                "lease": lease,
                "kind": delta.kind,
                "delta": delta.text,
            }));
        }
    }
}

/// How the hub opens Chamber sessions, with this device's key.
pub struct ChamberConnector {
    device: Arc<KeyPair>,
    /// What this Muon calls itself in handshakes.
    software: String,
}

impl ChamberConnector {
    pub fn new(device: Arc<KeyPair>, software: String) -> Self {
        Self { device, software }
    }

    /// A session with `host`, which must present its pinned key.
    async fn open_pinned(&self, host: &PinnedHost) -> Result<Connection> {
        Connection::open(&Target {
            url: host.url.clone(),
            expect: Expect::Pinned(host.key),
            device: self.device.clone(),
            software: self.software.clone(),
        })
        .await
    }
}

#[async_trait]
impl Connector for ChamberConnector {
    fn open(&self, host: &PinnedHost) -> Result<Arc<dyn SharedTransport>> {
        Ok(Arc::new(Chamber::new(Target {
            url: host.url.clone(),
            expect: Expect::Pinned(host.key),
            device: self.device.clone(),
            software: self.software.clone(),
        })))
    }

    /// A link pins the host key it carries; a code needs `address` and
    /// trusts the key on first use, the verification code being the check,
    /// unless the key is known (`pinned`: a team's server).
    async fn join(
        &self,
        invite: &str,
        address: Option<&str>,
        pinned: Option<PublicKey>,
        name: &str,
    ) -> Result<Waiting> {
        let presented = invites::parse(invite)?;
        let (expect, addresses, invited_name, project) = match &presented {
            Presented::Link(link) => {
                let body = &link.body;
                let addresses: Vec<String> = address
                    .map(str::to_owned)
                    .into_iter()
                    .chain(body.host.addrs.iter().cloned())
                    .collect();
                let project = body.project.as_ref().map(|p| p.id.clone());
                (
                    Expect::Pinned(body.host.key),
                    addresses,
                    Some(body.host.name.clone()),
                    project,
                )
            }
            Presented::Code(_) => {
                let address = address.context("Joining with a code needs the host's address")?;
                let expect = pinned.map_or(Expect::FirstUse, Expect::Pinned);
                (expect, vec![address.to_owned()], None, None)
            }
        };
        if addresses.is_empty() {
            bail!("This invite names no address to reach the host at");
        }
        let mut failure = None;
        let mut opened = None;
        for url in &addresses {
            let target = Target {
                url: url.clone(),
                expect,
                device: self.device.clone(),
                software: self.software.clone(),
            };
            match Connection::open(&target).await {
                Ok(connection) => {
                    opened = Some((url.clone(), connection));
                    break;
                }
                Err(e) if matches!(e.downcast_ref(), Some(LinkError::HostKeyChanged)) => {
                    return Err(e);
                }
                Err(e) => failure = Some(e),
            }
        }
        let Some((url, connection)) = opened else {
            return Err(failure.unwrap_or_else(lost));
        };
        let redeemed = connection
            .request(json!({ "t": "redeem", "invite": invite.trim(), "name": name }))
            .await?;
        let host = PinnedHost {
            url,
            key: connection.host_key,
            name: invited_name
                .or_else(|| connection.host_name.clone())
                .unwrap_or_else(|| connection.welcome.host.name.clone()),
        };
        Ok(waiting_room(connection, host, &redeemed, project))
    }

    /// A member of the host lists what it may ask to join; anyone else
    /// hears only whether they wait to be let in.
    async fn directory(&self, host: &PinnedHost) -> Result<TeamDirectory> {
        let connection = self.open_pinned(host).await?;
        let (member, waiting) = match &connection.welcome.you {
            You::Member { .. } => (true, false),
            You::Waiting { .. } => (false, true),
            You::Stranger { .. } => (false, false),
        };
        let projects = match member {
            true => serde_json::from_value(connection.call(&Command::ListJoinable).await?)
                .context("The host's list of projects isn't one Muon can read")?,
            false => Vec::new(),
        };
        Ok(TeamDirectory {
            member,
            waiting,
            projects,
        })
    }

    async fn request_join(
        &self,
        host: &PinnedHost,
        project: Option<&ProjectId>,
        name: &str,
    ) -> Result<Waiting> {
        let connection = self.open_pinned(host).await?;
        let mut request = json!({ "t": "requestJoin", "name": name });
        if let Some(project) = project {
            request["project"] = json!(project);
        }
        let answered = connection.request(request).await?;
        Ok(waiting_room(
            connection,
            host.clone(),
            &answered,
            project.cloned(),
        ))
    }

    /// Sign in with the team's provider (docs/multiplayer/sso.md §3): only
    /// where the host takes the same issuer as the team's profile, which is
    /// where the browser goes, never where the host says. The nonce is this
    /// session's, so the code is good for this session only.
    async fn sign_in(&self, host: &PinnedHost, sso: &TeamSso, open: OpenUrl) -> Result<Admission> {
        let connection = self.open_pinned(host).await?;
        if let You::Member { member, .. } = &connection.welcome.you {
            return Ok(admission(member.clone(), None));
        }
        match &connection.welcome.host.sso {
            Some(offered) if offered.issuer == sso.issuer => {}
            Some(_) => bail!(
                "{} signs people in with another provider than your team's",
                host.name
            ),
            None => bail!("{} doesn't take company sign-in", host.name),
        }
        let provider = Provider::new(&sso.issuer);
        let authorize = Authorize {
            client_id: &sso.client_id,
            scopes: &sso.scopes,
            params: &sso.params,
            redirect_port: sso.redirect_port,
        };
        let nonce = super::sso::nonce(&connection.hash);
        let pending = browser::start(&provider, &authorize, &nonce).await?;
        open(pending.url())?;
        let authorized = pending.finish(browser::SIGN_IN_TIME).await?;
        let answered = connection
            .request(json!({
                "t": "signIn",
                "code": authorized.code,
                "verifier": authorized.verifier,
                "redirectUri": authorized.redirect_uri,
            }))
            .await?;
        let member: WelcomeMember = serde_json::from_value(answered["member"].clone())
            .context("The host's answer to signing in isn't one Muon can read")?;
        Ok(admission(member, None))
    }

    async fn open_project(&self, host: &PinnedHost, project: &ProjectId) -> Result<Admission> {
        let connection = self.open_pinned(host).await?;
        let answered = connection
            .request(json!({ "t": "requestJoin", "project": project }))
            .await?;
        if answered["status"] != "member" {
            bail!("Opening this project needs an admin to let you in");
        }
        let member: WelcomeMember = serde_json::from_value(answered["member"].clone())
            .context("The host's answer to opening a project isn't one Muon can read")?;
        Ok(admission(member, Some(project)))
    }
}

/// In the waiting room after a redemption or a request: the code to read
/// out, and the admission to wait for.
fn waiting_room(
    connection: Connection,
    host: PinnedHost,
    answered: &Value,
    project: Option<ProjectId>,
) -> Waiting {
    let lifetime = super::members::WAITING_LIFETIME.as_millis() as u64;
    let expires = answered["expires"]
        .as_u64()
        .unwrap_or_else(|| crate::protocol::now_ms() + lifetime);
    // The code comes from this session's own handshake, never from the
    // host: a relay in between would show a different one (§2.5).
    let code = verification_code(&connection.hash);
    let admission = async move { admitted(connection, project).await }.boxed();
    Waiting {
        host,
        code,
        expires,
        admission,
    }
}

/// Wait on a redeemed session until an admin lets it in or turns it away.
async fn admitted(connection: Connection, project: Option<ProjectId>) -> Result<Admission> {
    let mut news = connection
        .news
        .lock()
        .expect("news lock")
        .take()
        .context("already waiting")?;
    let waiting = async {
        loop {
            match news.recv().await {
                Some(News::Message(message)) => match *message {
                    HostMessage::Admitted { member } => return Ok(member),
                    HostMessage::Notice { message, .. } => {
                        tracing::info!("the host says: {message}");
                    }
                    _ => {}
                },
                Some(News::Ended(e)) if matches!(e.downcast_ref(), Some(LinkError::Refused)) => {
                    bail!("You weren't let in.")
                }
                Some(News::Ended(e)) => return Err(e),
                None => return Err(lost()),
            }
        }
    };
    let lifetime = super::members::WAITING_LIFETIME + Duration::from_secs(30);
    let member = tokio::time::timeout(lifetime, waiting)
        .await
        .map_err(|_| anyhow!("Nobody let you in within 15 minutes. Ask for a new invite."))??;
    Ok(admission(member, project.as_ref()))
}

/// Who this device is on the host, with its role in `project`, else its
/// highest role.
fn admission(member: WelcomeMember, project: Option<&ProjectId>) -> Admission {
    let role = project
        .and_then(|id| member.projects.iter().find(|p| &p.id == id))
        .map(|p| p.role)
        .or_else(|| member.projects.iter().map(|p| p.role).max())
        .unwrap_or(Role::Viewer);
    Admission {
        you: MemberInfo {
            id: member.id,
            label: member.label,
            name: member.name,
            color: member.color,
            role,
            avatar: member.avatar.filter(|hash| picture::is_hash(hash)),
        },
    }
}

#[cfg(test)]
mod tests {
    use std::net::SocketAddr;

    use tokio::net::TcpListener;

    use super::*;
    use crate::chamber::invites::{InviteProject, Terms};
    use crate::chamber::members::Members;
    use crate::chamber::server::{Upgrader, listen};
    use crate::protocol::{ProjectEnvelope, ProjectEvent, TurnOfferReason};

    /// What the test devices call themselves.
    const SOFTWARE: &str = "Muon test";

    /// A host on localhost whose sessions `serve` handles; its URL and key.
    async fn host<F, Fut>(serve: F) -> (String, Arc<KeyPair>)
    where
        F: Fn(NoiseSession, SocketAddr) -> Fut + Clone + Send + Sync + 'static,
        Fut: std::future::Future<Output = ()> + Send + 'static,
    {
        let key = Arc::new(KeyPair::generate().unwrap());
        let upgrader = Arc::new(Upgrader::new(LocalIdentity::host(
            key.clone(),
            "Test host",
            "test",
        )));
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("ws://{}/chamber", listener.local_addr().unwrap());
        tokio::spawn(listen(listener, upgrader, serve));
        (url, key)
    }

    fn failed<T>(result: Result<T>) -> anyhow::Error {
        match result {
            Ok(_) => panic!("it should have failed"),
            Err(e) => e,
        }
    }

    fn target(url: &str, key: &KeyPair) -> Target {
        Target {
            url: url.to_owned(),
            expect: Expect::Pinned(*key.public()),
            device: Arc::new(KeyPair::generate().unwrap()),
            software: SOFTWARE.into(),
        }
    }

    fn welcome_member() -> Value {
        json!({ "t": "welcome", "protocol": "0.1", "caps": ["turns.remote"],
                "host": { "id": "h_aaaaaaaaaaaaaaaaaaaaaaaaaa", "name": "Test host" },
                "you": { "status": "member", "device": "d_aaaaaaaaaaaaaaaaaaaaaaaaaa",
                         "member": { "id": "m_aaaaaaaaaaaaaaaa", "label": "Ana", "name": "Ana",
                                     "color": 1, "projects": [
                                         { "id": "p_shop", "name": "shop", "role": "collaborator" },
                                         { "id": "p_docs", "name": "docs", "role": "approver" }] } },
                "streamEnd": 42 })
    }

    #[test]
    fn plain_transport_is_only_for_loopback_and_tailscale() {
        let private = |ip: &str| is_private_link(ip.parse().unwrap());
        for ip in [
            "127.0.0.1",
            "::1",
            "100.101.102.103",
            "fd7a:115c:a1e0::1",
            "::ffff:127.0.0.1",
        ] {
            assert!(private(ip), "{ip}");
        }
        for ip in [
            "192.168.1.20",
            "10.0.0.2",
            "100.128.0.1",
            "8.8.8.8",
            "fe80::1",
            "::ffff:10.0.0.2",
        ] {
            assert!(!private(ip), "{ip}");
        }
    }

    #[tokio::test]
    async fn ws_to_a_public_address_is_refused_and_loopback_allowed() {
        let check = |url: &str| {
            let url = Url::parse(url).unwrap();
            async move { require_private_or_tls(&url).await }
        };
        let refused = check("ws://192.168.1.20:7391/chamber").await.unwrap_err();
        assert!(refused.to_string().contains("wss://"), "{refused}");
        check("ws://127.0.0.1:7391/chamber").await.unwrap();
        check("ws://localhost:7391/chamber").await.unwrap();
        check("ws://100.100.1.2:7391/chamber").await.unwrap();
        check("wss://host.example.com/chamber").await.unwrap();

        let device = Arc::new(KeyPair::generate().unwrap());
        let public = Target {
            url: "ws://8.8.8.8:7391/chamber".into(),
            expect: Expect::FirstUse,
            device,
            software: SOFTWARE.into(),
        };
        let refused = failed(connect(&public).await);
        assert!(refused.to_string().contains("wss://"), "{refused}");
    }

    #[tokio::test]
    async fn a_redirect_on_the_upgrade_isnt_followed() {
        let elsewhere = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let location = format!("ws://{}/chamber", elsewhere.local_addr().unwrap());
        let redirecting = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("ws://{}/chamber", redirecting.local_addr().unwrap());
        tokio::spawn(async move {
            use tokio::io::{AsyncReadExt, AsyncWriteExt};
            let (mut socket, _) = redirecting.accept().await.unwrap();
            let mut request = [0u8; 4096];
            let _ = socket.read(&mut request).await;
            let answer =
                format!("HTTP/1.1 302 Found\r\nLocation: {location}\r\nContent-Length: 0\r\n\r\n");
            socket.write_all(answer.as_bytes()).await.unwrap();
        });
        let refused = failed(
            connect(&Target {
                url,
                expect: Expect::FirstUse,
                device: Arc::new(KeyPair::generate().unwrap()),
                software: SOFTWARE.into(),
            })
            .await,
        );
        assert!(refused.to_string().contains("redirect"), "{refused}");
        let followed = tokio::time::timeout(Duration::from_millis(300), elsewhere.accept()).await;
        assert!(
            followed.is_err(),
            "nobody connected to the redirect's target"
        );
    }

    #[tokio::test]
    async fn localhost_carries_ten_thousand_messages_and_a_100_mb_blob() {
        // The host echoes every message and blob back.
        let (url, key) = host(|mut session: NoiseSession, _| async move {
            while let Ok(incoming) = session.recv().await {
                let echoed = match incoming {
                    Incoming::Message(message) => session.send(&message).await,
                    Incoming::Blob { id, purpose, bytes } => {
                        session.send_blob(id, purpose, &bytes).await
                    }
                };
                if echoed.is_err() {
                    return;
                }
            }
        })
        .await;
        let mut session = connect(&target(&url, &key)).await.unwrap();
        assert_eq!(session.peer(), key.public());

        const COUNT: u64 = 10_000;
        let (mut sent, mut received) = (0, 0);
        while received < COUNT {
            // Keep a window in flight, so neither side's queue fills.
            while sent < COUNT && sent - received < 256 {
                let message = json!({ "t": "call", "id": sent, "cmd": { "n": sent } });
                session.send(&message).await.unwrap();
                sent += 1;
            }
            let Incoming::Message(message) = session.recv().await.unwrap() else {
                panic!("a blob instead of a message");
            };
            assert_eq!(message["id"], received, "in order");
            received += 1;
        }

        let blob: Vec<u8> = (0..100_000_000u32).map(|i| (i * 31 % 251) as u8).collect();
        session
            .send_blob(5, BlobPurpose::Bundle, &blob)
            .await
            .unwrap();
        let Incoming::Blob { id, purpose, bytes } = session.recv().await.unwrap() else {
            panic!("not a blob");
        };
        assert_eq!((id, purpose), (5, BlobPurpose::Bundle));
        assert!(
            bytes.as_ref() == blob.as_slice(),
            "the blob came back intact"
        );
    }

    #[tokio::test]
    async fn chamber_is_a_transport_for_the_hub() {
        let (streamed_tx, mut streamed) = mpsc::unbounded_channel();
        let (url, key) = host(move |mut session: NoiseSession, _| {
            let streamed_tx = streamed_tx.clone();
            async move {
                session.send(&welcome_member()).await.unwrap();
                while let Ok(Incoming::Message(message)) = session.recv().await {
                    let id = message["id"].clone();
                    match message["t"].as_str() {
                        Some("subscribe") => {
                            session.send(&json!({ "t": "result", "id": id, "value": {} })).await.unwrap();
                            let item = ProjectEnvelope {
                                seq: 1,
                                project_id: "p_shop".into(),
                                at: 1,
                                by: None,
                                event: ProjectEvent::Unshared,
                            };
                            let mut project = serde_json::to_value(&item).unwrap();
                            project["t"] = "project".into();
                            project["n"] = 43.into();
                            session.send(&project).await.unwrap();
                            let offer = json!({ "t": "turnOffer", "agentId": "t_1", "turn": 2, "reason": "message" });
                            session.send(&offer).await.unwrap();
                            session.send(&json!({ "t": "live", "n": 43 })).await.unwrap();
                        }
                        Some("call") if message["cmd"]["method"] == "fetchBranch" => {
                            session.send_blob(9, BlobPurpose::Bundle, b"bundle").await.unwrap();
                            session.send(&json!({ "t": "result", "id": id, "value": { "blob": 9 } })).await.unwrap();
                        }
                        Some("call") if message["cmd"]["method"] == "listThreads" => {
                            session.send(&json!({ "t": "result", "id": id, "value": [] })).await.unwrap();
                        }
                        Some("call") => {
                            let refused = json!({ "t": "error", "id": id, "code": "forbidden",
                                                  "message": "Needs the approver role." });
                            session.send(&refused).await.unwrap();
                        }
                        Some("stream") => {
                            let _ = streamed_tx.send(message);
                        }
                        _ => {}
                    }
                }
            }
        })
        .await;
        let chamber = Chamber::new(target(&url, &key));
        let hello = chamber.hello().await.unwrap();
        assert_eq!(hello.protocol, PROTOCOL);
        assert_eq!(hello.stream_end, 42);
        assert_eq!(hello.identity.id, "m_aaaaaaaaaaaaaaaa");
        assert_eq!(hello.identity.role, Role::Approver);

        let mut frames = chamber.subscribe(0).await.unwrap();
        let first = frames.next().await.unwrap().unwrap();
        assert!(matches!(first, Frame::Project { n: 43, .. }));
        let second = frames.next().await.unwrap().unwrap();
        assert!(matches!(
            second,
            Frame::Engine {
                event: EngineEvent::TurnOffer {
                    turn: 2,
                    reason: TurnOfferReason::Message,
                    ..
                }
            }
        ));

        assert_eq!(chamber.call(Command::ListThreads).await.unwrap(), json!([]));
        let refused = chamber
            .call(Command::Cancel {
                agent_id: "t_1".into(),
            })
            .await
            .unwrap_err();
        let refused = refused
            .downcast_ref::<crate::chamber::ChamberError>()
            .unwrap();
        assert_eq!(refused.code, crate::chamber::ErrorCode::Forbidden);

        let bundle = chamber.pull_bundle(&"t_1".into(), vec![]).await.unwrap();
        assert_eq!(bundle.as_deref(), Some(&b"bundle"[..]));

        let delta = StreamDelta {
            kind: crate::protocol::StreamedKind::Text,
            text: "hel".into(),
        };
        chamber.stream("l_1", delta);
        let streamed = streamed.recv().await.unwrap();
        assert_eq!(streamed["lease"], "l_1");
        assert_eq!(streamed["delta"], "hel");
        assert!(streamed.get("id").is_none(), "one-way");
    }

    #[tokio::test]
    async fn a_changed_host_key_stops_the_link_for_good() {
        let (url, _) = host(|mut session: NoiseSession, _| async move {
            let _ = session.send(&welcome_member()).await;
        })
        .await;
        let impostor = KeyPair::generate().unwrap();
        let chamber = Chamber::new(target(&url, &impostor));
        let refused = chamber.hello().await.unwrap_err();
        assert!(matches!(
            refused.downcast_ref(),
            Some(LinkError::HostKeyChanged)
        ));
    }

    /// A host that files invites in a real member book: redeeming puts the
    /// device in the waiting room, and `admit` lets it in.
    async fn inviting_host(
        members: Arc<Members>,
    ) -> (String, Arc<KeyPair>, mpsc::UnboundedSender<bool>) {
        let (decide_tx, decide) = mpsc::unbounded_channel::<bool>();
        let decide = Arc::new(tokio::sync::Mutex::new(decide));
        let (url, key) = host(move |mut session: NoiseSession, _| {
            let (members, decide) = (members.clone(), decide.clone());
            async move {
                let welcome = json!({ "t": "welcome", "protocol": "0.1", "caps": [],
                    "host": { "id": "h_aaaaaaaaaaaaaaaaaaaaaaaaaa", "name": "Tobi's Mac" },
                    "you": { "status": "stranger" }, "streamEnd": 0 });
                session.send(&welcome).await.unwrap();
                let Ok(Incoming::Message(redeem)) = session.recv().await else { return };
                let hash = session.handshake_hash();
                let peer = *session.peer();
                let waiting = members.redeem(
                    &peer,
                    redeem["invite"].as_str().unwrap(),
                    redeem["name"].as_str().unwrap(),
                    &hash,
                );
                let waiting = match waiting {
                    Ok(waiting) => waiting,
                    Err(e) => {
                        let error = crate::chamber::wire::ErrorMessage::answering(1, &e);
                        let _ = session.send(&wire::encode(&HostMessage::Error(error))).await;
                        return;
                    }
                };
                let answer = json!({ "t": "result", "id": redeem["id"],
                    "value": { "status": "waiting", "code": waiting.code, "expires": waiting.expires } });
                session.send(&answer).await.unwrap();
                let admit = decide.lock().await.recv().await.unwrap();
                if !admit {
                    members.deny(&waiting.device).unwrap();
                    session.close_with(close::DENIED, "denied").await;
                    return;
                }
                let admitted = members.admit(&waiting.device).unwrap();
                let card = json!({ "id": admitted.member.id, "label": admitted.member.label,
                    "name": admitted.member.name, "color": admitted.member.color,
                    "projects": [{ "id": "p_shop", "name": "shop-app", "role": admitted.member.role }] });
                session.send(&json!({ "t": "admitted", "member": card })).await.unwrap();
                let _ = session.recv().await;
            }
        })
        .await;
        (url, key, decide_tx)
    }

    fn invite_terms(label: &str) -> Terms {
        Terms {
            project: Some(InviteProject {
                id: "p_shop".into(),
                name: "shop-app".into(),
            }),
            role: Role::Collaborator,
            label: label.into(),
            expires_in: None,
            uses: None,
            member: None,
        }
    }

    #[tokio::test]
    async fn an_invite_link_joins_after_the_codes_match() {
        let dir = tempfile::tempdir().unwrap();
        let members = Arc::new(Members::open(dir.path().join("members.json")).unwrap());
        let owner = members.ensure_owner("Tobi").unwrap();
        let (url, key, decide) = inviting_host(members.clone()).await;
        let invite = members
            .create_invite(
                &key,
                "Tobi's Mac",
                vec![url.clone()],
                &owner.id,
                invite_terms("Mom"),
            )
            .unwrap();

        let device = Arc::new(KeyPair::generate().unwrap());
        let connector = ChamberConnector::new(device.clone(), SOFTWARE.into());
        let waiting = connector
            .join(&invite.link, None, None, "Gisela")
            .await
            .unwrap();
        assert_eq!(waiting.host.key, *key.public());
        assert_eq!(waiting.host.name, "Tobi's Mac");
        assert_eq!(waiting.host.url, url);
        // The joiner's code, from its own handshake, is the one admins see.
        let entry = members.waiting(Some("p_shop")).pop().unwrap();
        assert_eq!(entry.code, waiting.code);
        assert_eq!(entry.device, device.public().device_id());

        decide.send(true).unwrap();
        let admission = waiting.admission.await.unwrap();
        assert_eq!(admission.you.label, "Mom");
        assert_eq!(admission.you.name, "Gisela");
        assert_eq!(admission.you.role, Role::Collaborator);

        // Someone else, on a link of their own, is turned away.
        let invite = members
            .create_invite(
                &key,
                "Tobi's Mac",
                vec![url],
                &owner.id,
                invite_terms("Eve"),
            )
            .unwrap();
        let stranger =
            ChamberConnector::new(Arc::new(KeyPair::generate().unwrap()), SOFTWARE.into());
        let waiting = stranger
            .join(&invite.link, None, None, "Eve")
            .await
            .unwrap();
        decide.send(false).unwrap();
        let refused = waiting.admission.await.unwrap_err();
        assert!(refused.to_string().contains("weren't let in"), "{refused}");
    }

    #[tokio::test]
    async fn a_link_for_another_host_never_reaches_redeem() {
        let dir = tempfile::tempdir().unwrap();
        let members = Arc::new(Members::open(dir.path().join("members.json")).unwrap());
        let owner = members.ensure_owner("Tobi").unwrap();
        let (url, _, _decide) = inviting_host(members.clone()).await;
        // Signed by a key that isn't this host's, pointing at it.
        let other = KeyPair::generate().unwrap();
        let invite = members
            .create_invite(
                &other,
                "Tobi's Mac",
                vec![url],
                &owner.id,
                invite_terms("Mom"),
            )
            .unwrap();
        let connector =
            ChamberConnector::new(Arc::new(KeyPair::generate().unwrap()), SOFTWARE.into());
        let refused = failed(connector.join(&invite.link, None, None, "Gisela").await);
        assert!(matches!(
            refused.downcast_ref(),
            Some(LinkError::HostKeyChanged)
        ));
        assert!(members.waiting(None).is_empty());
    }
}
