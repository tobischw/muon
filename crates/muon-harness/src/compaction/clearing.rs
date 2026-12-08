//! Clearing stale tool outputs instead of summarizing everything: old
//! file reads, long command and search output from many steps back are the
//! bulk of most contexts, and the agent can run them again.
//!
//! Claude clears them on the server (context editing), from the policy in
//! [`server_policy`]. For other models Muon picks a batch with [`choose`]
//! and records it in the history, and translators send a stub in place of
//! each output. Both keep the latest outputs and those of a few tools whose
//! results can't be had again, and clear only in big batches, because each
//! clearing rewrites the cached prompt.

use std::collections::{HashMap, HashSet};

use serde_json::Value;

use super::{history, policy};
use crate::provider::ClearToolOutputs;

/// The latest outputs, which always stay.
const KEEP_RECENT: usize = 6;
/// Smaller outputs aren't worth a stub.
const MIN_OUTPUT_TOKENS: u64 = 500;
/// A batch must free at least this much (Muon's own clearing).
const AT_LEAST_TOKENS: u64 = 8_000;
/// The server clears more at a time: each clearing rewrites its cache.
const SERVER_AT_LEAST_TOKENS: u64 = 20_000;
/// The user's answers, subagent and scout reports and the task list can't
/// be had again by rerunning a tool, and a skill's instructions are still
/// being followed: clearing them would drop them mid-task without a word.
const KEEP_TOOLS: [&str; 5] = ["ask_user", "task", "tasks", "skill", "scout"];

/// Claude's server-side clearing: from the soft threshold on.
pub(crate) fn server_policy(threshold: u64) -> ClearToolOutputs {
    ClearToolOutputs {
        at_tokens: policy::soft(threshold),
        keep_recent: KEEP_RECENT as u32,
        at_least_tokens: SERVER_AT_LEAST_TOKENS,
        keep_tools: KEEP_TOOLS.to_vec(),
    }
}

/// Outputs to clear, and about how many tokens that frees.
#[derive(Debug, PartialEq)]
pub(crate) struct Batch {
    pub ids: Vec<String>,
    pub tokens: u64,
}

struct Output<'a> {
    id: &'a str,
    tokens: u64,
}

/// What to clear in `messages` (the part the model sees): outputs worth a
/// stub, of tools that can run again, not cleared yet, that are older than
/// the latest few, or a read that the same read later repeated. `None`
/// when that frees too little. Depends only on the history, so the same
/// history always gives the same batch.
pub(crate) fn choose(messages: &[Value], cleared: &HashSet<&str>) -> Option<Batch> {
    let blocks: Vec<&Value> = messages
        .iter()
        .filter_map(|m| m["content"].as_array())
        .flatten()
        .collect();
    let calls: HashMap<&str, (&str, &Value)> = blocks
        .iter()
        .filter(|b| b["type"] == "tool_use")
        .filter_map(|b| Some((b["id"].as_str()?, (b["name"].as_str()?, &b["input"]))))
        .collect();
    let outputs: Vec<Output> = blocks
        .iter()
        .filter(|b| b["type"] == "tool_result")
        .filter_map(|b| {
            Some(Output {
                id: b["tool_use_id"].as_str()?,
                tokens: history::block_tokens(b),
            })
        })
        .collect();
    let recent_from = outputs.len().saturating_sub(KEEP_RECENT);
    let repeated = repeated_reads(&blocks, &outputs);

    let chosen: Vec<&Output> = outputs
        .iter()
        .enumerate()
        .filter(|(index, output)| *index < recent_from || repeated.contains(output.id))
        .map(|(_, output)| output)
        .filter(|output| output.tokens >= MIN_OUTPUT_TOKENS && !cleared.contains(output.id))
        .filter(|output| {
            calls
                .get(output.id)
                .is_some_and(|(name, _)| !KEEP_TOOLS.contains(name))
        })
        .collect();
    let tokens: u64 = chosen.iter().map(|o| o.tokens).sum();
    (tokens >= AT_LEAST_TOKENS).then(|| Batch {
        ids: chosen.iter().map(|o| o.id.to_owned()).collect(),
        tokens,
    })
}

