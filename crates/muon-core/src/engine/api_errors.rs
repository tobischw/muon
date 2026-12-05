//! Model API errors the agent hears about, instead of only the user.
//!
//! A request the API refuses fails the turn, and the agent would never learn
//! why: its next request gets a note with the error. When the error blames
//! an image or document in the message the model hasn't answered yet (most
//! often a tool result), that block is swapped for a note and the step runs
//! again, so the agent carries on without it.

use std::sync::Arc;

use serde_json::{Value, json};

use super::Inner;
use super::agent::Agent;
use crate::protocol::AgentEvent;
use crate::provider::{ModelRequest, Provider};

/// Starts the note about a failed request; a newer failure replaces an unread one.
const FAILED_NOTE: &str = "The previous request to the model failed";

/// Tell the agent, at its next request, that the last one failed and why.
pub(super) fn note_failure(inner: &Inner, agent: &Agent, error: &str) {
    let note = format!("{FAILED_NOTE}, so the turn stopped there. The error: {error}");
    inner
        .notes
        .replace(&inner.emitter, &agent.info.id, FAILED_NOTE, note);
}

/// Swap the block `error` blames for a note saying why it couldn't be sent,
/// if it's an image or document in the last message of `request`. True when
/// the step can run again.
///
/// This edits the history, which is otherwise append-only. That rule keeps
/// what the API has accepted unchanged, for the prompt cache and for
/// preserved thinking. The API never accepted this message, so no cache entry
/// and no thinking block depend on it.
pub(super) async fn feed_back(
    inner: &Inner,
    agent: &Agent,
    provider: &Arc<dyn Provider>,
    request: &ModelRequest,
    error: &str,
) -> bool {
    let Some(rejected) = provider.rejected_block(request, error) else {
        return false;
    };
    let kind = {
        let mut conversation = agent.conversation.lock().await;
        // Only while the history still ends with the message that was sent.
        if conversation.messages.len() != request.messages.len() {
            return false;
        }
        let Some(last) = conversation.messages.last_mut() else {
            return false;
        };
        match replace_rejected(last, rejected.index, &rejected.reason) {
            Some(kind) => kind,
            None => return false,
        }
    };
    let message = format!(
        "{} couldn't be sent; the agent was told why.",
        kind.article()
    );
    agent.emit(&inner.emitter, AgentEvent::Notice { message });
    true
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Media {
    Image,
    Document,
}

impl Media {
    fn of(block: &Value) -> Option<Self> {
        match block["type"].as_str()? {
            "image" => Some(Self::Image),
            "document" => Some(Self::Document),
            _ => None,
        }
    }

    fn name(self) -> &'static str {
        match self {
            Self::Image => "image",
            Self::Document => "document",
        }
    }

    fn article(self) -> &'static str {
        match self {
            Self::Image => "An image",
            Self::Document => "A document",
        }
    }

    fn note(self, reason: &str) -> Value {
        let text = format!("The {} couldn't be sent: {reason}", self.name());
        json!({ "type": "text", "text": text })
    }
}

/// Replace the media block at `index` of `message`, or the media inside the
/// tool result there, by a note. The API names a tool result without saying
/// which of its images it means, so all of them go.
fn replace_rejected(message: &mut Value, index: usize, reason: &str) -> Option<Media> {
    let block = message.get_mut("content")?.as_array_mut()?.get_mut(index)?;
    if let Some(media) = Media::of(block) {
        *block = media.note(reason);
        return Some(media);
    }
    if block["type"] != "tool_result" {
        return None;
    }
    let mut replaced = None;
    for item in block.get_mut("content")?.as_array_mut()? {
        if let Some(media) = Media::of(item) {
            *item = media.note(reason);
            replaced = Some(media);
        }
    }
    replaced
}

#[cfg(test)]
mod tests {
    use super::*;

    fn image() -> Value {
        json!({"type": "image", "source": {"type": "base64", "media_type": "image/png", "data": "AAAA"}})
    }

    #[test]
    fn a_tool_results_images_become_a_note_and_its_text_stays() {
        let mut message = json!({"role": "user", "content": [
            {"type": "tool_result", "tool_use_id": "t1", "content": [{"type": "text", "text": "Image shot.png"}, image()]},
        ]});
        assert_eq!(
            replace_rejected(&mut message, 0, "too big"),
            Some(Media::Image)
        );
        assert_eq!(
            message["content"][0]["content"],
            json!([
                {"type": "text", "text": "Image shot.png"},
                {"type": "text", "text": "The image couldn't be sent: too big"},
            ])
        );
        assert_eq!(message["content"][0]["tool_use_id"], "t1");
    }

    #[test]
    fn only_media_is_replaced() {
        let mut message = json!({"role": "user", "content": [
            {"type": "text", "text": "look"},
            {"type": "document", "source": {"type": "base64", "data": "JVBE"}},
            {"type": "tool_result", "tool_use_id": "t1", "content": "plain output"},
        ]});
        assert_eq!(replace_rejected(&mut message, 0, "no"), None);
        assert_eq!(replace_rejected(&mut message, 2, "no"), None);
        assert_eq!(replace_rejected(&mut message, 9, "no"), None);
        assert_eq!(
            replace_rejected(&mut message, 1, "bad PDF"),
            Some(Media::Document)
        );
        assert_eq!(
            message["content"][1]["text"],
            "The document couldn't be sent: bad PDF"
        );
    }
}
