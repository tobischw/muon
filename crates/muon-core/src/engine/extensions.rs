//! Extensions: listing, enablement, dev folders, safe mode, installs and
//! the files frames load. The registry is replaced whole on any change;
//! running threads keep the effective set they started with.

use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, RwLock};

use anyhow::{Context, Result, anyhow, bail};

use super::{Engine, Inner};
use crate::extensions::install::{self, InstallReport};
use crate::extensions::manifest::Manifest;
use crate::extensions::migration::{self, BUILDING_EXTENSION};
use crate::extensions::{
    DevLink, DevWatcher, Extension, ExtensionAsset, Installed, Overrides, Registry, State, Toggle,
    USER_MCP,
};
use crate::protocol::{
    EngineEvent, ExtensionDetail, ExtensionList, ExtensionSource, ExtensionSummary,
    PresetSuggestion, Project, ProjectId, RuntimeProblem, UiContributions, now_ms,
};
use crate::store::Store;

/// Runtime problems kept per extension.
const MAX_RUNTIME_PROBLEMS: usize = 20;

/// The engine's extension state: the current registry and what outlives it.
pub(super) struct ExtensionRuntime {
    registry: RwLock<Arc<Registry>>,
    /// Runtime failures, kept across reloads.
    pub(super) runtime_problems: Mutex<HashMap<String, VecDeque<RuntimeProblem>>>,
    /// Watches linked dev folders while there are any.
    watcher: Mutex<Option<DevWatcher>>,
    /// Held across read-modify-write of state.json.
    state_lock: Mutex<()>,
}

impl ExtensionRuntime {
    pub(super) fn new(registry: Registry) -> Self {
        Self {
            registry: RwLock::new(Arc::new(registry)),
            runtime_problems: Mutex::default(),
            watcher: Mutex::default(),
            state_lock: Mutex::default(),
        }
    }
}

/// Load the registry at startup: clear interrupted installs and carry
/// pre-extension settings over (§13).
pub(super) fn open_registry(store: &Arc<Store>, bundled_dir: &Path) -> Registry {
    let extensions_dir = store.extensions_dir();
    install::clear_staging(&extensions_dir);
    let registry = Registry::load(store.clone(), bundled_dir, 1);
    match migrate_settings(store, &registry) {
        Ok(true) => registry.reloaded(),
        Ok(false) => registry,
        Err(e) => {
            tracing::warn!("couldn't move the old building settings: {e:#}");
            registry
        }
    }
}

/// Returns whether extension state changed.
fn migrate_settings(store: &Store, registry: &Registry) -> Result<bool> {
    let plain = registry
        .extension(BUILDING_EXTENSION)
        .and_then(Extension::usable)
        .and_then(|p| p.writing_styles.get("plain").cloned());
    let plan = migration::plan(&store.settings_text(), plain.as_deref());
    if let Some(skill) = &plan.web_ui_skill {
        migration::write_web_ui_skill(&store.skills_dir(), skill)?;
    }
    if plan.disable_building {
        let dir = store.extensions_dir();
        let mut state = State::load(&dir);
        state
            .bundled
            .insert(BUILDING_EXTENSION.into(), Toggle { enabled: false });
        state.save(&dir)?;
    }
    if let Some(text) = &plan.settings {
        store.save_settings_text(text)?;
    }
    Ok(plan.disable_building)
}

impl Inner {
    pub(super) fn extensions(&self) -> Arc<Registry> {
        self.extensions
            .registry
            .read()
            .expect("extensions lock")
            .clone()
    }

    /// Load the registry again, swap it in and tell the UI. Providers
    /// follow, and the dev watcher follows the linked folders.
    pub(super) fn reload_extensions(self: &Arc<Self>) {
        let registry = Arc::new(self.extensions().reloaded());
        let generation = registry.generation();
        let providers_before = provider_files(&self.extensions());
        let providers_changed = provider_files(&registry) != providers_before;
        *self.extensions.registry.write().expect("extensions lock") = registry;
        // Rebuilding providers drops their connections; only do it when
        // what extensions contribute changed.
        if providers_changed {
            self.reload_providers();
        }
        self.refresh_mcp_servers();
        self.retire_code_hooks();
        self.watch_dev_folders();
        // Skills come and go with their extension, for running agents too.
        self.skills_changed(None);
        self.emitter
            .engine_event(EngineEvent::ExtensionsChanged { generation });
    }

