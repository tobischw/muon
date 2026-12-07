//! Sharing from the desktop (docs/multiplayer/plan.md R4): the desktop's
//! own engine, served to the people it shares projects with, without
//! `muon-runner`.
//!
//! While anything is shared, a [`Journal`] records the local engine's
//! stream (its history first, then live events, taken from the same
//! fan-out the hub reads), and a [`Host`] serves it on `multiplayer.listen`,
//! on this Mac's Tailscale and local network addresses, and through the
//! relays in `multiplayer.relays` and the installed teams'. Those addresses
//! are looked at again every few seconds, since Wi-Fi changes under a
//! laptop. When the last project stops being shared, the listeners and the
//! relays' registrations close and the sessions end. Nothing listens
//! otherwise (protocol §10.6).
//!
//! Listening on the local network exposes only what `multiplayer.listen`
//! does: Chamber, where nobody gets past the Noise handshake and an invite,
//! under the per-address limits of protocol §10.5, and HTTP v1, which a
//! desktop pairs no clients for, so it answers every request 401.

use std::net::{IpAddr, SocketAddr};
use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context, Result};
use futures::StreamExt;
use serde_json::Value;
use tokio::net::TcpListener;
use tokio::sync::Mutex;
use tokio_util::sync::CancellationToken;

use super::Command;
use super::addresses::{invite_addresses, is_tailscale, this_macs_addresses};
use super::host::Host;
use super::hub::Hub;
use super::journal::Journal;
use super::keep_awake::{Activity, keep_awake};
use super::registry;
use super::wire::Frame;
use crate::chamber::host::{ChamberHost, SharedProjects};
use crate::chamber::keys::KeyRole;
use crate::chamber::relay;
use crate::chamber::stored_keys;
use crate::engine::{Engine, EventSink};
use crate::preferences::keys;
use crate::protocol::{LOCAL_RUNNER, ProjectPolicy, Reachability, RelayCheck};

/// Where a desktop listens unless `multiplayer.listen` says otherwise.
const DEFAULT_LISTEN: &str = "127.0.0.1:7391";

/// How often this Mac's addresses are looked at again while it shares.
const NETWORK_EVERY: Duration = Duration::from_secs(10);

/// The desktop as a host. Cheap to keep around: it opens nothing until a
/// project is shared.
pub struct DesktopHost {
    hub: Hub,
    serving: Mutex<Option<Serving>>,
    /// Hold off idle sleep while people use what's shared ([`Self::keeping_awake`]).
    keep_awake: bool,
}

struct Serving {
    host: Arc<Host>,
    /// Stops the listeners, the relays' registrations, the journal's feed
    /// and keeping awake.
    stop: CancellationToken,
}

impl DesktopHost {
    pub fn new(hub: Hub) -> Self {
        Self {
            hub,
            serving: Mutex::new(None),
            keep_awake: false,
        }
    }

    /// Hold off this Mac's idle sleep while people use what it shares, as
    /// `multiplayer.keepAwake` says. The app turns this on; tests don't, so
    /// they never start `caffeinate`.
    pub fn keeping_awake(self) -> Self {
        Self {
            keep_awake: true,
            ..self
        }
    }

    /// Share `project` under `policy`, and listen if nothing was shared yet.
    pub async fn share(&self, project: &str, policy: ProjectPolicy) -> Result<()> {
        registry::turn_on_multiplayer(self.hub.local())?;
        let mut serving = self.serving.lock().await;
        let host = self.open(&mut serving).await?;
        host.chamber().share(project, policy)
    }

    /// Stop sharing `project`; stop listening once nothing is shared.
    pub async fn unshare(&self, project: &str) -> Result<()> {
        let mut serving = self.serving.lock().await;
        let Some(current) = serving.as_ref() else {
            return Ok(());
        };
        current.host.chamber().unshare(project)?;
        if !current.host.chamber().is_sharing() {
            stop(serving.take());
        }
        Ok(())
    }

    /// At launch: serve again what was shared when Muon quit.
    pub async fn resume(&self) -> Result<()> {
        if !self.hub.local().preference_on(keys::MULTIPLAYER_ENABLED) {
            return Ok(());
        }
        let shared = self
            .hub
            .local()
            .data_dir()
            .join("chamber")
            .join("shared.json");
        if SharedProjects::open(shared)?.is_empty() {
            return Ok(());
        }
        let mut serving = self.serving.lock().await;
        self.open(&mut serving).await.map(drop)
    }

    /// The Chamber host while the desktop serves, for the owner's own
    /// actions (inviting, admitting) and what the window shows of them.
    pub async fn chamber(&self) -> Option<Arc<ChamberHost>> {
        let serving = self.serving.lock().await;
        serving.as_ref().map(|s| s.host.chamber().clone())
    }

