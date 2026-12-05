//! The runner inside the desktop: its engine, behind the same [`Transport`]
//! as a remote one. Nothing is serialized and the stream never drops.

use std::sync::{Arc, Mutex};

use anyhow::Result;
use async_trait::async_trait;
use futures::StreamExt;
use serde_json::Value;
use tokio::sync::mpsc;

use super::auth::Identity;
use super::dispatch::dispatch;
use super::transport::{Subscription, Transport};
use super::wire::{Command, Frame, Hello, PROTOCOL};
use crate::engine::{Engine, EventSink};
use crate::protocol::{EngineEvent, Envelope};

/// The engine's sink: hands every event to each subscriber.
#[derive(Default)]
pub struct FanOut {
    subscribers: Mutex<Vec<mpsc::UnboundedSender<Frame>>>,
}

impl FanOut {
    fn send(&self, frame: Frame) {
        let mut subscribers = self.subscribers.lock().expect("subscribers lock");
        subscribers.retain(|s| s.send(frame.clone()).is_ok());
    }
}

impl EventSink for FanOut {
    fn emit(&self, envelope: &Envelope) {
        self.send(Frame::Event {
            n: envelope.seq,
            envelope: envelope.clone(),
        });
    }

    fn engine_event(&self, event: &EngineEvent) {
        self.send(Frame::Engine {
            event: event.clone(),
        });
    }
}

pub struct InProcess {
    engine: Engine,
    fan_out: Arc<FanOut>,
}

impl InProcess {
    /// `fan_out` must be the sink `engine` was opened with.
    pub fn new(engine: Engine, fan_out: Arc<FanOut>) -> Self {
        Self { engine, fan_out }
    }
}

#[async_trait]
impl Transport for InProcess {
    async fn hello(&self) -> Result<Hello> {
        Ok(Hello {
            protocol: PROTOCOL,
            version: crate::build_info::VERSION.to_owned(),
            identity: Identity::local_user(),
            stream_end: self.engine.snapshot_for_ui().last_seq,
        })
    }

    async fn call(&self, command: Command) -> Result<Value> {
        dispatch(&self.engine, &Identity::local_user(), command).await
    }

    /// The engine's history, then live events. The subscriber is added
    /// before the history is taken, and live events the history covers are
    /// skipped, so nothing is missed or repeated. `n` is the engine's seq.
    async fn subscribe(&self, after: u64) -> Result<Subscription> {
        let (sender, mut live) = mpsc::unbounded_channel();
        self.fan_out
            .subscribers
            .lock()
            .expect("subscribers lock")
            .push(sender);
        let snapshot = self.engine.snapshot_for_ui();
        let covered = snapshot.last_seq.max(after);
        let recorded = snapshot
            .events
            .into_iter()
            .filter(move |e| e.seq > after)
            .map(|envelope| {
                Ok(Frame::Event {
                    n: envelope.seq,
                    envelope,
                })
            });
        let live = futures::stream::poll_fn(move |cx| live.poll_recv(cx)).filter(move |frame| {
            let new = !matches!(frame, Frame::Event { n, .. } if *n <= covered);
            async move { new }
        });
        Ok(futures::stream::iter(recorded).chain(live.map(Ok)).boxed())
    }

    fn shares_disk(&self) -> bool {
        true
    }
}
