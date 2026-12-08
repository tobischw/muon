//! The pure half of client-side compaction: how big the history is, which
//! recent messages stay verbatim, what the summarizer reads, and the
//! messages a compaction appends.

use serde_json::{Value, json};

use crate::provider::cleared_ids;
use crate::tools::truncate_middle;

/// A cheap token estimate: about four characters per token.
const CHARS_PER_TOKEN: u64 = 4;
/// Base64 media says little about its token count; images cost about this.
const IMAGE_TOKENS: u64 = 1_600;
/// Base64 characters of a PDF per token (pages are text plus a page image).
const PDF_CHARS_PER_TOKEN: u64 = 40;
/// Per-message overhead (role, separators).
const MESSAGE_TOKENS: u64 = 4;
/// What a cleared output's stub costs.
const CLEARED_STUB_TOKENS: u64 = 30;
/// What the summarizer sees of one tool call's input and one tool result.
const TOOL_INPUT_CHARS: usize = 1_000;
const TOOL_OUTPUT_CHARS: usize = 3_000;
/// The longest user message quoted in a trimming notice.
const QUOTED_USER_CHARS: usize = 300;
/// How many earlier user messages a trimming notice quotes.
const QUOTED_USER_MESSAGES: usize = 20;
/// The user's latest messages kept verbatim after a summary: about 4K tokens.
const RECENT_USER_CHARS: usize = 16_000;
/// How the notes Muon adds to user messages start.
const NOTE_TAGS: [&str; 3] = ["[Muon]", "[Web search]", "[Scheduled thread]"];
/// Less room than this left for another message isn't worth quoting it.
const MIN_QUOTED_CHARS: usize = 200;

/// The prompt size to compact at: the `context.compactAtTokens` setting,
/// lowered to 80% of the model's context window when that's smaller, so
/// the summary call and the reply still fit.
pub(crate) fn threshold(compact_at: u64, context_window: Option<u64>) -> u64 {
    match context_window {
        Some(window) => compact_at.min(window * 4 / 5),
        None => compact_at,
    }
}

pub(crate) fn text_tokens(text: &str) -> u64 {
    (text.len() as u64).div_ceil(CHARS_PER_TOKEN)
}

pub(crate) fn json_tokens(value: &Value) -> u64 {
    text_tokens(&value.to_string())
}

/// About what `messages` cost as the model sees them: outputs cleared in
/// them count as their stub.
pub(crate) fn messages_tokens(messages: &[Value]) -> u64 {
    let cleared = cleared_ids(messages);
    messages
        .iter()
        .map(|message| {
            MESSAGE_TOKENS
                + match &message["content"] {
                    Value::String(text) => text_tokens(text),
                    Value::Array(blocks) => blocks
                        .iter()
                        .map(|block| match block["tool_use_id"].as_str() {
                            Some(id) if cleared.contains(id) => CLEARED_STUB_TOKENS,
                            _ => block_tokens(block),
                        })
                        .sum(),
                    _ => 0,
                }
        })
        .sum()
}

fn message_tokens(message: &Value) -> u64 {
    messages_tokens(std::slice::from_ref(message))
}

pub(crate) fn block_tokens(block: &Value) -> u64 {
    let source = &block["source"];
    match block["type"].as_str().unwrap_or_default() {
        "image" if source["type"] == "base64" => IMAGE_TOKENS,
        "document" if source["type"] == "base64" => {
            let chars = source["data"].as_str().map_or(0, str::len) as u64;
            (chars / PDF_CHARS_PER_TOKEN).max(IMAGE_TOKENS)
        }
        "tool_result" => match &block["content"] {
            Value::String(text) => text_tokens(text),
            Value::Array(parts) => parts.iter().map(block_tokens).sum(),
            _ => 0,
        },
        _ => json_tokens(block),
    }
}

/// Whether the history can be cut just before `message`: a user message
/// that answers no tool calls, or an assistant message (whose calls the
/// next message answers).
fn starts_clean_run(message: &Value) -> bool {
    if message["role"] == "assistant" {
        return true;
    }
    !content_blocks(message)
        .iter()
        .any(|b| b["type"] == "tool_result")
}

fn only_summary(message: &Value) -> bool {
    let blocks = content_blocks(message);
    !blocks.is_empty() && blocks.iter().all(|b| b["type"] == "compaction")
}

