//! Extensions: folders with a `muon-extension.json` manifest that add skills,
//! instructions, providers, MCP servers, commands, settings, themes, editor
//! themes, previews, permission presets and sandboxed UI. See docs/extensions-design.md; §18
//! lists this contract as built.
//!
//! This crate is the package contract: manifests, validation, installing,
//! and the [`EffectiveSet`] of the extensions active in a project, which the
//! engine reads every contribution from. muon-core keeps the registry of
//! what's installed, the marketplace and settings migration. First-party
//! features ship the same way, as bundled `muon.*` extensions in the app's
//! resources.

use muon_chamber as chamber;
use muon_harness::{hooks, mcp, permissions, provider, skills};
use muon_protocol as protocol;

pub mod capabilities;
mod claude_plugin;
pub mod contributions;
mod editor_themes;
pub mod effective;
mod extension;
pub mod external_agents;
pub mod install;
pub mod layout;
pub mod manifest;
pub mod runner_profiles;
pub mod settings;
pub mod sharing;
pub mod state;
mod subst;
pub mod user_mcp;
pub mod validate;
mod watch;
pub mod when;

pub use effective::EffectiveSet;
pub use extension::Extension;
pub use sharing::MAX_DAILY_BUDGET;
pub use state::{DevLink, Installed, Overrides, State, Toggle, recommendations};
pub use user_mcp::ID as USER_MCP;
pub use validate::is_server_name;
pub use watch::DevWatcher;

/// Permissions a code extension may declare in its manifest (§8, §19),
/// besides the `network:` and `hooks:` families. Mirrored as `CodePermission`
/// in src/lib/extension-host-api.ts.
pub const CODE_PERMISSIONS: &[&str] = &[
    "agents:read",
    "transcripts:read",
    "agents:write",
    "agents:control",
    "files:read",
    "files:write",
    "shell",
    "settings:write",
    "clipboard:write",
    "threads:organize",
    "notifications",
];

/// Redirects an extension's or a marketplace's fetch follows at most.
pub const MAX_REDIRECTS: usize = 5;

/// Followed by one exact origin (`network:https://api.acme.dev`) or `*`.
pub const NETWORK_PERMISSION_PREFIX: &str = "network:";

/// Followed by a [`HookEvent`](crate::protocol::HookEvent) name (`hooks:PreToolUse`) or `*`.
pub const HOOKS_PERMISSION_PREFIX: &str = "hooks:";

/// Followed by the name of an environment variable the manifest reads with
/// `${env:NAME}` (or a provider's or external agent's `env` auth).
pub const ENV_PERMISSION_PREFIX: &str = "env:";

/// Where a frame loads an extension file from. The `muon-ext` scheme handler
/// serves it through `Engine::extension_asset`.
pub fn asset_url(id: &str, version: &str, path: &str) -> String {
    // WebView2 only routes custom schemes through `http://<scheme>.localhost`.
    if cfg!(windows) {
        format!("http://muon-ext.localhost/{id}/{version}/{path}")
    } else {
        format!("muon-ext://localhost/{id}/{version}/{path}")
    }
}

/// A file served to an extension frame.
#[derive(Debug, Clone)]
pub struct ExtensionAsset {
    pub bytes: Vec<u8>,
    pub mime: &'static str,
}
