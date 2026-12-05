//! The canonical history (Anthropic Messages content blocks) read in a
//! provider-neutral way, for translators of other APIs.
//!
//! Replies from other providers carry state those APIs need back (OpenAI
//! reasoning items, Gemini thought signatures) in a `muon_provider_state`
//! block tagged with the provider id. Each translator reads only its own;
//! everything provider-specific from elsewhere (Anthropic thinking, other
//! providers' state) is dropped, so a thread can switch models at any point.

use std::borrow::Cow;
use std::collections::{HashMap, HashSet};

use serde_json::{Value, json};

use super::definition::ModelDef;

pub(super) const STATE_BLOCK: &str = "muon_provider_state";

/// Tags the `compaction` blocks Muon writes itself (`engine/compaction`),
/// for models without Anthropic's server-side compaction. They have the
/// API's shape, so every translator reads them as it reads the API's; only
/// the Anthropic translator needs the tag, because the API didn't make them.
const CLIENT_ORIGIN: &str = "muon";

/// A compaction marker holding `summary`, as Muon writes it into the history.
pub(crate) fn client_compaction(summary: &str) -> Value {
    json!({ "type": "compaction", "content": summary, "origin": CLIENT_ORIGIN })
}

pub(super) fn is_client_compaction(block: &Value) -> bool {
    block["type"] == "compaction" && block["origin"] == CLIENT_ORIGIN
}

/// What a model is shown in place of everything a summary replaced.
pub(super) fn summary_text(summary: &str) -> String {
    format!("Summary of the conversation so far:\n\n{summary}")
}

/// Muon's record that old tool outputs are cleared from what the model
/// sees (`engine/compaction`), for models without server-side context
/// editing. The outputs stay in the history; translators send a short stub
/// in their place. Appended to the not-yet-sent user message, so requests
/// before it keep their prefix.
pub(crate) const CLEARED_BLOCK: &str = "muon_cleared_outputs";

pub(crate) fn cleared_outputs(tool_use_ids: &[String]) -> Value {
    json!({ "type": CLEARED_BLOCK, "tool_use_ids": tool_use_ids })
}

/// Every tool call whose output was cleared.
pub(crate) fn cleared_ids(messages: &[Value]) -> HashSet<&str> {
    messages
        .iter()
        .filter_map(|m| m["content"].as_array())
        .flatten()
        .filter(|b| b["type"] == CLEARED_BLOCK)
        .filter_map(|b| b["tool_use_ids"].as_array())
        .flatten()
        .filter_map(Value::as_str)
        .collect()
}

/// What a cleared output is replaced with. Depends only on the call, so
/// every request sends the same text.
pub(crate) fn cleared_stub(name: &str, input: &Value) -> String {
    const SHOWN_CHARS: usize = 120;
    let what = ["path", "command", "pattern", "query", "url", "description"]
        .iter()
        .find_map(|key| input[*key].as_str())
        .map(|text| {
            let line = text.split_whitespace().collect::<Vec<_>>().join(" ");
            let short: String = line.chars().take(SHOWN_CHARS).collect();
            format!(" {short}")
        })
        .unwrap_or_default();
    format!("[Output cleared to save context: {name}{what}. Run it again if it's needed.]")
}

fn has_compaction(message: &Value) -> bool {
    message["content"]
        .as_array()
        .is_some_and(|blocks| blocks.iter().any(|b| b["type"] == "compaction"))
}

/// The index of the message the model's view of the history starts at: the
/// one holding the last compaction block (server-side or Muon's), else 0.
pub(crate) fn visible_start(messages: &[Value]) -> usize {
    messages.iter().rposition(has_compaction).unwrap_or(0)
}

pub(super) fn state_block(provider_id: &str, state: Value) -> Value {
    json!({ "type": STATE_BLOCK, "provider": provider_id, "state": state })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Role {
    User,
    Assistant,
}

pub(super) struct Turn<'a> {
    pub role: Role,
    pub blocks: Vec<Block<'a>>,
}

