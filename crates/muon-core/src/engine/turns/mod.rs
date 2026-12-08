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

pub use crate::protocol::turn::{
    LeaseId, ReplyEnd, Step, StreamDelta, ToolCallRequest, ToolCallResult, TurnClaim,
    TurnCommand, TurnContext, TurnEnd, TurnOffer,
};
pub use crate::protocol::{PauseReason, TurnOfferReason};
pub(crate) use engine::{Gate, Turns, remote_author, run_remote, wait_for_author};
pub use muon_harness::turns::{KEEP_FROM, TurnHost, append_step, is_marker};
pub use offer::TurnNews;
#[cfg(test)]
pub(crate) use remote::Retry;

pub(crate) mod local;
pub(crate) use local::LocalTurnHost;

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
