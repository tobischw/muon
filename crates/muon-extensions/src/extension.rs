//! One extension Muon knows about, as the registry found it.

use std::path::PathBuf;
use std::sync::Arc;

use super::subst;
use super::validate::{Header, Package};
use crate::protocol::{ExtensionSource, Millis};

/// One extension Muon knows about, valid or not.
#[derive(Debug, Clone)]
pub struct Extension {
    pub id: String,
    pub source: ExtensionSource,
    pub dir: PathBuf,
    /// The valid package, or what could be read of a broken one.
    pub package: Result<Arc<Package>, Header>,
    /// Load errors; any makes the whole extension inactive.
    pub problems: Vec<String>,
    /// A dev folder (or installed folder) that's gone.
    pub missing: bool,
    pub enabled_globally: bool,
    /// Permission ids the user consented to. Bundled extensions are trusted
    /// with everything they declare.
    pub granted: Vec<String>,
    /// A dev extension's capabilities the user hasn't approved yet (it
    /// gained them on a reload, or was linked before links asked). It stays
    /// off until they're approved.
    pub pending_permissions: Vec<String>,
    pub reloaded_at: Option<Millis>,
}

impl Extension {
    /// The package, when it's valid and compatible with this Muon.
    pub fn usable(&self) -> Option<&Package> {
        let package = self.package.as_deref().ok()?;
        (self.problems.is_empty() && package.incompatible.is_none() && !self.missing)
            .then_some(package)
    }

    pub fn is_bundled(&self) -> bool {
        self.source == ExtensionSource::Bundled
    }

    /// The environment its shell commands get: `MUON_EXTENSION_PATH` and a
    /// `MUON_SETTING_*` variable per own setting, from `settings` or the
    /// default. Shell text itself is never substituted (see `subst`).
    pub fn shell_env(
        &self,
        settings: &serde_json::Map<String, serde_json::Value>,
    ) -> Vec<(String, String)> {
        let declared = self
            .package
            .as_deref()
            .ok()
            .map(|p| p.manifest.contributes.settings.as_slice())
            .unwrap_or_default();
        subst::shell_env(
            declared.iter().map(|s| (s.key.as_str(), &s.default)),
            settings,
            &self.dir,
        )
    }

    pub fn display_name(&self) -> String {
        match &self.package {
            Ok(p) => p.manifest.display_name.clone(),
            Err(h) => h.display_name.clone().unwrap_or_else(|| self.id.clone()),
        }
    }
}
