//! `muon-relay`: lets people reach a Chamber host that can't accept
//! connections, like a laptop at home (docs/multiplayer/protocol.md §3.7,
//! §12.9; docs/multiplayer/relay.md for running one).
//!
//! ```text
//! host   ── /h ──────────▶ relay   proves it holds the host key; stays connected
//! client ── /c/<host id> ▶ relay   "incoming c_…" ─▶ host
//! host   ── /a/c_… ──────▶ relay   proves the key again; the two sockets are joined
//! ```
//!
//! The relay only joins byte streams: the Noise session runs end to end
//! between client and host, and the client checks the host's key inside
//! it, so the relay can't read, change or impersonate anything. It logs
//! no content and keeps nothing on disk.

mod limits;
mod proof;
mod splice;
pub mod tls;

use std::collections::HashMap;
use std::net::{IpAddr, SocketAddr};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use anyhow::{Context, Result, bail};
use futures::{SinkExt, StreamExt};
use serde_json::json;
use tokio::io::{AsyncRead, AsyncWrite};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::{Semaphore, mpsc, oneshot};
use tokio::time::{Instant, timeout};
use tokio_rustls::TlsAcceptor;
use tokio_tungstenite::WebSocketStream;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::tungstenite::handshake::server::{ErrorResponse, Request, Response};
use tokio_tungstenite::tungstenite::http::{HeaderValue, StatusCode, header};
use tokio_tungstenite::tungstenite::protocol::frame::coding::CloseCode;
use tokio_tungstenite::tungstenite::protocol::{CloseFrame, WebSocketConfig};

pub use limits::Limits;
use limits::{Budgets, Counter, Slot};
use proof::Proof;

/// Chamber's WebSocket subprotocol, which a client asks for at `/c/`.
const SUBPROTOCOL: &str = "chamber.0";
/// The largest WebSocket message: one Noise message (§3.4), with room.
const MAX_MESSAGE: usize = 65_535 + 64;
/// Sockets open at once, whatever they are; more wait to be accepted.
const MAX_SOCKETS: usize = 4096;
/// How long a connection has for TLS and the WebSocket upgrade.
const UPGRADE_WITHIN: Duration = Duration::from_secs(10);
/// How often the relay pings a registered host, so both notice a dead one.
pub const PING_EVERY: Duration = Duration::from_secs(25);

/// Close codes the relay itself uses (§12.8).
mod close {
    /// A signature that doesn't check out.
    pub const AUTH_FAILED: u16 = 4001;
    /// A newer registration for the same host id took over.
    pub const REPLACED: u16 = 4009;
    /// The host didn't accept in time; try again later.
    pub const TRY_AGAIN: u16 = 1013;
}

/// A socket, over TLS or not.
pub trait Io: AsyncRead + AsyncWrite + Unpin + Send {}
impl<T: AsyncRead + AsyncWrite + Unpin + Send> Io for T {}
type Socket = WebSocketStream<Box<dyn Io>>;

/// How a relay runs.
#[derive(Debug, Clone)]
pub struct Config {
    /// The origin hosts sign with, from the address they reach the relay
    /// at: `wss://relay.example.org`.
    origin: String,
    pub limits: Limits,
    /// Take the client's IP address from the last `X-Forwarded-For` entry,
    /// for a relay behind a reverse proxy. Off otherwise: anyone could set it.
    pub trust_forwarded: bool,
}

impl Config {
    /// For a relay reached at `public_url` (`wss://relay.example.org`, or
    /// `ws://` on loopback).
    pub fn new(public_url: &str) -> Result<Self> {
        let url = url::Url::parse(public_url)
            .with_context(|| format!("{public_url} isn't a URL like wss://relay.example.org"))?;
        if !matches!(url.scheme(), "ws" | "wss") {
            bail!("{public_url} should start with wss://");
        }
        Ok(Self {
            origin: url.origin().ascii_serialization(),
            limits: Limits::default(),
            trust_forwarded: false,
        })
    }

    pub fn origin(&self) -> &str {
        &self.origin
    }
}