/// The first message to keep verbatim, of a history whose model view starts
/// at `start` and that ends with the next request's user message: the
/// earliest message that starts a clean run whose run to the end fits
/// `budget`, else the latest one (a tool round is never split). At least
/// one message besides an earlier summary is left to summarize; `None` when
/// there is nothing to summarize.
pub(crate) fn keep_from(messages: &[Value], start: usize, budget: u64) -> Option<usize> {
    let first = start + 1 + usize::from(messages.get(start).is_some_and(only_summary));
    let mut size = 0;
    let mut latest = None;
    let mut earliest_fitting = None;
    for index in (first..messages.len()).rev() {
        size += message_tokens(&messages[index]);
        if !starts_clean_run(&messages[index]) {
            continue;
        }
        latest.get_or_insert(index);
        if size > budget {
            break;
        }
        earliest_fitting = Some(index);
    }
    earliest_fitting.or(latest)
}

/// The messages a compaction appends: an assistant message with the marker,
/// then copies of the kept messages (the first one joins the marker's
/// message when it is the assistant's, as after a server-side compaction),
/// so roles keep alternating.
pub fn compacted(marker: Value, kept: &[Value]) -> Vec<Value> {
    let mut blocks = vec![marker];
    let rest = match kept.split_first() {
        Some((first, rest)) if first["role"] == "assistant" => {
            blocks.extend(content_blocks(first));
            rest
        }
        _ => kept,
    };
    let mut out = vec![json!({ "role": "assistant", "content": blocks })];
    out.extend_from_slice(rest);
    out
}

/// The part to summarize as plain text, at most `max_chars` long. Tool
/// calls and results are shortened, images and documents become references,
/// and thinking and provider state are left out.
pub(crate) fn transcript(messages: &[Value], max_chars: usize) -> String {
    let mut out = String::new();
    for message in messages {
        let role = if message["role"] == "assistant" {
            "Assistant"
        } else {
            "User"
        };
        let parts: Vec<String> = content_blocks(message)
            .iter()
            .filter_map(describe_block)
            .collect();
        if parts.is_empty() {
            continue;
        }
        out.push_str(&format!("[{role}]\n{}\n\n", parts.join("\n")));
    }
    truncate_middle(out.trim_end(), max_chars)
}

fn describe_block(block: &Value) -> Option<String> {
    let str_of = |key: &str| block[key].as_str().unwrap_or_default();
    match str_of("type") {
        "text" => Some(str_of("text").to_owned()).filter(|t| !t.trim().is_empty()),
        "compaction" => Some(format!(
            "Summary of the conversation before this:\n{}",
            str_of("content")
        )),
        "image" => Some(match block["source"]["url"].as_str() {
            Some(url) => format!("[image: {url}]"),
            None => "[image]".to_owned(),
        }),
        "document" => {
            let title = block["title"].as_str().unwrap_or("untitled");
            Some(match block["source"]["type"].as_str() {
                Some("text") => {
                    let text = block["source"]["data"].as_str().unwrap_or_default();
                    format!(
                        "[document \"{title}\"]\n{}",
                        truncate_middle(text, TOOL_OUTPUT_CHARS)
                    )
                }
                _ => format!("[document \"{title}\"]"),
            })
        }
        "tool_use" => Some(format!(
            "Called {} {}",
            str_of("name"),
            truncate_middle(&block["input"].to_string(), TOOL_INPUT_CHARS)
        )),
        "tool_result" => {
            let output = match &block["content"] {
                Value::String(text) => text.clone(),
                Value::Array(parts) => parts
                    .iter()
                    .filter_map(describe_block)
                    .collect::<Vec<_>>()
                    .join("\n"),
                _ => String::new(),
            };
            let label = if block["is_error"] == true {
                "Tool error"
            } else {
                "Tool result"
            };
            Some(format!(
                "{label}: {}",
                truncate_middle(&output, TOOL_OUTPUT_CHARS)
            ))
        }
        // Thinking, provider state, server tool blocks and fallback markers.
        _ => None,
    }
}

/// The user's latest messages of `messages`, verbatim, to follow a summary
/// of them (as Codex keeps them): a summary can lose the user's exact
/// words, which matter most. Newest first until about 4K tokens; empty
/// when there are none.
pub(crate) fn recent_user_messages(messages: &[Value]) -> String {
    let mut left = RECENT_USER_CHARS;
    let mut quoted = Vec::new();
    // Muon's own notes join user messages too; they aren't the user's words.
    let texts = user_texts(messages);
    let by_user = |t: &&String| !NOTE_TAGS.iter().any(|tag| t.starts_with(tag));
    for text in texts.iter().rev().filter(by_user) {
        if left < MIN_QUOTED_CHARS {
            break;
        }
        let text = truncate_middle(text, left);
        left = left.saturating_sub(text.chars().count());
        quoted.push(text);
    }
    if quoted.is_empty() {
        return String::new();
    }
    let mut section = String::from(
        "\n\n## Latest user messages\nThe user's last messages before this summary, verbatim, \
         oldest first:",
    );
    for text in quoted.iter().rev() {
        section.push_str(&format!("\n<message>\n{text}\n</message>"));
    }
    section
}

