//! Restoring context for a turn that was cut off when Muon closed.
//!
//! History is saved after every tool round, so usually only the last partial
//! round is lost. If even the turn's first message never reached disk, the
//! event log still has it; we hand the model a summary of it instead.

use std::collections::HashMap;

use super::agent::Conversation;
use crate::protocol::{AgentEvent, AgentId, Envelope, StreamedKind};

const RESUMED_NOTE: &str = "[Muon] The app closed during your previous turn. It was restored from the last \
     saved point; check the current state of the files before continuing.";
const MAX_TAIL_CHARS: usize = 1500;

/// If `thread`'s last turn never finished, tell the model what happened in it
/// and close the turn so turn numbers keep counting up.
pub(crate) fn recover_interrupted_turn(
    events: &[Envelope],
    thread: &AgentId,
    conversation: &mut Conversation,
) {
    let own: Vec<&Envelope> = events.iter().filter(|e| &e.agent_id == thread).collect();
    let Some(start) = own
        .iter()
        .rposition(|e| matches!(e.event, AgentEvent::UserMessage { .. }))
    else {
        return;
    };
    let AgentEvent::UserMessage { turn, text, .. } = &own[start].event else {
        return;
    };
    let turn = *turn as usize;
    if turn <= conversation.turn_ends.len() {
        return;
    }

    let note = if contains_user_text(conversation, text) {
        RESUMED_NOTE.to_owned()
    } else {
        lost_turn_note(text, &own[start + 1..])
    };
    conversation.push_user_text(&note);
    while conversation.turn_ends.len() < turn {
        conversation.turn_ends.push(conversation.messages.len());
    }
}

fn contains_user_text(conversation: &Conversation, text: &str) -> bool {
    conversation
        .messages
        .iter()
        .filter(|m| m["role"] == "user")
        .any(|m| {
            m["content"]
                .as_array()
                .is_some_and(|blocks| blocks.iter().any(|b| b["text"].as_str() == Some(text)))
        })
}

fn lost_turn_note(request: &str, events: &[&Envelope]) -> String {
    let mut steps: Vec<(String, String)> = Vec::new();
    let mut step_index: HashMap<&str, usize> = HashMap::new();
    let mut said = String::new();
    for envelope in events {
        match &envelope.event {
            AgentEvent::ToolStarted { call } => {
                step_index.insert(&call.id, steps.len());
                steps.push((call.title.clone(), "did not finish".into()));
            }
            AgentEvent::ToolFinished { result } => {
                if let Some(&i) = step_index.get(result.call_id.as_str()) {
                    steps[i].1 = result.summary.clone();
                }
            }
            AgentEvent::TextDelta { text } => said.push_str(text),
            AgentEvent::StepRestarted { discarded, .. } => {
                let text = discarded.iter().filter(|p| p.kind == StreamedKind::Text);
                drop_tail(&mut said, text.map(|p| p.length as usize).sum());
            }
            _ => {}
        }
    }

    let mut note = format!(
        "[Muon] The app closed while you were working on this request, before your progress was saved:\n\n\
         <request>\n{request}\n</request>"
    );
    if !steps.is_empty() {
        note.push_str("\n\nSteps you had taken (from the activity log):");
        for (title, summary) in &steps {
            note.push_str(&format!("\n- {title} ({summary})"));
        }
    }
    let said = said.trim();
    if !said.is_empty() {
        let skip = said.chars().count().saturating_sub(MAX_TAIL_CHARS);
        let tail: String = said.chars().skip(skip).collect();
        note.push_str(&format!("\n\nThe end of what you had written:\n{tail}"));
    }
    note.push_str("\n\nFiles may have changed since. Check the current state before continuing.");
    note
}

