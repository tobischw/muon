//! Serving an engine as a runner over HTTP (docs/remote-runners.md §5): the
//! `muon-runner` binary is this plus its command line.

use std::collections::HashMap;
use std::convert::Infallible;
use std::net::IpAddr;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use anyhow::{Context, Result, anyhow};
use http_body_util::combinators::UnsyncBoxBody;
use http_body_util::{BodyExt, Full, Limited, StreamBody};
use hyper::body::{Bytes, Incoming};
use hyper::service::service_fn;
use hyper::{Method, Request, Response, StatusCode, header};
use hyper_util::rt::{TokioIo, TokioTimer};
use serde_json::{Value, json};
use tokio::net::TcpListener;
use tokio::sync::{Semaphore, mpsc};
use tokio_util::sync::CancellationToken;

use super::auth::{Caller, Clients, Identity, authorize};
use super::dispatch::{check, dispatch};
use super::git_sync::RunnerRepos;
use super::journal::{Feed, Journal, everything};
use super::transport::LinkError;
use super::wire::{Action, Command, Frame, Hello, PROTOCOL};
use crate::chamber::host::ChamberHost;
use crate::chamber::noise::LocalIdentity;
use crate::chamber::server::{Upgrader, computer_name};
use crate::engine::Engine;
use crate::preferences::keys;

type Body = UnsyncBoxBody<Bytes, Infallible>;

/// The largest command (attachments travel inside) and bundle accepted.
const MAX_COMMAND: usize = 64 << 20;
const MAX_BUNDLE: usize = 1 << 30;
/// Keeps proxies from closing a quiet stream.
const PING_EVERY: Duration = Duration::from_secs(15);
/// How long a client has to send a request's headers. Without a limit, a
/// connection that never finishes them stays open, unauthenticated, for good.
const HEADER_TIMEOUT: Duration = Duration::from_secs(10);
/// Connections served at once; more wait to be accepted. A desktop needs a
/// stream and a few calls, so this leaves room for many clients but keeps
/// someone opening connections from exhausting the runner.
const MAX_CONNECTIONS: usize = 64;

pub struct Host {
    engine: Engine,
    journal: Arc<Journal>,
    /// Chamber sessions, at `/chamber` (docs/multiplayer/protocol.md).
    chamber: Arc<ChamberHost>,
    upgrader: Arc<Upgrader>,
    /// HTTP v1's paired clients. A desktop has none: it serves only Chamber.
    clients: Clients,
    repos: RunnerRepos,
    /// Cancelling one closes that client's streams (revoked, or a test
    /// dropping the connection).
    streams: Mutex<HashMap<String, CancellationToken>>,
}

impl Host {
    /// Open the runner's engine on `data` (its own keys, settings,
    /// extensions and threads). Must be called inside a Tokio runtime.
    pub fn open(data: PathBuf, bundled_extensions: PathBuf) -> Result<Arc<Self>> {
        Self::open_as(data, bundled_extensions, &computer_name())
    }

    /// Like [`Host::open`], under the name people see it as (`muon-runner up`).
    pub fn open_as(data: PathBuf, bundled_extensions: PathBuf, name: &str) -> Result<Arc<Self>> {
        std::fs::create_dir_all(&data)
            .with_context(|| format!("cannot create {}", data.display()))?;
        let journal = Arc::new(Journal::open(data.join("stream.jsonl"))?);
        let engine = Engine::open(data.clone(), bundled_extensions, journal.clone())?;
        let (_, owner) = names();
        let chamber =
            ChamberHost::open(engine.clone(), journal.clone(), &data, name, &owner, false)?;
        Ok(Arc::new(Self {
            upgrader: upgrader(&chamber),
            engine,
            journal,
            chamber,
            clients: Clients::open(data.join("clients.json"))?,
            repos: RunnerRepos::new(data.join("repos")),
            streams: Mutex::default(),
        }))
    }