    /// Run a shared project's command as its owner: invites, admitting,
    /// roles and policy, from the owner's own window.
    pub async fn call_as_owner(&self, command: Command) -> Result<Value> {
        let chamber = self
            .chamber()
            .await
            .context("This computer isn't sharing a project.")?;
        chamber.call_as_owner(command).await
    }

    /// Where people reach this Mac, as invites say it: while it shares,
    /// the addresses its invites carry; before, the ones they would. So the
    /// share dialog can say whether others can reach it before anything is
    /// sent (ux §3).
    pub async fn addresses(&self) -> Vec<String> {
        if let Some(serving) = self.serving.lock().await.as_ref() {
            return serving.host.chamber().addrs();
        }
        self.planned_addresses().unwrap_or_else(|e| {
            tracing::debug!("couldn't tell where this Mac would be reached: {e:#}");
            Vec::new()
        })
    }

    /// Who could reach this Mac if it shared now: Tailscale, each relay
    /// (tried with a registration), and the local network. For the share
    /// dialog's first-share check (ux §3); it opens no listener.
    pub async fn check_reachability(&self) -> Reachability {
        let engine = self.hub.local();
        let tried = relays(engine).into_iter().map(|url| async move {
            let reachable = match relay::host::check(&url).await {
                Ok(()) => true,
                Err(e) => {
                    tracing::info!("{url} didn't take a registration: {e:#}");
                    false
                }
            };
            RelayCheck { url, reachable }
        });
        let network = this_macs_addresses(lan_on(engine));
        let open_beyond_this_mac = listen_on(engine)
            .parse::<SocketAddr>()
            .is_ok_and(|listen| !listen.ip().is_loopback());
        Reachability {
            tailscale: network
                .iter()
                .find(|ip| is_tailscale(**ip))
                .map(IpAddr::to_string),
            relays: futures::future::join_all(tried).await,
            local_network: open_beyond_this_mac || network.iter().any(|ip| !is_tailscale(*ip)),
        }
    }

    /// Whether this Mac holds off idle sleep now, or would with
    /// [`Self::keeping_awake`]: something is shared and someone is
    /// connected or an agent in it is working (`multiplayer.keepAwake`).
    pub async fn stays_awake(&self) -> bool {
        let serving = self.serving.lock().await;
        serving
            .as_ref()
            .is_some_and(|s| Activity::of(&s.host).keeps_awake())
    }

    /// [`Self::addresses`] before sharing, without listening anywhere.
    fn planned_addresses(&self) -> Result<Vec<String>> {
        let engine = self.hub.local();
        let listen: SocketAddr = listen_on(engine).parse()?;
        let key = stored_keys::load_or_create(engine.store(), KeyRole::Host)?;
        Ok(invite_addresses(
            listen,
            &this_macs_addresses(lan_on(engine)),
            &relays(engine),
            &key.public().host_id(),
        ))
    }

    /// Stop serving, at quit.
    pub async fn shutdown(&self) {
        stop(self.serving.lock().await.take());
    }

    /// The host, opened and listening if it wasn't.
    async fn open(&self, serving: &mut Option<Serving>) -> Result<Arc<Host>> {
        if let Some(current) = serving {
            return Ok(current.host.clone());
        }
        let engine = self.hub.local().clone();
        let dir = engine.data_dir().join("chamber");
        std::fs::create_dir_all(&dir)?;
        let journal = Arc::new(Journal::begin(dir.join("stream.jsonl"))?);
        let host = Host::for_engine(engine.clone(), journal.clone())?;
        let listen = listen_on(&engine);
        let listener = TcpListener::bind(&listen)
            .await
            .with_context(|| format!("Couldn't listen on {listen}"))?;
        let stop = CancellationToken::new();
        self.record_into(journal, stop.clone()).await?;
        let mut network = Network {
            host: host.clone(),
            listen: listener.local_addr()?,
            stop: stop.clone(),
            found: None,
            listening: Vec::new(),
            relays: relays(&engine),
        };
        serve(host.clone(), listener, stop.clone());
        network.follow(this_macs_addresses(lan_on(&engine))).await;
        host.serve_relays(&network.relays, stop.clone());
        follow_network(network, engine);
        if self.keep_awake {
            keep_awake(host.clone(), stop.clone());
        }
        *serving = Some(Serving {
            host: host.clone(),
            stop,
        });
        Ok(host)
    }