/// Cut `units` UTF-16 code units (how restarts count) off the end of `text`.
fn drop_tail(text: &mut String, units: usize) {
    let mut dropped = 0;
    let mut cut = text.len();
    for (i, c) in text.char_indices().rev() {
        if dropped >= units {
            break;
        }
        dropped += c.len_utf16();
        cut = i;
    }
    text.truncate(cut);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::{ToolCall, ToolResult};
    use serde_json::json;

    fn env(seq: u64, agent: &str, event: AgentEvent) -> Envelope {
        Envelope {
            seq,
            agent_id: agent.into(),
            at: 0,
            by: None,
            event,
        }
    }

    fn lost_turn_log() -> Vec<Envelope> {
        let call = ToolCall {
            id: "c1".into(),
            name: "bash".into(),
            title: "Run npm init".into(),
            detail: None,
            child_agent_id: None,
        };
        let result = ToolResult {
            call_id: "c1".into(),
            ok: true,
            summary: "exit 0".into(),
            output: String::new(),
            patch: None,
            images: vec![],
            links: vec![],
        };
        vec![
            env(
                1,
                "t",
                AgentEvent::UserMessage {
                    turn: 1,
                    text: "Build a storefront".into(),
                    attachments: vec![],
                },
            ),
            env(2, "t", AgentEvent::ToolStarted { call }),
            env(3, "t", AgentEvent::ToolFinished { result }),
            env(
                4,
                "t",
                AgentEvent::TextDelta {
                    text: "Scaffolded the app.".into(),
                },
            ),
        ]
    }

    #[test]
    fn rebuilds_a_turn_that_never_reached_disk() {
        let mut conversation = Conversation::default();
        recover_interrupted_turn(&lost_turn_log(), &"t".to_string(), &mut conversation);

        let note = conversation.messages[0]["content"][0]["text"]
            .as_str()
            .unwrap();
        assert!(note.contains("<request>\nBuild a storefront\n</request>"));
        assert!(note.contains("- Run npm init (exit 0)"));
        assert!(note.contains("Scaffolded the app."));
        assert_eq!(conversation.turn_ends, vec![1]);
        assert_eq!(conversation.next_turn(), 2);
    }

    #[test]
    fn leaves_out_text_from_a_reply_that_was_restarted() {
        use crate::protocol::StreamedPart;
        let mut log = lost_turn_log();
        let text = |text: &str| AgentEvent::TextDelta { text: text.into() };
        log.push(env(5, "t", text(" Now the 🙂 cart")));
        let discarded = vec![StreamedPart {
            kind: StreamedKind::Text,
            length: " Now the 🙂 cart".encode_utf16().count() as u32,
        }];
        let reason = "The stream broke".into();
        log.push(env(6, "t", AgentEvent::StepRestarted { reason, discarded }));
        log.push(env(7, "t", text(" Added the cart.")));
        let mut conversation = Conversation::default();
        recover_interrupted_turn(&log, &"t".to_string(), &mut conversation);

        let note = conversation.messages[0]["content"][0]["text"]
            .as_str()
            .unwrap();
        assert!(
            note.contains("Scaffolded the app. Added the cart."),
            "{note}"
        );
        assert!(!note.contains("Now the"));
    }

    #[test]
    fn notes_a_resumed_turn_and_ignores_finished_ones() {
        let mut conversation = Conversation::default();
        conversation.push_user_text("Build a storefront");
        conversation
            .messages
            .push(json!({"role": "assistant", "content": [{"type": "text", "text": "ok"}]}));
        recover_interrupted_turn(&lost_turn_log(), &"t".to_string(), &mut conversation);
        assert_eq!(conversation.messages[2]["content"][0]["text"], RESUMED_NOTE);

        let before = conversation.messages.len();
        recover_interrupted_turn(&lost_turn_log(), &"t".to_string(), &mut conversation);
        assert_eq!(
            conversation.messages.len(),
            before,
            "a finished turn is left alone"
        );
    }

    #[test]
    fn resumes_a_thread_saved_mid_round_with_a_valid_history() {
        use crate::engine::agent::tests::thread_info;
        use crate::store::ThreadRecord;

        // Saved after the model asked for a tool, before its result.
        let record = ThreadRecord {
            info: thread_info("t"),
            base_sha: None,
            messages: vec![
                json!({"role": "user", "content": [{"type": "text", "text": "Build a storefront"}]}),
                json!({"role": "assistant", "content": [{"type": "tool_use", "id": "c1", "name": "bash", "input": {}}]}),
            ],
            turn_ends: vec![],
            checkpoints: Default::default(),
            archived: false,
            pinned: false,
            title_locked: false,
            folder_id: None,
            folder_locked: false,
            schedule: None,
        };
        let (_, mut conversation) = Conversation::restore(record);
        recover_interrupted_turn(&lost_turn_log(), &"t".to_string(), &mut conversation);

        let last = conversation.messages.last().unwrap();
        assert_eq!(conversation.messages.len(), 3);
        assert_eq!(last["role"], "user");
        assert_eq!(last["content"][0]["type"], "tool_result");
        assert_eq!(last["content"][0]["tool_use_id"], "c1");
        assert_eq!(last["content"][0]["is_error"], true);
        assert_eq!(last["content"][1]["text"], RESUMED_NOTE);
    }
}
