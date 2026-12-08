//! `report_problem`: in a run the user isn't watching step by step (a
//! scheduled or recurring thread, or a subagent), the agent says what's
//! wrong with its task or its environment: a missing file, a credential
//! that doesn't work, a tool that fails silently. It's recorded as an
//! event, so the report stays with the thread as a record of what went
//! wrong, and the user sees it: a line in the transcript, a mark on the
//! thread and its schedule, a notification. Nothing stops; the agent goes
//! on or ends its turn as it judges.
//!
//! It's core rather than an extension because it's the agent's own state:
//! the report is an agent event (replayed with the thread, marked in the
//! sidebar), and hooks hear it as a notification.

use serde::Deserialize;
use serde_json::{Value, json};

use super::Inner;
use super::agent::Agent;
use super::runner::PendingCall;
use crate::protocol::{AgentEvent, AgentKind, NotificationKind, ProblemKind, ProblemReport};
use crate::tools::{self, ToolOutput, truncate_middle};

pub(crate) const TOOL_NAME: &str = "report_problem";

/// Events stay small: a summary is one short line, and details are trimmed.
const MAX_SUMMARY_CHARS: usize = 200;
const MAX_DETAILS_CHARS: usize = 4_000;

/// What the run's note says about the tool, for runs that have it.
pub(crate) const UNATTENDED_NOTE: &str = "No one watches this run as it works. If something \
     about the task or the environment stops you or looks wrong (a missing file, a credential that \
     doesn't work, a tool that fails without saying so), report it with `report_problem`, then \
     carry on where you can.";

/// Whether `agent` is offered the tool: subagents, and threads that are
/// scheduled or recurring runs. It never changes during a thread, so the
/// tool list stays the same from request to request.
pub(crate) async fn offered(agent: &Agent) -> bool {
    if agent.own_tools_only {
        return false;
    }
    match agent.info.kind {
        AgentKind::Subagent => true,
        AgentKind::Thread | AgentKind::Fork => agent.conversation.lock().await.schedule.is_some(),
        AgentKind::Context => false,
    }
}

pub(crate) fn definition() -> Value {
    tools::definition(
        TOOL_NAME,
        "Tell the user about a problem with your task or your environment that they need to \
         know about: a file or dependency that's missing, a credential that doesn't work, a \
         service that's down, a tool that fails or returns wrong results without saying so, or \
         instructions that are unclear or contradict each other. The user may not be watching \
         this run, so this is how they hear about it. It doesn't end your turn: carry on with \
         what you can, or stop if you can't go further. Report each problem once, and not ones \
         you worked around.",
        json!({
            "type": "object",
            "properties": {
                "summary": {"type": "string", "description": "One line saying what's wrong, e.g. \"The staging API key is rejected\""},
                "details": {"type": "string", "description": "What you tried and what you saw: the command, file or tool and its error"},
                "kind": {"type": "string", "enum": ["task", "environment", "tool"], "description": "task: the task is unclear, contradictory or can't be done as asked. environment: something it needs is missing or broken. tool: a tool failed or misbehaved."}
            },
            "required": ["summary"]
        }),
    )
}

#[derive(Deserialize)]
struct ReportInput {
    summary: String,
    details: Option<String>,
    kind: Option<ProblemKind>,
}

pub(crate) fn run(inner: &Inner, agent: &Agent, call: &PendingCall) -> ToolOutput {
    let input: ReportInput = match tools::parse_input(call.input.clone()) {
        Ok(input) => input,
        Err(error) => return error,
    };
    let Some(report) = report(input) else {
        return ToolOutput::error("Give a one-line summary of the problem.");
    };
    let message = format!("{} reported a problem: {}", agent.title(), report.summary);
    agent.emit(&inner.emitter, AgentEvent::ProblemReported { report });
    inner.notify_hooks(agent, NotificationKind::Problem, &message);
    ToolOutput::ok("Reported. The user will see it.", "reported")
}

/// The report as it's recorded: the summary's first line, and the details
/// if there are any, both trimmed.
fn report(input: ReportInput) -> Option<ProblemReport> {
    let summary = input.summary.lines().find(|l| !l.trim().is_empty())?.trim();
    let details = input
        .details
        .map(|d| d.trim().to_owned())
        .filter(|d| !d.is_empty());
    Some(ProblemReport {
        summary: clip(summary, MAX_SUMMARY_CHARS),
        details: details.map(|d| truncate_middle(&d, MAX_DETAILS_CHARS)),
        kind: input.kind,
    })
}

fn clip(text: &str, max_chars: usize) -> String {
    match text.char_indices().nth(max_chars) {
        Some((end, _)) => format!("{}…", &text[..end]),
        None => text.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn input(summary: &str, details: Option<&str>) -> ReportInput {
        ReportInput {
            summary: summary.into(),
            details: details.map(Into::into),
            kind: None,
        }
    }

    #[test]
    fn a_report_is_one_short_line_and_trimmed_details() {
        let trimmed = report(input("\n  Key rejected  \nmore", Some("  401  "))).unwrap();
        assert_eq!(trimmed.summary, "Key rejected");
        assert_eq!(trimmed.details.as_deref(), Some("401"));

        let long = report_of(&"x".repeat(300));
        assert_eq!(long.summary.chars().count(), MAX_SUMMARY_CHARS + 1);
        assert!(long.summary.ends_with('…'));
        assert_eq!(report(input("x", Some("  "))).unwrap().details, None);
    }

    #[test]
    fn a_report_needs_a_summary() {
        assert!(report(input(" \n ", Some("details"))).is_none());
    }

    fn report_of(summary: &str) -> ProblemReport {
        report(input(summary, None)).unwrap()
    }
}
