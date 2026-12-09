//! `muon-extension.json` as written (§4, §6). Unknown keys are errors so
//! typos surface; rules serde can't express live in `validate.rs`.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::external_agents::ExternalAgentDecl;
use super::runner_profiles::RunnerProfileDecl;
use super::sharing::{SharingPresetDecl, TeamDecl};
use crate::protocol::{
    Activation, BuiltinPreview, CommandCwd, HookEvent, InstructionRole, LayoutSpec, MenuKind,
    PanelPlacement, PanelScope, PreviewPriority, ThemeAppearance,
};
use crate::provider::ModelProfile;

pub use crate::mcp::McpServerDecl;

pub const FILE_NAME: &str = "muon-extension.json";

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct Manifest {
    #[serde(rename = "$schema", default, skip_serializing_if = "Option::is_none")]
    pub schema: Option<String>,
    pub manifest_version: u32,
    pub id: String,
    pub version: String,
    pub engines: Engines,
    pub display_name: String,
    pub description: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
    pub categories: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub keywords: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub publisher: Option<Publisher>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub license: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub repository: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub homepage: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub readme: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub changelog: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub main: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub activation: Option<Activation>,
    /// Whether the `muon-ext` scheme links the SDK's `muon.css` into the
    /// extension's pages. Read by the scheme handler.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub styles: Option<FrameStyles>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub permissions: Vec<String>,
    /// Ids of extensions this one replaces, e.g. a sample that became a
    /// built-in. Only bundled extensions may say so; an installed copy of a
    /// superseded id is turned off with a hint to uninstall it.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub supersedes: Vec<String>,
    pub contributes: Contributes,
}

impl Manifest {
    /// The part of the id after the dot.
    pub fn name(&self) -> &str {
        self.id.split_once('.').map_or(&self.id, |(_, name)| name)
    }

    /// The part of the id before the dot.
    pub fn publisher_id(&self) -> &str {
        self.id
            .split_once('.')
            .map_or("", |(publisher, _)| publisher)
    }
}

