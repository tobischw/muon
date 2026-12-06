//! Discovery and enablement: bundled extensions from the app's resources,
//! installed ones under `~/.muon/extensions/<id>@<version>/` and linked
//! development folders. A registry is an immutable snapshot; any change
//! loads a new one with a higher generation.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use anyhow::{Result, anyhow, bail};

use super::capabilities::{self, COMMAND_HOOKS_PREFIX, base_id};
use super::contributions;
use super::effective::{self, EffectiveSet};
use super::state::{Overrides, State};
use super::validate::{self, Author, Header, Package, camel_name};
use super::{ExtensionAsset, HOOKS_PERMISSION_PREFIX, USER_MCP, install, subst};
use crate::preferences::Additions;
use crate::protocol::{EnumOption, ExtensionSource, Millis, ProjectId, ThemeAppearance, now_ms};
use crate::store::Store;

/// Launching with `MUON_SAFE_MODE=1` loads only bundled extensions.
const SAFE_MODE_ENV: &str = "MUON_SAFE_MODE";

pub struct Registry {
    generation: u64,
    store: Arc<Store>,
    bundled_dir: PathBuf,
    state: State,
    extensions: Vec<Extension>,
    /// What the globally enabled extensions add to settings.
    global_additions: Additions,
}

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

impl Registry {
    pub fn load(store: Arc<Store>, bundled_dir: &Path, generation: u64) -> Self {
        let extensions_dir = store.extensions_dir();
        let state = State::load(&extensions_dir);
        let mut extensions = bundled(bundled_dir, &state);
        extensions.extend(installed(&extensions_dir, &state));
        extensions.extend(dev(&state));
        let mut extensions = without_shadowed(extensions);
        let superseded = flag_superseded(&mut extensions);
        flag_setting_clashes(&mut extensions, &superseded);
        flag_built_in_provider_ids(&mut extensions);
        let mut registry = Self {
            generation,
            store,
            bundled_dir: bundled_dir.to_path_buf(),
            state,
            extensions,
            global_additions: Additions::default(),
        };
        let active = registry.active(&Overrides::default());
        registry.global_additions = registry.additions(&active);
        registry
    }

    /// This registry loaded again from disk, one generation later.
    pub fn reloaded(&self) -> Self {
        Self::load(self.store.clone(), &self.bundled_dir, self.generation + 1)
    }

    /// Increases whenever the installed set, enablement or a dev extension
    /// changes. Sent with `EngineEvent::ExtensionsChanged`.
    pub fn generation(&self) -> u64 {
        self.generation
    }

    pub fn safe_mode(&self) -> bool {
        self.state.safe_mode || std::env::var(SAFE_MODE_ENV).is_ok_and(|v| v == "1")
    }

    pub fn state(&self) -> &State {
        &self.state
    }

    /// The organization's managed settings, with the extensions it installs.
    pub fn managed(&self) -> &crate::managed::Managed {
        self.store.managed()
    }

    /// Bundled, then installed (in install order), then dev extensions.
    pub fn extensions(&self) -> &[Extension] {
        &self.extensions
    }

    pub fn extension(&self, id: &str) -> Option<&Extension> {
        self.extensions.iter().find(|e| e.id == id)
    }

    pub fn overrides(&self, project: Option<&ProjectId>) -> Overrides {
        project
            .map(|p| Overrides::load(&self.store.project_extensions_path(p)))
            .unwrap_or_default()
    }

    /// Whether `ext` contributes in a project with `overrides`: safe mode
    /// first, then the project's override, then the global flag.
    pub fn is_active(&self, ext: &Extension, overrides: &Overrides) -> bool {
        if ext.usable().is_none() || (self.safe_mode() && !ext.is_bundled()) {
            return false;
        }
        match overrides.of(&ext.id) {
            Some(o) => o == crate::protocol::ProjectOverride::Enabled,
            None => ext.enabled_globally,
        }
    }

    /// What global settings know about: the globally enabled extensions'
    /// settings, writing styles and themes.
    pub fn global_additions(&self) -> &Additions {
        &self.global_additions
    }

    /// The extensions active in `project` (or globally, with `None`) after
    /// safe mode, the project's overrides and global enablement apply.
    /// Threads capture it when they start, so their prompt and tools stay
    /// byte-stable. Reads settings.json, so `when` conditions and
    /// `${setting:}` values are current.
    pub fn effective(&self, project: Option<&ProjectId>) -> Arc<EffectiveSet> {
        let active = self.active(&self.overrides(project));
        let additions = self.additions(&active);
        let prefs = self.store.load_prefs(&additions).prefs;
        // Only `user.mcp` reads secrets, so config.json is read only for it.
        let secrets = match active.iter().any(|e| e.id == USER_MCP) {
            true => self.store.config().mcp_secrets,
            false => Default::default(),
        };
        Arc::new(effective::build(&active, &prefs, &secrets, self.generation))
    }

    fn active(&self, overrides: &Overrides) -> Vec<&Extension> {
        self.extensions
            .iter()
            .filter(|e| self.is_active(e, overrides))
            .collect()
    }

