//! Talking to a subagent directly, once it has stopped or finished.
//!
//! Its parent didn't see that conversation, so it gets a note at its next step
//! with what the user said and what the subagent answered. Messages to a
//! subagent that is still running are refused: its parent is waiting on it.

use std::sync::Arc;

use anyhow::{Result, anyhow};

use super::Inner;
use super::delegate::{RunEnd, run_subagent};
use crate::protocol::AgentEvent;

impl Inner {
    pub(super) fn chat_with_subagent(self: &Arc<Self>, id: &str, text: &str) -> Result<()> {
        let root = self
            .emitter
            .root_of(id)
            .ok_or_else(|| anyhow!("No agent {id}"))?;
        let record = self
            .store
            .subagent(&root, id)
            .ok_or_else(|| anyhow!("No saved conversation for {id}"))?;
        // Stopping or deleting the thread stops this chat too.
        let cancel = self.agent(&root)?.side_token();
        let parent = record.info.parent_id.clone();
        let child = self.revive_subagent(record, cancel);
        if let Some(parent) = &parent {
            let message = format!(
                "You messaged {} directly. This agent will hear about it at its next step.",
                child.info.title
            );
            self.emitter
                .emit(&root, parent, AgentEvent::Notice { message });
        }

        let (inner, text) = (Arc::clone(self), text.to_owned());
        tokio::spawn(async move {
            run_subagent(&inner, &child, &text, |end| {
                // Left before the reply is announced, so the parent can't miss it.
                if let Some(parent) = &parent {
                    let note = parent_note(&child.info.id, &child.info.title, &text, end);
                    inner.leave_note(parent, note);
                }
            })
            .await;
        });
        Ok(())
    }
}

fn parent_note(id: &str, title: &str, text: &str, end: &RunEnd) -> String {
    let what_happened = match end {
        RunEnd::Done(report) => format!("Its reply:\n\n{report}"),
        RunEnd::Stopped => "It was stopped before replying.".to_owned(),
        RunEnd::Failed(error) => format!("It failed: {error}"),
    };
    format!(
        "[Muon] The user talked directly with your subagent {id} ({title}). They said:\n\n\"{text}\"\n\n\
         {what_happened}\n\nTake this into account; its earlier report to you may be out of date."
    )
}
