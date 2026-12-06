//! Extensions: folders with a `muon-extension.json` manifest that add skills,
//! instructions, providers, MCP servers, commands, settings, themes, editor
//! themes, previews, permission presets and sandboxed UI. See docs/extensions-design.md; §18
//! lists this contract as built.
//!
//! The engine holds a [`Registry`] (everything installed, replaced whole on
//! any change), asks it for the [`EffectiveSet`] of a project, and reads
//! every contribution from that. First-party features ship the same way, as
//! bundled `muon.*` extensions in the app's resources.

pub mod capabilities;
pub mod external_agents;
mod claude_plugin;
mod contributions;
mod editor_themes;
mod effective;
pub mod install;
pub mod manifest;
pub mod marketplace;
pub mod migration;
mod registry;
mod runner_profiles;
mod sharing;
mod state;
mod subst;
mod summary;
pub mod user_mcp;
mod validate;
mod watch;

pub use claude_plugin::muon_matcher as claude_matcher;
pub use effective::{EffectiveSet, ExtensionProvider, ExtensionSkillRoot};
pub use registry::{Extension, Registry};
pub use sharing::MAX_DAILY_BUDGET;
pub use state::{DevLink, Installed, Overrides, State, Toggle, recommendations};
pub use user_mcp::ID as USER_MCP;
pub(crate) use validate::is_server_name;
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