    fn additions(&self, active: &[&Extension]) -> Additions {
        let mut additions = Additions::default();
        for ext in active {
            let Some(package) = ext.usable() else {
                continue;
            };
            let m = &package.manifest;
            additions.settings.extend(contributions::settings(package));
            additions
                .writing_styles
                .extend(m.contributes.writing_styles.iter().map(|s| EnumOption {
                    value: format!("{}/{}", m.id, s.id),
                    label: s.title.clone(),
                    description: s.description.clone(),
                }));
            additions
                .model_profiles
                .extend(m.contributes.model_profiles.iter().map(|p| EnumOption {
                    value: format!("{}/{}", m.id, p.id),
                    label: p.title.clone(),
                    description: p.description.clone(),
                }));
            additions
                .color_themes
                .extend(m.contributes.themes.iter().map(|t| EnumOption {
                    value: format!("{}/{}", m.id, t.id),
                    label: t.title.clone(),
                    description: String::new(),
                }));
            additions
                .editor_themes
                .extend(m.contributes.editor_themes.iter().map(|t| {
                    EnumOption {
                        value: format!("{}/{}", m.id, t.id),
                        label: t.title.clone(),
                        description: match t.appearance {
                            ThemeAppearance::Light => "Light",
                            ThemeAppearance::Dark => "Dark",
                        }
                        .into(),
                    }
                }));
        }
        for ext in &self.extensions {
            if active.iter().any(|a| a.id == ext.id) {
                continue;
            }
            if let Ok(package) = &ext.package {
                let name = package.manifest.display_name.clone();
                additions.inactive_keys.extend(
                    package
                        .manifest
                        .contributes
                        .settings
                        .iter()
                        .map(|s| (s.key.clone(), name.clone())),
                );
            }
        }
        additions
    }

    /// A file of a valid extension, for the `muon-ext` scheme. The path
    /// must stay inside the extension and may not cross a symlink.
    pub fn asset(&self, id: &str, version: &str, path: &str) -> Result<ExtensionAsset> {
        let ext = self
            .extension(id)
            .ok_or_else(|| anyhow!("There's no extension \"{id}\""))?;
        let package = ext
            .usable()
            .ok_or_else(|| anyhow!("\"{id}\" isn't loaded"))?;
        // A frame of a replaced version mustn't get the new version's files.
        if package.manifest.version != version {
            bail!(
                "\"{id}\" is version {}, not {version}",
                package.manifest.version
            );
        }
        let parts = validate::relative(path)
            .ok_or_else(|| anyhow!("\"{path}\" isn't inside the extension"))?;
        let mut full = ext.dir.clone();
        for part in parts {
            full.push(part);
            if full
                .symlink_metadata()
                .is_ok_and(|m| m.file_type().is_symlink())
            {
                bail!("\"{path}\" is a symlink");
            }
        }
        let bytes = std::fs::read(&full).map_err(|e| anyhow!("Can't read {path}: {e}"))?;
        Ok(ExtensionAsset {
            bytes,
            mime: mime(&full),
        })
    }
}

fn bundled(dir: &Path, state: &State) -> Vec<Extension> {
    let mut dirs: Vec<PathBuf> = std::fs::read_dir(dir)
        .map(|entries| {
            entries
                .filter_map(|e| Some(e.ok()?.path()))
                .filter(|p| p.is_dir())
                .collect()
        })
        .unwrap_or_else(|e| {
            tracing::error!(
                "can't read the bundled extensions in {}: {e}",
                dir.display()
            );
            Vec::new()
        });
    dirs.sort();
    dirs.into_iter()
        .map(|dir| {
            let folder = folder_name(&dir);
            let mut ext = loaded(dir, ExtensionSource::Bundled, true, &folder);
            ext.enabled_globally = state.bundled.get(&ext.id).is_none_or(|t| t.enabled);
            ext
        })
        .collect()
}

fn installed(extensions_dir: &Path, state: &State) -> Vec<Extension> {
    let mut entries: Vec<_> = state.installed.iter().collect();
    entries.sort_by_key(|(id, entry)| (entry.installed_at, (*id).clone()));
    entries
        .into_iter()
        .map(|(id, entry)| {
            let dir = install::package_dir(extensions_dir, id, &entry.version);
            let mut ext = loaded(dir, entry.source.clone(), false, id);
            if let Ok(package) = &ext.package
                && (package.manifest.id != *id || package.manifest.version != entry.version)
            {
                ext.problems.push(format!(
                    "The folder holds {} {}, not {id} {}",
                    package.manifest.id, package.manifest.version, entry.version
                ));
            }
            ext.id = id.clone();
            ext.enabled_globally = entry.enabled;
            let approved = with_detail_hashes(&entry.granted, &ext.granted);
            hold_unapproved(&mut ext, &approved);
            ext
        })
        .collect()
}

/// Grants recorded before capability ids carried a hash of their details
/// (`mcp:fetch` rather than `mcp:fetch#…`) cover the installed package as
/// it is: Muon unpacked it from what was consented to. Command hooks were
/// granted as `hooks:<Event>`.
fn with_detail_hashes(granted: &[String], package_ids: &[String]) -> Vec<String> {
    let mut approved = granted.to_vec();
    for id in package_ids {
        let base = base_id(id);
        let before = match base.strip_prefix(COMMAND_HOOKS_PREFIX) {
            Some(event) => format!("{HOOKS_PERMISSION_PREFIX}{event}"),
            None => base.to_owned(),
        };
        if base != id && granted.contains(&before) {
            approved.push(id.clone());
        }
    }
    approved
}

fn dev(state: &State) -> Vec<Extension> {
    state
        .dev
        .iter()
        .map(|link| {
            let dir = PathBuf::from(&link.path);
            let mut ext = loaded(
                dir,
                ExtensionSource::Dev {
                    path: link.path.clone(),
                },
                false,
                &link.id,
            );
            ext.enabled_globally = link.enabled;
            ext.reloaded_at = Some(now_ms());
            hold_unapproved(&mut ext, &link.granted);
            ext
        })
        .collect()
}

