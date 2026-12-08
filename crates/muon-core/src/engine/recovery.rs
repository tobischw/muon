//! Restoring context for a turn that was cut off when Muon closed.
//!
//! History is saved after every tool round, so usually only the last partial
//! round is lost. If even the turn's first message never reached disk, the
//! event log still has it; we hand the model a summary of it instead.
//!
//! The user hears about it once, as a `TurnInterrupted` notice, and can
//! resume from there (`Engine::resume_turn`).

use std::collections::{HashMap, HashSet};

use super::agent::Conversation;
use super::emitter::Emitter;
use crate::protocol::{AgentEvent, AgentId, AgentStatus, Envelope, StreamedKind};

const RESUMED_NOTE: &str = "[Muon] The app closed during your previous turn. It was restored from the last \
     saved point; check the current state of the files before continuing.";
/// What "Resume" tells a thread whose history doesn't end in a recovery
/// note, i.e. the model had already answered.
pub(super) const CONTINUE_NOTE: &str = "[Muon] The user asked you to continue where you left off.";
const MAX_TAIL_CHARS: usize = 1500;

/// Mark the agents that were running when Muon last closed as interrupted,
/// and say so once in the transcript: on each thread whose turn was cut off,
/// and on a subagent the user was chatting with while its thread was idle.
/// A running thread's notice covers its subagents. `quit`: Muon quit
/// normally, rather than crashing or being killed.
pub(super) fn announce_interrupted(
    emitter: &Emitter,
    interrupted: &[(AgentId, AgentId)],
    quit: bool,
) {
    let (activity, message) = if quit {
        ("Muon quit", "Interrupted when Muon quit")
    } else {
        (
            "Muon closed unexpectedly",
            "Interrupted when Muon closed unexpectedly",
        )
    };
    for (thread, agent) in interrupted {
        let status = AgentStatus::Interrupted;
        let activity = Some(activity.to_owned());
        emitter.emit(thread, agent, AgentEvent::Status { status, activity });
    }
    for (thread, agent) in notified(interrupted) {
        let message = message.to_owned();
        emitter.emit(thread, agent, AgentEvent::TurnInterrupted { message });
    }
}

/// Which of the interrupted (thread, agent) pairs get a notice: threads, and
/// subagents whose thread wasn't running (a direct chat).
fn notified(interrupted: &[(AgentId, AgentId)]) -> Vec<&(AgentId, AgentId)> {
    let running_threads: HashSet<&AgentId> = interrupted
        .iter()
        .filter(|(thread, agent)| thread == agent)
        .map(|(thread, _)| thread)
        .collect();
    interrupted
        .iter()
        .filter(|(thread, agent)| agent == thread || !running_threads.contains(thread))
        .collect()
}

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

    let turn_events = &own[start + 1..];
    let note = if contains_user_text(conversation, text) {
        resumed_note(conversation, turn_events)
    } else {
        lost_turn_note(text, turn_events)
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

/// The saved part of the turn is in the history; the steps begun after the
/// last save (e.g. subagents still running) are only in the activity log.
fn resumed_note(conversation: &Conversation, events: &[&Envelope]) -> String {
    let saved = saved_tool_calls(conversation);
    let mut note = RESUMED_NOTE.to_owned();
    let lost = steps_taken(events, |id| !saved.contains(id));
    if !lost.is_empty() {
        note.push_str("\n\nSteps you had begun after that point (from the activity log):");
        push_steps(&mut note, &lost);
    }
    note
}

fn saved_tool_calls(conversation: &Conversation) -> HashSet<&str> {
    conversation
        .messages
        .iter()
        .filter(|m| m["role"] == "assistant")
        .filter_map(|m| m["content"].as_array())
        .flatten()
        .filter(|b| b["type"] == "tool_use")
        .filter_map(|b| b["id"].as_str())
        .collect()
}

/// The tool calls in `events` that `keep` accepts, as (title, how it ended).
fn steps_taken(events: &[&Envelope], keep: impl Fn(&str) -> bool) -> Vec<(String, String)> {
    let mut steps: Vec<(String, String)> = Vec::new();
    let mut step_index: HashMap<&str, usize> = HashMap::new();
    for envelope in events {
        match &envelope.event {
            AgentEvent::ToolStarted { call } if keep(&call.id) => {
                step_index.insert(&call.id, steps.len());
                steps.push((call.title.clone(), "did not finish".into()));
            }
            AgentEvent::ToolFinished { result } => {
                if let Some(&i) = step_index.get(result.call_id.as_str()) {
                    steps[i].1 = result.summary.clone();
                }
            }
            _ => {}
        }
    }
    steps
}

fn push_steps(note: &mut String, steps: &[(String, String)]) {
    for (title, summary) in steps {
        note.push_str(&format!("\n- {title} ({summary})"));
    }
}

fn lost_turn_note(request: &str, events: &[&Envelope]) -> String {
    let steps = steps_taken(events, |_| true);
    let mut said = String::new();
    for envelope in events {
        match &envelope.event {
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
        push_steps(&mut note, &steps);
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
            loop_owner: None,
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
            description: None,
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
                    mentions: Vec::new(),
                    skills: Vec::new(),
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
    fn a_running_thread_speaks_for_its_subagents() {
        let pair = |thread: &str, agent: &str| (thread.to_owned(), agent.to_owned());
        let interrupted = [
            pair("t1", "s1"),
            pair("t1", "t1"),
            // The user was chatting with s2 while its thread sat idle.
            pair("t2", "s2"),
        ];
        let notified: Vec<_> = notified(&interrupted).into_iter().cloned().collect();
        assert_eq!(notified, [pair("t1", "t1"), pair("t2", "s2")]);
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
        // The step never reached the saved history, so the note names it.
        let note = conversation.messages[2]["content"][0]["text"]
            .as_str()
            .unwrap();
        assert!(note.starts_with(RESUMED_NOTE), "{note}");
        assert!(
            note.ends_with("after that point (from the activity log):\n- Run npm init (exit 0)")
        );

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
            reminders: Vec::new(),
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
