//! Publishing events: sequence, keep in history, forward to the UI, persist.
//!
//! Ordering guarantee: `seq` is assigned, the event recorded in the history and
//! queued for the sink under one short lock, so the history and the sink both
//! see every event in strictly increasing `seq` order. The sink runs on its own
//! thread and the log append happens after the lock is released, so neither a
//! slow UI nor disk I/O serializes the agents. Concurrent emitters may append
//! to a log file out of `seq` order; that's fine because loading sorts by `seq`.

use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, mpsc};

use crate::history::EventHistory;
use crate::protocol::{
    AgentEvent, AgentId, AgentInfo, AgentKind, EngineEvent, Envelope, Snapshot, now_ms,
};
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
    state: Mutex<State>,
    sink: mpsc::Sender<Delivery>,
    /// Where events are logged; `None` for the desktop hub, whose runners keep their own logs.
    store: Option<Arc<Store>>,
}

tokio::task_local! {
    /// The client a runner is running a command for (docs/remote-runners.md
    /// §12). Events emitted while it runs say who caused them.
    pub(crate) static ACTOR: String;

    /// The member whose Muon runs the remote turn being recorded
    /// (docs/multiplayer/protocol.md §9.6): its events carry `loop`.
    pub(crate) static LOOP: String;
}

fn current_actor() -> Option<String> {
    ACTOR.try_with(Clone::clone).ok()
}

fn current_loop() -> Option<String> {
    LOOP.try_with(Clone::clone).ok()
}

/// What the emit lock guards.
struct State {
    history: EventHistory,
    /// Every agent that ever existed, from its (first) `Spawned` event; an
    /// index so lookups don't scan the history under this lock.
    spawned: HashMap<AgentId, AgentInfo>,
    /// Threads deleted this session. Whatever their agents still say as they
    /// wind down goes nowhere: not to the UI, the history or the log.
    deleted: HashSet<AgentId>,
    /// Loops this engine runs for turns another host records (a shared
    /// project's remote turns): what they say is the host's to record.
    muted: HashSet<AgentId>,
}

impl Emitter {
    pub fn new(history: EventHistory, store: Arc<Store>, sink: Arc<dyn EventSink>) -> Self {
        Self::with_store(history, Some(store), sink)
    }

    /// The desktop hub's sequencer: it numbers what runners send and keeps
    /// the merged history, but logs nothing itself.
    pub fn for_hub(sink: Arc<dyn EventSink>) -> Self {
        Self::with_store(EventHistory::default(), None, sink)
    }

    fn with_store(
        history: EventHistory,
        store: Option<Arc<Store>>,
        sink: Arc<dyn EventSink>,
    ) -> Self {
        let mut spawned = HashMap::new();
        for envelope in history.events() {
            if let AgentEvent::Spawned { agent } = &envelope.event {
                spawned
                    .entry(agent.id.clone())
                    .or_insert_with(|| agent.clone());
            }
        }
        Self {
            seq: AtomicU64::new(history.max_seq()),
            state: Mutex::new(State {
                history,
                spawned,
                deleted: HashSet::new(),
                muted: HashSet::new(),
            }),
            sink: spawn_delivery(sink),
            store,
        }
    }

    /// Publish `event` for `agent`, recorded in the log of `thread`.
    pub fn emit(&self, thread: &AgentId, agent: &AgentId, event: AgentEvent) {
        let (by, loop_owner) = (current_actor(), current_loop());
        self.publish(thread, agent.clone(), now_ms(), by, loop_owner, event);
    }

    /// Publish an envelope a runner sent, under the next local `seq` but
    /// keeping when it happened and who caused it. A runner's `deleted`
    /// forgets the thread here too.
    pub fn relay(&self, thread: &AgentId, envelope: Envelope) {
        let Envelope {
            agent_id,
            at,
            by,
            loop_owner,
            event,
            ..
        } = envelope;
        match event {
            AgentEvent::Deleted => {
                self.forget_thread(thread, at, by);
            }
            event => self.publish(thread, agent_id, at, by, loop_owner, event),
        }
    }