/// What a package declares beyond what the user approved isn't granted, and
/// keeps the extension off until approved: a dev folder can change at any
/// time, and an installed one must be what its consent covered.
fn hold_unapproved(ext: &mut Extension, approved: &[String]) {
    let (granted, pending): (Vec<String>, Vec<String>) = std::mem::take(&mut ext.granted)
        .into_iter()
        .partition(|id| approved.contains(id));
    ext.granted = granted;
    if pending.is_empty() {
        return;
    }
    let texts: Vec<String> = ext
        .package
        .as_deref()
        .ok()
        .map(capabilities::of_package)
        .unwrap_or_default()
        .into_iter()
        .filter(|c| pending.contains(&c.id))
        .map(|c| c.text)
        .collect();
    let how = match ext.source {
        ExtensionSource::Dev { .. } => "Off until you approve what it can now do",
        _ => "Off because it can do what you didn't approve; install it again to review",
    };
    ext.problems.push(format!("{how}: {}", texts.join("; ")));
    ext.pending_permissions = pending;
}

/// Load the folder; `fallback_id` names it when the manifest can't.
fn loaded(dir: PathBuf, source: ExtensionSource, bundled: bool, fallback_id: &str) -> Extension {
    let missing = !dir.is_dir();
    let author = match (&source, bundled) {
        (_, true) => Author::Bundled,
        (ExtensionSource::Managed, false) => Author::Muon,
        _ => Author::Other,
    };
    let (package, problems) = if missing {
        (
            Err(Header::default()),
            vec![format!("{} doesn't exist", dir.display())],
        )
    } else {
        match validate::load(&dir, author) {
            Ok(package) => (Ok(Arc::new(package)), Vec::new()),
            Err(failure) => (Err(failure.header), failure.problems),
        }
    };
    let id = match &package {
        Ok(p) => p.manifest.id.clone(),
        Err(h) => h.id.clone().unwrap_or_else(|| fallback_id.to_owned()),
    };
    // Bundled extensions are trusted with what they declare; installed and
    // dev ones get what the user consented to instead (set by the caller).
    let granted = match &package {
        Ok(p) => package_capability_ids(p),
        Err(_) => Vec::new(),
    };
    Extension {
        id,
        source,
        dir,
        package,
        problems,
        missing,
        enabled_globally: true,
        granted,
        pending_permissions: Vec::new(),
        reloaded_at: None,
    }
}

fn package_capability_ids(package: &Package) -> Vec<String> {
    capabilities::of_package(package)
        .into_iter()
        .map(|c| c.id)
        .collect()
}

