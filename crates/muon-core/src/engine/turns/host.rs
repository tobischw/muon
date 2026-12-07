//! What the agent loop needs from the project a turn works on ([`TurnHost`]),
//! and how a recorded step joins a history, the same on both sides.

use anyhow::Result;
use async_trait::async_trait;
use serde_json::{Value, json};

use crate::protocol::PauseReason;
use crate::protocol::turn::{
    Step, StreamDelta, ToolCallRequest, ToolCallResult, TurnContext, TurnEnd,
};
use crate::provider::{CLEARED_BLOCK, RejectedBlock};

/// What the agent loop needs from the project a turn works on.
/// Local (WP3): this engine. Remote (WP4): a Chamber host.
#[async_trait]
pub trait TurnHost: Send + Sync {
    /// System prompt, tool definitions and model history; with `after`,
    /// only the history appended since.
    async fn context(&self, after: Option<u64>) -> Result<TurnContext>;
    /// Authorize one tool call, ask approvers if needed, run it, record it.
    async fn tool_call(&self, call: ToolCallRequest) -> Result<ToolCallResult>;
    /// Record a finished step: an assistant message or a compaction marker,
    /// with its model and usage.
    async fn step(&self, step: Step) -> Result<()>;
    /// Live text and thinking, dropped once the step is recorded.
    fn stream(&self, delta: StreamDelta);
    async fn pause(&self, reason: PauseReason) -> Result<()>;
    async fn end(&self, end: TurnEnd) -> Result<()>;

    /// Record an error result for a call the loop won't send: its input
    /// wasn't valid JSON, or the reply was cut off mid-call. Every call of a
    /// step gets a result, so the host must keep this one too.
    async fn refuse_call(&self, call_id: &str, error: &str) -> Result<()> {
        let _ = (call_id, error);
        Ok(())
    }
    /// The model answered without tool calls. Whether the turn goes on
    /// anyway: messages arrived meanwhile, or the host has something to say
    /// before it ends (a task left in progress, a stop hook's objection),
    /// which the next [`context`](Self::context) carries. After a reply
    /// `cut_off` at the output limit, only arrived messages keep it going.
    async fn goes_on(&self, cut_off: bool) -> Result<bool> {
        let _ = cut_off;
        Ok(false)
    }
    /// The model API refused a request of `sent` messages. With `rejected`,
    /// an image or document of the last message (which the model never
    /// answered), the host may swap it for a note and answer true: the step
    /// runs again from a whole new context. Otherwise it tells the agent at
    /// its next request.
    async fn refused(
        &self,
        error: &str,
        rejected: Option<RejectedBlock>,
        sent: usize,
    ) -> Result<bool> {
        let _ = (error, rejected, sent);
        Ok(false)
    }
}

/// The field of a compaction marker step that says where the turns it keeps
/// start. Only the step carries it; the history's marker doesn't.
pub const KEEP_FROM: &str = "keep_from";

/// Whether a step is a marker rather than a reply: a compaction (with the
/// turns it keeps) or old tool outputs cleared from the unanswered message.
pub fn is_marker(content: &[Value]) -> bool {
    matches!(content, [block] if (block["type"] == "compaction" && block.get(KEEP_FROM).is_some())
        || block["type"] == CLEARED_BLOCK)
}

/// Add one recorded step to `messages`, as the host keeps it: a reply as an
/// assistant message; a compaction marker as the marker and copies of the
/// turns it keeps (`keep_from` on); cleared outputs added to the unanswered
/// last message. The loop applies the same to its copy of the history.
pub fn append_step(messages: &mut Vec<Value>, mut content: Vec<Value>) {
    if !is_marker(&content) {
        messages.push(json!({ "role": "assistant", "content": content }));
        return;
    }
    let mut marker = content.remove(0);
    if marker["type"] == CLEARED_BLOCK {
        if let Some(last) = messages.last_mut().filter(|m| m["role"] == "user") {
            append_block(last, marker);
        }
        return;
    }
    let keep = marker
        .as_object_mut()
        .and_then(|block| block.remove(KEEP_FROM))
        .and_then(|keep| keep.as_u64())
        .map_or(messages.len(), |keep| (keep as usize).min(messages.len()));
    let appended = super::super::compaction::compacted(marker, &messages[keep..]);
    messages.extend(appended);
}

fn append_block(message: &mut Value, block: Value) {
    if let Some(text) = message["content"].as_str().map(str::to_owned) {
        message["content"] = json!([{ "type": "text", "text": text }]);
    }
    if let Some(blocks) = message["content"].as_array_mut() {
        blocks.push(block);
    }
}
