//! A model step's streamed output on its way to the UI, kept track of so a
//! reply that breaks off and is requested again can be taken back.

use super::Inner;
use super::agent::Agent;
use super::turns::{StreamDelta, TurnHost};
use crate::protocol::{AgentEvent, AgentStatus, StreamedKind, StreamedPart};

pub(super) struct StepStream<'a> {
    inner: &'a Inner,
    agent: &'a Agent,
    /// Where the live text goes: the turn's host shows it to whoever watches.
    host: &'a dyn TurnHost,
    /// What this try streamed so far, in order, runs of one kind merged.
    parts: Vec<StreamedPart>,
    /// The status says it's retrying; the next output says otherwise.
    retrying: bool,
}

impl<'a> StepStream<'a> {
    pub fn new(inner: &'a Inner, agent: &'a Agent, host: &'a dyn TurnHost) -> Self {
        Self {
            inner,
            agent,
            host,
            parts: Vec::new(),
            retrying: false,
        }
    }

    pub fn text(&mut self, kind: StreamedKind, text: String) {
        self.resume();
        let length = text.encode_utf16().count() as u32;
        match self.parts.last_mut() {
            Some(last) if last.kind == kind => last.length += length,
            _ => self.parts.push(StreamedPart { kind, length }),
        }
        self.host.stream(StreamDelta { kind, text });
    }

    /// The model began writing a tool call.
    pub fn tool_input(&mut self, name: &str) {
        self.retrying = false;
        let activity = format!("Preparing {}", name.replace('_', " "));
        self.set_activity(activity);
    }

    pub fn retrying(&mut self, message: String, retry_at: u64, offline: bool) {
        self.retrying = true;
        let activity = if offline {
            "Waiting for network…"
        } else {
            "Retrying"
        };
        self.set_activity(activity.into());
        let event = AgentEvent::Retrying {
            message,
            retry_at,
            offline,
        };
        self.agent.emit(&self.inner.emitter, event);
    }

    /// The reply broke off: the UI drops what this try streamed.
    pub fn restarted(&mut self, reason: String) {
        let discarded = std::mem::take(&mut self.parts);
        let event = AgentEvent::StepRestarted { reason, discarded };
        self.agent.emit(&self.inner.emitter, event);
    }

    /// Output arrived after a retry: back to thinking.
    fn resume(&mut self) {
        if std::mem::take(&mut self.retrying) {
            self.set_activity("Thinking".into());
        }
    }

    fn set_activity(&self, activity: String) {
        let status = AgentStatus::Thinking;
        self.agent
            .set_status(&self.inner.emitter, status, Some(activity));
    }
}