/// The text the user's messages of `messages` hold, oldest first.
fn user_texts(messages: &[Value]) -> Vec<String> {
    messages
        .iter()
        .filter(|m| m["role"] == "user")
        .flat_map(content_blocks)
        .filter(|b| b["type"] == "text")
        .filter_map(|b| b["text"].as_str().map(str::trim).map(str::to_owned))
        .filter(|t| !t.is_empty())
        .collect()
}

/// What replaces the dropped messages when they couldn't be summarized:
/// a plain notice, the earlier summary if there was one, and what the user
/// asked for, so their instructions survive.
pub(crate) fn trimmed_notice(messages: &[Value]) -> String {
    let mut notice = String::from(
        "Earlier messages were dropped to stay within the context window, because summarizing \
         them failed. Check the current state of the files, and ask the user if something from \
         before is needed.",
    );
    let blocks: Vec<Value> = messages.iter().flat_map(content_blocks).collect();
    if let Some(summary) = blocks
        .iter()
        .rev()
        .find(|b| b["type"] == "compaction")
        .and_then(|b| b["content"].as_str())
    {
        notice.push_str(&format!("\n\nThe summary before that:\n{summary}"));
    }
    let asked = user_texts(messages);
    if !asked.is_empty() {
        notice.push_str("\n\nWhat the user wrote in the dropped part, oldest first:");
        let skip = asked.len().saturating_sub(QUOTED_USER_MESSAGES);
        for text in &asked[skip..] {
            let line = text.split_whitespace().collect::<Vec<_>>().join(" ");
            notice.push_str(&format!(
                "\n- {}",
                truncate_middle(&line, QUOTED_USER_CHARS)
            ));
        }
    }
    notice
}