/// `muon` (the default) links the SDK stylesheet into every page; `none`
/// leaves the pages' styles entirely to the extension.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum FrameStyles {
    Muon,
    None,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Engines {
    pub muon: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct Publisher {
    pub display_name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase", default)]
pub struct Contributes {
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub skills: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub instructions: Vec<InstructionDecl>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub writing_styles: Vec<WritingStyleDecl>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub providers: Vec<String>,
    /// Which model serves each smart-models tier (docs/model-routing.md).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub model_profiles: Vec<ModelProfile>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub mcp_servers: BTreeMap<String, McpServerDecl>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub provider_tools: Vec<ProviderToolDecl>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub commands: Vec<CommandDecl>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub settings: Vec<SettingDecl>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub themes: Vec<ThemeDecl>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub editor_themes: Vec<EditorThemeDecl>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub previews: Vec<PreviewDecl>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub permission_presets: Vec<PresetDecl>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub layout_profiles: Vec<LayoutProfileDecl>,
    /// Ways to share a project in one pick (docs/multiplayer/teams.md).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub sharing_presets: Vec<SharingPresetDecl>,
    /// An organization's relays, servers and sharing defaults.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub teams: Vec<TeamDecl>,
    /// Defaults for setting up `muon-runner` (docs/remote-runners.md §15).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub runner_profiles: Vec<RunnerProfileDecl>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub hooks: BTreeMap<HookEvent, Vec<HookGroupDecl>>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub composer_actions: Vec<ComposerActionDecl>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub task_list_actions: Vec<TaskListActionDecl>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub status_items: Vec<StatusItemDecl>,
    /// Items in Muon's context menus, each running one of the extension's commands.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub menus: BTreeMap<MenuKind, Vec<MenuItemDecl>>,
    /// Marks the extension may show on thread rows (`muon.ui.setThreadMark`).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub thread_marks: Vec<ThreadMarkDecl>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub panels: Vec<PanelDecl>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub external_agents: Vec<ExternalAgentDecl>,
}

impl Contributes {
    pub fn is_empty(&self) -> bool {
        self.skills.is_empty()
            && self.instructions.is_empty()
            && self.writing_styles.is_empty()
            && self.providers.is_empty()
            && self.model_profiles.is_empty()
            && self.mcp_servers.is_empty()
            && self.provider_tools.is_empty()
            && self.commands.is_empty()
            && self.settings.is_empty()
            && self.themes.is_empty()
            && self.editor_themes.is_empty()
            && self.previews.is_empty()
            && self.permission_presets.is_empty()
            && self.layout_profiles.is_empty()
            && self.sharing_presets.is_empty()
            && self.teams.is_empty()
            && self.runner_profiles.is_empty()
            && self.hooks.is_empty()
            && self.composer_actions.is_empty()
            && self.task_list_actions.is_empty()
            && self.status_items.is_empty()
            && self.menus.is_empty()
            && self.thread_marks.is_empty()
            && self.panels.is_empty()
            && self.external_agents.is_empty()
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct InstructionDecl {
    pub id: String,
    pub file: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub roles: Option<Vec<InstructionRole>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub when: Option<When>,
}

impl InstructionDecl {
    pub fn roles(&self) -> Vec<InstructionRole> {
        self.roles
            .clone()
            .unwrap_or_else(|| vec![InstructionRole::Thread, InstructionRole::Subagent])
    }
}

/// Include an instruction only while one of the extension's own settings
/// has a value.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct When {
    pub setting: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub equals: Option<Value>,
}

impl When {
    pub fn expected(&self) -> Value {
        self.equals.clone().unwrap_or(Value::Bool(true))
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct WritingStyleDecl {
    pub id: String,
    pub title: String,
    pub description: String,
    pub file: String,
}

/// A tool the model provider runs itself, by its generic name (`webSearch`,
/// `webFetch`), optionally with the extension's own settings that hold its
/// options.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(untagged)]
pub enum ProviderToolDecl {
    Name(String),
    WithOptions(ProviderToolOptions),
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct ProviderToolOptions {
    pub name: String,
    /// Keys of the extension's own settings: an integer setting for the
    /// per-turn limit, string lists for the domains.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_uses: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub allowed_domains: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub blocked_domains: Option<String>,
}

impl ProviderToolDecl {
    pub fn name(&self) -> &str {
        match self {
            Self::Name(name) => name,
            Self::WithOptions(options) => &options.name,
        }
    }

    pub fn options(&self) -> Option<&ProviderToolOptions> {
        match self {
            Self::Name(_) => None,
            Self::WithOptions(options) => Some(options),
        }
    }
}

/// Exactly one of `shell`, `prompt`, `panel` and `code` is set.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct CommandDecl {
    pub id: String,
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub category: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shell: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prompt: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub panel: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub code: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cwd: Option<CommandCwd>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub confirm: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub send: Option<bool>,
    /// Shown only while this holds (see `when.rs`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub when: Option<String>,
    /// `prompt` commands only: offered as `/<slash>` in the composer.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub slash: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SettingType {
    Boolean,
    Integer,
    Number,
    String,
    Enum,
    StringList,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct SettingDecl {
    pub key: String,
    pub title: String,
    pub description: String,
    #[serde(rename = "type")]
    pub kind: SettingType,
    pub default: Value,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub multiline: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub options: Option<Vec<SettingOptionDecl>>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct SettingOptionDecl {
    pub value: String,
    pub label: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct ThemeDecl {
    pub id: String,
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub light: Option<ThemeVariantDecl>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dark: Option<ThemeVariantDecl>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct ThemeVariantDecl {
    pub colors: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub editor: BTreeMap<String, String>,
}

/// A code editor theme in its own file: Monaco's theme format or a VS Code
/// color theme (see `editor_themes.rs`).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct EditorThemeDecl {
    pub id: String,
    pub title: String,
    pub appearance: ThemeAppearance,
    pub path: String,
}

/// A mapping (`as`) or a code preview (`entry`), never both.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct PreviewDecl {
    pub extensions: Vec<String>,
    #[serde(rename = "as", default, skip_serializing_if = "Option::is_none")]
    pub renderer: Option<BuiltinPreview>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub language: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub entry: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub priority: Option<PreviewPriority>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct PresetDecl {
    pub id: String,
    pub title: String,
    pub description: String,
    pub commands: Vec<String>,
    #[serde(default)]
    pub allow_edits: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detect: Option<Detect>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct Detect {
    pub file_exists: String,
}

/// A dock layout the UI can suggest and the user apply (`layoutProfiles`).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct LayoutProfileDecl {
    pub id: String,
    pub title: String,
    /// One line on what it changes.
    pub description: String,
    pub spec: LayoutSpec,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detect: Option<LayoutDetect>,
}

/// Files that mark a project the profile suits; any one of them is enough.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct LayoutDetect {
    pub files: Vec<String>,
}

/// Claude Code's `hooks.json` group: a matcher and the commands it runs.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct HookGroupDecl {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub matcher: Option<String>,
    pub hooks: Vec<HookCommandDecl>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct HookCommandDecl {
    #[serde(rename = "type")]
    pub kind: String,
    pub command: String,
    /// Seconds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timeout: Option<u64>,
    /// `PreToolUse` only: when the hook can't run, deny the calls whose
    /// input field (key) matches one of the regexes (value); the rest
    /// proceed. See [`crate::hooks::FailClosed`].
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub fail_closed: BTreeMap<String, Vec<String>>,
    /// The command stays running and answers one input per line, instead
    /// of starting for every call. See `muon_harness::hooks::served`.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub persistent: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct ComposerActionDecl {
    pub command: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct TaskListActionDecl {
    pub command: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct MenuItemDecl {
    pub command: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub when: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct ThreadMarkDecl {
    pub id: String,
    pub icon: String,
    pub tooltip: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct StatusItemDecl {
    pub id: String,
    pub tooltip: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub command: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct PanelDecl {
    pub id: String,
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
    pub entry: String,
    pub scope: PanelScope,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub placement: Option<PanelPlacement>,
}

/// An npm-style range (`>=0.2.0 <0.4.0`, `^1.2`, `1.x || 2.x`) as the
/// alternatives it allows. Comparators may be separated by spaces or commas.
pub fn version_range(range: &str) -> Result<Vec<semver::VersionReq>, semver::Error> {
    range
        .split("||")
        .map(|set| {
            let comparators: Vec<&str> = set
                .split(|c: char| c.is_whitespace() || c == ',')
                .filter(|part| !part.is_empty())
                .collect();
            if comparators.is_empty() {
                Ok(semver::VersionReq::STAR)
            } else {
                semver::VersionReq::parse(&comparators.join(", "))
            }
        })
        .collect()
}

/// Parse a manifest. The error names the field, e.g.
/// `contributes.themes[0]: unknown field "colour"`.
pub fn parse(text: &str) -> Result<Manifest, String> {
    let deserializer = &mut serde_json::Deserializer::from_str(text);
    serde_path_to_error::deserialize(deserializer).map_err(|e| {
        let path = e.path().to_string();
        let inner = e.into_inner();
        if path == "." {
            inner.to_string()
        } else {
            format!("{path}: {inner}")
        }
    })
}
