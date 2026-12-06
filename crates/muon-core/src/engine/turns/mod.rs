//! The seam between the agent loop and the project a turn works on
//! (docs/multiplayer/plan.md §1, R6).
//!
//! The loop calls the model, routes, compacts and runs subagents. Everything
//! that touches the project (building the context, running a tool call with
//! its permission check, recording steps) goes through a [`TurnHost`]: this
//! engine for a local turn, or a Chamber host for a turn a person's Muon runs
//! in a shared project's `members` mode (protocol §9). A [`TurnLink`] carries
//! a remote turn's commands to its host.

mod engine;
mod lease;
#[cfg(test)]
mod loopback;
mod offer;
mod provider_state;
mod remote;
mod schema;
mod serve;

use anyhow::Result;
use async_trait::async_trait;
use bytes::Bytes;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::protocol::{AgentId, MemberId, StreamedKind, Usage};
use crate::provider::RejectedBlock;

pub use crate::protocol::{PauseReason, TurnOfferReason};
pub(crate) use engine::{Gate, Turns, remote_author, run_remote, wait_for_author};
pub use offer::TurnNews;
#[cfg(test)]
pub(crate) use remote::Retry;

pub(crate) mod local;
pub(crate) use local::LocalTurnHost;

/// A turn's lease: who may run it right now (protocol §9.4). Given out by
/// the host, opaque to everyone else.
pub type LeaseId = String;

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

/// How a client's remote turns reach their host. WP5 implements it on the
/// hub's connection.
#[async_trait]
pub trait TurnLink: Send + Sync {
    /// One turn command; the host's answer as JSON.
    async fn call(&self, cmd: TurnCommand) -> Result<Value>;
    /// A blob the host announced in an answer, such as a turn's context.
    async fn blob(&self, id: u32) -> Result<Bytes>;
    /// One-way: a live delta for the turn `lease` holds.
    fn stream(&self, lease: &str, delta: StreamDelta);
}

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
    /// objection). Answers `{ "goesOn": bool }`.
    GoesOn {
        lease: LeaseId,
        cut_off: bool,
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
