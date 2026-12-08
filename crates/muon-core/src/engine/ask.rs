//! The `ask_user` tool: multiple-choice questions for decisions only the user
//! can make. The agent waits (status "waiting") until they're answered or
//! skipped; the user can always write their own answer instead of an option.

use anyhow::{Result, bail};
use serde::Deserialize;
use serde_json::{Value, json};
use tokio_util::sync::CancellationToken;

use super::agent::Agent;
use super::multiplayer::{self, as_author};
use super::runner::{PendingCall, finish_call};
use super::{Engine, Inner};
use crate::protocol::{
    AgentEvent, AgentStatus, NotificationKind, Question, QuestionAnswer, QuestionOption,
    QuestionRequest, ToolCall,
};
use crate::tools::{self, ToolOutput};

pub(crate) const TOOL_NAME: &str = "ask_user";
const MAX_QUESTIONS: usize = 4;
const OPTIONS: std::ops::RangeInclusive<usize> = 2..=6;

pub(crate) fn definition() -> Value {
    tools::definition(
        TOOL_NAME,
        "Ask the user one to four multiple-choice questions and wait for the answers. Use it for \
         decisions only the user can make (a product choice, a trade-off, a missing requirement), \
         not for things you can find out yourself and not to confirm a plan you can simply carry \
         out. Give 2-6 short options per question, each with a one-line description of what it \
         implies. Put the option you recommend first and end its label with \"(recommended)\". \
         The user can always write their own answer instead.",
        json!({
            "type": "object",
            "properties": {
                "questions": {
                    "type": "array",
                    "items": {
                        "type": "object",
                        "properties": {
                            "question": {"type": "string", "description": "The full question, ending with a question mark"},
                            "header": {"type": "string", "description": "A 1-3 word label, e.g. \"Database\""},
                            "options": {
                                "type": "array",
                                "items": {
                                    "type": "object",
                                    "properties": {
                                        "label": {"type": "string"},
                                        "description": {"type": "string"}
                                    },
                                    "required": ["label"]
                                }
                            },
                            "multi_select": {"type": "boolean", "description": "Allow choosing several options"}
                        },
                        "required": ["question", "options"]
                    }
                }
            },
            "required": ["questions"]
        }),
    )
}

#[derive(Deserialize)]
struct AskInput {
    questions: Vec<QuestionInput>,
}

#[derive(Deserialize)]
struct QuestionInput {
    question: String,
    header: Option<String>,
    options: Vec<OptionInput>,
    #[serde(default)]
    multi_select: bool,
}

#[derive(Deserialize)]
struct OptionInput {
    label: String,
    description: Option<String>,
}

impl Engine {
    /// Answer an agent's questions, or skip them with `None`.
    pub fn answer_question(
        &self,
        request_id: &str,
        answers: Option<Vec<QuestionAnswer>>,
    ) -> Result<()> {
        let project = self.project_of_pending(request_id);
        if let Some(by) = project.and_then(|p| self.inner.author(&p)) {
            self.inner.answered(request_id, by);
        }
        if !self.inner.questions.resolve(request_id, answers) {
            self.inner.take_answer(request_id);
            bail!("These questions are no longer waiting for an answer");
        }
        Ok(())
    }
}