/// `read_file` calls the agent later made again with the same input and
/// got a full output for: the later output supersedes theirs. A short later
/// output (efficient reads' "unchanged") points back at the earlier one, so
/// it supersedes nothing.
fn repeated_reads<'a>(blocks: &[&'a Value], outputs: &[Output]) -> HashSet<&'a str> {
    let full: HashSet<&str> = outputs
        .iter()
        .filter(|o| o.tokens >= MIN_OUTPUT_TOKENS)
        .map(|o| o.id)
        .collect();
    let reads: Vec<(&str, &Value)> = blocks
        .iter()
        .filter(|b| b["type"] == "tool_use" && b["name"] == "read_file")
        .filter_map(|b| Some((b["id"].as_str()?, &b["input"])))
        .collect();
    reads
        .iter()
        .enumerate()
        .filter(|(index, (_, input))| {
            reads[index + 1..]
                .iter()
                .any(|(id, later)| later == input && full.contains(id))
        })
        .map(|(_, (id, _))| *id)
        .collect()
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn round(id: &str, name: &str, input: Value, output_chars: usize) -> [Value; 2] {
        [
            json!({ "role": "assistant", "content": [
                { "type": "tool_use", "id": id, "name": name, "input": input },
            ]}),
            json!({ "role": "user", "content": [
                { "type": "tool_result", "tool_use_id": id, "content": "x".repeat(output_chars) },
            ]}),
        ]
    }

    /// Two big old outputs (a bash run and an answer from the user), then
    /// `recent` small rounds.
    fn history(recent: usize) -> Vec<Value> {
        let mut messages = vec![json!({ "role": "user", "content": "Fix the build" })];
        messages.extend(round(
            "b1",
            "bash",
            json!({ "command": "cargo build" }),
            40_000,
        ));
        messages.extend(round("q1", "ask_user", json!({}), 40_000));
        for i in 0..recent {
            messages.extend(round(
                &format!("s{i}"),
                "grep",
                json!({ "pattern": "x" }),
                10,
            ));
        }
        messages
    }

    #[test]
    fn clears_big_old_outputs_but_not_the_latest_or_the_users_answers() {
        let batch = choose(&history(KEEP_RECENT), &HashSet::new()).unwrap();
        assert_eq!(batch.ids, ["b1"]);
        assert!(batch.tokens >= 10_000);
        // Still among the latest outputs: kept.
        assert_eq!(choose(&history(KEEP_RECENT - 2), &HashSet::new()), None);
        // Already cleared: nothing left worth a batch.
        assert_eq!(choose(&history(KEEP_RECENT), &HashSet::from(["b1"])), None);
    }

    #[test]
    fn a_repeated_read_supersedes_the_earlier_one_even_when_recent() {
        let read = json!({ "path": "src/app.ts" });
        let mut messages = vec![json!({ "role": "user", "content": "Go" })];
        messages.extend(round("r1", "read_file", read.clone(), 40_000));
        messages.extend(round("r2", "read_file", read, 40_000));
        let batch = choose(&messages, &HashSet::new()).unwrap();
        assert_eq!(batch.ids, ["r1"]);

        // "Unchanged" from efficient reads refers back to the first read: keep it.
        let read = json!({ "path": "src/app.ts" });
        let mut messages = vec![json!({ "role": "user", "content": "Go" })];
        messages.extend(round("r1", "read_file", read.clone(), 40_000));
        messages.extend(round("r2", "read_file", read, 40));
        assert_eq!(choose(&messages, &HashSet::new()), None);
    }

    #[test]
    fn skill_instructions_and_scout_reports_stay() {
        for kept in ["skill", "scout"] {
            let mut messages = vec![json!({ "role": "user", "content": "Go" })];
            messages.extend(round("k1", kept, json!({ "name": "web-ui" }), 40_000));
            messages.extend(round("b1", "bash", json!({ "command": "ls" }), 40_000));
            for i in 0..KEEP_RECENT {
                messages.extend(round(&format!("s{i}"), "grep", json!({}), 10));
            }
            let batch = choose(&messages, &HashSet::new()).unwrap();
            assert_eq!(batch.ids, ["b1"], "{kept}");
        }
        assert!(server_policy(150_000).keep_tools.contains(&"skill"));
    }

    #[test]
    fn small_batches_wait() {
        let mut messages = vec![json!({ "role": "user", "content": "Go" })];
        messages.extend(round("b1", "bash", json!({ "command": "ls" }), 4_000));
        for i in 0..KEEP_RECENT {
            messages.extend(round(&format!("s{i}"), "grep", json!({}), 10));
        }
        assert_eq!(choose(&messages, &HashSet::new()), None);
    }

    #[test]
    fn the_same_history_gives_the_same_batch() {
        let messages = history(KEEP_RECENT + 3);
        assert_eq!(
            choose(&messages, &HashSet::new()),
            choose(&messages, &HashSet::new())
        );
    }
}
