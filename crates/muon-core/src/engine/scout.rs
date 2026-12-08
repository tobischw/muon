//! The `scout` tool: skim with a cheap model, read with a smart one.
//!
//! An agent asks where something is ("where is tab pinning saved, and what
//! reads it?"). A subagent on the provider's fast tier, never above the
//! asker's model, searches with read-only tools and reports a short answer
//! plus ranked line ranges. The asker then reads only those ranges itself.
//! Scouts are subagents in the tree like any other, titled "Scout: …", so
//! the user can follow them. Offered only with efficient reads and smart
//! models on, when the provider has a fast tier (docs/model-routing.md).

use std::sync::{Arc, LazyLock};

use regex::Regex;
use serde::Deserialize;
use serde_json::{Value, json};
use tokio_util::sync::CancellationToken;

use super::Inner;
use super::agent::{Agent, Conversation};
use super::delegate::{self, RunEnd};
use super::runner::{PendingCall, finish_call};
use crate::preferences::{Prefs, keys};
use crate::prompt::{self, PromptInputs, Role};
use crate::protocol::{AgentEvent, AgentOptions, ToolCall};
use crate::provider::Tier;
use crate::tools::{self, ToolOutput, ToolSet};

pub(crate) const TOOL_NAME: &str = "scout";

/// The longest topic shown in a scout's title.
const MAX_TOPIC_CHARS: usize = 40;

/// What a scout of `parent` runs with: the fast tier (of the chosen model
/// profile, else its provider), under its model. `None` when there's no
/// fast model to give, or `parent` is on the fast tier itself: a scout
/// skims for a bigger model.
fn fast_options(inner: &Inner, parent: &Agent) -> Option<AgentOptions> {
    let parent = parent.options();
    if inner.providers().model_tier(&parent.model)? == Tier::Fast {
        return None;
    }
    match inner.router().route(&parent, Tier::Fast)? {
        (Tier::Fast, options) => Some(options),
        _ => None,
    }
}

/// Whether `agent` gets the `scout` tool.
pub(crate) fn offered(inner: &Inner, agent: &Agent, prefs: &Prefs) -> bool {
    prefs.bool(keys::EFFICIENT_READS)
        && prefs.bool(keys::SMART_MODELS)
        && delegate::can_delegate(inner, agent)
        && fast_options(inner, agent).is_some()
}

pub(crate) fn definition() -> Value {
    tools::definition(
        TOOL_NAME,
        "Send a fast, cheap scout to find where something is in the code. It searches with \
         read-only tools and returns a short answer plus the most relevant line ranges, ranked \
         (`path:start-end — why it matters`). It's worth it when finding the answer in code you \
         don't know would take several searches (\"where is tab pinning saved, and what reads \
         it?\"); then read only the ranges you need. Several scouts in one reply run in \
         parallel. When you already know the file, or one grep will do, search yourself.",
        json!({
            "type": "object",
            "properties": {
                "question": {"type": "string", "description": "What to find, as a specific question"},
                "topic": {"type": "string", "description": "2-4 words shown to the user, as \"Scout: <topic>\""},
                "paths": {"type": "array", "items": {"type": "string"}, "description": "Folders or files to start from, if you know them"}
            },
            "required": ["question"]
        }),
    )
}

#[derive(Deserialize)]
struct ScoutInput {
    question: String,
    topic: Option<String>,
    #[serde(default)]
    paths: Vec<String>,
}