/// A message's content as blocks (string content becomes one text block).
fn content_blocks(message: &Value) -> Vec<Value> {
    match &message["content"] {
        Value::String(text) => vec![json!({ "type": "text", "text": text })],
        Value::Array(blocks) => blocks.clone(),
        _ => Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::provider::{client_compaction, visible_start};

    fn user(text: &str) -> Value {
        json!({ "role": "user", "content": [{ "type": "text", "text": text }] })
    }

    fn call(id: &str) -> Value {
        json!({ "role": "assistant", "content": [
            { "type": "tool_use", "id": id, "name": "read_file", "input": { "path": "a" } },
        ]})
    }

    fn result(id: &str, output: &str) -> Value {
        json!({ "role": "user", "content": [
            { "type": "tool_result", "tool_use_id": id, "content": output },
        ]})
    }

    #[test]
    fn the_threshold_is_capped_by_the_context_window() {
        assert_eq!(threshold(150_000, None), 150_000);
        assert_eq!(threshold(150_000, Some(1_000_000)), 150_000);
        assert_eq!(threshold(150_000, Some(128_000)), 102_400);
        assert_eq!(threshold(150_000, Some(32_000)), 25_600);
    }

    #[test]
    fn media_counts_at_a_flat_rate_not_its_base64_size() {
        let image = json!({ "role": "user", "content": [
            { "type": "image", "source": { "type": "base64", "media_type": "image/png", "data": "A".repeat(400_000) } },
        ]});
        assert_eq!(messages_tokens(&[image]), MESSAGE_TOKENS + IMAGE_TOKENS);
        assert_eq!(
            messages_tokens(&[user(&"x".repeat(4_000))]),
            MESSAGE_TOKENS + json_tokens(&json!({ "type": "text", "text": "x".repeat(4_000) }))
        );
    }

    fn history() -> Vec<Value> {
        vec![
            user("Build the parser"),
            call("c1"),
            result("c1", &"x".repeat(40_000)),
            user("Now add tests"),
            call("c2"),
            result("c2", "short"),
            call("c3"),
            result("c3", "short"),
        ]
    }

    #[test]
    fn keeps_the_latest_turns_that_fit_the_budget() {
        let history = history();
        // Everything since "Now add tests" fits; the big result before it doesn't.
        assert_eq!(keep_from(&history, 0, 1_000), Some(3));
        // A tighter budget starts at an assistant message, never at a tool result.
        let tight = messages_tokens(&history[6..]);
        assert_eq!(keep_from(&history, 0, tight), Some(6));
        // Nothing fits: the last tool round is still kept whole.
        assert_eq!(keep_from(&history, 0, 1), Some(6));
        // A generous budget still leaves something to summarize.
        assert_eq!(keep_from(&history, 0, u64::MAX), Some(1));
    }

    #[test]
    fn an_earlier_summary_alone_is_not_worth_summarizing_again() {
        let mut history = history();
        let appended = compacted(client_compaction("S"), &history[6..]);
        history.extend(appended);
        let start = visible_start(&history);
        assert_eq!(start, 8);
        // Only [marker + call c3, result c3] is visible: no clean place to cut.
        assert_eq!(keep_from(&history, start, u64::MAX), None);
        history.push(call("c4"));
        history.push(result("c4", "ok"));
        assert_eq!(keep_from(&history, start, u64::MAX), Some(10));
    }

    #[test]
    fn appended_copies_keep_roles_alternating() {
        let history = history();
        let from_user = compacted(client_compaction("S"), &history[3..]);
        let roles: Vec<&str> = from_user
            .iter()
            .map(|m| m["role"].as_str().unwrap())
            .collect();
        assert_eq!(
            roles,
            [
                "assistant",
                "user",
                "assistant",
                "user",
                "assistant",
                "user"
            ]
        );
        assert_eq!(from_user[0]["content"].as_array().unwrap().len(), 1);

        let from_assistant = compacted(client_compaction("S"), &history[6..]);
        assert_eq!(from_assistant.len(), 2);
        assert_eq!(from_assistant[0]["content"][0]["type"], "compaction");
        assert_eq!(from_assistant[0]["content"][1]["id"], "c3");
    }

    #[test]
    fn the_transcript_shortens_tools_and_references_media() {
        let messages = vec![
            json!({ "role": "user", "content": [
                { "type": "text", "text": "Attached image `a.png`, saved as `artifact:a.png`:" },
                { "type": "image", "source": { "type": "base64", "media_type": "image/png", "data": "SECRETBYTES" } },
                { "type": "document", "title": "spec.pdf", "source": { "type": "base64", "media_type": "application/pdf", "data": "PDFBYTES" } },
            ]}),
            json!({ "role": "assistant", "content": [
                { "type": "thinking", "thinking": "private", "signature": "sig" },
                { "type": "muon_provider_state", "provider": "openai", "state": { "x": 1 } },
                { "type": "tool_use", "id": "c1", "name": "bash", "input": { "command": "cargo test" } },
            ]}),
            result("c1", &"y".repeat(10_000)),
        ];
        let text = transcript(&messages, 100_000);
        assert!(text.contains("saved as `artifact:a.png`") && text.contains("[image]"));
        assert!(text.contains("[document \"spec.pdf\"]"));
        assert!(text.contains("Called bash {\"command\":\"cargo test\"}"));
        for gone in ["SECRETBYTES", "PDFBYTES", "private", "muon_provider_state"] {
            assert!(!text.contains(gone), "{gone}");
        }
        assert!(text.len() < 5_000, "tool output is shortened");
        assert!(transcript(&messages, 200).chars().count() < 400);
    }

    #[test]
    fn compacting_again_carries_the_earlier_summary_over() {
        let mut messages = vec![
            json!({ "role": "assistant", "content": [client_compaction("Old plan: parser first")] }),
        ];
        messages.extend(history());
        let text = transcript(&messages[..4], 100_000);
        assert!(text.starts_with(
            "[Assistant]\nSummary of the conversation before this:\nOld plan: parser first"
        ));
    }

    #[test]
    fn a_trimming_notice_keeps_the_users_words_and_the_earlier_summary() {
        let mut messages =
            vec![json!({ "role": "assistant", "content": [client_compaction("Old plan")] })];
        messages.extend(history());
        let notice = trimmed_notice(&messages[..6]);
        assert!(notice.contains("summarizing them failed"));
        assert!(notice.contains("Old plan"));
        assert!(notice.contains("- Build the parser\n- Now add tests"));
        assert!(!notice.contains("xxxx"), "tool output isn't quoted");
    }

    #[test]
    fn the_users_latest_messages_follow_a_summary_verbatim() {
        let mut messages = history();
        messages.push(user(
            "[Muon] You haven't updated your task list in 8 steps.",
        ));
        let quoted = recent_user_messages(&messages);
        assert!(
            quoted.starts_with("\n\n## Latest user messages\n"),
            "{quoted}"
        );
        assert!(quoted.contains(
            "oldest first:\n<message>\nBuild the parser\n</message>\n<message>\nNow add tests\n</message>"
        ));
        assert!(!quoted.contains("[Muon]"), "Muon's notes aren't the user's");
        assert!(recent_user_messages(&[call("a")]).is_empty());

        // About 4K tokens: the newest messages first, the rest left out.
        let long: Vec<Value> = (0..10)
            .map(|i| user(&format!("{i}{}", "w".repeat(5_000))))
            .collect();
        let quoted = recent_user_messages(&long);
        assert!(quoted.chars().count() < RECENT_USER_CHARS + 400);
        assert!(quoted.contains("\n9www") && quoted.contains("\n7www"));
        assert!(!quoted.contains("\n5www"));
    }
}
