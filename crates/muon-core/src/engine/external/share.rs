//! What an external agent is sent: the thread's visible conversation as plain
//! text, without tool output, thinking or anything that looks like a secret
//! (docs/external-agents.md §3).

use std::collections::HashMap;
use std::sync::LazyLock;

use regex::Regex;

use crate::protocol::{AgentEvent, Envelope, ExternalReplyStatus, Participant};

/// The most characters of conversation sent at once; the oldest lines go first.
const MAX_CHARS: usize = 60_000;

/// The message that triggered a reply, which is sent on its own and so is
/// left out of the context.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Trigger {
    /// `MentionSent` with this message id.
    Mention(String),
    /// The thread agent's `UserMessage` of this turn.
    Turn(u32),
    /// An agent's `ask_external_agent` call: the `ExternalReplyStarted` with this message id.
    Asked(String),
}

/// The thread's conversation for `participant`, from the events of `thread`.
/// `since` keeps only what came after that seq (its last reply). `None` when
/// there's nothing to share.
pub fn context(
    events: &[Envelope],
    thread: &str,
    title: &str,
    participants: &[Participant],
    trigger: &Trigger,
    since: Option<u64>,
) -> Option<String> {
    let names: HashMap<&str, &str> = participants
        .iter()
        .map(|p| (p.id.as_str(), p.name.as_str()))
        .collect();
    let mut lines: Vec<String> = Vec::new();
    // Where each running tool's line is, to add its summary when it ends.
    let mut tools: HashMap<&str, usize> = HashMap::new();
    let mut agent_text: Option<usize> = None;
    for envelope in events.iter().filter(|e| e.agent_id == thread) {
        if since.is_some_and(|since| envelope.seq <= since) {
            continue;
        }
        let continues_text = matches!(envelope.event, AgentEvent::TextDelta { .. });
        if !continues_text {
            agent_text = None;
        }
        match &envelope.event {
            // Attachments alone aren't shared, so neither is a message of only attachments.
            AgentEvent::UserMessage { text, .. } if text.trim().is_empty() => {}
            AgentEvent::UserMessage { turn, text, .. } if *trigger != Trigger::Turn(*turn) => {
                lines.push(format!("[User] {}", text.trim()));
            }
            AgentEvent::MentionSent {
                message_id,
                text,
                to,
                ..
            } if *trigger != Trigger::Mention(message_id.clone()) => {
                let to: Vec<&str> = to
                    .iter()
                    .map(|id| *names.get(id.as_str()).unwrap_or(&"someone"))
                    .collect();
                lines.push(format!("[User, to {}] {}", to.join(", "), text.trim()));
            }
            AgentEvent::TextDelta { text } => match agent_text {
                Some(i) => lines[i].push_str(text),
                None => {
                    agent_text = Some(lines.len());
                    lines.push(format!("[Agent] {text}"));
                }
            },
            AgentEvent::ExternalReplyStarted {
                message_id,
                participant_id,
                question: Some(question),
                ..
            } if *trigger != Trigger::Asked(message_id.clone()) => {
                let name = names.get(participant_id.as_str()).unwrap_or(&"someone");
                lines.push(format!("[Agent, to {name}] {}", question.text.trim()));
            }
            // Its question and the reply are lines of their own (above).
            AgentEvent::ToolStarted { call } if call.name == super::tool::TOOL_NAME => {}
            AgentEvent::ToolStarted { call } => {
                tools.insert(&call.id, lines.len());
                lines.push(format!("[Agent · tool] {}", call.title));
            }
            AgentEvent::ToolFinished { result } if !result.summary.is_empty() => {
                if let Some(&i) = tools.get(result.call_id.as_str()) {
                    lines[i].push_str(&format!(" — {}", result.summary));
                }
            }
            AgentEvent::ExternalMessage {
                participant_id,
                text,
                status: ExternalReplyStatus::Done | ExternalReplyStatus::InputRequired,
                ..
            } => {
                let name = names
                    .get(participant_id.as_str())
                    .unwrap_or(&"External agent");
                lines.push(format!("[{name}] {}", text.trim()));
            }
            _ => {}
        }
    }
    if lines.is_empty() {
        return None;
    }
    let body = redact(&lines.join("\n\n"));
    let (body, cut) = keep_latest(&body, MAX_CHARS);
    let mut out = format!(
        "The conversation so far in the Muon thread \"{title}\". [User] is the person who \
         shared it with you; [Agent] is the coding agent working in the thread."
    );
    if since.is_some() {
        out.push_str(" Only what happened since your last reply is included.");
    }
    if cut {
        out.push_str(" Earlier messages were left out for length.");
    }
    out.push_str("\n\n");
    out.push_str(body);
    Some(out)
}