    /// Serve `engine`, which runs already (a desktop's), whose stream
    /// `journal` records. It keeps its Chamber state in `<data>/chamber`.
    pub fn for_engine(engine: Engine, journal: Arc<Journal>) -> Result<Arc<Self>> {
        let dir = engine.data_dir().join("chamber");
        let (name, account) = names();
        let owner = engine
            .preferences()
            .values
            .get(keys::MULTIPLAYER_NAME)
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|n| !n.is_empty())
            .map_or(account, str::to_owned);
        let chamber =
            ChamberHost::open(engine.clone(), journal.clone(), &dir, &name, &owner, true)?;
        Ok(Arc::new(Self {
            upgrader: upgrader(&chamber),
            clients: Clients::open(dir.join("clients.json"))?,
            repos: RunnerRepos::new(dir.join("repos")),
            engine,
            journal,
            chamber,
            streams: Mutex::default(),
        }))
    }

    pub fn chamber(&self) -> &Arc<ChamberHost> {
        &self.chamber
    }

    pub fn engine(&self) -> &Engine {
        &self.engine
    }

    pub fn clients(&self) -> &Clients {
        &self.clients
    }

    /// Close the streams of `client`, or of everyone.
    pub fn disconnect(&self, client: Option<&str>) {
        let mut streams = self.streams.lock().expect("streams lock");
        match client {
            Some(id) => {
                if let Some(token) = streams.remove(id) {
                    token.cancel();
                }
            }
            None => streams.drain().for_each(|(_, token)| token.cancel()),
        }
    }

    /// Answer connections on `listener` until the process ends.
    pub async fn serve(self: Arc<Self>, listener: TcpListener) -> Result<()> {
        let slots = Arc::new(Semaphore::new(MAX_CONNECTIONS));
        loop {
            let slot = slots.clone().acquire_owned().await?;
            let (stream, peer) = listener.accept().await?;
            let host = self.clone();
            tokio::spawn(async move {
                let _slot = slot;
                let service = service_fn(move |request| {
                    let host = host.clone();
                    async move { Ok::<_, Infallible>(host.answer(request, peer.ip()).await) }
                });
                // Upgraded Chamber connections leave the slot to the session.
                let served = hyper::server::conn::http1::Builder::new()
                    .timer(TokioTimer::new())
                    .header_read_timeout(HEADER_TIMEOUT)
                    .serve_connection(TokioIo::new(stream), service)
                    .with_upgrades()
                    .await;
                if let Err(e) = served {
                    tracing::debug!("connection ended: {e}");
                }
            });
        }
    }

    /// Stay registered at `relays` (`multiplayer.relays`) until `stop`,
    /// serving each session one brings like one that reached the listener
    /// (docs/multiplayer/protocol.md §3.7).
    pub fn serve_relays(&self, relays: &[String], stop: CancellationToken) {
        let chamber = self.chamber.clone();
        let serve = move |session| chamber.clone().serve(Box::new(session), None);
        crate::chamber::relay::host::keep(relays, self.upgrader.clone(), serve, stop);
    }

    /// `/chamber` (a WebSocket for a Chamber session), or HTTP v1.
    async fn answer(self: Arc<Self>, request: Request<Incoming>, peer: IpAddr) -> Response<Body> {
        if !Upgrader::wants(&request) {
            return self.handle(request).await;
        }
        let chamber = self.chamber.clone();
        self.upgrader
            .upgrade(request, peer, move |session| {
                chamber.serve_noise(session, peer)
            })
            .map(BodyExt::boxed_unsync)
    }

    async fn handle(self: Arc<Self>, request: Request<Incoming>) -> Response<Body> {
        let Some(identity) = self.identify(&request) else {
            return error(StatusCode::UNAUTHORIZED, "Unknown or revoked token");
        };
        let method = request.method().clone();
        let path = request.uri().path().to_owned();
        let segments: Vec<&str> = path.trim_matches('/').split('/').collect();
        let answer = match (&method, segments.as_slice()) {
            (&Method::GET, ["v1", "hello"]) => Ok(self.hello(identity)),
            (&Method::GET, ["v1", "stream"]) => {
                let after = query(&request, "after").and_then(|a| a.parse().ok());
                let token = bearer(&request).unwrap_or_default();
                self.clone().stream(&identity, token, after.unwrap_or(0))
            }
            (&Method::POST, ["v1", "call"]) => self.call(&identity, request).await,
            (&Method::POST, ["v1", "projects", project, "bundle"]) => {
                let (project, name) = (project.to_string(), query(&request, "name"));
                self.take_bundle(&identity, &project, name, request).await
            }
            (&Method::POST, ["v1", "threads", thread, "bundle"]) => {
                let thread = thread.to_string();
                self.give_bundle(&identity, &thread, request).await
            }
            _ => return error(StatusCode::NOT_FOUND, "No such endpoint"),
        };
        answer.unwrap_or_else(|e| match e.downcast_ref::<LinkError>() {
            Some(LinkError::MissingPrerequisites) => error(StatusCode::CONFLICT, &e.to_string()),
            _ => error(StatusCode::UNPROCESSABLE_ENTITY, &format!("{e:#}")),
        })
    }

    fn identify(&self, request: &Request<Incoming>) -> Option<Identity> {
        self.clients.identify(&bearer(request)?)
    }

    fn hello(&self, identity: Identity) -> Response<Body> {
        let hello = Hello {
            protocol: PROTOCOL,
            version: crate::build_info::VERSION.to_owned(),
            identity,
            stream_end: self.journal.end(),
        };
        json_response(
            StatusCode::OK,
            &serde_json::to_value(hello).unwrap_or_default(),
        )
    }

    async fn call(
        &self,
        identity: &Identity,
        request: Request<Incoming>,
    ) -> Result<Response<Body>> {
        let body = read_body(request, MAX_COMMAND).await?;
        let command: Command = serde_json::from_slice(&body).context("Not a command")?;
        // Before anything moves: a new thread's base is checked out first.
        check(&self.engine, &Caller::Client(identity), &command)?;
        let base = match &command {
            Command::CreateThread {
                project_id, base, ..
            }
            | Command::ScheduleThread {
                project_id, base, ..
            } => Some((project_id.clone(), base.clone())),
            _ => None,
        };
        let value = match base {
            Some((project, base)) => {
                let start = dispatch(&self.engine, identity, command);
                self.repos
                    .starting_from(&project, base.as_deref(), start)
                    .await?
            }
            None => dispatch(&self.engine, identity, command).await?,
        };
        Ok(json_response(StatusCode::OK, &value))
    }

    /// A desktop's bundle of a project's HEAD.
    async fn take_bundle(
        &self,
        identity: &Identity,
        project: &str,
        name: Option<String>,
        request: Request<Incoming>,
    ) -> Result<Response<Body>> {
        authorize(&Caller::Client(identity), Some(project), Action::Send)?;
        let bytes = read_body(request, MAX_BUNDLE).await?;
        let head = self.repos.import(&project.to_owned(), &bytes).await?;
        let name = name.unwrap_or_else(|| project.to_owned());
        let path = self.repos.path(&project.to_owned())?;
        self.engine.ensure_project(project, &name, &path).await?;
        Ok(json_response(StatusCode::OK, &json!({ "head": head })))
    }

    /// A thread's branch and checkpoints, without what the desktop has.
    async fn give_bundle(
        &self,
        identity: &Identity,
        thread: &str,
        request: Request<Incoming>,
    ) -> Result<Response<Body>> {
        authorize(
            &Caller::Client(identity),
            self.engine.project_of(thread).as_deref(),
            Action::View,
        )?;
        let body: Value = serde_json::from_slice(&read_body(request, MAX_COMMAND).await?)?;
        let have: Vec<String> = serde_json::from_value(body["have"].clone()).unwrap_or_default();
        let (repo, branch) = self.engine.thread_repo(thread)?;
        let bundle = self
            .repos
            .export(&repo, &thread.to_owned(), branch.as_deref(), &have)
            .await?;
        Ok(match bundle {
            None => empty(StatusCode::NO_CONTENT),
            Some(bytes) => Response::builder()
                .status(StatusCode::OK)
                .header(header::CONTENT_TYPE, "application/octet-stream")
                .body(Full::new(Bytes::from(bytes)).boxed_unsync())
                .expect("a valid response"),
        })
    }

    /// The journal after `after`, then live frames, as server-sent events.
    fn stream(
        self: Arc<Self>,
        identity: &Identity,
        token: String,
        after: u64,
    ) -> Result<Response<Body>> {
        authorize(&Caller::Client(identity), None, Action::View)?;
        let feed = self.journal.subscribe(after, everything())?;
        let closed = self
            .streams
            .lock()
            .expect("streams lock")
            .entry(identity.id.clone())
            .or_default()
            .clone();
        let (sender, mut receiver) = mpsc::channel::<Bytes>(64);
        // A client revoked from the command line loses its stream at the next ping.
        let still_paired = move || self.clients.identify(&token).is_some();
        tokio::spawn(forward(feed, sender, closed, still_paired));
        let body = StreamBody::new(futures::stream::poll_fn(move |cx| {
            receiver
                .poll_recv(cx)
                .map(|chunk| chunk.map(|bytes| Ok(hyper::body::Frame::data(bytes))))
        }));
        Ok(Response::builder()
            .status(StatusCode::OK)
            .header(header::CONTENT_TYPE, "text/event-stream")
            .header(header::CACHE_CONTROL, "no-cache")
            .body(body.boxed_unsync())
            .expect("a valid response"))
    }
}