/// A host's open registration.
struct Registration {
    /// Which registration this is, so an older one ending doesn't remove a newer one.
    generation: u64,
    /// Connection ids to tell the host about.
    incoming: mpsc::UnboundedSender<String>,
    /// Fired when a newer registration takes over.
    replaced: oneshot::Sender<()>,
}

/// A client waiting for its host to accept.
struct Pending {
    host: String,
    accepted: oneshot::Sender<Socket>,
}

/// What a request is for, decided before the upgrade.
enum Route {
    Register,
    Client {
        host: String,
        connection: Slot<String>,
        waiting: Slot<IpAddr>,
    },
    Accept {
        connection: String,
    },
}

/// The relay: who's registered and who's waiting. Everything is in memory.
pub struct Relay {
    config: Config,
    hosts: Mutex<HashMap<String, Registration>>,
    pending: Mutex<HashMap<String, Pending>>,
    connections: Counter<String>,
    waiting: Counter<IpAddr>,
    budgets: Budgets,
    generations: AtomicU64,
}

impl Relay {
    pub fn new(config: Config) -> Arc<Self> {
        Arc::new(Self {
            connections: Counter::new(config.limits.connections_per_host),
            waiting: Counter::new(config.limits.pending_per_ip),
            budgets: Budgets::new(config.limits.bytes_per_minute),
            config,
            hosts: Mutex::default(),
            pending: Mutex::default(),
            generations: AtomicU64::new(1),
        })
    }

    /// Answer connections on `listener`, over TLS when `tls` is given.
    pub async fn serve(
        self: Arc<Self>,
        listener: TcpListener,
        tls: Option<TlsAcceptor>,
    ) -> Result<()> {
        let sockets = Arc::new(Semaphore::new(MAX_SOCKETS));
        loop {
            let socket = sockets.clone().acquire_owned().await?;
            let (stream, peer) = listener.accept().await?;
            let (relay, tls) = (self.clone(), tls.clone());
            tokio::spawn(async move {
                let _socket = socket;
                relay.handle(stream, peer, tls).await;
            });
        }
    }

    async fn handle(
        self: Arc<Self>,
        stream: TcpStream,
        peer: SocketAddr,
        tls: Option<TlsAcceptor>,
    ) {
        let mut route = None;
        let upgrading = async {
            let stream: Box<dyn Io> = match tls {
                Some(tls) => Box::new(tls.accept(stream).await?),
                None => Box::new(stream),
            };
            let config = WebSocketConfig::default()
                .max_message_size(Some(MAX_MESSAGE))
                .max_frame_size(Some(MAX_MESSAGE));
            let decide = |request: &Request, response: Response| {
                let (decided, response) = self.route(request, peer.ip(), response)?;
                route = Some(decided);
                Ok(response)
            };
            anyhow::Ok(
                tokio_tungstenite::accept_hdr_async_with_config(stream, decide, Some(config))
                    .await?,
            )
        };
        let socket = match timeout(UPGRADE_WITHIN, upgrading).await {
            Ok(Ok(socket)) => socket,
            Ok(Err(e)) => return tracing::debug!("a connection from {peer} failed: {e:#}"),
            Err(_) => return tracing::debug!("a connection from {peer} took too long"),
        };
        match route {
            Some(Route::Register) => self.register(socket).await,
            Some(Route::Client {
                host,
                connection,
                waiting,
            }) => self.join(socket, host, connection, waiting).await,
            Some(Route::Accept { connection }) => self.accept(socket, connection).await,
            None => {}
        }
    }