    /// Start or stop watching, so the watcher covers exactly the linked folders.
    pub(super) fn watch_dev_folders(self: &Arc<Self>) {
        let paths: Vec<PathBuf> = self
            .extensions()
            .state()
            .dev
            .iter()
            .map(|link| PathBuf::from(&link.path))
            .collect();
        let mut watcher = self.extensions.watcher.lock().expect("watcher lock");
        if watcher
            .as_ref()
            .map_or(paths.is_empty(), |w| w.paths() == paths)
        {
            return;
        }
        *watcher = None;
        if paths.is_empty() {
            return;
        }
        let inner = Arc::downgrade(self);
        let started = DevWatcher::start(paths, &self.runtime, move || {
            if let Some(inner) = inner.upgrade() {
                inner.reload_extensions();
            }
        });
        match started {
            Ok(started) => *watcher = Some(started),
            Err(e) => tracing::warn!("can't watch development extensions: {e}"),
        }
    }

    /// Link a dev folder, or record what the user approved for one already
    /// linked: exactly `granted`, whatever it declares now. It's validated
    /// now and reloaded on change.
    pub(super) fn link_dev(
        self: &Arc<Self>,
        folder: &Path,
        id: &str,
        granted: Vec<String>,
    ) -> Result<ExtensionSummary> {
        let path = folder.to_string_lossy().into_owned();
        self.update_state(|state| {
            match state.dev.iter_mut().find(|link| link.path == path) {
                Some(link) => link.granted = granted,
                None => state.dev.push(DevLink {
                    path: path.clone(),
                    enabled: true,
                    id: id.to_owned(),
                    granted,
                }),
            }
            Ok(())
        })?;
        self.reload_extensions();
        self.summary(id, None)
    }

    /// Record a contribution that failed at runtime (an MCP server crashed,
    /// a frame didn't load) and tell the UI.
    pub(crate) fn record_extension_problem(&self, id: &str, contribution: &str, message: &str) {
        {
            let mut problems = self
                .extensions
                .runtime_problems
                .lock()
                .expect("problems lock");
            let list = problems.entry(id.to_owned()).or_default();
            list.push_back(RuntimeProblem {
                at: now_ms(),
                contribution: contribution.to_owned(),
                message: message.to_owned(),
            });
            while list.len() > MAX_RUNTIME_PROBLEMS {
                list.pop_front();
            }
        }
        self.emitter.engine_event(EngineEvent::ExtensionProblem {
            id: id.to_owned(),
            message: format!("{contribution}: {message}"),
        });
    }

    /// Drop `id`'s runtime problems with `contribution` once the cause is
    /// fixed (a runtime set up on retry), and tell the UI.
    pub(crate) fn forget_extension_problems(&self, id: &str, contribution: &str) {
        let removed = {
            let mut problems = self
                .extensions
                .runtime_problems
                .lock()
                .expect("problems lock");
            let Some(list) = problems.get_mut(id) else {
                return;
            };
            let before = list.len();
            list.retain(|p| p.contribution != contribution);
            before != list.len()
        };
        if removed {
            let generation = self.extensions().generation();
            self.emitter
                .engine_event(EngineEvent::ExtensionsChanged { generation });
        }
    }

    /// Record an install from `install_archive` or `install_folder` in
    /// state.json, remove the version it replaced, and reload. `granted`
    /// is what the user consented to.
    pub(crate) fn finish_install(
        self: &Arc<Self>,
        report: &InstallReport,
        source: ExtensionSource,
        granted: Vec<String>,
    ) -> Result<ExtensionSummary> {
        let dir = self.store.extensions_dir();
        let replaced = self.update_state(|state| {
            let previous = state.installed.get(&report.id).cloned();
            state.installed.insert(
                report.id.clone(),
                Installed {
                    version: report.version.clone(),
                    enabled: previous.as_ref().is_none_or(|p| p.enabled),
                    // An update keeps its place in the install order.
                    installed_at: previous.as_ref().map_or_else(now_ms, |p| p.installed_at),
                    source,
                    granted,
                },
            );
            Ok(previous.map(|p| p.version).filter(|v| *v != report.version))
        })?;
        if let Some(old) = replaced
            && let Err(e) = std::fs::remove_dir_all(install::package_dir(&dir, &report.id, &old))
        {
            tracing::warn!("couldn't remove {} {old}: {e}", report.id);
        }
        self.reload_extensions();
        self.summary(&report.id, None)
    }

    /// Change state.json under the lock, so concurrent changes are all kept.
    pub(super) fn update_state<T>(
        &self,
        change: impl FnOnce(&mut State) -> Result<T>,
    ) -> Result<T> {
        let _guard = self.extensions.state_lock.lock().expect("state lock");
        let dir = self.store.extensions_dir();
        let mut state = State::load(&dir);
        let result = change(&mut state)?;
        state.save(&dir)?;
        Ok(result)
    }

    fn summary(&self, id: &str, project: Option<&ProjectId>) -> Result<ExtensionSummary> {
        let registry = self.extensions();
        let ext = registry
            .extension(id)
            .ok_or_else(|| anyhow!("There's no extension \"{id}\""))?;
        let overrides = registry.overrides(project);
        Ok(self.with_runtime_problems(registry.summary(ext, &overrides)))
    }