/// Write the feed's frames, with pings, until the client goes or the
/// stream is closed.
async fn forward(
    mut feed: Feed,
    sender: mpsc::Sender<Bytes>,
    closed: CancellationToken,
    still_paired: impl Fn() -> bool,
) {
    let mut ping = tokio::time::interval(PING_EVERY);
    ping.tick().await;
    loop {
        let chunk = tokio::select! {
            () = closed.cancelled() => return,
            _ = ping.tick() => {
                if !still_paired() {
                    return;
                }
                Bytes::from_static(b": ping\n\n")
            }
            frame = feed.next() => match frame {
                Some(frame) => event(&frame),
                // Fell behind: end, and the client resumes from its cursor.
                None => return,
            },
        };
        if sender.send(chunk).await.is_err() {
            return;
        }
    }
}

fn event(frame: &Frame) -> Bytes {
    let json = serde_json::to_string(frame).unwrap_or_default();
    Bytes::from(format!("data: {json}\n\n"))
}

/// What answers `/chamber`: the WebSocket upgrade and the host's side of
/// the handshake, as `chamber`'s host key.
fn upgrader(chamber: &ChamberHost) -> Arc<Upgrader> {
    let software = format!("Muon {}", crate::build_info::VERSION);
    let identity = LocalIdentity::host(chamber.key().clone(), chamber.name(), &software);
    Arc::new(Upgrader::new(identity))
}

