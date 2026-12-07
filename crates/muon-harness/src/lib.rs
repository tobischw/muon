//! Muon's agent harness, with no UI, store or git.

use muon_io::{http_guard, net};
use muon_protocol as protocol;

pub mod assets;
pub mod attachments;
pub mod child_env;
pub mod hooks;
pub mod image_fit;
pub mod mcp;
pub mod pending;
pub mod permissions;
pub mod processes;
pub mod provider;
pub mod skills;
pub mod tools;