pub(crate) async fn run(
    inner: &Arc<Inner>,
    parent: &Arc<Agent>,
    call: &PendingCall,
    cancel: &CancellationToken,
) -> ToolOutput {
    let input: ScoutInput = match tools::parse_input(call.input.clone()) {
        Ok(input) => input,
        Err(error) => return error,
    };
    let options = offered(inner, parent, &inner.prefs())
        .then(|| fast_options(inner, parent))
        .flatten();
    let Some(options) = options else {
        return ToolOutput::error(
            "Scouts aren't available here. Grep for names, then read outlines and just the \
             ranges you need.",
        );
    };
    let topic = input
        .topic
        .as_deref()
        .map(str::trim)
        .filter(|t| !t.is_empty())
        .map_or_else(|| topic_of(&input.question), str::to_owned);
    let title = format!("Scout: {topic}");
    let child = spawn(inner, parent, &title, options, cancel.child_token());

    let tool_call = ToolCall {
        id: call.id.clone(),
        name: TOOL_NAME.into(),
        title: title.clone(),
        detail: Some(input.question.clone()),
        child_agent_id: Some(child.info.id.clone()),
        description: None,
    };
    parent.emit(&inner.emitter, AgentEvent::ToolStarted { call: tool_call });
    parent.tool_started(&inner.emitter, &call.id, &format!("Waiting on {title}"));

    let output = match delegate::run_subagent(inner, &child, &brief(&input), |_| {}).await {
        RunEnd::Done(report) => {
            let ranges = ranges_in(&report);
            let summary = match ranges {
                0 => "done".to_owned(),
                1 => "1 range".to_owned(),
                n => format!("{n} ranges"),
            };
            ToolOutput::ok(
                format!(
                    "{title} reported:\n\n{report}\n\nRead only the ranges you need: `read_file` \
                     with `offset` and `limit`, or `symbol`."
                ),
                summary,
            )
        }
        RunEnd::Stopped => ToolOutput::error(format!("{title} was stopped before it reported.")),
        RunEnd::Failed(error) => ToolOutput::error(format!(
            "{title} failed: {error}. Search with grep and outlines yourself."
        )),
    };
    finish_call(inner, parent, &call.id, &output);
    output
}

/// Create and announce a scout working for `parent`: read-only tools, the
/// scout brief as its system prompt, nothing else.
fn spawn(
    inner: &Inner,
    parent: &Agent,
    title: &str,
    options: AgentOptions,
    cancel: CancellationToken,
) -> Arc<Agent> {
    let info = inner.subagent_info(parent, title, options);
    let project_context = inner
        .prefs()
        .bool(keys::PROJECT_CONTEXT)
        .then(|| inner.store.project_context(&parent.info.project_id))
        .flatten()
        .map(|c| c.text);
    let system_prompt = prompt::system_prompt(&PromptInputs {
        role: Role::Scout,
        cwd: &parent.cwd(),
        branch: parent.info.branch.as_deref(),
        skills: &[],
        custom_instructions: "",
        project_context: project_context.as_deref(),
        memory: None,
        other_threads: &[],
        auto_commit: false,
        visual: false,
        writing_style: "",
        extension_instructions: &[],
        efficient_reads: true,
    });
    let agent = Arc::new(
        Agent::new(
            info.clone(),
            system_prompt,
            ToolSet::read_only(),
            Conversation::default(),
            cancel,
            None,
        )
        .with_own_tools_only(),
    );
    inner.register(agent.clone());
    agent.emit(&inner.emitter, AgentEvent::Spawned { agent: info });
    agent
}

/// The scout's instruction: the question, and where to start if known.
fn brief(input: &ScoutInput) -> String {
    let mut brief = input.question.trim().to_owned();
    if !input.paths.is_empty() {
        brief.push_str(&format!("\n\nStart from: {}", input.paths.join(", ")));
    }
    brief
}

/// A short title from the question: its first words, without the question mark.
fn topic_of(question: &str) -> String {
    let mut topic = String::new();
    for word in question.split_whitespace() {
        if topic.len() + word.len() + 1 > MAX_TOPIC_CHARS && !topic.is_empty() {
            break;
        }
        if !topic.is_empty() {
            topic.push(' ');
        }
        topic.push_str(word);
    }
    topic
        .trim_end_matches(|c: char| c.is_ascii_punctuation())
        .to_owned()
}

/// How many `- path:start-end` lines a report lists.
fn ranges_in(report: &str) -> usize {
    static RANGE: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?m)^\s*[-*]\s+`?[^\s:`]+:\d+(?:-\d+)?").expect("valid pattern")
    });
    RANGE.find_iter(report).count()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn topics_come_from_the_question() {
        assert_eq!(
            topic_of("Where is tab pinning persisted, and what reads it?"),
            "Where is tab pinning persisted, and what"
        );
        assert_eq!(topic_of("Who calls parse?"), "Who calls parse");
    }

    #[test]
    fn counts_the_ranges_in_a_report() {
        let report = "Answer: In the store.\nRanges:\n- src/store.ts:10-40 — saves\n- `src/a.rs:7` — reads\nnot - a:1-2";
        assert_eq!(ranges_in(report), 2);
    }
}