    fn with_runtime_problems(&self, mut summary: ExtensionSummary) -> ExtensionSummary {
        let problems = self
            .extensions
            .runtime_problems
            .lock()
            .expect("problems lock");
        if let Some(list) = problems.get(&summary.id) {
            summary.runtime_problems = list.iter().cloned().collect();
        }
        let guards_off = self.hooks.guards_off.lock().expect("hooks lock");
        summary.guard_off = guards_off.get(&summary.id).cloned();
        // What the last update check found (engine/marketplace.rs).
        summary.update = self.marketplaces.update_for(&summary.id);
        summary
    }

    fn project_for(&self, project_id: Option<&str>) -> Result<Option<Project>> {
        project_id.map(|id| self.project(id)).transpose()
    }
}

/// The provider definitions the globally active extensions contribute.
/// A folder that can be linked for development, made canonical, with its
/// manifest. Only Muon extensions can be linked; a Claude Code plugin is
/// converted, so it's installed from the folder instead.
pub(super) fn dev_folder(path: &str) -> Result<(PathBuf, Manifest)> {
    let folder = Path::new(path)
        .canonicalize()
        .with_context(|| format!("Cannot open {path}"))?;
    let manifest = install::folder_manifest(&folder)?;
    if !folder.join("muon-extension.json").is_file() {
        bail!("A Claude Code plugin can't be linked; install it from the folder instead");
    }
    Ok((folder, manifest))
}

pub(super) fn provider_files(registry: &Registry) -> Vec<(String, String)> {
    registry
        .effective(None)
        .providers()
        .iter()
        .map(|p| (p.extension_id.clone(), p.json.clone()))
        .collect()
}

impl Engine {
    /// Every known extension, with `project_id`'s overrides and recommendations.
    pub fn extensions(&self, project_id: Option<&str>) -> Result<ExtensionList> {
        let project = self.inner.project_for(project_id)?;
        let registry = self.inner.extensions();
        let project_key = project.as_ref().map(|p| p.id.clone());
        let overrides = registry.overrides(project_key.as_ref());
        let effective = registry.effective(project_key.as_ref());
        let mut extensions: Vec<ExtensionSummary> = registry
            .extensions()
            .iter()
            .map(|ext| {
                let mut summary = self
                    .inner
                    .with_runtime_problems(registry.summary(ext, &overrides));
                summary.problems.extend(
                    effective
                        .problems()
                        .iter()
                        .filter(|(id, _)| *id == ext.id)
                        .map(|(_, message)| message.clone()),
                );
                summary
            })
            .collect();
        extensions.sort_by_key(|e| e.display_name.to_lowercase());
        Ok(ExtensionList {
            generation: registry.generation(),
            safe_mode: registry.safe_mode(),
            extensions,
            recommended: project
                .map(|p| crate::extensions::recommendations(Path::new(&p.path)))
                .unwrap_or_default(),
        })
    }

    pub fn extension_detail(&self, id: &str, project_id: Option<&str>) -> Result<ExtensionDetail> {
        let project = self.inner.project_for(project_id)?.map(|p| p.id);
        let registry = self.inner.extensions();
        let ext = registry
            .extension(id)
            .ok_or_else(|| anyhow!("There's no extension \"{id}\""))?;
        let mut detail = registry.detail(ext, &registry.overrides(project.as_ref()));
        detail.summary = self.inner.with_runtime_problems(detail.summary);
        Ok(detail)
    }

    /// The UI side of the effective set for `project_id`, or globally.
    pub fn extension_contributions(&self, project_id: Option<&str>) -> Result<UiContributions> {
        let project = self.inner.project_for(project_id)?;
        let effective = self
            .inner
            .extensions()
            .effective(project.as_ref().map(|p| &p.id));
        let mut ui = effective.ui().clone();
        if let Some(project) = project {
            ui.preset_suggestions = effective
                .presets()
                .iter()
                .filter(|p| {
                    // Validation made sure the path stays inside the project.
                    p.preset
                        .detect_file
                        .as_ref()
                        .is_some_and(|file| Path::new(&project.path).join(file).exists())
                })
                .map(|p| PresetSuggestion {
                    extension_id: p.extension_id.clone(),
                    preset_id: p.preset.id.clone(),
                    title: p.preset.title.clone(),
                    description: p.preset.description.clone(),
                })
                .collect();
            // Validation made sure these stay inside the project too.
            let root = Path::new(&project.path);
            ui.layout_suggestions = ui
                .layout_profiles
                .iter()
                .filter(|p| p.detect_files.iter().any(|file| root.join(file).exists()))
                .map(|p| p.id.clone())
                .collect();
        }
        Ok(ui)
    }