/// The last `max` bytes (at a line start when possible), and whether anything was cut.
fn keep_latest(text: &str, max: usize) -> (&str, bool) {
    if text.len() <= max {
        return (text, false);
    }
    let mut start = text.len() - max;
    while !text.is_char_boundary(start) {
        start += 1;
    }
    let tail = &text[start..];
    let tail = tail.find('\n').map_or(tail, |i| &tail[i + 1..]);
    (tail, true)
}

/// Secrets that commonly end up in a conversation, replaced by `[redacted]`.
static SECRETS: LazyLock<Vec<Regex>> = LazyLock::new(|| {
    [
        r"-----BEGIN [A-Z ]*PRIVATE KEY-----[\s\S]*?-----END [A-Z ]*PRIVATE KEY-----",
        r"\bsk-[A-Za-z0-9_-]{16,}",
        r"\bgh[pousr]_[A-Za-z0-9]{20,}",
        r"\bgithub_pat_[A-Za-z0-9_]{20,}",
        r"\bxox[abposr]-[A-Za-z0-9-]{10,}",
        r"\b(?:AKIA|ASIA)[A-Z0-9]{16}\b",
        r"\bAIza[0-9A-Za-z_-]{30,}",
        r"(?i)\bbearer\s+[A-Za-z0-9._~+/-]{16,}=*",
    ]
    .iter()
    .map(|p| Regex::new(p).expect("a valid pattern"))
    .collect()
});

/// `password=…`, `api_key: …` and the like keep their name, lose their value.
static ASSIGNED: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r#"(?i)\b([A-Z0-9_]*(?:password|passwd|secret|token|api[_-]?key)[A-Z0-9_]*)(\s*[:=]\s*)["']?[^\s"',;]{6,}["']?"#,
    )
    .expect("a valid pattern")
});

/// Whether `text` holds a private key or a token in a known format. Used on
/// files, where `token: string` and the like are code, not secrets.
pub fn has_secret(text: &str) -> bool {
    SECRETS.iter().any(|pattern| pattern.is_match(text))
}

