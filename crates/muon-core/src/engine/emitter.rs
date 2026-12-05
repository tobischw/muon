//! Publishing events: sequence, keep in history, forward to the UI, persist.
//!
//! Ordering guarantee: `seq` is assigned, the event recorded in the history and
//! queued for the sink under one short lock, so the history and the sink both
//! see every event in strictly increasing `seq` order. The sink runs on its own
//! thread and the log append happens after the lock is released, so neither a
//! slow UI nor disk I/O serializes the agents. Concurrent emitters may append
//! to a log file out of `seq` order; that's fine because loading sorts by `seq`.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, mpsc};

use crate::history::EventHistory;
use crate::protocol::{AgentEvent, AgentId, AgentInfo, EngineEvent, Envelope, now_ms};
use crate::store::Store;

/// Receives every event as it happens, in `seq` order, on a dedicated thread.
/// Implemented by the UI layer.
pub trait EventSink: Send + Sync {
    fn emit(&self, envelope: &Envelope);

    /// Engine-wide news that isn't about any agent.
    fn engine_event(&self, _event: &EngineEvent) {}
}

/// What the delivery thread hands to the sink.
// Envelopes are nearly every delivery; boxing them would allocate per event.
#[allow(clippy::large_enum_variant)]
enum Delivery {
    Agent(Envelope),
    Engine(EngineEvent),
}

pub(crate) struct Emitter {
    seq: AtomicU64,
    /// Held while sequencing so the history and the sink queue keep `seq` order.
    history: Mutex<EventHistory>,
    sink: mpsc::Sender<Delivery>,
    store: Arc<Store>,
}

impl Emitter {
    pub fn new(history: EventHistory, store: Arc<Store>, sink: Arc<dyn EventSink>) -> Self {
        Self {
            seq: AtomicU64::new(history.max_seq()),
            history: Mutex::new(history),
            sink: spawn_delivery(sink),
            store,
        }
    }

    /// Publish `event` for `agent`, recorded in the log of `thread`.
    pub fn emit(&self, thread: &AgentId, agent: &AgentId, event: AgentEvent) {
        let envelope = {
            let mut history = self.history.lock().expect("history lock");
            let envelope = Envelope {
                seq: self.seq.fetch_add(1, Ordering::SeqCst) + 1,
                agent_id: agent.clone(),
                at: now_ms(),
                event,
            };
            // Fails only once the delivery thread is gone (shutting down).
            let _ = self.sink.send(Delivery::Agent(envelope.clone()));
            history.push(envelope.clone());
            envelope
        };
        if let Err(e) = self.store.append_event(thread, &envelope) {
            tracing::error!("failed to persist event: {e:#}");
        }
    }

    /// Forget a deleted thread and its subagents, and tell the UI. Unlike
    /// `emit`, nothing is persisted: the thread's log is gone.
    pub fn delete_thread(&self, thread: &AgentId) {
        let mut history = self.history.lock().expect("history lock");
        let mut agents: std::collections::HashSet<AgentId> = history
            .events()
            .iter()
            .filter_map(|e| match &e.event {
                AgentEvent::Spawned { agent } if &agent.root_id == thread => Some(agent.id.clone()),
                _ => None,
            })
            .collect();
        agents.insert(thread.clone());
        history.remove_agents(&agents);
        let envelope = Envelope {
            seq: self.seq.fetch_add(1, Ordering::SeqCst) + 1,
            agent_id: thread.clone(),
            at: now_ms(),
            event: AgentEvent::Deleted,
        };
        let _ = self.sink.send(Delivery::Agent(envelope));
    }

    /// Tell the UI something engine-wide. Never persisted.
    pub fn engine_event(&self, event: EngineEvent) {
        let _ = self.sink.send(Delivery::Engine(event));
    }

    pub fn snapshot(&self) -> Vec<Envelope> {
        self.history.lock().expect("history lock").events().to_vec()
    }

    /// Look through the history in place, without copying it. Keep `f` quick:
    /// every emit waits for it.
    pub fn read<R>(&self, f: impl FnOnce(&[Envelope]) -> R) -> R {
        f(self.history.lock().expect("history lock").events())
    }

    /// The thread an agent that ever existed belongs to, from its `Spawned` event.
    pub fn root_of(&self, agent: &str) -> Option<AgentId> {
        self.info_of(agent).map(|info| info.root_id)
    }

    /// How an agent that ever existed was spawned, from its `Spawned` event.
    pub fn info_of(&self, agent: &str) -> Option<AgentInfo> {
        let history = self.history.lock().expect("history lock");
        history.events().iter().find_map(|e| match &e.event {
            AgentEvent::Spawned { agent: info } if info.id == agent => Some(info.clone()),
            _ => None,
        })
    }
}

/// Forward queued events to `sink`, in order, until the emitter is dropped.
fn spawn_delivery(sink: Arc<dyn EventSink>) -> mpsc::Sender<Delivery> {
    let (sender, queue) = mpsc::channel::<Delivery>();
    std::thread::Builder::new()
        .name("muon-events".into())
        .spawn(move || {
            for delivery in queue {
                match delivery {
                    Delivery::Agent(envelope) => sink.emit(&envelope),
                    Delivery::Engine(event) => sink.engine_event(&event),
                }
            }
        })
        .expect("cannot start the event delivery thread");
    sender
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use super::*;

    /// Records seqs; blocks on the first event until released.
    struct GatedSink {
        seqs: Mutex<Vec<u64>>,
        gate: Mutex<mpsc::Receiver<()>>,
    }

    impl EventSink for GatedSink {
        fn emit(&self, envelope: &Envelope) {
            if envelope.seq == 1 {
                let _ = self
                    .gate
                    .lock()
                    .unwrap()
                    .recv_timeout(Duration::from_secs(5));
            }
            self.seqs.lock().unwrap().push(envelope.seq);
        }
    }

    fn notice() -> AgentEvent {
        AgentEvent::Notice {
            message: "x".into(),
        }
    }

    fn wait_for_count(sink: &GatedSink, count: usize) -> Vec<u64> {
        let deadline = Instant::now() + Duration::from_secs(5);
        while Instant::now() < deadline {
            let seqs = sink.seqs.lock().unwrap().clone();
            if seqs.len() >= count {
                return seqs;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        panic!("sink never received {count} events");
    }

    #[test]
    fn a_slow_sink_neither_blocks_emitters_nor_reorders_events() {
        let dir = tempfile::tempdir().unwrap();
        let store = Arc::new(Store::open(dir.path().to_path_buf()).unwrap());
        let (release, gate) = mpsc::channel();
        let sink = Arc::new(GatedSink {
            seqs: Mutex::new(Vec::new()),
            gate: Mutex::new(gate),
        });
        let emitter = Emitter::new(EventHistory::default(), store, sink.clone());

        let started = Instant::now();
        std::thread::scope(|scope| {
            for t in 0..8 {
                let emitter = &emitter;
                scope.spawn(move || {
                    let thread = format!("t{t}");
                    for _ in 0..50 {
                        emitter.emit(&thread, &thread, notice());
                    }
                });
            }
        });
        assert!(
            started.elapsed() < Duration::from_secs(2),
            "emitters waited on the sink"
        );
        assert_eq!(emitter.snapshot().len(), 400);

        release.send(()).unwrap();
        let seqs = wait_for_count(&sink, 400);
        assert_eq!(seqs, (1..=400).collect::<Vec<u64>>());
    }
}