    /// What `request` is for, or why it's refused: an unknown host, a
    /// limit reached, or a path that isn't the relay's.
    fn route(
        &self,
        request: &Request,
        peer: IpAddr,
        mut response: Response,
    ) -> Result<(Route, Response), ErrorResponse> {
        let path = request.uri().path();
        if path == "/h" {
            return Ok((Route::Register, response));
        }
        if let Some(host) = path.strip_prefix("/c/") {
            if !proof::is_id(host, b'h')
                || !self.hosts.lock().expect("hosts lock").contains_key(host)
            {
                return Err(refusal(
                    StatusCode::NOT_FOUND,
                    "That host isn't connected to this relay",
                ));
            }
            let ip = self.client_ip(request, peer);
            let waiting = self.waiting.take(&ip).ok_or_else(|| {
                refusal(
                    StatusCode::TOO_MANY_REQUESTS,
                    "Too many connections waiting",
                )
            })?;
            let connection = self.connections.take(&host.to_owned()).ok_or_else(|| {
                refusal(
                    StatusCode::TOO_MANY_REQUESTS,
                    "That host has too many connections",
                )
            })?;
            if offers_chamber(request) {
                response.headers_mut().insert(
                    header::SEC_WEBSOCKET_PROTOCOL,
                    HeaderValue::from_static(SUBPROTOCOL),
                );
            }
            let host = host.to_owned();
            return Ok((
                Route::Client {
                    host,
                    connection,
                    waiting,
                },
                response,
            ));
        }
        if let Some(connection) = path.strip_prefix("/a/") {
            let known = proof::is_id(connection, b'c')
                && self
                    .pending
                    .lock()
                    .expect("pending lock")
                    .contains_key(connection);
            if !known {
                return Err(refusal(StatusCode::NOT_FOUND, "No such connection"));
            }
            let connection = connection.to_owned();
            return Ok((Route::Accept { connection }, response));
        }
        Err(refusal(StatusCode::NOT_FOUND, "Not found"))
    }

    fn client_ip(&self, request: &Request, peer: IpAddr) -> IpAddr {
        if !self.config.trust_forwarded {
            return peer;
        }
        request
            .headers()
            .get_all("x-forwarded-for")
            .iter()
            .filter_map(|value| value.to_str().ok())
            .flat_map(|value| value.split(','))
            .next_back()
            .and_then(|last| last.trim().parse().ok())
            .unwrap_or(peer)
    }

    /// `/h`: challenge the host, check its proof, and keep the registration
    /// open, telling it about each client, until it drops or a newer one
    /// for the same host id takes over.
    async fn register(self: Arc<Self>, mut socket: Socket) {
        let Ok((challenge, text)) = proof::challenge() else {
            return;
        };
        if socket
            .send(Message::text(json!({ "challenge": text }).to_string()))
            .await
            .is_err()
        {
            return;
        }
        let answer = timeout(self.config.limits.answer_within, read_proof(&mut socket)).await;
        let host = match answer
            .map(|proof| proof.and_then(|p| p.verify(&self.config.origin, &challenge)))
        {
            Ok(Ok(host)) => host,
            Ok(Err(e)) => return refuse(socket, close::AUTH_FAILED, &e.to_string()).await,
            Err(_) => {
                return refuse(socket, close::AUTH_FAILED, "No answer to the challenge").await;
            }
        };
        let generation = self.generations.fetch_add(1, Ordering::Relaxed);
        let (incoming, mut told) = mpsc::unbounded_channel();
        let (replaced, mut taken_over) = oneshot::channel();
        let previous = self.hosts.lock().expect("hosts lock").insert(
            host.clone(),
            Registration {
                generation,
                incoming,
                replaced,
            },
        );
        if let Some(previous) = previous {
            let _ = previous.replaced.send(());
        }
        tracing::info!("{host} registered");
        let welcome = json!({ "ok": true, "hostId": host });
        if socket
            .send(Message::text(welcome.to_string()))
            .await
            .is_ok()
            && self.keep(&mut socket, &mut told, &mut taken_over).await
        {
            refuse(socket, close::REPLACED, "A newer registration took over").await;
            return tracing::info!("{host} registered again");
        }
        let mut hosts = self.hosts.lock().expect("hosts lock");
        if hosts.get(&host).is_some_and(|r| r.generation == generation) {
            hosts.remove(&host);
            tracing::info!("{host} left");
        }
    }

    /// Keep a registration open: tell the host about each client and ping
    /// it. Ends when it drops or goes quiet; true when a newer
    /// registration took over.
    async fn keep(
        &self,
        socket: &mut Socket,
        told: &mut mpsc::UnboundedReceiver<String>,
        taken_over: &mut oneshot::Receiver<()>,
    ) -> bool {
        let mut heard = Instant::now();
        let mut ping = tokio::time::interval(PING_EVERY);
        loop {
            tokio::select! {
                Some(connection) = told.recv() => {
                    let incoming = json!({ "incoming": connection }).to_string();
                    if socket.send(Message::text(incoming)).await.is_err() {
                        return false;
                    }
                }
                _ = &mut *taken_over => return true,
                _ = ping.tick() => {
                    let quiet = heard.elapsed() > self.config.limits.idle;
                    if quiet || socket.send(Message::Ping(Default::default())).await.is_err() {
                        return false;
                    }
                }
                message = socket.next() => match message {
                    Some(Ok(Message::Close(_))) | Some(Err(_)) | None => return false,
                    Some(Ok(_)) => heard = Instant::now(),
                },
            }
        }
    }

