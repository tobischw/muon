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
use serde_json::Value;

use crate::provider::RejectedBlock;

pub use crate::protocol::turn::{
    LeaseId, Step, StreamDelta, ToolCallRequest, ToolCallResult, TurnClaim, TurnCommand,
    TurnContext, TurnEnd, TurnOffer,
};
pub use crate::protocol::{PauseReason, TurnOfferReason};
pub(crate) use engine::{Gate, Turns, remote_author, run_remote, wait_for_author};
pub use offer::TurnNews;
#[cfg(test)]
pub(crate) use remote::Retry;

pub(crate) mod local;
pub(crate) use local::LocalTurnHost;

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
