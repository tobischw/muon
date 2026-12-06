//! Sharing from the desktop (docs/multiplayer/plan.md R4): the desktop's
//! own engine, served to the people it shares projects with, without
//! `muon-runner`.
//!
//! While anything is shared, a [`Journal`] records the local engine's
//! stream (its history first, then live events, taken from the same
//! fan-out the hub reads), and a [`Host`] serves it on `multiplayer.listen`.
//! When the last project stops being shared, the listener closes and its
//! sessions end. Nothing listens otherwise (protocol §10.6).

use std::sync::Arc;

use anyhow::{Context, Result, bail};
use futures::StreamExt;
use serde_json::Value;
use tokio::net::TcpListener;
use tokio::sync::Mutex;
use tokio_util::sync::CancellationToken;

use super::Command;
use super::host::Host;
use super::hub::Hub;
use super::journal::Journal;
use super::wire::Frame;
use crate::chamber::host::{ChamberHost, SharedProjects};
use crate::engine::EventSink;
use crate::preferences::keys;
use crate::protocol::{LOCAL_RUNNER, ProjectPolicy};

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
    /// Stops the listener and the journal's feed.
    stop: CancellationToken,
    /// Where it listens, for invite links.
    addr: String,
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
        if !self.hub.local().preference_on(keys::MULTIPLAYER_ENABLED) {
            bail!("Shared projects are off in Settings.");
        }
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

    /// Where the desktop listens while it shares.
    pub async fn address(&self) -> Option<String> {
        let serving = self.serving.lock().await;
        serving.as_ref().map(|s| s.addr.clone())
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
        let listen = engine
            .preferences()
            .values
            .get(keys::MULTIPLAYER_LISTEN)
            .and_then(Value::as_str)
            .unwrap_or(DEFAULT_LISTEN)
            .to_owned();
        let listener = TcpListener::bind(&listen)
            .await
            .with_context(|| format!("Couldn't listen on {listen}"))?;
        let addr = listener.local_addr()?.to_string();
        host.chamber().set_addrs(vec![addr.clone()]);
        let stop = CancellationToken::new();
        self.record_into(journal, stop.clone()).await?;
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
        *serving = Some(Serving {
            host: host.clone(),
            stop,
            addr,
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

fn stop(serving: Option<Serving>) {
    if let Some(serving) = serving {
        serving.host.chamber().close_all();
        serving.stop.cancel();
    }
}
