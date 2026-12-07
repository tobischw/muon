//! Muon's agent engine.
//!
//! [`Engine`] is the whole public surface: the UI layer calls its methods and
//! receives every change as an [`Envelope`] through an [`EventSink`].

mod assets;
mod attachments;
pub mod avatar;
pub mod build_info;
pub mod chamber;
pub mod dock;
mod engine;
mod extensions;
mod git;
mod history;
mod hooks;
mod layout;
mod managed;
mod mcp;
mod memory;
mod permissions;
mod preferences;
pub mod profile;
mod prompt;
mod provider;
pub mod runners;
mod runtimes;
mod skills;
mod store;
mod tools;

use muon_harness::{child_env, image_fit, pending, processes};
use muon_io::{http_guard, net};
pub use muon_protocol as protocol;

/// The seam between the agent loop and the project a turn works on (docs/multiplayer/plan.md).
pub use engine::turns;
pub use engine::{Engine, EventSink, NewMessage, NewThread};
pub use extensions::ExtensionAsset;
pub use protocol::Envelope;
pub use store::Store;
