//! The host's end of a Chamber connection (docs/multiplayer/protocol.md
//! §3.2): the WebSocket upgrade at `/chamber` on hyper, then the Noise
//! handshake. What a session may do after that is the host loop's business
//! (`chamber::host`).

use std::convert::Infallible;
use std::future::Future;
use std::net::{IpAddr, SocketAddr};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use anyhow::Result;
use http_body_util::Full;
use hyper::body::Bytes;
use hyper::header::{self, HeaderValue};
use hyper::service::service_fn;
use hyper::{Method, Request, Response, StatusCode};
use hyper_util::rt::{TokioIo, TokioTimer};
use tokio::net::TcpListener;
use tokio_tungstenite::WebSocketStream;
use tokio_tungstenite::tungstenite::handshake::derive_accept_key;
use tokio_tungstenite::tungstenite::protocol::Role as WsRole;

use super::limits::{Limiter, defaults};
use super::noise::{LocalIdentity, respond};
use super::session::{NoiseSession, Pipe, websocket_config};

/// Where Chamber is served, and its WebSocket subprotocol (§12.10).
pub const PATH: &str = "/chamber";
pub const SUBPROTOCOL: &str = "chamber.0";
/// How long a connection has to send its request's headers.
const HEADER_TIMEOUT: Duration = Duration::from_secs(10);

/// What a host calls itself until its owner names it: this computer's
/// name, without `.local`.
pub fn computer_name() -> String {
    let mut buffer = [0u8; 256];
    // SAFETY: `buffer` is writable for its whole length, which is passed.
    let named = unsafe { libc::gethostname(buffer.as_mut_ptr().cast(), buffer.len()) } == 0;
    let end = buffer.iter().position(|b| *b == 0).unwrap_or(buffer.len());
    let name = String::from_utf8_lossy(&buffer[..end]);
    let name = name.trim_end_matches(".local");
    if named && !name.is_empty() {
        name.to_owned()
    } else {
        "Muon".into()
    }
}

/// Turns `/chamber` requests into sessions: the upgrade, a handshake rate
/// limit per IP address (§10.5), and the host's side of the handshake.
pub struct Upgrader {
    identity: Arc<LocalIdentity>,
    handshakes: Mutex<Limiter<IpAddr>>,
}

impl Upgrader {
    pub fn new(identity: LocalIdentity) -> Self {
        Self {
            identity: Arc::new(identity),
            handshakes: Mutex::new(Limiter::new([defaults::handshakes()])),
        }
    }

    pub fn identity(&self) -> &LocalIdentity {
        &self.identity
    }

    /// Whether `request` is for Chamber rather than HTTP v1.
    pub fn wants<B>(request: &Request<B>) -> bool {
        request.uri().path() == PATH
    }

    /// Answer a `/chamber` request from `peer`. On `101 Switching
    /// Protocols`, the handshake runs in the background and `serve` gets
    /// the session; a failed handshake ends quietly. The connection must
    /// be served `with_upgrades()`.
    pub fn upgrade<B, F, Fut>(
        &self,
        mut request: Request<B>,
        peer: IpAddr,
        serve: F,
    ) -> Response<Full<Bytes>>
    where
        B: Send + 'static,
        F: FnOnce(NoiseSession) -> Fut + Send + 'static,
        Fut: Future<Output = ()> + Send + 'static,
    {
        let key = match check_upgrade(&request) {
            Ok(key) => key,
            Err(refusal) => return refusal,
        };
        if let Err(wait) = self.handshakes.lock().expect("limiter lock").take(&peer) {
            let mut refusal = plain(StatusCode::TOO_MANY_REQUESTS, "Too many connections");
            if let Ok(value) = HeaderValue::from_str(&wait.as_secs().max(1).to_string()) {
                refusal.headers_mut().insert(header::RETRY_AFTER, value);
            }
            return refusal;
        }
        let upgrading = hyper::upgrade::on(&mut request);
        let identity = self.identity.clone();
        tokio::spawn(async move {
            let upgraded = match upgrading.await {
                Ok(upgraded) => upgraded,
                Err(e) => return tracing::debug!("chamber upgrade failed: {e}"),
            };
            let socket = WebSocketStream::from_raw_socket(
                TokioIo::new(upgraded),
                WsRole::Server,
                Some(websocket_config()),
            )
            .await;
            let mut pipe = Pipe::websocket(socket);
            match respond(&mut pipe, &identity).await {
                Ok(handshake) => serve(NoiseSession::new(pipe, handshake)).await,
                Err(e) => tracing::debug!("chamber handshake from {peer} failed: {e:#}"),
            }
        });
        let mut response = Response::new(Full::default());
        *response.status_mut() = StatusCode::SWITCHING_PROTOCOLS;
        let headers = response.headers_mut();
        headers.insert(header::UPGRADE, HeaderValue::from_static("websocket"));
        headers.insert(header::CONNECTION, HeaderValue::from_static("upgrade"));
        headers.insert(
            header::SEC_WEBSOCKET_PROTOCOL,
            HeaderValue::from_static(SUBPROTOCOL),
        );
        if let Ok(accept) = HeaderValue::from_str(&derive_accept_key(key.as_bytes())) {
            headers.insert(header::SEC_WEBSOCKET_ACCEPT, accept);
        }
        response
    }
}