pub fn redact(text: &str) -> String {
    let mut out = ASSIGNED.replace_all(text, "$1$2[redacted]").into_owned();
    for pattern in SECRETS.iter() {
        out = pattern.replace_all(&out, "[redacted]").into_owned();
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::{ParticipantKind, ToolCall, ToolResult};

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

    fn river() -> Participant {
        Participant {
            id: "x/river".into(),
            kind: ParticipantKind::External,
            name: "River".into(),
            icon: None,
            color: None,
            source: "river.example.com".into(),
            extension_id: Some("x".into()),
        }
    }

    fn thread_events() -> Vec<Envelope> {
        vec![
            env(
                1,
                "t",
                AgentEvent::UserMessage {
                    turn: 1,
                    text: "Fix the cart test".into(),
                    attachments: vec![],
                    mentions: Vec::new(),
                    skills: Vec::new(),
                },
            ),
            env(2, "t", AgentEvent::ThinkingDelta { text: "hmm".into() }),
            env(
                3,
                "t",
                AgentEvent::TextDelta {
                    text: "Looking ".into(),
                },
            ),
            env(
                4,
                "t",
                AgentEvent::TextDelta {
                    text: "now.".into(),
                },
            ),
            env(
                5,
                "t",
                AgentEvent::ToolStarted {
                    call: ToolCall {
                        id: "c1".into(),
                        name: "bash".into(),
                        title: "Run pnpm test".into(),
                        detail: None,
                        child_agent_id: None,
                        description: None,
                    },
                },
            ),
            env(
                6,
                "a_sub",
                AgentEvent::TextDelta {
                    text: "subagent detail".into(),
                },
            ),
            env(
                7,
                "t",
                AgentEvent::ToolFinished {
                    result: ToolResult {
                        call_id: "c1".into(),
                        ok: true,
                        summary: "3 passed".into(),
                        output: "SECRET OUTPUT".into(),
                        patch: None,
                        images: vec![],
                        links: vec![],
                    },
                },
            ),
            env(
                8,
                "t",
                AgentEvent::ExternalMessage {
                    message_id: "x1".into(),
                    participant_id: "x/river".into(),
                    text: "Use a fake clock.".into(),
                    status: ExternalReplyStatus::Done,
                    error: None,
                    context_id: None,
                    task_id: None,
                    files: vec![],
                    initiated_by: None,
                },
            ),
            env(
                9,
                "t",
                AgentEvent::MentionSent {
                    message_id: "m2".into(),
                    text: "@River more?".into(),
                    to: vec!["x/river".into()],
                    attachments: vec![],
                },
            ),
        ]
    }

    #[test]
    fn shares_what_the_user_saw_and_nothing_else() {
        let text = context(
            &thread_events(),
            "t",
            "Cart",
            &[river()],
            &Trigger::Mention("m2".into()),
            None,
        )
        .unwrap();
        assert!(text.starts_with("The conversation so far in the Muon thread \"Cart\""));
        assert!(text.contains("[User] Fix the cart test\n\n[Agent] Looking now.\n\n[Agent · tool] Run pnpm test — 3 passed\n\n[River] Use a fake clock."));
        assert!(
            !text.contains("hmm") && !text.contains("SECRET OUTPUT") && !text.contains("subagent")
        );
        assert!(
            !text.contains("more?"),
            "the triggering message is sent separately"
        );
    }

    #[test]
    fn since_last_mention_starts_after_the_last_reply() {
        let text = context(
            &thread_events(),
            "t",
            "Cart",
            &[river()],
            &Trigger::Turn(5),
            Some(8),
        )
        .unwrap();
        assert!(text.contains("since your last reply"));
        assert!(text.ends_with("[User, to River] @River more?"));
        assert!(
            context(
                &thread_events(),
                "t",
                "Cart",
                &[river()],
                &Trigger::Mention("m2".into()),
                Some(9)
            )
            .is_none()
        );
    }

    #[test]
    fn redacts_secrets() {
        let text = "key sk-ant-api03-abcdefghijklmnopqrstuv and ANTHROPIC_API_KEY=sk-live-123456 \
                    Authorization: Bearer abcdefghijklmnopqrstuvwxyz ghp_abcdefghijklmnopqrstuvwxyz0123 \
                    AKIAABCDEFGHIJKLMNOP password: \"hunter22\" plain words stay";
        let out = redact(text);
        for secret in [
            "abcdefghijklmnopqrstuv",
            "sk-live-123456",
            "ghp_",
            "AKIAABCD",
            "hunter22",
        ] {
            assert!(!out.contains(secret), "{secret} leaked: {out}");
        }
        assert!(out.contains("ANTHROPIC_API_KEY=[redacted]") && out.ends_with("plain words stay"));
    }

    #[test]
    fn keeps_the_latest_lines_when_too_long() {
        let text = "old line\nnewer line\nnewest";
        assert_eq!(keep_latest(text, 15), ("newest", true));
        assert_eq!(keep_latest(text, 100), (text, false));
    }
}
