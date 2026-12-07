//! Muon's agent harness, with no UI, store or git. Give [`run_loop`] a [`TurnHost`] (context,
//! tool calls, recorded steps) and a [`LoopAgent`] (options, the model registry, settings, where
//! news goes), and it runs a turn. The tools, permissions, MCP and hooks a host answers tool calls
//! with live here too; muon-core is one such host.

use muon_io::{http_guard, net};
use muon_protocol as protocol;

mod agent_loop;
pub mod assets;
pub mod attachments;
pub mod child_env;
pub mod compaction;
pub mod hooks;
pub mod image_fit;
pub mod mcp;
pub mod pending;
pub mod permissions;
pub mod processes;
pub mod provider;
pub mod routing;
pub mod skills;
mod step_stream;
pub mod task_list;
pub mod tools;
pub mod turns;

pub use agent_loop::{LoopAgent, LoopError, LoopSettings, run_loop};
pub use turns::TurnHost;