/// The request's `Sec-WebSocket-Key`, once it's a WebSocket upgrade that
/// offers Chamber's subprotocol; otherwise the refusal to answer with.
fn check_upgrade<B>(request: &Request<B>) -> Result<String, Response<Full<Bytes>>> {
    let headers = request.headers();
    let has = |name: header::HeaderName, wanted: &str| {
        headers.get_all(name).iter().any(|value| {
            value.to_str().is_ok_and(|v| {
                v.split(',')
                    .any(|item| item.trim().eq_ignore_ascii_case(wanted))
            })
        })
    };
    if request.method() != Method::GET
        || !has(header::UPGRADE, "websocket")
        || !has(header::CONNECTION, "upgrade")
        || !has(header::SEC_WEBSOCKET_VERSION, "13")
    {
        return Err(plain(StatusCode::BAD_REQUEST, "Chamber is a WebSocket"));
    }
    if !has(header::SEC_WEBSOCKET_PROTOCOL, SUBPROTOCOL) {
        return Err(plain(
            StatusCode::BAD_REQUEST,
            "Chamber needs subprotocol chamber.0",
        ));
    }
    headers
        .get(header::SEC_WEBSOCKET_KEY)
        .and_then(|key| key.to_str().ok())
        .map(str::to_owned)
        .ok_or_else(|| plain(StatusCode::BAD_REQUEST, "No Sec-WebSocket-Key"))
}

fn plain(status: StatusCode, text: &'static str) -> Response<Full<Bytes>> {
    let mut response = Response::new(Full::new(Bytes::from_static(text.as_bytes())));
    *response.status_mut() = status;
    response
}

/// Serve only Chamber on `listener`, handing each session to `serve` with
/// the address it came from. For hosts without HTTP v1 beside it, and tests.
pub async fn listen<F, Fut>(listener: TcpListener, upgrader: Arc<Upgrader>, serve: F) -> Result<()>
where
    F: Fn(NoiseSession, SocketAddr) -> Fut + Clone + Send + Sync + 'static,
    Fut: Future<Output = ()> + Send + 'static,
{
    loop {
        let (stream, peer) = listener.accept().await?;
        let (upgrader, serve) = (upgrader.clone(), serve.clone());
        tokio::spawn(async move {
            let service = service_fn(move |request: Request<hyper::body::Incoming>| {
                let serve = serve.clone();
                let response = if Upgrader::wants(&request) {
                    upgrader.upgrade(request, peer.ip(), move |session| serve(session, peer))
                } else {
                    plain(StatusCode::NOT_FOUND, "Not found")
                };
                async move { Ok::<_, Infallible>(response) }
            });
            let served = hyper::server::conn::http1::Builder::new()
                .timer(TokioTimer::new())
                .header_read_timeout(HEADER_TIMEOUT)
                .serve_connection(TokioIo::new(stream), service)
                .with_upgrades()
                .await;
            if let Err(e) = served {
                tracing::debug!("chamber connection ended: {e}");
            }
        });
    }
}
