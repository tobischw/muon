//! Which content block a request error blames, for APIs whose errors say so.
//!
//! Anthropic's validation errors start with the path of what's wrong, e.g.
//! `messages.204.content.0.image.source.base64.data: At least one of the
//! image dimensions exceed max allowed size …`. The path indexes the
//! messages as sent, which the translator may have changed (a summary in
//! front, dropped blocks), so the blamed block is found in the history by
//! its contents.

use std::sync::LazyLock;

use regex::Regex;
use serde_json::Value;

/// A content block of the request's last message that the API refused.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RejectedBlock {
    /// Its index in the last message's content, as the history holds it.
    pub index: usize,
    /// What the API said was wrong, without the path.
    pub reason: String,
}

static BLOCK_PATH: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"\bmessages\.(\d+)\.content\.(\d+)[\w.]*:\s*(.+)").expect("valid regex")
});

/// The message and block an Anthropic error names, and its reason.
fn anthropic_path(error: &str) -> Option<(usize, usize, String)> {
    let captures = BLOCK_PATH.captures(error)?;
    let reason = captures[3].trim().to_owned();
    Some((captures[1].parse().ok()?, captures[2].parse().ok()?, reason))
}

/// The block an Anthropic error blames, if it's in the last message, a
/// user message (the one the model hasn't answered). `sent` is the history
/// as the translator sent it, `history` as the request held it.
pub(super) fn in_last_message(
    history: &[Value],
    sent: &[Value],
    error: &str,
) -> Option<RejectedBlock> {
    let (message, block, reason) = anthropic_path(error)?;
    if message + 1 != sent.len() {
        return None;
    }
    let blamed = sent[message]["content"].get(block)?;
    let last = history.last().filter(|m| m["role"] == "user")?;
    let index = last["content"]
        .as_array()?
        .iter()
        .position(|b| b == blamed)?;
    Some(RejectedBlock { index, reason })
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    const TOO_LARGE: &str = "Anthropic API error 400: messages.2.content.1.image.source.base64.data: \
        At least one of the image dimensions exceed max allowed size for many-image requests: 3000 pixels";

    #[test]
    fn reads_the_path_and_reason_of_an_anthropic_error() {
        assert_eq!(
            anthropic_path(TOO_LARGE),
            Some((
                2,
                1,
                "At least one of the image dimensions exceed max allowed size for many-image requests: 3000 pixels".into()
            ))
        );
        assert_eq!(
            anthropic_path("Anthropic API error (invalid_request_error): prompt is too long"),
            None
        );
    }

    #[test]
    fn finds_the_blamed_block_only_in_the_last_message() {
        let image = json!({"type": "image", "source": {"type": "base64", "data": "AAAA"}});
        let history = vec![
            json!({"role": "user", "content": [{"type": "text", "text": "hi"}]}),
            json!({"role": "assistant", "content": [{"type": "text", "text": "hello"}]}),
            json!({"role": "user", "content": [{"type": "muon_state"}, {"type": "text", "text": "look"}, image]}),
        ];
        // The translator dropped Muon's own block, so the index moved.
        let mut sent = history.clone();
        sent[2]["content"].as_array_mut().unwrap().remove(0);
        assert_eq!(
            in_last_message(&history, &sent, TOO_LARGE),
            Some(RejectedBlock {
                index: 2,
                reason: anthropic_path(TOO_LARGE).unwrap().2
            })
        );

        let earlier = TOO_LARGE.replace("messages.2", "messages.0");
        assert_eq!(in_last_message(&history, &sent, &earlier), None);
        let missing = TOO_LARGE.replace("content.1", "content.7");
        assert_eq!(in_last_message(&history, &sent, &missing), None);
    }
}