    fn publish(
        &self,
        thread: &AgentId,
        agent: AgentId,
        at: u64,
        by: Option<String>,
        loop_owner: Option<String>,
        event: AgentEvent,
    ) {
        let envelope = {
            let mut state = self.state.lock().expect("emit lock");
            if state.deleted.contains(thread) || state.muted.contains(thread) {
                return;
            }
            if let AgentEvent::Spawned { agent: info } = &event {
                state
                    .spawned
                    .entry(info.id.clone())
                    .or_insert_with(|| info.clone());
            }
            let envelope = Envelope {
                seq: self.seq.fetch_add(1, Ordering::SeqCst) + 1,
                agent_id: agent,
                at,
                by,
                loop_owner,
                event,
            };
            // Fails only once the delivery thread is gone (shutting down).
            let _ = self.sink.send(Delivery::Agent(envelope.clone()));
            state.history.push(envelope.clone());
            envelope
        };
        if let Some(store) = &self.store
            && let Err(e) = store.append_event(thread, &envelope)
        {
            tracing::error!("failed to persist event: {e:#}");
        }
    }

    /// Forget a deleted thread and its subagents, and tell the UI. Unlike
    /// `emit`, nothing is persisted: the thread's log is gone. Anything its
    /// agents emit from now on is dropped. Returns the agents it forgot.
    pub fn delete_thread(&self, thread: &AgentId) -> HashSet<AgentId> {
        self.forget_thread(thread, now_ms(), current_actor())
    }

    fn forget_thread(&self, thread: &AgentId, at: u64, by: Option<String>) -> HashSet<AgentId> {
        let mut state = self.state.lock().expect("emit lock");
        state.deleted.insert(thread.clone());
        let mut agents: HashSet<AgentId> = state
            .spawned
            .values()
            .filter(|info| &info.root_id == thread)
            .map(|info| info.id.clone())
            .collect();
        agents.insert(thread.clone());
        state.spawned.retain(|id, _| !agents.contains(id));
        state.history.remove_agents(&agents);
        let envelope = Envelope {
            seq: self.seq.fetch_add(1, Ordering::SeqCst) + 1,
            agent_id: thread.clone(),
            at,
            by,
            loop_owner: None,
            event: AgentEvent::Deleted,
        };
        let _ = self.sink.send(Delivery::Agent(envelope));
        agents
    }

    /// Drop what agents of `thread` say, unseen and unlogged, until
    /// [`Self::unmute`]: the loop of a remote turn, whose host records it.
    pub fn mute(&self, thread: &AgentId) {
        let mut state = self.state.lock().expect("emit lock");
        state.muted.insert(thread.clone());
    }

    pub fn unmute(&self, thread: &AgentId) {
        self.state.lock().expect("emit lock").muted.remove(thread);
    }

    /// Tell the UI something engine-wide. Never persisted.
    pub fn engine_event(&self, event: EngineEvent) {
        let _ = self.sink.send(Delivery::Engine(event));
    }

    pub fn snapshot(&self) -> Vec<Envelope> {
        self.read(<[Envelope]>::to_vec)
    }

    /// The history with the last `seq` handed out, taken under the emit lock so every event up to
    /// that `seq` is in it (or was dropped with a deleted thread). Merged deltas keep their first
    /// `seq`, so the UI needs this, not the events' own seqs, to drop live events it already has.
    pub fn snapshot_for_ui(&self) -> Snapshot {
        let state = self.state.lock().expect("emit lock");
        Snapshot {
            events: state.history.events().to_vec(),
            last_seq: self.seq.load(Ordering::SeqCst),
            // [WP5] Shared hosts' project items, kept by the hub.
            project_events: Vec::new(),
        }
    }

    /// Look through the history in place, without copying it. Keep `f` quick:
    /// every emit waits for it.
    pub fn read<R>(&self, f: impl FnOnce(&[Envelope]) -> R) -> R {
        f(self.state.lock().expect("emit lock").history.events())
    }

