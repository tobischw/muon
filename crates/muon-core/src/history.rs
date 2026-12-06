//! An ordered event history in which consecutive streaming deltas of the same
//! agent are merged, so memory and replay cost grow with structure, not tokens.

use std::collections::HashMap;

use crate::protocol::{AgentEvent, AgentId, Envelope};

#[derive(Default)]
pub struct EventHistory {
    events: Vec<Envelope>,
    last_by_agent: HashMap<AgentId, usize>,
    max_seq: u64,
}

impl EventHistory {
    pub fn push(&mut self, envelope: Envelope) {
        self.max_seq = self.max_seq.max(envelope.seq);
        if let Some(&i) = self.last_by_agent.get(&envelope.agent_id) {
            match (&mut self.events[i].event, &envelope.event) {
                (AgentEvent::TextDelta { text }, AgentEvent::TextDelta { text: more })
                | (AgentEvent::ThinkingDelta { text }, AgentEvent::ThinkingDelta { text: more }) => {
                    text.push_str(more);
                    return;
                }
                _ => {}
            }
        }
        self.last_by_agent
            .insert(envelope.agent_id.clone(), self.events.len());
        self.events.push(envelope);
    }

    /// Drop every event of `agents` (e.g. a deleted thread and its subagents).
    pub fn remove_agents(&mut self, agents: &std::collections::HashSet<AgentId>) {
        let kept: Vec<Envelope> = std::mem::take(&mut self.events)
            .into_iter()
            .filter(|e| !agents.contains(&e.agent_id))
            .collect();
        self.last_by_agent.clear();
        for (i, envelope) in kept.iter().enumerate() {
            self.last_by_agent.insert(envelope.agent_id.clone(), i);
        }
        self.events = kept;
    }

    pub fn events(&self) -> &[Envelope] {
        &self.events
    }

    /// The highest `seq` ever pushed. A merged delta keeps the seq of the
    /// first delta it absorbed, so this can exceed every stored envelope's seq.
    pub fn max_seq(&self) -> u64 {
        self.max_seq
    }
}

impl FromIterator<Envelope> for EventHistory {
    fn from_iter<I: IntoIterator<Item = Envelope>>(iter: I) -> Self {
        let mut history = Self::default();
        for envelope in iter {
            history.push(envelope);
        }
        history
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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

    #[test]
    fn merges_deltas_per_agent_only() {
        let text = |t: &str| AgentEvent::TextDelta { text: t.into() };
        let history: EventHistory = [
            envelope(1, "a", text("Hel")),
            envelope(2, "b", text("sub")),
            envelope(3, "a", text("lo")),
            envelope(
                4,
                "a",
                AgentEvent::Notice {
                    message: "x".into(),
                },
            ),
            envelope(5, "a", text("!")),
        ]
        .into_iter()
        .collect();
        let events = history.events();
        assert_eq!(events.len(), 4);
        assert!(matches!(&events[0].event, AgentEvent::TextDelta { text } if text == "Hello"));
        assert!(matches!(&events[3].event, AgentEvent::TextDelta { text } if text == "!"));
        assert_eq!(history.max_seq(), 5);
    }

    #[test]
    fn max_seq_counts_deltas_merged_into_earlier_envelopes() {
        let text = |t: &str| AgentEvent::TextDelta { text: t.into() };
        let history: EventHistory = [envelope(1, "a", text("Hel")), envelope(2, "a", text("lo"))]
            .into_iter()
            .collect();
        assert_eq!(history.events().len(), 1);
        assert_eq!(history.events()[0].seq, 1);
        assert_eq!(
            history.max_seq(),
            2,
            "seq 2 was used and must not be reused"
        );
    }
}