pub(super) enum Block<'a> {
    Text(Cow<'a, str>),
    /// Base64 data.
    Image {
        media_type: &'a str,
        data: &'a str,
    },
    /// Base64 data.
    Pdf {
        data: &'a str,
        title: Option<&'a str>,
    },
    ToolUse {
        id: &'a str,
        name: &'a str,
        input: &'a Value,
    },
    ToolResult {
        id: &'a str,
        /// The called tool's name (Gemini wants it), empty if unknown.
        name: &'a str,
        content: Vec<Block<'a>>,
        is_error: bool,
    },
    /// This provider's own state from one of its earlier replies.
    State(&'a Value),
}

impl Turn<'_> {
    pub fn state(&self) -> Option<&Value> {
        self.blocks.iter().find_map(|b| match b {
            Block::State(state) => Some(*state),
            _ => None,
        })
    }
}

impl Block<'_> {
    /// The text of a text-only tool result; media is described in words.
    pub fn plain_text(blocks: &[Block]) -> String {
        let texts: Vec<&str> = blocks
            .iter()
            .map(|b| match b {
                Block::Text(text) => text.as_ref(),
                Block::Image { .. } => IMAGE_IN_TOOL_RESULT,
                _ => "",
            })
            .filter(|t| !t.is_empty())
            .collect();
        texts.join("\n")
    }
}

const IMAGE_IN_TOOL_RESULT: &str = "[The image from this result is attached below.]";

pub(super) fn data_url(media_type: &str, data: &str) -> String {
    format!("data:{media_type};base64,{data}")
}

/// A canonical `tool_use` block for a call whose arguments arrived as JSON
/// text. Arguments that aren't a JSON object are recorded in `invalid` and
/// the input is left empty, as the runner expects.
pub(super) fn tool_use(
    id: &str,
    name: &str,
    arguments: &str,
    invalid: &mut HashMap<String, String>,
) -> Value {
    let input = match serde_json::from_str::<Value>(arguments) {
        Ok(input) if input.is_object() => input,
        // Some servers send no arguments for parameterless calls.
        _ if arguments.trim().is_empty() => json!({}),
        _ => {
            invalid.insert(id.to_owned(), arguments.to_owned());
            json!({})
        }
    };
    json!({ "type": "tool_use", "id": id, "name": name, "input": input })
}

/// The conversation as `provider_id` should see it with `model`: media the
/// model can't read becomes a note, and only history after the last
/// server-side compaction is kept, starting with its summary.
pub(super) fn conversation<'a>(
    messages: &'a [Value],
    provider_id: &str,
    model: &ModelDef,
) -> Vec<Turn<'a>> {
    let tool_names: HashMap<&str, &str> = messages
        .iter()
        .filter_map(|m| m["content"].as_array())
        .flatten()
        .filter(|b| b["type"] == "tool_use")
        .filter_map(|b| Some((b["id"].as_str()?, b["name"].as_str()?)))
        .collect();
    let tool_inputs: HashMap<&str, &Value> = messages
        .iter()
        .filter_map(|m| m["content"].as_array())
        .flatten()
        .filter(|b| b["type"] == "tool_use")
        .filter_map(|b| Some((b["id"].as_str()?, &b["input"])))
        .collect();
    let reader = Reader {
        provider_id,
        model,
        tool_names,
        tool_inputs,
        cleared: cleared_ids(messages),
    };

    let compacted = messages.iter().rposition(has_compaction);
    let mut turns = Vec::new();
    let mut rest = messages;
    if let Some(index) = compacted {
        let blocks = messages[index]["content"]
            .as_array()
            .expect("checked above");
        let at = blocks
            .iter()
            .rposition(|b| b["type"] == "compaction")
            .expect("checked above");
        if let Some(summary) = blocks[at]["content"].as_str() {
            turns.push(Turn {
                role: Role::User,
                blocks: vec![Block::Text(Cow::Owned(summary_text(summary)))],
            });
        }
        turns.push(Turn {
            role: Role::Assistant,
            blocks: blocks[at + 1..]
                .iter()
                .flat_map(|b| reader.block(b))
                .collect(),
        });
        rest = &messages[index + 1..];
    }
    for message in rest {
        let role = if message["role"] == "assistant" {
            Role::Assistant
        } else {
            Role::User
        };
        let blocks = match &message["content"] {
            Value::String(text) => vec![Block::Text(Cow::Borrowed(text))],
            Value::Array(blocks) => blocks.iter().flat_map(|b| reader.block(b)).collect(),
            _ => Vec::new(),
        };
        turns.push(Turn { role, blocks });
    }
    turns.retain(|t| !t.blocks.is_empty());
    turns
}