    /// The thread an agent that ever existed belongs to, from its `Spawned` event.
    pub fn root_of(&self, agent: &str) -> Option<AgentId> {
        self.info_of(agent).map(|info| info.root_id)
    }

    /// How an agent that ever existed was spawned, from its `Spawned` event.
    pub fn info_of(&self, agent: &str) -> Option<AgentInfo> {
        let state = self.state.lock().expect("emit lock");
        state.spawned.get(agent).cloned()
    }

    /// The threads of `project` that work on their own branch, by branch name.
    pub fn thread_branches(&self, project: &str) -> HashMap<String, AgentId> {
        let state = self.state.lock().expect("emit lock");
        state
            .spawned
            .values()
            .filter(|info| info.kind == AgentKind::Thread && info.project_id == project)
            .filter(|info| !state.deleted.contains(&info.id))
            .filter_map(|info| Some((info.branch.clone()?, info.id.clone())))
            .collect()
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

    /// Records seqs; blocks on the first event until released, or for a
    /// minute, so a sink that's waited on fails its test instead of hanging it.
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
                    .recv_timeout(Duration::from_secs(60));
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
        // All emitted while the sink still holds the first event.
        assert!(
            sink.seqs.lock().unwrap().is_empty(),
            "emitters waited on the sink"
        );
        assert_eq!(emitter.snapshot().len(), 400);

        release.send(()).unwrap();
        let seqs = wait_for_count(&sink, 400);
        assert_eq!(seqs, (1..=400).collect::<Vec<u64>>());
    }

    #[test]
    fn a_deleted_thread_says_nothing_more() {
        let dir = tempfile::tempdir().unwrap();
        let store = Arc::new(Store::open(dir.path().to_path_buf()).unwrap());
        let sink = Arc::new(GatedSink {
            seqs: Mutex::new(Vec::new()),
            gate: Mutex::new(mpsc::channel().1),
        });
        let emitter = Emitter::new(EventHistory::default(), store, sink);
        let (thread, other) = ("t".to_owned(), "u".to_owned());
        let mut info = crate::engine::agent::tests::thread_info("t");
        emitter.emit(
            &thread,
            &thread,
            AgentEvent::Spawned {
                agent: info.clone(),
            },
        );
        info.id = "a".into();
        emitter.emit(
            &thread,
            &"a".to_owned(),
            AgentEvent::Spawned { agent: info },
        );
        assert_eq!(emitter.root_of("a").as_deref(), Some("t"));

        let forgotten = emitter.delete_thread(&thread);
        assert_eq!(forgotten.len(), 2);
        emitter.emit(&thread, &"a".to_owned(), notice());
        emitter.emit(&other, &other, notice());
        let left: Vec<String> = emitter.snapshot().into_iter().map(|e| e.agent_id).collect();
        assert_eq!(left, vec![other]);
        assert_eq!(emitter.root_of("a"), None);
    }

    /// A merged delta keeps its first seq; the UI snapshot must still cover the later ones, or the
    /// UI applies the buffered live copy of "lo" again after a reload ("Hellolo").
    #[test]
    fn the_ui_snapshot_covers_deltas_merged_into_earlier_events() {
        let dir = tempfile::tempdir().unwrap();
        let store = Arc::new(Store::open(dir.path().to_path_buf()).unwrap());
        let sink = Arc::new(GatedSink {
            seqs: Mutex::new(Vec::new()),
            gate: Mutex::new(mpsc::channel().1),
        });
        let emitter = Emitter::new(EventHistory::default(), store, sink);
        let thread = "t".to_owned();
        for text in ["Hel", "lo"] {
            emitter.emit(
                &thread,
                &thread,
                AgentEvent::TextDelta { text: text.into() },
            );
        }

        let snapshot = emitter.snapshot_for_ui();
        assert_eq!(snapshot.events.len(), 1);
        assert_eq!(snapshot.events[0].seq, 1);
        assert_eq!(snapshot.last_seq, 2);
    }
}