/// This computer's name and its user's, until people name them: what
/// members see the host and its owner as.
fn names() -> (String, String) {
    let owner = std::env::var("USER").unwrap_or_else(|_| "Owner".into());
    (computer_name(), owner)
}

fn bearer(request: &Request<Incoming>) -> Option<String> {
    let header = request
        .headers()
        .get(header::AUTHORIZATION)?
        .to_str()
        .ok()?;
    Some(header.strip_prefix("Bearer ")?.trim().to_owned())
}

fn query(request: &Request<Incoming>, key: &str) -> Option<String> {
    let url = reqwest::Url::parse(&format!("http://runner{}", request.uri())).ok()?;
    url.query_pairs()
        .find(|(k, _)| k == key)
        .map(|(_, v)| v.into_owned())
}

async fn read_body(request: Request<Incoming>, limit: usize) -> Result<Bytes> {
    let collected = Limited::new(request.into_body(), limit)
        .collect()
        .await
        .map_err(|e| anyhow!("Couldn't read the request: {e}"))?;
    Ok(collected.to_bytes())
}

fn json_response(status: StatusCode, value: &Value) -> Response<Body> {
    Response::builder()
        .status(status)
        .header(header::CONTENT_TYPE, "application/json")
        .body(Full::new(Bytes::from(value.to_string())).boxed_unsync())
        .expect("a valid response")
}

fn error(status: StatusCode, message: &str) -> Response<Body> {
    json_response(status, &json!({ "error": message }))
}

fn empty(status: StatusCode) -> Response<Body> {
    Response::builder()
        .status(status)
        .body(Full::new(Bytes::new()).boxed_unsync())
        .expect("a valid response")
}
