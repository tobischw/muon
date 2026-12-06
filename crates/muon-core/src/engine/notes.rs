//! Notes waiting for an agent's next step, e.g. that the user talked to one
//! of its subagents. Each note is recorded as a `NoteLeft` event and reading
//! them as `NotesRead`, so notes not yet read come back after a restart.

use std::collections::{HashMap, HashSet};
use std::sync::Mutex;

use super::agent::Agent;
use super::emitter::Emitter;
use crate::history::EventHistory;
use crate::protocol::{AgentEvent, AgentId};

#[derive(Default)]
pub(crate) struct Notes(Mutex<HashMap<AgentId, Vec<String>>>);

impl Notes {
    /// The notes left and not yet read when Muon last closed.
    pub fn from_history(history: &EventHistory) -> Self {
        let mut waiting: HashMap<AgentId, Vec<String>> = HashMap::new();
        for envelope in history.events() {
            match &envelope.event {
                AgentEvent::NoteLeft { note } => waiting
                    .entry(envelope.agent_id.clone())
                    .or_default()
                    .push(note.clone()),
                AgentEvent::NotesRead => {
                    waiting.remove(&envelope.agent_id);
                }
                _ => {}
            }
        }
        Self(Mutex::new(waiting))
    }

    /// Leave `note` for `agent`, to read at its next step.
    pub fn leave(&self, emitter: &Emitter, agent: &AgentId, note: String) {
        // Recorded under the lock, so the log's order matches what was read.
        let mut waiting = self.0.lock().expect("notes lock");
        record(emitter, agent, AgentEvent::NoteLeft { note: note.clone() });
        waiting.entry(agent.clone()).or_default().push(note);
    }

    /// Leave `note`, dropping unread notes that start with `prefix` (out of
    /// date).
    pub fn replace(&self, emitter: &Emitter, agent: &AgentId, prefix: &str, note: String) {
        let mut waiting = self.0.lock().expect("notes lock");
        let pending = waiting.entry(agent.clone()).or_default();
        drop_unread(emitter, agent, pending, prefix);
        record(emitter, agent, AgentEvent::NoteLeft { note: note.clone() });
        pending.push(note);
    }

    /// Take back the unread notes that start with `prefix`; whether there were any.
    pub fn withdraw(&self, emitter: &Emitter, agent: &AgentId, prefix: &str) -> bool {
        let mut waiting = self.0.lock().expect("notes lock");
        let pending = waiting.entry(agent.clone()).or_default();
        drop_unread(emitter, agent, pending, prefix)
    }

    /// Every note waiting for `agent`, oldest first; they count as read.
    pub fn take(&self, emitter: &Emitter, agent: &Agent) -> Vec<String> {
        let mut waiting = self.0.lock().expect("notes lock");
        let notes = waiting.remove(&agent.info.id).unwrap_or_default();
        if !notes.is_empty() {
            agent.emit(emitter, AgentEvent::NotesRead);
        }
        notes
    }

    #[cfg(test)]
    pub fn waiting(&self) -> HashMap<AgentId, Vec<String>> {
        self.0.lock().expect("notes lock").clone()
    }

    /// Forget the notes of deleted agents.
    pub fn forget(&self, agents: &HashSet<AgentId>) {
        self.0
            .lock()
            .expect("notes lock")
            .retain(|agent, _| !agents.contains(agent));
    }
}

/// Drop the notes in `pending` that start with `prefix`; whether there were
/// any. The log can't take notes back, so the ones kept are recorded again
/// after marking all of them read.
fn drop_unread(
    emitter: &Emitter,
    agent: &AgentId,
    pending: &mut Vec<String>,
    prefix: &str,
) -> bool {
    if !pending.iter().any(|n| n.starts_with(prefix)) {
        return false;
    }
    pending.retain(|n| !n.starts_with(prefix));
    record(emitter, agent, AgentEvent::NotesRead);
    for kept in pending.iter() {
        record(emitter, agent, AgentEvent::NoteLeft { note: kept.clone() });
    }
    true
}

/// Record `event` for `agent` in its thread's log.
fn record(emitter: &Emitter, agent: &AgentId, event: AgentEvent) {
    let thread = emitter.root_of(agent).unwrap_or_else(|| agent.clone());
    emitter.emit(&thread, agent, event);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::Envelope;

    fn envelope(seq: u64, agent: &str, event: AgentEvent) -> Envelope {
        Envelope {
            seq,
            agent_id: agent.into(),
            at: 0,
            by: None,
            loop_owner: None,
            event,
        }
    }

    fn note(text: &str) -> AgentEvent {
        AgentEvent::NoteLeft { note: text.into() }
    }

    #[test]
    fn only_unread_notes_come_back() {
        let history: EventHistory = [
            envelope(1, "a", note("old")),
            envelope(2, "a", AgentEvent::NotesRead),
            envelope(3, "a", note("new")),
            envelope(4, "b", note("for b")),
        ]
        .into_iter()
        .collect();
        let notes = Notes::from_history(&history);
        let waiting = notes.0.lock().unwrap();
        assert_eq!(waiting["a"], vec!["new".to_owned()]);
        assert_eq!(waiting["b"], vec!["for b".to_owned()]);
    }
}