struct Reader<'m, 'a> {
    provider_id: &'m str,
    model: &'m ModelDef,
    tool_names: HashMap<&'a str, &'a str>,
    tool_inputs: HashMap<&'a str, &'a Value>,
    /// Calls whose output is sent as a stub.
    cleared: HashSet<&'a str>,
}

impl<'a> Reader<'_, 'a> {
    fn block(&self, block: &'a Value) -> Option<Block<'a>> {
        let str_of = |key: &str| block[key].as_str().unwrap_or_default();
        match str_of("type") {
            "text" => Some(Block::Text(Cow::Borrowed(str_of("text")))),
            "image" => Some(self.image(&block["source"])),
            "document" => self.document(block),
            "tool_use" => Some(Block::ToolUse {
                id: str_of("id"),
                name: str_of("name"),
                input: &block["input"],
            }),
            "tool_result" => {
                let id = str_of("tool_use_id");
                let name = self.tool_names.get(id).copied().unwrap_or_default();
                if self.cleared.contains(id) {
                    let input = self.tool_inputs.get(id).copied().unwrap_or(&Value::Null);
                    let stub = cleared_stub(name, input);
                    return Some(Block::ToolResult {
                        id,
                        name,
                        content: vec![Block::Text(Cow::Owned(stub))],
                        is_error: block["is_error"] == true,
                    });
                }
                let content = match &block["content"] {
                    Value::String(text) => vec![Block::Text(Cow::Borrowed(text))],
                    Value::Array(parts) => parts.iter().filter_map(|p| self.block(p)).collect(),
                    _ => Vec::new(),
                };
                Some(Block::ToolResult {
                    id,
                    name,
                    content,
                    is_error: block["is_error"] == true,
                })
            }
            STATE_BLOCK if block["provider"] == self.provider_id => {
                Some(Block::State(&block["state"]))
            }
            // Thinking, other providers' state, compaction, clearing and fallback markers.
            _ => None,
        }
    }

    fn image(&self, source: &'a Value) -> Block<'a> {
        let data = source["data"].as_str();
        match (source["type"].as_str(), data, self.model.images) {
            (Some("base64"), Some(data), true) => Block::Image {
                media_type: source["media_type"].as_str().unwrap_or("image/png"),
                data,
            },
            (Some("url"), ..) => {
                let url = source["url"].as_str().unwrap_or_default();
                Block::Text(Cow::Owned(format!("[Image: {url}]")))
            }
            _ => Block::Text(Cow::Borrowed(
                "[An image was here, but this model can't read images.]",
            )),
        }
    }

    fn document(&self, block: &'a Value) -> Option<Block<'a>> {
        let source = &block["source"];
        let title = block["title"].as_str();
        let data = source["data"].as_str()?;
        match source["type"].as_str()? {
            "text" => Some(Block::Text(Cow::Owned(match title {
                Some(title) => format!("Document \"{title}\":\n{data}"),
                None => data.to_owned(),
            }))),
            "base64" if source["media_type"] == "application/pdf" => Some(if self.model.pdfs {
                Block::Pdf { data, title }
            } else {
                let title = title.map(|t| format!(" \"{t}\"")).unwrap_or_default();
                Block::Text(Cow::Owned(format!(
                    "[The PDF{title} was attached, but this model can't read PDFs.]"
                )))
            }),
            _ => None,
        }
    }
}

/// A representative history for translator tests: text, an image, a PDF,
/// Anthropic thinking, a tool call with an image result, and another
/// provider's state.
#[cfg(test)]
pub(super) fn sample_history() -> Vec<Value> {
    vec![
        json!({"role": "user", "content": [
            {"type": "text", "text": "Look at this"},
            {"type": "image", "source": {"type": "base64", "media_type": "image/png", "data": "iVBO"}},
            {"type": "document", "title": "spec.pdf", "source": {"type": "base64", "media_type": "application/pdf", "data": "JVBE"}},
            {"type": "document", "title": "notes.txt", "source": {"type": "text", "media_type": "text/plain", "data": "remember"}},
        ]}),
        json!({"role": "assistant", "content": [
            {"type": "thinking", "thinking": "hmm", "signature": "anthropic-sig"},
            {"type": "muon_provider_state", "provider": "someone-else", "state": {"secret": 1}},
            {"type": "text", "text": "Taking a screenshot."},
            {"type": "tool_use", "id": "call_1", "name": "screenshot", "input": {"url": "http://x"}},
        ]}),
        json!({"role": "user", "content": [
            {"type": "tool_result", "tool_use_id": "call_1", "is_error": false, "content": [
                {"type": "text", "text": "Saved shot.png"},
                {"type": "image", "source": {"type": "base64", "media_type": "image/png", "data": "SHOT"}},
            ]},
            {"type": "text", "text": "Now fix it"},
        ]}),
    ]
}

/// A history Muon compacted itself: older turns (an image, a tool call and
/// `provider_id`'s own state), the marker, then the kept tail copied after it.
#[cfg(test)]
pub(super) fn client_compacted_history(provider_id: &str) -> Vec<Value> {
    vec![
        json!({"role": "user", "content": [
            {"type": "text", "text": "old request"},
            {"type": "image", "source": {"type": "base64", "media_type": "image/png", "data": "OLDIMG"}},
        ]}),
        json!({"role": "assistant", "content": [
            {"type": "muon_provider_state", "provider": provider_id, "state": {"old_state": 1}},
            {"type": "tool_use", "id": "call_old", "name": "read_file", "input": {"path": "a"}},
        ]}),
        json!({"role": "user", "content": [
            {"type": "tool_result", "tool_use_id": "call_old", "content": "old output"},
        ]}),
        json!({"role": "assistant", "content": [client_compaction("SUMMARY")]}),
        json!({"role": "user", "content": [{"type": "text", "text": "Now fix it"}]}),
        json!({"role": "assistant", "content": [
            {"type": "tool_use", "id": "call_new", "name": "read_file", "input": {"path": "b"}},
        ]}),
        json!({"role": "user", "content": [
            {"type": "tool_result", "tool_use_id": "call_new", "content": "new output"},
        ]}),
    ]
}

/// Checks a translated request body holds the summary and the tail, and
/// nothing from before the marker.
#[cfg(test)]
pub(super) fn assert_summary_and_tail(body: &Value) {
    let text = body.to_string();
    for kept in [
        "Summary of the conversation so far",
        "SUMMARY",
        "Now fix it",
        "new output",
    ] {
        assert!(text.contains(kept), "{kept:?} should be sent: {text}");
    }
    for dropped in [
        "old request",
        "OLDIMG",
        "old output",
        "old_state",
        "call_old",
    ] {
        assert!(
            !text.contains(dropped),
            "{dropped:?} should not be sent: {text}"
        );
    }
    assert!(
        text.find("SUMMARY") < text.find("Now fix it"),
        "the summary comes first"
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::ProviderApi;

    #[test]
    fn keeps_only_own_state_and_drops_thinking() {
        let history = sample_history();
        let model = ModelDef::unlisted(ProviderApi::Gemini, "m");
        let turns = conversation(&history, "gemini", &model);
        assert_eq!(turns.len(), 3);
        let assistant = &turns[1];
        assert!(assistant.state().is_none());
        assert_eq!(assistant.blocks.len(), 2);
        let Block::ToolResult { name, content, .. } = &turns[2].blocks[0] else {
            panic!("expected a tool result");
        };
        assert_eq!(*name, "screenshot");
        assert!(matches!(content[1], Block::Image { data: "SHOT", .. }));
    }

    #[test]
    fn media_the_model_cant_read_becomes_a_note() {
        let history = sample_history();
        let model = ModelDef::unlisted(ProviderApi::OpenaiChat, "m");
        let turns = conversation(&history, "local", &model);
        let texts: Vec<String> = turns[0]
            .blocks
            .iter()
            .map(|b| match b {
                Block::Text(t) => t.to_string(),
                _ => panic!("only text expected"),
            })
            .collect();
        assert!(texts[1].contains("can't read images"));
        assert!(texts[2].contains("\"spec.pdf\"") && texts[2].contains("can't read PDFs"));
        assert_eq!(texts[3], "Document \"notes.txt\":\nremember");
    }

    #[test]
    fn starts_from_the_last_compaction_summary() {
        let history = vec![
            json!({"role": "user", "content": "old"}),
            json!({"role": "assistant", "content": [
                {"type": "compaction", "content": "we did things"},
                {"type": "text", "text": "continuing"},
            ]}),
            json!({"role": "user", "content": "next"}),
        ];
        let model = ModelDef::unlisted(ProviderApi::Gemini, "m");
        let turns = conversation(&history, "gemini", &model);
        assert_eq!(turns.len(), 3);
        assert!(matches!(&turns[0].blocks[0], Block::Text(t) if t.contains("we did things")));
        assert_eq!(turns[1].role, Role::Assistant);
    }

    #[test]
    fn cleared_outputs_become_the_same_stub_every_time() {
        let mut history = sample_history();
        let model = ModelDef::unlisted(ProviderApi::Gemini, "m");
        history[2]["content"]
            .as_array_mut()
            .unwrap()
            .push(cleared_outputs(&["call_1".to_owned()]));
        let stub = |history: &[Value]| {
            let turns = conversation(history, "gemini", &model);
            let Block::ToolResult { content, .. } = &turns[2].blocks[0] else {
                panic!("expected a tool result");
            };
            let [Block::Text(text)] = content.as_slice() else {
                panic!("one stub, no image: {}", content.len());
            };
            text.to_string()
        };
        let first = stub(&history);
        assert_eq!(
            first,
            "[Output cleared to save context: screenshot http://x. Run it again if it's needed.]"
        );
        history.push(json!({"role": "assistant", "content": [{"type": "text", "text": "ok"}]}));
        assert_eq!(stub(&history), first, "later requests send the same text");
    }

    #[test]
    fn a_client_summary_replaces_everything_before_it() {
        let history = client_compacted_history("gemini");
        assert_eq!(visible_start(&history), 3);
        let model = ModelDef::unlisted(ProviderApi::Gemini, "m");
        let turns = conversation(&history, "gemini", &model);
        let roles: Vec<Role> = turns.iter().map(|t| t.role).collect();
        assert_eq!(
            roles,
            [Role::User, Role::User, Role::Assistant, Role::User],
            "summary, the kept user message, then its tool round"
        );
        assert!(matches!(&turns[0].blocks[0], Block::Text(t) if t.ends_with("SUMMARY")));
        assert!(turns.iter().all(|t| t.state().is_none()));
    }
}
