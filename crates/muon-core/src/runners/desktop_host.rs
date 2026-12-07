//! Sharing from the desktop (docs/multiplayer/plan.md R4): the desktop's
//! own engine, served to the people it shares projects with, without
//! `muon-runner`.
//!
//! While anything is shared, a [`Journal`] records the local engine's
//! stream (its history first, then live events, taken from the same
//! fan-out the hub reads), and a [`Host`] serves it on `multiplayer.listen`
//! and through the relays in `multiplayer.relays` and the installed teams'.
//! When the last project stops being shared, the listener and the relays'
//! registrations close and the sessions end. Nothing listens otherwise
//! (protocol §10.6).

use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::sync::Arc;

use anyhow::{Context, Result};
use futures::StreamExt;
use serde_json::Value;
use tokio::net::TcpListener;
use tokio::sync::Mutex;
use tokio_util::sync::CancellationToken;

use super::Command;
use super::host::Host;
use super::hub::Hub;
use super::journal::Journal;
use super::registry;
use super::wire::Frame;
use crate::chamber::HostId;
use crate::chamber::host::{ChamberHost, SharedProjects};
use crate::chamber::keys::KeyRole;
use crate::chamber::relay;
use crate::chamber::stored_keys;
use crate::engine::{Engine, EventSink};
use crate::preferences::keys;
use crate::protocol::{LOCAL_RUNNER, ProjectPolicy, Reachability, RelayCheck};

/// Where a desktop listens unless `multiplayer.listen` says otherwise.
const DEFAULT_LISTEN: &str = "127.0.0.1:7391";

/// The desktop as a host. Cheap to keep around: it opens nothing until a
/// project is shared.
pub struct DesktopHost {
    hub: Hub,
    serving: Mutex<Option<Serving>>,
}

struct Serving {
    host: Arc<Host>,
    /// Stops the listener, the relays' registrations and the journal's feed.
    stop: CancellationToken,
    /// What invite links carry.
    addrs: Vec<String>,
}

impl DesktopHost {
    pub fn new(hub: Hub) -> Self {
        Self {
            hub,
            serving: Mutex::new(None),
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
            return serving.addrs.clone();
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
        let local_network = listen_on(engine)
            .parse::<SocketAddr>()
            .is_ok_and(|listen| !listen.ip().is_loopback());
        Reachability {
            tailscale: tailscale_address().map(|ip| ip.to_string()),
            relays: futures::future::join_all(tried).await,
            local_network,
        }
    }

    /// [`Self::addresses`] before sharing, without listening anywhere.
    fn planned_addresses(&self) -> Result<Vec<String>> {
        let engine = self.hub.local();
        let listen: SocketAddr = listen_on(engine).parse()?;
        let mut direct = vec![listen];
        if let Some(tailscale) = tailscale_address() {
            direct.insert(0, SocketAddr::new(tailscale, listen.port()));
        }
        let key = stored_keys::load_or_create(engine.store(), KeyRole::Host)?;
        Ok(invite_addresses(
            &direct,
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
        let mut listeners = vec![
            TcpListener::bind(&listen)
                .await
                .with_context(|| format!("Couldn't listen on {listen}"))?,
        ];
        let port = listeners[0].local_addr()?.port();
        // People on other machines reach it over Tailscale, when there is one.
        if let Some(tailscale) = tailscale_address() {
            match TcpListener::bind(SocketAddr::new(tailscale, port)).await {
                Ok(listener) => listeners.insert(0, listener),
                Err(e) => tracing::warn!("couldn't listen on Tailscale ({tailscale}): {e}"),
            }
        }
        let direct: Vec<SocketAddr> = listeners
            .iter()
            .filter_map(|l| l.local_addr().ok())
            .collect();
        let relays = relays(&engine);
        let host_id = host.chamber().key().public().host_id();
        let addrs = invite_addresses(&direct, &relays, &host_id);
        host.chamber().set_addrs(addrs.clone());
        let stop = CancellationToken::new();
        self.record_into(journal, stop.clone()).await?;
        host.serve_relays(&relays, stop.clone());
        for listener in listeners {
            let served = host.clone();
            let stopped = stop.clone();
            tokio::spawn(async move {
                tokio::select! {
                    () = stopped.cancelled() => {}
                    result = served.serve(listener) => {
                        if let Err(e) = result {
                            tracing::error!("stopped sharing: {e:#}");
                        }
                    }
                }
            });
        }
        *serving = Some(Serving {
            host: host.clone(),
            stop,
            addrs,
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

/// What invites carry, in the order clients try them: Tailscale, then the
/// relays, then the listener itself (this Mac, or an SSH tunnel to it).
fn invite_addresses(direct: &[SocketAddr], relays: &[String], host: &HostId) -> Vec<String> {
    let url = |address: &&SocketAddr| format!("ws://{address}/chamber");
    let (tailnet, local): (Vec<&SocketAddr>, Vec<&SocketAddr>) =
        direct.iter().partition(|a| is_tailscale(a.ip()));
    tailnet
        .iter()
        .map(url)
        .chain(relays.iter().map(|r| relay::client_address(r, host)))
        .chain(local.iter().map(url))
        .collect()
}

fn is_tailscale(ip: IpAddr) -> bool {
    matches!(ip, IpAddr::V4(v4) if v4.octets()[0] == 100 && v4.octets()[1] & 0xc0 == 64)
}

/// This Mac's address on Tailscale (100.64.0.0/10), if it's on one.
fn tailscale_address() -> Option<IpAddr> {
    let mut list: *mut libc::ifaddrs = std::ptr::null_mut();
    // SAFETY: getifaddrs fills `list` with a linked list we free below.
    if unsafe { libc::getifaddrs(&mut list) } != 0 {
        return None;
    }
    let mut found = None;
    let mut entry = list;
    while !entry.is_null() && found.is_none() {
        // SAFETY: `entry` is a node of the list getifaddrs returned.
        let ifaddr = unsafe { &*entry };
        if !ifaddr.ifa_addr.is_null()
            // SAFETY: checked non-null; every sockaddr starts with its family.
            && i32::from(unsafe { (*ifaddr.ifa_addr).sa_family }) == libc::AF_INET
        {
            // SAFETY: an AF_INET address is a sockaddr_in.
            let addr = unsafe { &*(ifaddr.ifa_addr as *const libc::sockaddr_in) };
            let ip = Ipv4Addr::from(u32::from_be(addr.sin_addr.s_addr));
            let [a, b, ..] = ip.octets();
            if a == 100 && b & 0xc0 == 64 {
                found = Some(IpAddr::V4(ip));
            }
        }
        entry = ifaddr.ifa_next;
    }
    // SAFETY: `list` came from getifaddrs and is freed once.
    unsafe { libc::freeifaddrs(list) };
    found
}

fn stop(serving: Option<Serving>) {
    if let Some(serving) = serving {
        serving.host.chamber().close_all();
        serving.stop.cancel();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn invites_offer_tailscale_then_relays_then_this_mac() {
        let direct: Vec<SocketAddr> = vec![
            "100.101.1.2:7391".parse().unwrap(),
            "127.0.0.1:7391".parse().unwrap(),
        ];
        let relays = vec!["wss://relay.example.org".to_owned()];
        let host: HostId = "h_7q2mx4kdhw3ra5ntj6bzyfe2lu".into();
        assert_eq!(
            invite_addresses(&direct, &relays, &host),
            [
                "ws://100.101.1.2:7391/chamber",
                "wss://relay.example.org/c/h_7q2mx4kdhw3ra5ntj6bzyfe2lu",
                "ws://127.0.0.1:7391/chamber",
            ]
        );
    }
}
