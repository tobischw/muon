//! A host's side of a relay (docs/multiplayer/protocol.md §12.9): stay
//! registered at each relay, proving the host key, and on "incoming", dial
//! back, prove the key again, and run the host's side of the Noise
//! handshake on the joined socket, as if the client had reached the
//! listener. Registrations reconnect with backoff (§3.8).

use std::future::Future;
use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context, Result, anyhow, bail};
use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use futures::{SinkExt, StreamExt};
use reqwest::Url;
use serde::Deserialize;
use serde_json::json;
use tokio::time::{sleep, timeout};
use tokio_tungstenite::WebSocketStream;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_util::sync::CancellationToken;

use super::{endpoint, parse};
use crate::chamber::client::{Stream, dial};
use crate::chamber::keys::{KeyPair, Purpose, check_id};
use crate::chamber::noise::respond;
use crate::chamber::server::Upgrader;
use crate::chamber::session::{NoiseSession, Pipe, websocket_config};

/// Reconnect after 0.5 s, doubling to 30 s (§12.10).
const BACKOFF_FIRST: Duration = Duration::from_millis(500);
const BACKOFF_MAX: Duration = Duration::from_secs(30);
/// How long the relay has to challenge and confirm a registration.
const ANSWER_WITHIN: Duration = Duration::from_secs(10);
/// How long the setup check waits for a relay, connecting included.
const CHECK_WITHIN: Duration = Duration::from_secs(8);
/// The relay pings a registered host every 25 s; this much silence means
/// the connection is gone, even if the socket hasn't noticed.
const SILENCE: Duration = Duration::from_secs(60);

type Socket = WebSocketStream<Box<dyn Stream>>;