    /// `/c/<host id>`: tell the host, wait for it to accept, then join the
    /// two sockets.
    async fn join(
        self: Arc<Self>,
        client: Socket,
        host: String,
        connection: Slot<String>,
        waiting: Slot<IpAddr>,
    ) {
        let Ok(id) = proof::connection_id() else {
            return;
        };
        let (accepted, host_socket) = oneshot::channel();
        self.pending.lock().expect("pending lock").insert(
            id.clone(),
            Pending {
                host: host.clone(),
                accepted,
            },
        );
        let told = self
            .hosts
            .lock()
            .expect("hosts lock")
            .get(&host)
            .is_some_and(|r| r.incoming.send(id.clone()).is_ok());
        let answered = match told {
            true => timeout(self.config.limits.answer_within, host_socket)
                .await
                .ok()
                .and_then(Result::ok),
            false => None,
        };
        let Some(host_socket) = answered else {
            self.pending.lock().expect("pending lock").remove(&id);
            return refuse(client, close::TRY_AGAIN, "The host didn't answer").await;
        };
        drop(waiting);
        tracing::debug!("joined a connection to {host}");
        let budget = self.budgets.of(&host);
        splice::splice(client, host_socket, budget, self.config.limits.idle).await;
        drop(connection);
    }

    /// `/a/<connection id>`: the host's proof over the connection's id, then
    /// hand its socket to the waiting client.
    async fn accept(self: Arc<Self>, mut socket: Socket, connection: String) {
        let answer = timeout(self.config.limits.answer_within, read_proof(&mut socket)).await;
        let host = match answer
            .map(|proof| proof.and_then(|p| p.verify(&self.config.origin, connection.as_bytes())))
        {
            Ok(Ok(host)) => host,
            Ok(Err(e)) => return refuse(socket, close::AUTH_FAILED, &e.to_string()).await,
            Err(_) => return refuse(socket, close::AUTH_FAILED, "No proof").await,
        };
        let pending = {
            let mut pending = self.pending.lock().expect("pending lock");
            match pending.get(&connection) {
                Some(waiting) if waiting.host == host => pending.remove(&connection),
                _ => None,
            }
        };
        match pending {
            Some(pending) => {
                // If the client gave up meanwhile, the socket is dropped and the host's session ends.
                let _ = pending.accepted.send(socket);
            }
            None => refuse(socket, close::AUTH_FAILED, "Not this host's connection").await,
        }
    }
}

/// The host's next text message, as a proof.
async fn read_proof(socket: &mut Socket) -> Result<Proof> {
    loop {
        match socket.next().await {
            Some(Ok(Message::Text(text))) => {
                return serde_json::from_str(&text).context("That isn't a proof");
            }
            Some(Ok(Message::Close(_))) | Some(Err(_)) | None => bail!("The host left"),
            Some(Ok(_)) => {}
        }
    }
}

async fn refuse(mut socket: Socket, code: u16, reason: &str) {
    let frame = CloseFrame {
        code: CloseCode::from(code),
        reason: reason.into(),
    };
    let _ = socket.close(Some(frame)).await;
}

fn offers_chamber(request: &Request) -> bool {
    request
        .headers()
        .get_all(header::SEC_WEBSOCKET_PROTOCOL)
        .iter()
        .filter_map(|value| value.to_str().ok())
        .flat_map(|value| value.split(','))
        .any(|offered| offered.trim() == SUBPROTOCOL)
}

fn refusal(status: StatusCode, text: &str) -> ErrorResponse {
    let mut response = ErrorResponse::new(Some(text.to_owned()));
    *response.status_mut() = status;
    response
}