    /// Enable or disable globally, or for one project when `project_id` is set.
    /// Running threads keep what they started with, except skills, which
    /// they hear about at their next step.
    pub fn extension_set_enabled(
        &self,
        id: &str,
        enabled: bool,
        project_id: Option<&str>,
    ) -> Result<()> {
        let registry = self.inner.extensions();
        let ext = registry
            .extension(id)
            .ok_or_else(|| anyhow!("There's no extension \"{id}\""))?;
        if let Some(project) = self.inner.project_for(project_id)? {
            let path = self.inner.store.project_extensions_path(&project.id);
            let mut overrides = Overrides::load(&path);
            overrides.set(id, enabled);
            overrides.save(&path)?;
        } else {
            let source = ext.source.clone();
            self.inner.update_state(|state| {
                match source {
                    ExtensionSource::Bundled => {
                        state.bundled.insert(id.to_owned(), Toggle { enabled });
                    }
                    ExtensionSource::Dev { path } => {
                        if let Some(link) = state.dev.iter_mut().find(|l| l.path == path) {
                            link.enabled = enabled;
                        }
                    }
                    _ => {
                        if let Some(entry) = state.installed.get_mut(id) {
                            entry.enabled = enabled;
                        }
                    }
                }
                Ok(())
            })?;
        }
        self.inner.reload_extensions();
        Ok(())
    }

    /// Remove an installed extension, its storage and every project's
    /// override for it, or unlink a dev folder (which stays on disk).
    /// Refused for bundled extensions.
    pub fn extension_uninstall(&self, id: &str) -> Result<()> {
        let registry = self.inner.extensions();
        let ext = registry
            .extension(id)
            .ok_or_else(|| anyhow!("There's no extension \"{id}\""))?;
        if registry.managed().lists_extension(id) {
            bail!(
                "{} is installed by your organization; it can be disabled but not uninstalled",
                ext.display_name()
            );
        }
        let dir = self.inner.store.extensions_dir();
        match ext.source.clone() {
            ExtensionSource::Bundled => {
                bail!(
                    "{} is built in; it can be disabled but not uninstalled",
                    ext.display_name()
                )
            }
            ExtensionSource::Dev { path } => self.inner.update_state(|state| {
                state.dev.retain(|link| link.path != path);
                Ok(())
            })?,
            _ => {
                let removed = self
                    .inner
                    .update_state(|state| Ok(state.installed.remove(id)))?;
                if let Some(entry) = removed {
                    install::uninstall(&dir, id, &entry.version)?;
                }
                if id == USER_MCP {
                    self.inner.forget_secrets_of_all_projects_servers()?;
                }
                for project in self.projects() {
                    let path = self.inner.store.project_extensions_path(&project.id);
                    let mut overrides = Overrides::load(&path);
                    if overrides.forget(id) {
                        overrides.save(&path)?;
                    }
                }
            }
        }
        self.inner.reload_extensions();
        Ok(())
    }

    /// Link a folder as a dev extension, granting everything it declares
    /// now, as if the user approved it. The app links through an install
    /// plan (`InstallRequest::Dev`), which asks first.
    #[cfg(test)]
    pub fn extension_add_dev(&self, path: &str) -> Result<ExtensionSummary> {
        let (folder, manifest) = dev_folder(path)?;
        let providers = super::marketplace::provider_texts(&folder, &manifest)?;
        let declared = crate::extensions::capabilities::capabilities(&manifest, &providers)
            .into_iter()
            .map(|c| c.id)
            .collect();
        self.inner.link_dev(&folder, &manifest.id, declared)
    }

    /// Reload from disk: all extensions, which picks up any dev folder's
    /// changes. `id` only checks that the extension exists.
    pub fn extension_reload(&self, id: Option<&str>) -> Result<()> {
        if let Some(id) = id
            && self.inner.extensions().extension(id).is_none()
        {
            bail!("There's no extension \"{id}\"");
        }
        self.inner.reload_extensions();
        Ok(())
    }

    /// With safe mode on, only bundled extensions load.
    pub fn extension_set_safe_mode(&self, on: bool) -> Result<()> {
        self.inner.update_state(|state| {
            state.safe_mode = on;
            Ok(())
        })?;
        self.inner.reload_extensions();
        Ok(())
    }

    /// A file of a valid extension for the `muon-ext` scheme, at the version
    /// the URL names (`muon-ext://localhost/<id>/<version>/<path>`). The
    /// path is checked to stay inside the extension.
    pub fn extension_asset(&self, id: &str, version: &str, path: &str) -> Result<ExtensionAsset> {
        self.inner.extensions().asset(id, version, path)
    }
}