#[derive(Deserialize)]
struct Challenge {
    challenge: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Registered {
    ok: bool,
    host_id: String,
}

#[derive(Deserialize)]
struct Incoming {
    incoming: String,
}

/// Keep a registration open at each of `relays` until `stop`, handing
/// every session one brings to `serve`. A relay address that doesn't parse
/// is skipped with a warning.
pub fn keep<F, Fut>(relays: &[String], upgrader: Arc<Upgrader>, serve: F, stop: CancellationToken)
where
    F: Fn(NoiseSession) -> Fut + Clone + Send + Sync + 'static,
    Fut: Future<Output = ()> + Send + 'static,
{
    for relay in relays {
        match parse(relay) {
            Ok(relay) => {
                let registration =
                    stay_registered(relay, upgrader.clone(), serve.clone(), stop.clone());
                tokio::spawn(registration);
            }
            Err(e) => tracing::warn!("skipped a relay: {e:#}"),
        }
    }
}

async fn stay_registered<F, Fut>(
    relay: Url,
    upgrader: Arc<Upgrader>,
    serve: F,
    stop: CancellationToken,
) where
    F: Fn(NoiseSession) -> Fut + Clone + Send + Sync + 'static,
    Fut: Future<Output = ()> + Send + 'static,
{
    let mut backoff = BACKOFF_FIRST;
    loop {
        let registered = tokio::select! {
            () = stop.cancelled() => return,
            registered = register(&relay, &upgrader.identity().key) => registered,
        };
        match registered {
            Ok(control) => {
                backoff = BACKOFF_FIRST;
                tracing::info!("reachable through {relay}");
                let ended = tokio::select! {
                    () = stop.cancelled() => return,
                    ended = listen(control, &relay, &upgrader, &serve, &stop) => ended,
                };
                tracing::info!("the registration at {relay} ended: {ended:#}");
            }
            Err(e) => tracing::warn!("couldn't register at {relay}: {e:#}"),
        }
        tokio::select! {
            () = stop.cancelled() => return,
            () = sleep(backoff) => {}
        }
        backoff = (backoff * 2).min(BACKOFF_MAX);
    }
}

/// Whether `relay` takes a registration, for the share dialog's setup
/// check. It registers a throwaway key, so a registration this host keeps
/// there stays up; the relay forgets the throwaway one when it closes.
pub async fn check(relay: &str) -> Result<()> {
    let relay = parse(relay)?;
    let throwaway = KeyPair::generate()?;
    timeout(CHECK_WITHIN, register(&relay, &throwaway))
        .await
        .map_err(|_| anyhow!("{relay} didn't answer in time"))?
        .map(drop)
}

/// A WebSocket to one of the relay's endpoints.
async fn open(url: Url) -> Result<Socket> {
    let stream = dial(&url).await?;
    let request = url
        .as_str()
        .into_client_request()
        .map_err(|e| anyhow!("{url} isn't a WebSocket address: {e}"))?;
    let (socket, _) =
        tokio_tungstenite::client_async_with_config(request, stream, Some(websocket_config()))
            .await
            .map_err(|e| anyhow!("{url}: {e}"))?;
    Ok(socket)
}

/// The host key's proof over the relay's origin and `signed` (§12.9).
fn proof(key: &KeyPair, relay: &Url, signed: &[u8]) -> Message {
    let mut bytes = relay.origin().ascii_serialization().into_bytes();
    bytes.extend_from_slice(signed);
    let sig = key.sign(Purpose::RelayRegister, &bytes);
    Message::text(json!({ "key": key.public(), "sig": sig }).to_string())
}

/// `/h`: answer the relay's challenge; the registration's socket.
async fn register(relay: &Url, key: &KeyPair) -> Result<Socket> {
    let mut socket = open(endpoint(relay, "h")?).await?;
    let registering = async {
        let Challenge { challenge } = read_json(&mut socket).await?;
        let challenge = URL_SAFE_NO_PAD
            .decode(challenge)
            .context("The challenge isn't base64url")?;
        // Only ever a 32-byte challenge, so the relay can't get a
        // signature over anything else this way.
        if challenge.len() != 32 {
            bail!("The relay's challenge isn't 32 bytes");
        }
        socket.send(proof(key, relay, &challenge)).await?;
        let registered: Registered = read_json(&mut socket).await?;
        if !registered.ok || registered.host_id != key.public().host_id() {
            bail!("The relay didn't register this host");
        }
        Ok(())
    };
    timeout(ANSWER_WITHIN, registering)
        .await
        .map_err(|_| anyhow!("The relay didn't answer in time"))??;
    Ok(socket)
}

/// Follow a registration: accept each connection the relay announces.
/// Answers why it ended.
async fn listen<F, Fut>(
    mut control: Socket,
    relay: &Url,
    upgrader: &Arc<Upgrader>,
    serve: &F,
    stop: &CancellationToken,
) -> anyhow::Error
where
    F: Fn(NoiseSession) -> Fut + Clone + Send + Sync + 'static,
    Fut: Future<Output = ()> + Send + 'static,
{
    loop {
        let message = match timeout(SILENCE, control.next()).await {
            Err(_) => return anyhow!("the relay went quiet"),
            Ok(None) => return anyhow!("the connection dropped"),
            Ok(Some(Err(e))) => return e.into(),
            Ok(Some(Ok(message))) => message,
        };
        match message {
            Message::Text(text) => {
                let Ok(Incoming { incoming }) = serde_json::from_str(&text) else {
                    continue;
                };
                if let Err(e) = check_id(&incoming, 'c') {
                    tracing::debug!("ignored an incoming connection: {e:#}");
                    continue;
                }
                let accepting = accept(relay.clone(), incoming, upgrader.clone(), serve.clone());
                let stop = stop.clone();
                tokio::spawn(async move {
                    tokio::select! {
                        () = stop.cancelled() => {}
                        accepted = accepting => if let Err(e) = accepted {
                            tracing::debug!("a relayed connection failed: {e:#}");
                        },
                    }
                });
            }
            Message::Close(frame) => {
                let why = frame.map(|f| f.reason.to_string()).unwrap_or_default();
                return anyhow!("the relay closed it ({why})");
            }
            _ => {}
        }
    }
}

/// `/a/<connection>`: prove the key over the connection's id, then serve
/// the joined socket like one that reached the listener.
async fn accept<F, Fut>(
    relay: Url,
    connection: String,
    upgrader: Arc<Upgrader>,
    serve: F,
) -> Result<()>
where
    F: Fn(NoiseSession) -> Fut,
    Fut: Future<Output = ()>,
{
    let mut socket = open(endpoint(&relay, &format!("a/{connection}"))?).await?;
    let key = &upgrader.identity().key;
    socket
        .send(proof(key, &relay, connection.as_bytes()))
        .await?;
    let mut pipe = Pipe::websocket(socket);
    let handshake = respond(&mut pipe, upgrader.identity()).await?;
    serve(NoiseSession::new(pipe, handshake)).await;
    Ok(())
}

/// The relay's next text message, as `T`.
async fn read_json<T: serde::de::DeserializeOwned>(socket: &mut Socket) -> Result<T> {
    loop {
        match socket.next().await {
            Some(Ok(Message::Text(text))) => {
                return serde_json::from_str(&text).context("The relay said something unexpected");
            }
            Some(Ok(Message::Close(frame))) => {
                let why = frame.map(|f| f.reason.to_string()).unwrap_or_default();
                bail!("The relay refused: {why}");
            }
            Some(Ok(_)) => {}
            Some(Err(e)) => return Err(e.into()),
            None => bail!("The relay closed the connection"),
        }
    }
}
