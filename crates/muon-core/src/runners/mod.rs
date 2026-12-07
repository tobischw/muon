//! Runners: where threads run (docs/remote-runners.md). The desktop's
//! [`Hub`] reaches each runner through a [`transport::Transport`]: the
//! engine in this process, or a [`Host`] serving one over HTTP elsewhere.

mod addresses;
pub mod auth;
mod avatars;
mod connection;
mod desktop_host;
pub(crate) mod dispatch;
mod git_sync;
mod host;
mod http;
mod hub;
mod in_process;
pub mod journal;
mod keep_awake;
mod link;
mod mirror;
mod offers;
mod presence;
mod registry;
pub mod shared;
mod sharing;
pub mod transport;
mod turn_link;

pub use desktop_host::DesktopHost;
pub use host::Host;
pub use http::Http;
pub use hub::Hub;
pub use registry::RunnerEntry;
pub use muon_protocol::runner as wire;
pub use sharing::preview_invite;
pub use wire::Command;