    /// Feed `journal` the local engine's stream from its start, until `stop`.
    async fn record_into(&self, journal: Arc<Journal>, stop: CancellationToken) -> Result<()> {
        let link = self.hub.inner.link(LOCAL_RUNNER)?;
        let mut stream = link.transport.subscribe(0).await?;
        tokio::spawn(async move {
            loop {
                let frame = tokio::select! {
                    () = stop.cancelled() => return,
                    frame = stream.next() => frame,
                };
                match frame {
                    Some(Ok(Frame::Event { envelope, .. })) => journal.emit(&envelope),
                    Some(Ok(Frame::Engine { event })) => journal.engine_event(&event),
                    Some(Ok(Frame::Project { .. })) => {}
                    Some(Err(_)) | None => return,
                }
            }
        });
        Ok(())
    }
}

/// Where to listen: `multiplayer.listen`, as `host:port`.
fn listen_on(engine: &Engine) -> String {
    engine
        .preferences()
        .values
        .get(keys::MULTIPLAYER_LISTEN)
        .and_then(Value::as_str)
        .unwrap_or(DEFAULT_LISTEN)
        .to_owned()
}

/// The relays in `multiplayer.relays`, then the installed teams'.
fn relays(engine: &Engine) -> Vec<String> {
    engine.sharing_relays()
}

/// Whether to listen on the local network too: `multiplayer.lan`.
fn lan_on(engine: &Engine) -> bool {
    engine.preference_on(keys::MULTIPLAYER_LAN)
}

/// Answer connections on `listener` until `stop`.
fn serve(host: Arc<Host>, listener: TcpListener, stop: CancellationToken) {
    tokio::spawn(async move {
        tokio::select! {
            () = stop.cancelled() => {}
            result = host.serve(listener) => {
                if let Err(e) = result {
                    tracing::error!("stopped sharing: {e:#}");
                }
            }
        }
    });
}

/// The listeners on this Mac's own addresses, on Tailscale and the local
/// network, which come and go with the network, and the invite addresses
/// they make.
struct Network {
    host: Arc<Host>,
    /// The listener on `multiplayer.listen`; the others share its port.
    listen: SocketAddr,
    stop: CancellationToken,
    /// The addresses the last look found; `None` before the first.
    found: Option<Vec<IpAddr>>,
    /// A listener for each found address the main one doesn't answer at.
    listening: Vec<(IpAddr, CancellationToken)>,
    relays: Vec<String>,
}

impl Network {
    /// Listen at `found`, stop listening where it isn't any more, and
    /// update what invites carry. An address it couldn't listen at isn't
    /// offered, and is tried again when the network changes.
    async fn follow(&mut self, found: Vec<IpAddr>) {
        if self.found.as_ref() == Some(&found) {
            return;
        }
        self.listening.retain(|(ip, stop)| {
            let kept = found.contains(ip);
            if !kept {
                stop.cancel();
            }
            kept
        });
        for ip in &found {
            if self.answers_at(*ip) {
                continue;
            }
            match TcpListener::bind(SocketAddr::new(*ip, self.listen.port())).await {
                Ok(listener) => {
                    let stop = self.stop.child_token();
                    serve(self.host.clone(), listener, stop.clone());
                    self.listening.push((*ip, stop));
                }
                Err(e) => tracing::warn!("couldn't listen on {ip}: {e}"),
            }
        }
        let answering: Vec<IpAddr> = found
            .iter()
            .copied()
            .filter(|ip| self.answers_at(*ip))
            .collect();
        self.found = Some(found);
        let host_id = self.host.chamber().key().public().host_id();
        let addrs = invite_addresses(self.listen, &answering, &self.relays, &host_id);
        self.host.chamber().set_addrs(addrs);
    }

    /// Whether a listener answers at `ip` already: the main one, on every
    /// interface or this one, or one of this Mac's own.
    fn answers_at(&self, ip: IpAddr) -> bool {
        self.listen.ip().is_unspecified()
            || self.listen.ip() == ip
            || self.listening.iter().any(|(at, _)| *at == ip)
    }
}

/// Look at this Mac's addresses again every few seconds while it shares:
/// Wi-Fi changes, Tailscale comes up, `multiplayer.lan` is turned off.
fn follow_network(mut network: Network, engine: Engine) {
    tokio::spawn(async move {
        loop {
            tokio::select! {
                () = network.stop.cancelled() => return,
                () = tokio::time::sleep(NETWORK_EVERY) => {}
            }
            network.follow(this_macs_addresses(lan_on(&engine))).await;
        }
    });
}

fn stop(serving: Option<Serving>) {
    if let Some(serving) = serving {
        serving.host.chamber().close_all();
        serving.stop.cancel();
    }
}