pub(crate) async fn run(
    inner: &Inner,
    agent: &Agent,
    call: &PendingCall,
    cancel: &CancellationToken,
) -> ToolOutput {
    let questions = match parse(call.input.clone()) {
        Ok(questions) => questions,
        Err(error) => return error,
    };
    let first = questions[0].question.clone();
    let tool_call = ToolCall {
        id: call.id.clone(),
        name: TOOL_NAME.into(),
        title: format!("Ask: {first}"),
        detail: None,
        child_agent_id: None,
        description: None,
    };
    agent.emit(&inner.emitter, AgentEvent::ToolStarted { call: tool_call });

    let (request_id, answer) = inner.questions.register();
    let people = inner.project_with_people(&agent.info.project_id);
    let to = people
        .as_ref()
        .map(|shared| multiplayer::addressees(&call.input, &shared.roster))
        .unwrap_or_default();
    let request = QuestionRequest {
        id: request_id.clone(),
        questions,
        to,
    };
    agent.emit(&inner.emitter, AgentEvent::QuestionAsked { request });
    let activity = format!("Asks: {first}");
    agent.set_status(&inner.emitter, AgentStatus::Waiting, Some(activity.clone()));
    inner.notify_hooks(agent, NotificationKind::Waiting, &activity);

    let answers = tokio::select! {
        answer = answer => answer.unwrap_or(None),
        _ = cancel.cancelled() => {
            inner.questions.forget(&request_id);
            None
        }
    };
    let by = inner.take_answer(&request_id);
    let answered = AgentEvent::QuestionAnswered {
        request_id,
        answers: answers.clone(),
    };
    as_author(by.as_ref(), || agent.emit(&inner.emitter, answered));

    let output = match (&answers, cancel.is_cancelled()) {
        (_, true) => ToolOutput::error("Cancelled."),
        (Some(answers), false) => {
            // In a project with people, the agent hears who answered.
            let mut text = format_answers(answers);
            if let (Some(shared), Some(by)) = (&people, &by) {
                text = format!("{}.\n{text}", multiplayer::answered_by(&shared.member(by)));
            }
            ToolOutput::ok(text, "answered")
        }
        (None, false) => ToolOutput::ok(
            "The user skipped these questions. Use your best judgment and say what you assumed.",
            "skipped",
        ),
    };
    finish_call(inner, agent, &call.id, &output);
    output
}

// The error is a ready-made tool result, returned rarely; its size doesn't matter.
#[allow(clippy::result_large_err)]
fn parse(input: Value) -> Result<Vec<Question>, ToolOutput> {
    let input: AskInput = tools::parse_input(input)?;
    if input.questions.is_empty() || input.questions.len() > MAX_QUESTIONS {
        return Err(ToolOutput::error(format!(
            "Ask between 1 and {MAX_QUESTIONS} questions."
        )));
    }
    if let Some(q) = input
        .questions
        .iter()
        .find(|q| !OPTIONS.contains(&q.options.len()))
    {
        let message = format!(
            "\"{}\" needs {} to {} options.",
            q.question,
            OPTIONS.start(),
            OPTIONS.end()
        );
        return Err(ToolOutput::error(message));
    }
    Ok(input
        .questions
        .into_iter()
        .map(|q| Question {
            question: q.question,
            header: q.header,
            options: q
                .options
                .into_iter()
                .map(|o| QuestionOption {
                    label: o.label,
                    description: o.description,
                })
                .collect(),
            multi_select: q.multi_select,
        })
        .collect())
}

fn format_answers(answers: &[QuestionAnswer]) -> String {
    let lines: Vec<String> = answers
        .iter()
        .map(|a| {
            let mut chosen = a.selected.join(", ");
            if let Some(other) = a.other.as_deref().map(str::trim).filter(|o| !o.is_empty()) {
                if !chosen.is_empty() {
                    chosen.push_str("; ");
                }
                chosen.push_str(&format!("in their own words: \"{other}\""));
            }
            if chosen.is_empty() {
                chosen = "(no answer)".into();
            }
            format!("{}\n→ {chosen}", a.question)
        })
        .collect();
    format!("The user answered:\n\n{}", lines.join("\n\n"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_question_and_option_counts() {
        let question = |n: usize| json!({"question": "Q?", "options": (0..n).map(|i| json!({"label": i.to_string()})).collect::<Vec<_>>()});
        assert!(parse(json!({"questions": [question(2)]})).is_ok());
        assert!(parse(json!({"questions": [question(1)]})).is_err());
        assert!(parse(json!({"questions": []})).is_err());
        assert!(parse(json!({"questions": [question(2), question(2), question(2), question(2), question(2)]})).is_err());
    }

    #[test]
    fn formats_choices_and_free_text() {
        let answers = [
            QuestionAnswer {
                question: "Database?".into(),
                selected: vec!["Postgres".into()],
                other: None,
            },
            QuestionAnswer {
                question: "Auth?".into(),
                selected: vec![],
                other: Some("Magic links".into()),
            },
        ];
        let text = format_answers(&answers);
        assert!(text.contains("Database?\n→ Postgres"));
        assert!(text.contains("Auth?\n→ in their own words: \"Magic links\""));
    }
}
