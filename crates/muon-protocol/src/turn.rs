//! A turn's commands between Muons (docs/multiplayer/protocol.md §12.6): what a loop owner's Muon
//! sends the host of a shared project's turn, and what the agent loop and its host exchange. Not
//! part of the UI's protocol, so outside `protocol.rs` and its fingerprint.

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::protocol::{AgentId, MemberId, PauseReason, StreamedKind, TurnOfferReason, Usage};

/// A turn's lease: who may run it right now (protocol §9.4). Given out by
/// the host, opaque to everyone else.
pub type LeaseId = String;

/// What a turn's model request is built from.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TurnContext {
    /// Muon's system prompt for the thread, with the project context and,
    /// in a shared project, who's in it.
    pub system: String,
    /// The thread's tool definitions. Always whole: they can change between
    /// steps (an MCP server starts, say).
    pub tools: Vec<Value>,
    /// Canonical model history (Anthropic content blocks). Messages after
    /// `after` when asked with one, else all of it.
    pub history: Vec<Value>,
    /// The history's length with these messages: the next `after`.
    pub at: u64,
}

/// A tool call the model made, for the host to authorize and run.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolCallRequest {
    /// The model's `tool_use` id. Makes the call idempotent: a retry gets the
    /// recorded result.
    pub call_id: String,
    pub name: String,
    pub input: Value,
}

/// A tool call's result, as the model sees it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolCallResult {
    pub ok: bool,
    /// The `content` of the `tool_result` block: a string, or text and image blocks.
    pub content: Value,
    /// Very short, for the transcript row ("42 lines", "exit 1").
    pub summary: String,
}

/// One finished model step, as it joins the history.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Step {
    /// Its position in the turn, from 0. Makes recording it idempotent.
    pub index: u32,
    /// Assistant content blocks exactly as they go back to the model, or a
    /// compaction marker (a `compaction` block).
    pub content: Vec<Value>,
    /// The model that wrote it, as `provider:model`.
    pub model: String,
    pub usage: Usage,
}

/// Live output of the step being written.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StreamDelta {
    pub kind: StreamedKind,
    #[serde(rename = "delta")]
    pub text: String,
}

/// How a turn ended, from the loop's side.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum TurnEnd {
    /// The model finished.
    Done,
    /// The loop owner stopped it.
    Cancelled,
    /// A model call failed for good.
    Failed { error: String },
}

/// How a model reply without tool calls ended, which decides whether the
/// turn goes on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReplyEnd {
    /// The model finished.
    Done,
    /// The reply hit the output limit or filled the context window.
    CutOff,
    /// Nothing came back right after tool results, which the model
    /// sometimes does when it reads text after the results as its cue to stop.
    Empty,
}

impl ReplyEnd {
    /// From `goesOn`'s fields.
    pub fn from_flags(cut_off: bool, empty: bool) -> Self {
        match (cut_off, empty) {
            (true, _) => Self::CutOff,
            (false, true) => Self::Empty,
            (false, false) => Self::Done,
        }
    }
}

/// A host's offer of a turn to one of its person's devices.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TurnOffer {
    pub agent_id: AgentId,
    pub turn: u32,
    pub reason: TurnOfferReason,
}

/// What `claimTurn`, `takeOverTurn` and a remote `resumeTurn` answer: the
/// lease, and the whole context to start from. On the wire the context
/// goes as a blob.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TurnClaim {
    pub lease: LeaseId,
    pub context: TurnContext,
    /// Who the host knows the claimant as. Steps marked as theirs keep
    /// their provider state (protocol §9.10); every other step's is dropped.
    #[serde(default)]
    pub you: MemberId,
    /// The index the turn's next step takes: steps already recorded, from
    /// earlier in a turn that was paused or taken over.
    #[serde(default)]
    pub step: u32,
}

/// The turn commands of protocol §12.6, as a loop owner's Muon sends them.
/// Every one but the claims needs the lease.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(
    tag = "method",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum TurnCommand {
    /// Take an offered turn. Answers a [`TurnClaim`].
    ClaimTurn {
        agent_id: AgentId,
        turn: u32,
    },
    /// Continue a paused or waiting turn on the sender's account. Answers a [`TurnClaim`].
    TakeOverTurn {
        agent_id: AgentId,
        turn: u32,
    },
    /// The loop owner resumes their own paused turn. The same wire shape as
    /// the thread command `resumeTurn`; the host serves it here when the
    /// thread's turn is paused in `members` mode. Answers a [`TurnClaim`].
    ResumeTurn {
        agent_id: AgentId,
    },
    /// What's new since `after`. Answers a [`TurnContext`].
    TurnContext {
        lease: LeaseId,
        after: u64,
    },
    Step {
        lease: LeaseId,
        #[serde(flatten)]
        step: Step,
    },
    /// Answers a [`ToolCallResult`], once the call has run.
    ToolCall {
        lease: LeaseId,
        #[serde(flatten)]
        call: ToolCallRequest,
    },
    /// A call of the latest step the loop won't send (its input wasn't
    /// valid JSON, or the reply was cut off mid-call): the host records
    /// `error` as its result, so every call has one.
    RefuseCall {
        lease: LeaseId,
        call_id: String,
        error: String,
    },
    /// The model answered without tool calls: whether the turn goes on
    /// (messages arrived meanwhile, a task left in progress, a stop hook's
    /// objection, an empty reply to nudge). Answers `{ "goesOn": bool }`.
    GoesOn {
        lease: LeaseId,
        cut_off: bool,
        /// The reply was empty, right after tool results.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        empty: bool,
    },
    PauseTurn {
        lease: LeaseId,
        reason: PauseReason,
    },
    EndTurn {
        lease: LeaseId,
        stop: TurnEnd,
    },
    /// Sent as the one-way `stream` message, never as a call.
    Stream {
        lease: LeaseId,
        #[serde(flatten)]
        delta: StreamDelta,
    },
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn turn_commands_have_the_wire_shape_of_the_protocol() {
        let step = TurnCommand::Step {
            lease: "l_1".into(),
            step: Step {
                index: 2,
                content: vec![json!({ "type": "text", "text": "Done" })],
                model: "anthropic:claude".into(),
                usage: Usage::default(),
            },
        };
        let wire = serde_json::to_value(&step).unwrap();
        assert_eq!(wire["method"], "step");
        assert_eq!(wire["lease"], "l_1");
        assert_eq!(wire["index"], 2);
        assert_eq!(serde_json::from_value::<TurnCommand>(wire).unwrap(), step);

        let stream = TurnCommand::Stream {
            lease: "l_1".into(),
            delta: StreamDelta {
                kind: StreamedKind::Thinking,
                text: "Hm".into(),
            },
        };
        let wire = serde_json::to_value(&stream).unwrap();
        assert_eq!(
            wire,
            json!({ "method": "stream", "lease": "l_1", "kind": "thinking", "delta": "Hm" })
        );
        assert_eq!(serde_json::from_value::<TurnCommand>(wire).unwrap(), stream);
    }
}
