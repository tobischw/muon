//! What's installed and where it's enabled, on disk (§10):
//! `extensions/state.json`, the per-project overrides in
//! `projects/<project>/extensions.json`, and the recommendations a team
//! commits in `<repo>/.muon/extensions.json`.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};

use crate::protocol::{ExtensionSource, Millis, ProjectOverride};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct State {
    pub version: u32,
    #[serde(default)]
    pub safe_mode: bool,
    #[serde(default)]
    pub installed: BTreeMap<String, Installed>,
    /// Linked development folders, in the order they were added.
    #[serde(default)]
    pub dev: Vec<DevLink>,
    /// Only bundled extensions that were switched off or on; the rest are on.
    #[serde(default)]
    pub bundled: BTreeMap<String, Toggle>,
}

impl Default for State {
    fn default() -> Self {
        Self {
            version: 1,
            safe_mode: false,
            installed: BTreeMap::new(),
            dev: Vec::new(),
            bundled: BTreeMap::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Installed {
    pub version: String,
    pub enabled: bool,
    pub installed_at: Millis,
    pub source: ExtensionSource,
    /// Permission ids the user consented to (§18).
    #[serde(default)]
    pub granted: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DevLink {
    pub path: String,
    pub enabled: bool,
    /// The id it had when last loaded, so it can be named while the folder
    /// is missing or broken.
    pub id: String,
    /// Capability ids the user approved when linking it, or after a reload
    /// added some. Anything else it declares keeps it off until approved.
    #[serde(default)]
    pub granted: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Toggle {
    pub enabled: bool,
}

impl State {
    pub fn path(extensions_dir: &Path) -> PathBuf {
        extensions_dir.join("state.json")
    }

    /// The saved state; a missing or unreadable file means nothing installed.
    pub fn load(extensions_dir: &Path) -> Self {
        read(&Self::path(extensions_dir)).unwrap_or_default()
    }

    pub fn save(&self, extensions_dir: &Path) -> Result<()> {
        write(&Self::path(extensions_dir), self)
    }
}

/// A project's own choices, overriding global enablement on this machine.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Overrides {
    #[serde(default)]
    pub enabled: Vec<String>,
    #[serde(default)]
    pub disabled: Vec<String>,
}

impl Overrides {
    pub fn load(path: &Path) -> Self {
        read(path).unwrap_or_default()
    }

    pub fn save(&self, path: &Path) -> Result<()> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        write(path, self)
    }

    pub fn of(&self, id: &str) -> Option<ProjectOverride> {
        if self.disabled.iter().any(|d| d == id) {
            Some(ProjectOverride::Disabled)
        } else if self.enabled.iter().any(|e| e == id) {
            Some(ProjectOverride::Enabled)
        } else {
            None
        }
    }

    pub fn set(&mut self, id: &str, enabled: bool) {
        self.enabled.retain(|e| e != id);
        self.disabled.retain(|d| d != id);
        let list = if enabled {
            &mut self.enabled
        } else {
            &mut self.disabled
        };
        list.push(id.to_owned());
    }

    pub fn forget(&mut self, id: &str) -> bool {
        let before = self.enabled.len() + self.disabled.len();
        self.enabled.retain(|e| e != id);
        self.disabled.retain(|d| d != id);
        before != self.enabled.len() + self.disabled.len()
    }
}

/// Ids a repository's `.muon/extensions.json` recommends.
pub fn recommendations(project_dir: &Path) -> Vec<String> {
    #[derive(Deserialize)]
    struct File {
        #[serde(default)]
        recommendations: Vec<String>,
    }
    read::<File>(&project_dir.join(".muon/extensions.json"))
        .map(|f| f.recommendations)
        .unwrap_or_default()
}

fn read<T: serde::de::DeserializeOwned>(path: &Path) -> Option<T> {
    let text = std::fs::read_to_string(path).ok()?;
    serde_json::from_str(&text)
        .inspect_err(|e| tracing::warn!("ignoring unreadable {}: {e}", path.display()))
        .ok()
}

/// Through a temp file and a rename, so a crash never leaves half a file.
fn write<T: Serialize>(path: &Path, value: &T) -> Result<()> {
    let dir = path.parent().context("no parent folder")?;
    std::fs::create_dir_all(dir)?;
    let tmp = dir.join(format!(".state.{}.tmp", uuid::Uuid::new_v4().simple()));
    let mut text = serde_json::to_string_pretty(value)?;
    text.push('\n');
    std::fs::write(&tmp, text)
        .and_then(|()| std::fs::rename(&tmp, path))
        .inspect_err(|_| {
            let _ = std::fs::remove_file(&tmp);
        })
        .with_context(|| format!("cannot write {}", path.display()))
}