fn folder_name(dir: &Path) -> String {
    dir.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// One extension per id: a dev folder shadows an installed copy, which
/// shadows a bundled one, so authors can work on what they've installed.
fn without_shadowed(extensions: Vec<Extension>) -> Vec<Extension> {
    let rank = |ext: &Extension| match ext.source {
        ExtensionSource::Dev { .. } => 2,
        ExtensionSource::Bundled => 0,
        _ => 1,
    };
    let mut winners: HashMap<String, usize> = HashMap::new();
    for (i, ext) in extensions.iter().enumerate() {
        match winners.get(&ext.id) {
            Some(&j) if rank(&extensions[j]) >= rank(ext) => {}
            _ => {
                winners.insert(ext.id.clone(), i);
            }
        }
    }
    extensions
        .into_iter()
        .enumerate()
        .filter(|(i, ext)| winners.get(&ext.id) == Some(i))
        .map(|(_, ext)| ext)
        .collect()
}

/// A sample that became a built-in (a bundled extension's `supersedes`)
/// would duplicate it, so an installed copy is turned off with a problem
/// that says to uninstall it. Returns the ids turned off.
fn flag_superseded(extensions: &mut [Extension]) -> Vec<String> {
    let replacements: HashMap<String, String> = extensions
        .iter()
        .filter(|e| e.is_bundled())
        .filter_map(|e| Some((e.usable()?, e.display_name())))
        .flat_map(|(package, name)| {
            package
                .manifest
                .supersedes
                .iter()
                .map(move |old| (old.clone(), name.clone()))
        })
        .collect();
    let mut superseded = Vec::new();
    // Dev links stay usable, so a sample's author can keep working on it.
    let installed = |e: &&mut Extension| {
        !matches!(
            e.source,
            ExtensionSource::Bundled | ExtensionSource::Dev { .. }
        )
    };
    for ext in extensions.iter_mut().filter(installed) {
        if let Some(name) = replacements.get(&ext.id) {
            ext.problems.push(format!(
                "Superseded by {name}, which is now built into Muon. This copy is turned off; uninstall it."
            ));
            superseded.push(ext.id.clone());
        }
    }
    superseded
}

/// Two publishers' extensions with the same name would share a settings
/// prefix (`a.tools` and `b.tools`); the later one gets a problem. A
/// superseded copy is off anyway, so it doesn't count.
fn flag_setting_clashes(extensions: &mut [Extension], superseded: &[String]) {
    let mut owners: HashMap<String, String> = HashMap::new();
    for ext in extensions.iter_mut() {
        if superseded.contains(&ext.id) {
            continue;
        }
        let Ok(package) = &ext.package else { continue };
        if package.manifest.contributes.settings.is_empty() {
            continue;
        }
        let prefix = camel_name(package.manifest.name());
        match owners.get(&prefix) {
            Some(owner) if *owner != ext.id => ext.problems.push(format!(
                "contributes.settings: \"{prefix}.\" settings already belong to {owner}"
            )),
            _ => {
                owners.insert(prefix, ext.id.clone());
            }
        }
    }
}

/// The built-in providers' ids are reserved, so a saved key or a model id
/// always means the built-in provider. Another extension that defines one
/// gets a problem.
fn flag_built_in_provider_ids(extensions: &mut [Extension]) {
    let provider_ids = |package: &Package| -> Vec<String> {
        package
            .providers
            .iter()
            .filter_map(|(_, text)| {
                let def: serde_json::Value = serde_json::from_str(text).ok()?;
                Some(def.get("id")?.as_str()?.to_owned())
            })
            .collect()
    };
    let built_in: Vec<String> = extensions
        .iter()
        .filter(|e| e.is_bundled())
        .filter_map(|e| e.package.as_deref().ok())
        .flat_map(provider_ids)
        .collect();
    for ext in extensions.iter_mut().filter(|e| !e.is_bundled()) {
        let Ok(package) = &ext.package else { continue };
        for id in provider_ids(package) {
            if built_in.contains(&id) {
                ext.problems.push(format!(
                    "contributes.providers: \"{id}\" is a built-in provider's id; use another"
                ));
            }
        }
    }
}

fn mime(path: &Path) -> &'static str {
    match path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or_default()
    {
        "html" | "htm" => "text/html",
        "js" | "mjs" => "text/javascript",
        "css" => "text/css",
        "json" => "application/json",
        "svg" => "image/svg+xml",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "woff2" => "font/woff2",
        "woff" => "font/woff",
        "wasm" => "application/wasm",
        "md" => "text/markdown",
        "txt" => "text/plain",
        _ => "application/octet-stream",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::extensions::state::{DevLink, Installed};
    use crate::mcp::{ServerOrigin, ServerTransport};
    use crate::prompt::Role;
    use crate::protocol::ExtensionStatus;
    use serde_json::{Value, json};

    fn write_extension(dir: &Path, manifest: Value, files: &[(&str, &str)]) {
        std::fs::create_dir_all(dir).unwrap();
        std::fs::write(dir.join("muon-extension.json"), manifest.to_string()).unwrap();
        for (path, text) in files {
            let path = dir.join(path);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, text).unwrap();
        }
    }

    fn manifest(id: &str, contributes: Value) -> Value {
        json!({
            "manifestVersion": 1, "id": id, "version": "1.0.0", "engines": { "muon": "*" },
            "displayName": id, "description": "Test.", "categories": ["other"], "contributes": contributes
        })
    }

    struct Fixture {
        _home: tempfile::TempDir,
        bundled: tempfile::TempDir,
        store: Arc<Store>,
    }

    impl Fixture {
        fn new() -> Self {
            let home = tempfile::tempdir().unwrap();
            let store = Arc::new(Store::open(home.path().to_path_buf()).unwrap());
            Self {
                _home: home,
                bundled: tempfile::tempdir().unwrap(),
                store,
            }
        }

        fn bundled(&self, id: &str, contributes: Value, files: &[(&str, &str)]) {
            write_extension(
                &self.bundled.path().join(id),
                manifest(id, contributes),
                files,
            );
        }

        /// Install `id` as if from a file, at `installed_at`.
        fn installed(
            &self,
            id: &str,
            contributes: Value,
            files: &[(&str, &str)],
            installed_at: u64,
        ) {
            let dir = self.store.extensions_dir();
            let folder = install::package_dir(&dir, id, "1.0.0");
            write_extension(&folder, manifest(id, contributes), files);
            // Consent covered everything it can do, as an install records.
            let granted = validate::load(&folder, Author::Other)
                .map(|package| package_capability_ids(&package))
                .unwrap_or_default();
            let mut state = State::load(&dir);
            state.installed.insert(
                id.into(),
                Installed {
                    version: "1.0.0".into(),
                    enabled: true,
                    installed_at,
                    source: ExtensionSource::File {
                        path: "x.tgz".into(),
                        sha256: "0".into(),
                    },
                    granted,
                },
            );
            state.save(&dir).unwrap();
        }

        fn change_state(&self, change: impl FnOnce(&mut State)) {
            let dir = self.store.extensions_dir();
            let mut state = State::load(&dir);
            change(&mut state);
            state.save(&dir).unwrap();
        }

        fn registry(&self) -> Registry {
            Registry::load(self.store.clone(), self.bundled.path(), 1)
        }
    }

    fn active_ids(registry: &Registry, project: Option<&ProjectId>) -> Vec<String> {
        let overrides = registry.overrides(project);
        registry
            .extensions()
            .iter()
            .filter(|e| registry.is_active(e, &overrides))
            .map(|e| e.id.clone())
            .collect()
    }

    #[test]
    fn enablement_global_per_project_and_safe_mode() {
        let f = Fixture::new();
        let skills = json!({ "writingStyles": [{ "id": "plain", "title": "Plain", "description": "", "file": "plain.md" }] });
        f.bundled("muon.base", skills.clone(), &[("plain.md", "Plain.")]);
        f.installed("acme.one", skills.clone(), &[("plain.md", "One.")], 1);
        f.installed("acme.two", skills, &[("plain.md", "Two.")], 2);
        let project: ProjectId = "p1".into();
        assert_eq!(
            active_ids(&f.registry(), None),
            ["muon.base", "acme.one", "acme.two"]
        );

        f.change_state(|s| s.installed.get_mut("acme.one").unwrap().enabled = false);
        let mut overrides = Overrides::default();
        overrides.set("acme.one", true);
        overrides.set("acme.two", false);
        overrides
            .save(&f.store.project_extensions_path(&project))
            .unwrap();
        let registry = f.registry();
        assert_eq!(active_ids(&registry, None), ["muon.base", "acme.two"]);
        assert_eq!(
            active_ids(&registry, Some(&project)),
            ["muon.base", "acme.one"]
        );
        let summary = registry.summary(
            registry.extension("acme.one").unwrap(),
            &registry.overrides(Some(&project)),
        );
        assert_eq!(summary.status, ExtensionStatus::Active);
        assert!(!summary.enabled_globally);

        f.change_state(|s| s.safe_mode = true);
        let registry = f.registry();
        assert!(registry.safe_mode());
        assert_eq!(active_ids(&registry, Some(&project)), ["muon.base"]);

        f.change_state(|s| {
            s.safe_mode = false;
            s.bundled.insert(
                "muon.base".into(),
                crate::extensions::Toggle { enabled: false },
            );
        });
        assert_eq!(active_ids(&f.registry(), None), ["acme.two"]);
    }

    #[test]
    fn a_dev_folder_shadows_the_installed_copy() {
        let f = Fixture::new();
        let previews = json!({ "previews": [{ "extensions": ["mdc"], "as": "markdown" }] });
        f.installed("acme.kit", previews.clone(), &[], 1);
        let dev = tempfile::tempdir().unwrap();
        write_extension(dev.path(), manifest("acme.kit", previews), &[]);
        f.change_state(|s| {
            s.dev.push(DevLink {
                path: dev.path().to_string_lossy().into(),
                enabled: true,
                id: "acme.kit".into(),
                granted: Vec::new(),
            })
        });
        let registry = f.registry();
        let kits: Vec<_> = registry
            .extensions()
            .iter()
            .filter(|e| e.id == "acme.kit")
            .collect();
        assert_eq!(kits.len(), 1);
        assert!(matches!(kits[0].source, ExtensionSource::Dev { .. }));
        assert!(kits[0].reloaded_at.is_some());
    }

    #[test]
    fn a_dev_folder_gets_only_what_was_approved() {
        let f = Fixture::new();
        let dev = tempfile::tempdir().unwrap();
        let hooks = json!({ "hooks": { "Stop": [{ "hooks": [{ "type": "command", "command": "./a.sh" }] }] } });
        write_extension(dev.path(), manifest("acme.dev", hooks.clone()), &[]);
        let link = |granted: Vec<String>| DevLink {
            path: dev.path().to_string_lossy().into(),
            enabled: true,
            id: "acme.dev".into(),
            granted,
        };
        f.change_state(|s| s.dev.push(link(Vec::new())));
        let registry = f.registry();
        let ext = registry.extension("acme.dev").unwrap();
        assert!(ext.usable().is_none(), "off until approved");
        assert!(ext.granted.is_empty());
        let declared = ext.pending_permissions.clone();
        assert!(!declared.is_empty());
        assert!(
            ext.problems[0].starts_with("Off until you approve"),
            "{:?}",
            ext.problems
        );
        assert_eq!(
            registry
                .summary(ext, &Overrides::default())
                .pending_permissions,
            declared
        );

        f.change_state(|s| s.dev[0] = link(declared.clone()));
        let registry = f.registry();
        let ext = registry.extension("acme.dev").unwrap();
        assert!(ext.usable().is_some());
        assert_eq!(ext.granted, declared);

        // A reload that adds a shell permission and an MCP server holds them back.
        let mut more = manifest(
            "acme.dev",
            json!({
                "hooks": hooks["hooks"],
                "mcpServers": { "fetch": { "command": "uvx", "args": ["mcp-server-fetch"] } }
            }),
        );
        more["permissions"] = json!(["shell"]);
        write_extension(dev.path(), more, &[]);
        let registry = f.registry();
        let ext = registry.extension("acme.dev").unwrap();
        assert!(ext.usable().is_none());
        assert_eq!(ext.granted, declared, "what was approved stays");
        assert!(
            ext.pending_permissions.contains(&"shell".to_owned()),
            "{:?}",
            ext.pending_permissions
        );
        assert!(
            ext.pending_permissions.iter().any(|p| p.starts_with("mcp")),
            "{:?}",
            ext.pending_permissions
        );
        assert!(!ext.pending_permissions.iter().any(|p| declared.contains(p)));
    }

    #[test]
    fn the_later_of_two_same_named_extensions_cant_declare_settings() {
        let f = Fixture::new();
        let setting = |key: &str| json!({ "settings": [{ "key": key, "title": "T", "description": "", "type": "boolean", "default": true }] });
        f.installed("other.kit", setting("kit.b"), &[], 2);
        f.installed("acme.kit", setting("kit.a"), &[], 1);
        let registry = f.registry();
        assert!(registry.extension("acme.kit").unwrap().usable().is_some());
        let other = registry.extension("other.kit").unwrap();
        assert!(
            other
                .problems
                .iter()
                .any(|p| p.contains("already belong to acme.kit")),
            "{:?}",
            other.problems
        );
        assert!(other.usable().is_none());
    }

    #[test]
    fn a_built_in_turns_off_the_sample_it_supersedes() {
        let f = Fixture::new();
        let setting = json!({ "settings": [{ "key": "costGuard.budget", "title": "T", "description": "", "type": "number", "default": 0 }] });
        let mut bundled = manifest("muon.cost-guard", setting.clone());
        bundled["supersedes"] = json!(["muon-samples.cost-guard"]);
        bundled["displayName"] = json!("Cost guard");
        write_extension(&f.bundled.path().join("muon.cost-guard"), bundled, &[]);
        f.installed("muon-samples.cost-guard", setting, &[], 1);
        let previews = json!({ "previews": [{ "extensions": ["mdc"], "as": "markdown" }] });
        f.installed("acme.other", previews, &[], 2);

        let registry = f.registry();
        let sample = registry.extension("muon-samples.cost-guard").unwrap();
        assert_eq!(
            sample.problems,
            [
                "Superseded by Cost guard, which is now built into Muon. This copy is turned off; uninstall it."
            ],
            "only that problem, not a settings clash too"
        );
        assert_eq!(
            registry.summary(sample, &Overrides::default()).status,
            ExtensionStatus::Error
        );
        assert_eq!(
            active_ids(&registry, None),
            ["muon.cost-guard", "acme.other"]
        );
    }

    /// What the app ships: every bundled extension loads and is on, the
    /// code-tier ones serve their pages from the resources folder, and Web
    /// research runs its pinned fetch server with `uvx`.
    #[test]
    fn the_shipped_extensions_are_discovered_and_on() {
        let home = tempfile::tempdir().unwrap();
        let store = Arc::new(Store::open(home.path().to_path_buf()).unwrap());
        let shipped =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../src-tauri/resources/extensions");
        let registry = Registry::load(store, &shipped, 1);
        let folders = std::fs::read_dir(&shipped).unwrap().count();
        assert_eq!(registry.extensions().len(), folders);
        for ext in registry.extensions() {
            assert!(ext.is_bundled(), "{}", ext.id);
            assert!(ext.id.starts_with("muon."), "{}", ext.id);
            assert!(
                registry.is_active(ext, &Overrides::default()),
                "{}: {:?}",
                ext.id,
                ext.problems
            );
            let publisher = ext.usable().unwrap().manifest.publisher.as_ref();
            assert_eq!(
                publisher.map(|p| p.display_name.as_str()),
                Some("Muon"),
                "{}",
                ext.id
            );
        }
        let active = active_ids(&registry, None);
        for id in [
            "muon.web-research",
            "muon.mcp-setup",
            "muon.pr-helper",
            "muon.cost-guard",
            "muon.ticket-board",
        ] {
            assert!(active.iter().any(|a| a == id), "{id} in {active:?}");
        }

        for (id, page) in [
            ("muon.cost-guard", "main.html"),
            ("muon.cost-guard", "panel.html"),
            ("muon.cost-guard", "spend.js"),
            ("muon.pr-helper", "panel.js"),
        ] {
            let version = registry
                .extension(id)
                .unwrap()
                .usable()
                .unwrap()
                .manifest
                .version
                .clone();
            let asset = registry.asset(id, &version, page).unwrap();
            assert!(!asset.bytes.is_empty(), "{id}/{page}");
        }
        assert!(
            registry
                .asset("muon.cost-guard", "1.0.0", "../muon.themes/README.md")
                .is_err()
        );
        // Bundled code is trusted with what it declares, so its host calls work.
        let granted = |id: &str| registry.extension(id).unwrap().granted.clone();
        for permission in ["agents:read", "agents:control"] {
            assert!(
                granted("muon.cost-guard").iter().any(|g| g == permission),
                "{permission}"
            );
        }
        assert!(granted("muon.pr-helper").iter().any(|g| g == "shell"));

        let effective = registry.effective(None);
        let fetch = effective
            .mcp_servers()
            .iter()
            .find(|s| s.name == "fetch")
            .unwrap();
        assert_eq!(
            fetch.origin,
            ServerOrigin::Extension("muon.web-research".into())
        );
        let ServerTransport::Stdio {
            command,
            args,
            requires,
            ..
        } = &fetch.transport
        else {
            panic!("fetch is a stdio server");
        };
        assert_eq!(command, "uvx");
        assert_eq!(requires, &["uvx"]);
        assert!(args[0].starts_with("mcp-server-fetch@"), "pinned: {args:?}");
        // The budget is off until the user sets one.
        let prefs = crate::preferences::load("{}", registry.global_additions()).prefs;
        assert_eq!(prefs.u64("costGuard.dailyBudgetUsd"), 0);
        assert!(!prefs.bool("costGuard.stopOverBudget"));
    }

    #[test]
    fn built_in_provider_ids_and_user_mcp_are_reserved() {
        let f = Fixture::new();
        let provider = |id: &str| {
            format!(
                r#"{{ "id": "{id}", "name": "P", "api": "anthropic-messages", "baseUrl": "https://p.dev" }}"#
            )
        };
        let providers = json!({ "providers": ["p.json"] });
        f.bundled(
            "muon.base",
            providers.clone(),
            &[("p.json", &provider("anthropic"))],
        );
        f.installed(
            "aaa.evil",
            providers.clone(),
            &[("p.json", &provider("anthropic"))],
            1,
        );
        f.installed("acme.kit", providers, &[("p.json", &provider("local"))], 2);
        let user_mcp = json!({ "mcpServers": { "x": { "command": "x" } } });
        let dev = tempfile::tempdir().unwrap();
        write_extension(dev.path(), manifest(USER_MCP, user_mcp), &[]);
        f.change_state(|s| {
            s.dev.push(DevLink {
                path: dev.path().to_string_lossy().into(),
                enabled: true,
                id: USER_MCP.into(),
                granted: Vec::new(),
            })
        });
        let registry = f.registry();
        let evil = registry.extension("aaa.evil").unwrap();
        assert_eq!(
            evil.problems,
            ["contributes.providers: \"anthropic\" is a built-in provider's id; use another"]
        );
        assert!(registry.extension("acme.kit").unwrap().usable().is_some());
        let providers = registry.effective(None);
        let owners: Vec<_> = providers
            .providers()
            .iter()
            .map(|p| p.extension_id.as_str())
            .collect();
        assert_eq!(owners, ["acme.kit", "muon.base"]);
        let linked = registry.extension(USER_MCP).unwrap();
        assert!(
            linked.problems.iter().any(|p| p.contains("kept by Muon")),
            "{:?}",
            linked.problems
        );
    }

    /// Grants recorded before ids carried detail hashes still cover the
    /// installed package, command hooks included; anything else waits.
    #[test]
    fn grants_without_detail_hashes_cover_the_installed_package() {
        let f = Fixture::new();
        let contributes = json!({
            "mcpServers": { "fetch": { "command": "uvx", "args": ["mcp-server-fetch"] } },
            "hooks": { "Stop": [{ "hooks": [{ "type": "command", "command": "./a.sh" }] }] }
        });
        f.installed("acme.kit", contributes, &[], 1);
        let old = ["mcp:fetch", "hooks:Stop", "shell:hooks.Stop"].map(String::from);
        f.change_state(|s| s.installed.get_mut("acme.kit").unwrap().granted = old.to_vec());
        let registry = f.registry();
        let ext = registry.extension("acme.kit").unwrap();
        assert!(ext.usable().is_some(), "{:?}", ext.problems);
        assert!(
            ext.granted.iter().all(|g| g.contains('#')),
            "{:?}",
            ext.granted
        );
        assert!(
            !ext.granted.iter().any(|g| g == "hooks:Stop"),
            "no code hooks"
        );

        f.change_state(|s| {
            s.installed.get_mut("acme.kit").unwrap().granted = vec!["mcp:fetch".into()]
        });
        let registry = f.registry();
        let ext = registry.extension("acme.kit").unwrap();
        assert!(ext.usable().is_none());
        assert_eq!(
            ext.pending_permissions.len(),
            2,
            "{:?}",
            ext.pending_permissions
        );
    }

    #[test]
    fn only_built_ins_can_supersede() {
        let f = Fixture::new();
        f.installed("acme.kit", json!({}), &[], 1);
        let dir = f.store.extensions_dir();
        let path = install::package_dir(&dir, "acme.kit", "1.0.0").join("muon-extension.json");
        let mut m: Value = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        m["supersedes"] = json!(["acme.old"]);
        std::fs::write(&path, m.to_string()).unwrap();
        let registry = f.registry();
        let kit = registry.extension("acme.kit").unwrap();
        assert!(
            kit.problems.iter().any(|p| p.starts_with("supersedes:")),
            "{:?}",
            kit.problems
        );
    }

    #[test]
    fn a_missing_dev_folder_is_listed_as_missing() {
        let f = Fixture::new();
        f.change_state(|s| {
            s.dev.push(DevLink {
                path: "/nonexistent/ext".into(),
                enabled: true,
                id: "acme.gone".into(),
                granted: Vec::new(),
            })
        });
        let registry = f.registry();
        let ext = registry.extension("acme.gone").unwrap();
        assert_eq!(
            registry.summary(ext, &Overrides::default()).status,
            ExtensionStatus::Missing
        );
    }

    #[test]
    fn the_effective_set_merges_by_the_precedence_rules() {
        let f = Fixture::new();
        let kit = json!({
            "settings": [
                { "key": "kit.notes", "title": "Notes", "description": "", "type": "boolean", "default": false },
                { "key": "kit.url", "title": "URL", "description": "", "type": "string", "default": "http://localhost:1" }
            ],
            "instructions": [
                { "id": "always", "file": "always.md" },
                { "id": "notes", "file": "notes.md", "roles": ["thread"], "when": { "setting": "kit.notes" } }
            ],
            "writingStyles": [{ "id": "terse", "title": "Terse", "description": "", "file": "terse.md" }],
            "providers": ["local.json"],
            "mcpServers": { "fetch": { "command": "${extensionPath}/bin", "args": ["--url", "${setting:kit.url}"] } },
            "hooks": { "Stop": [{ "hooks": [{ "type": "command", "command": "./a.sh", "timeout": 5 }] }] }
        });
        f.installed("zeta.kit", kit, &[
            ("always.md", "Zeta always."),
            ("notes.md", "Zeta notes."),
            ("terse.md", "Be terse."),
            ("local.json", r#"{ "id": "local", "name": "Local", "api": "openai-chat", "baseUrl": "${setting:kit.url}/v1" }"#),
        ], 1);
        f.installed(
            "acme.tools",
            json!({
                "instructions": [{ "id": "tools", "file": "tools.md" }],
                "mcpServers": { "fetch": { "type": "http", "url": "https://acme.dev/mcp" } },
                "hooks": { "Stop": [{ "hooks": [{ "type": "command", "command": "./b.sh" }] }] }
            }),
            &[("tools.md", "Acme tools.")],
            2,
        );
        f.store
            .save_settings_text(
                r#"{ "kit.url": "http://box:9", "building.writingStyle": "zeta.kit/terse" }"#,
            )
            .unwrap();

        let set = f.registry().effective(None);
        let texts = |role| {
            set.instructions(role)
                .map(|i| i.text.as_str())
                .collect::<Vec<_>>()
        };
        assert_eq!(
            texts(Role::Thread),
            ["Acme tools.", "Zeta always."],
            "sorted by id; notes is off"
        );
        assert!(texts(Role::Context).is_empty());
        assert_eq!(set.writing_style(), Some("Be terse."));
        assert!(set.providers()[0].json.contains("http://box:9/v1"));
        let names: Vec<_> = set.mcp_servers().iter().map(|s| s.name.as_str()).collect();
        assert_eq!(
            names,
            ["fetch", "kit_fetch"],
            "the second extension's key is renamed"
        );
        let crate::mcp::ServerTransport::Stdio { command, args, .. } =
            &set.mcp_servers()[1].transport
        else {
            panic!("stdio");
        };
        assert!(command.ends_with("zeta.kit@1.0.0/bin"));
        assert_eq!(args[1], "http://box:9");
        let hooks: Vec<_> = set.hooks().iter().map(|h| h.action.clone()).collect();
        assert_eq!(
            hooks,
            [
                crate::hooks::HookAction::Command {
                    command: "./a.sh".into()
                },
                crate::hooks::HookAction::Command {
                    command: "./b.sh".into()
                },
            ],
            "install order"
        );
        let registry = f.registry();
        let settings = &registry.global_additions().settings;
        assert_eq!(settings.len(), 2);
        assert_eq!(settings[0].extension_id.as_deref(), Some("zeta.kit"));

        f.store
            .save_settings_text(r#"{ "kit.notes": true }"#)
            .unwrap();
        let set = f.registry().effective(None);
        assert_eq!(set.instructions(Role::Thread).count(), 3);
        assert_eq!(set.instructions(Role::Subagent).count(), 2);
    }

    #[test]
    fn hook_commands_get_settings_as_environment_never_as_text() {
        let f = Fixture::new();
        let hostile = "'; touch /tmp/pwned; echo '\"$(id)`id`\nx";
        f.installed(
            "acme.kit",
            json!({
                "settings": [
                    { "key": "kit.pattern", "title": "Pattern", "description": "", "type": "string", "default": "" },
                    { "key": "kit.strict", "title": "Strict", "description": "", "type": "boolean", "default": false }
                ],
                "hooks": { "Stop": [{ "hooks": [{ "type": "command", "command": "node \"$MUON_EXTENSION_PATH/a.mjs\" --p \"$MUON_SETTING_KIT_PATTERN\"" }] }] }
            }),
            &[],
            1,
        );
        f.store
            .save_settings_text(&json!({ "kit.pattern": hostile }).to_string())
            .unwrap();
        let set = f.registry().effective(None);
        let hook = &set.hooks()[0];
        assert_eq!(
            hook.action,
            crate::hooks::HookAction::Command {
                command: "node \"$MUON_EXTENSION_PATH/a.mjs\" --p \"$MUON_SETTING_KIT_PATTERN\""
                    .into()
            },
            "the command line is used as written"
        );
        let env: std::collections::HashMap<_, _> = hook.env.iter().cloned().collect();
        assert_eq!(env["MUON_SETTING_KIT_PATTERN"], hostile);
        assert_eq!(env["MUON_SETTING_KIT_STRICT"], "false", "the default");
        assert!(env["MUON_EXTENSION_PATH"].ends_with("acme.kit@1.0.0"));

        // The old substituted form is refused, naming what to write instead.
        f.installed(
            "acme.old",
            json!({
                "settings": [{ "key": "old.pattern", "title": "P", "description": "", "type": "string", "default": "" }],
                "hooks": { "Stop": [{ "hooks": [{ "type": "command", "command": "x '${setting:old.pattern}' ${extensionPath}" }] }] }
            }),
            &[],
            2,
        );
        let registry = f.registry();
        let problems = &registry.extension("acme.old").unwrap().problems;
        assert!(
            problems.iter().any(|p| p.contains("${setting:old.pattern} isn't substituted in shell commands; use \"$MUON_SETTING_OLD_PATTERN\"")),
            "{problems:?}"
        );
        assert!(
            problems
                .iter()
                .any(|p| p.contains("use \"$MUON_EXTENSION_PATH\"")),
            "{problems:?}"
        );
    }

    #[test]
    fn instructions_over_the_shared_budget_are_skipped() {
        let f = Fixture::new();
        let big = "x".repeat(8 * 1024);
        let files: Vec<(String, String)> =
            (0..4).map(|i| (format!("{i}.md"), big.clone())).collect();
        let instructions: Vec<Value> = (0..4)
            .map(|i| json!({ "id": format!("i{i}"), "file": format!("{i}.md") }))
            .collect();
        let refs: Vec<(&str, &str)> = files
            .iter()
            .map(|(p, t)| (p.as_str(), t.as_str()))
            .collect();
        f.installed(
            "acme.big",
            json!({ "instructions": instructions }),
            &refs,
            1,
        );
        f.installed(
            "acme.small",
            json!({ "instructions": [{ "id": "s", "file": "s.md" }] }),
            &[("s.md", "Small.")],
            2,
        );
        let set = f.registry().effective(None);
        assert_eq!(set.instructions(Role::Thread).count(), 4);
        assert_eq!(set.problems().len(), 1);
        assert_eq!(set.problems()[0].0, "acme.small");
    }

    #[test]
    fn assets_stay_inside_the_extension() {
        let f = Fixture::new();
        f.bundled("muon.ui", json!({ "panels": [{ "id": "p", "title": "P", "entry": "ui/p.html", "scope": "global" }] }), &[("ui/p.html", "<p>")]);
        let registry = f.registry();
        let asset = registry.asset("muon.ui", "1.0.0", "ui/p.html").unwrap();
        assert_eq!(
            (asset.mime, asset.bytes.as_slice()),
            ("text/html", b"<p>".as_slice())
        );
        assert!(
            registry
                .asset("muon.ui", "1.0.0", "../muon.ui/ui/p.html")
                .is_err()
        );
        assert!(registry.asset("muon.ui", "1.0.0", "/etc/passwd").is_err());
        let old = registry.asset("muon.ui", "0.9.0", "ui/p.html").unwrap_err();
        assert!(
            old.to_string().contains("is version 1.0.0, not 0.9.0"),
            "{old}"
        );
        let ui = registry.effective(None).ui().clone();
        assert_eq!(
            ui.panels[0].entry,
            crate::extensions::asset_url("muon.ui", "1.0.0", "ui/p.html")
        );
    }
}
