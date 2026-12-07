//! Marketplaces and installs: sources, search, detail, install plans and
//! update checks, over `crate::extensions::marketplace`. Installing hands
//! the bytes to `extensions::install` and records the result with
//! `Inner::finish_install`.

use std::collections::{BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context, Result, anyhow, bail};
use futures::future::join_all;

use super::{Engine, Inner};
use crate::extensions::capabilities::{self, base_id, capabilities};
use crate::extensions::install::{self, Expected};
use crate::extensions::manifest::Manifest;
use crate::extensions::marketplace::index::{self, IndexEntry, IndexVersion};
use crate::extensions::marketplace::search::{self, Listing, SearchContext};
use crate::extensions::marketplace::{self as market, PlanPayload, Snapshot, feed, sources};
use crate::preferences::{self, keys};
use crate::protocol::{
    Capability, CapabilityGroup, EngineEvent, ExtensionSource, ExtensionSummary, ExtensionUpdate,
    InstallPhase, InstallPlan, InstallRequest, MarketplaceDetail, MarketplacePublisher,
    MarketplaceQuery, MarketplaceResults, MarketplaceSource, MarketplaceSourceSummary,
    MarketplaceVersion, SourceRating,
};

/// Check for updates soon after startup and then daily, while
/// `extensions.checkForUpdates` is on. With `extensions.autoUpdate`, updates
/// that need no new consent install right away; the rest wait in the
/// Extensions view.
// Tests never reach the network; they call `run_update_check` directly.
#[cfg_attr(
    test,
    expect(dead_code, reason = "Engine::open starts it outside tests")
)]
pub(super) fn start_update_checks(inner: &Arc<Inner>) {
    // Startup isn't slowed by the first check.
    const FIRST_CHECK_AFTER: Duration = Duration::from_secs(15);
    const CHECK_EVERY: Duration = Duration::from_secs(24 * 60 * 60);
    let inner = Arc::downgrade(inner);
    let runtime = match inner.upgrade() {
        Some(inner) => inner.runtime.clone(),
        None => return,
    };
    runtime.spawn(async move {
        tokio::time::sleep(FIRST_CHECK_AFTER).await;
        loop {
            let Some(inner) = inner.upgrade() else { return };
            Engine { inner }.run_update_check().await;
            tokio::time::sleep(CHECK_EVERY).await;
        }
    });
}

impl Engine {
    pub fn marketplaces(&self) -> Result<Vec<MarketplaceSourceSummary>> {
        Ok(self.inner.marketplace_summaries())
    }

    /// Fetch and validate `url`'s index, then save it as a **disabled** source
    /// and return its summary for the trust prompt. Trusting it enables it
    /// (`set_marketplace_enabled`); cancelling removes it.
    pub async fn add_marketplace(&self, url: &str) -> Result<MarketplaceSourceSummary> {
        let url = sources::normalize_url(url)?;
        let existing = self.inner.marketplace_sources();
        if let Some(known) = existing.iter().find(|s| s.url == url) {
            bail!("{url} is already a source, as \"{}\"", known.name);
        }
        let probed = self
            .inner
            .marketplaces
            .probe(&url)
            .await
            .with_context(|| format!("{url} isn't a usable marketplace"))?;
        let source = MarketplaceSource {
            id: sources::unique_id(probed.name(), &existing),
            name: probed.display_name().to_owned(),
            url,
            enabled: false,
        };
        // The disk check above may be stale by now; re-read before writing.
        self.inner.change_sources(|list| {
            list.push(source.clone());
            Ok(())
        })?;
        self.inner.marketplaces.adopt(&source, probed).await;
        self.inner.marketplaces_changed();
        Ok(self.inner.marketplaces.summary(&source))
    }

    pub fn remove_marketplace(&self, id: &str) -> Result<()> {
        self.inner.change_sources(|list| {
            let before = list.len();
            list.retain(|s| s.id != id);
            if list.len() == before {
                bail!("There's no marketplace \"{id}\"");
            }
            Ok(())
        })?;
        self.inner.marketplaces.forget(id);
        self.inner.marketplaces_changed();
        Ok(())
    }

    pub fn set_marketplace_enabled(&self, id: &str, enabled: bool) -> Result<()> {
        self.inner.change_sources(|list| {
            let source = list
                .iter_mut()
                .find(|s| s.id == id)
                .ok_or_else(|| anyhow!("There's no marketplace \"{id}\""))?;
            source.enabled = enabled;
            Ok(())
        })?;
        self.inner.marketplaces_changed();
        Ok(())
    }

    /// One page of results from every enabled source (or `query.source`):
    /// static sources' cached indexes, refetched first when stale, and the
    /// servers of sources with the search API, merged into one list.
    pub async fn marketplace_search(&self, query: MarketplaceQuery) -> Result<MarketplaceResults> {
        let enabled = self.inner.enabled_sources(query.source.as_deref())?;
        self.inner.refresh_sources(&enabled, false).await;
        let installed = self.inner.installed_versions();
        let app = app_version();
        let ctx = SearchContext {
            app: &app,
            installed: &installed,
        };
        let (results, errors_changed) =
            feed::search(&self.inner.marketplaces, &enabled, &ctx, &query).await?;
        if errors_changed {
            self.inner.marketplaces_changed();
        }
        Ok(results)
    }

    /// One extension as `source` lists it; `None`: the first enabled source
    /// that has it.
    pub async fn marketplace_detail(
        &self,
        id: &str,
        source: Option<&str>,
    ) -> Result<MarketplaceDetail> {
        let enabled = self.inner.enabled_sources(None)?;
        self.inner.refresh_sources(&enabled, false).await;
        let found = self.inner.find_listing(id, source, &enabled).await?;
        let app = app_version();
        let installed = self.inner.installed_versions();
        let latest = found.entry.latest(&app);
        let base = &found.source.url;
        let fetch_text = |resource: &Option<String>| {
            let resource = resource.clone();
            async move {
                let resource = resource?;
                let text = self.inner.marketplaces.fetch_text(base, &resource).await;
                text.map_err(|e| tracing::warn!("{id}: {e:#}")).ok()
            }
        };
        let (readme, changelog, manifest) = futures::join!(
            fetch_text(&latest.readme),
            fetch_text(&latest.changelog),
            self.inner.marketplaces.fetch_text(base, &latest.manifest),
        );
        let capabilities =
            match manifest.and_then(|text| parse_published(&text, &found.entry.id, latest)) {
                Ok((manifest, _)) => marketplace_capabilities(&manifest, latest),
                Err(e) => {
                    tracing::warn!("{id}: {e:#}");
                    Vec::new()
                }
            };
        let listing = Listing {
            source_id: &found.source.id,
            featured: &found.featured,
            icons: &found.icons,
        };
        let ctx = SearchContext {
            app: &app,
            installed: &installed,
        };
        let others = enabled.iter().filter(|s| s.id != found.source.id);
        let also_in: Vec<(String, Option<market::index::Rating>)> =
            join_all(others.map(|s| async move {
                let (entry, _) = self.inner.lookup(s, id, false).await?;
                Some((s.id.clone(), entry.rating))
            }))
            .await
            .into_iter()
            .flatten()
            .collect();
        Ok(MarketplaceDetail {
            entry: search::to_entry(&listing, &found.entry, &ctx),
            versions: found
                .entry
                .versions
                .iter()
                .map(|v| MarketplaceVersion {
                    version: v.version.clone(),
                    engines: v.engines.muon.clone(),
                    compatible: v.is_compatible(&app),
                    published_at: v.published_at.clone(),
                    size: v.size,
                    yanked: v.yanked,
                })
                .collect(),
            readme,
            changelog,
            capabilities,
            also_rated: also_in
                .iter()
                .filter_map(|(source, rating)| {
                    Some(SourceRating {
                        source: source.clone(),
                        rating: (*rating)?,
                    })
                })
                .collect(),
            also_in: also_in.into_iter().map(|(source, _)| source).collect(),
            accepts_ratings: found.accepts_ratings,
        })
    }

    /// Work out what an install would do, for the consent dialog.
    pub async fn extension_plan_install(&self, request: InstallRequest) -> Result<InstallPlan> {
        let (mut plan, payload) = match request {
            InstallRequest::Marketplace {
                id,
                source,
                version,
            } => {
                self.plan_marketplace(&id, source.as_deref(), version.as_deref())
                    .await?
            }
            InstallRequest::File { path } => self.plan_file(Path::new(&path)).await?,
            InstallRequest::Folder { path } => self.plan_folder(Path::new(&path)).await?,
            InstallRequest::Dev { path } => self.plan_dev(&path).await?,
        };
        let registry = self.inner.extensions();
        // What was granted before: the installed copy's, or a linked dev
        // folder's (a reload added capabilities); asking again marks the new ones.
        let before = match &plan.source {
            ExtensionSource::Dev { path } => registry
                .state()
                .dev
                .iter()
                .find(|link| link.path == *path)
                .map(|link| (plan.version.clone(), link.granted.clone())),
            _ => registry.state().installed.get(&plan.id).map(|i| {
                // As loaded, so grants from before ids carried detail hashes count.
                let granted = registry
                    .extension(&plan.id)
                    .filter(|e| !e.is_bundled())
                    .map_or_else(|| i.granted.clone(), |e| e.granted.clone());
                (i.version.clone(), granted)
            }),
        };
        let granted: BTreeSet<&str> = before
            .iter()
            .flat_map(|(_, granted)| granted.iter().map(String::as_str))
            .collect();
        plan.new_permissions = plan
            .capabilities
            .iter()
            .map(|c| c.id.clone())
            .filter(|id| !granted.contains(id.as_str()))
            .collect();
        if before.is_some() {
            let installed = registry
                .extension(&plan.id)
                .and_then(|e| e.package.as_deref().ok())
                .map(capabilities::of_package)
                .unwrap_or_default();
            mark_changes(&mut plan, &installed);
        }
        plan.replaces = before.map(|(version, _)| version);
        self.inner.marketplaces.store_plan(plan.clone(), payload);
        Ok(plan)
    }

    /// Carry out a plan, emitting `ExtensionInstallProgress` as it goes.
    pub async fn extension_install(&self, plan_id: &str) -> Result<ExtensionSummary> {
        let stored = self.inner.marketplaces.take_plan(plan_id)?;
        let progress = |phase, received, total, error: Option<String>| {
            self.inner
                .emitter
                .engine_event(EngineEvent::ExtensionInstallProgress {
                    plan_id: plan_id.to_owned(),
                    phase,
                    received,
                    total,
                    error,
                });
        };
        match self
            .install_stored(&stored.plan, stored.payload, &progress)
            .await
        {
            Ok(summary) => {
                progress(InstallPhase::Done, stored.plan.size, stored.plan.size, None);
                self.inner.marketplaces.forget_update(&summary.id);
                Ok(summary)
            }
            Err(error) => {
                progress(
                    InstallPhase::Failed,
                    0,
                    stored.plan.size,
                    Some(format!("{error:#}")),
                );
                Err(error)
            }
        }
    }

    /// Refetch the indexes; returns the extensions that have an update.
    /// Each is checked only against the source it was installed from.
    pub async fn extension_check_updates(&self) -> Result<Vec<ExtensionSummary>> {
        let state = self.inner.extensions().state().clone();
        let sources = self.inner.marketplace_sources();
        let wanted: Vec<MarketplaceSource> = sources
            .iter()
            .filter(|s| s.enabled)
            .filter(|s| {
                state.installed.values().any(|i| {
                    matches!(&i.source, ExtensionSource::Marketplace { source_id, .. } if *source_id == s.id)
                })
            })
            .cloned()
            .collect();
        self.inner.refresh_sources(&wanted, true).await;
        let app = &app_version();
        let checks = state.installed.iter().filter_map(|(id, installed)| {
            let ExtensionSource::Marketplace { source_id, .. } = &installed.source else {
                return None;
            };
            let source = wanted.iter().find(|s| s.id == *source_id)?;
            Some(async move {
                let (entry, _) = self.inner.lookup(source, id, true).await?;
                let update = update_for(&entry, &installed.version, &installed.granted, app)?;
                Some((id.clone(), update))
            })
        });
        let updates: HashMap<String, ExtensionUpdate> =
            join_all(checks).await.into_iter().flatten().collect();
        self.inner.marketplaces.set_updates(updates.clone());
        let mut summaries: Vec<ExtensionSummary> = self
            .extensions(None)?
            .extensions
            .into_iter()
            .filter_map(|mut summary| {
                summary.update = Some(updates.get(&summary.id)?.clone());
                Some(summary)
            })
            .collect();
        summaries.sort_by(|a, b| a.display_name.cmp(&b.display_name));
        Ok(summaries)
    }

    /// One scheduled update check, following the update settings.
    async fn run_update_check(&self) {
        let text = self.inner.store.settings_text();
        let setting = |key: &str, default: bool| {
            preferences::parse_object(&text)
                .ok()
                .and_then(|file| file.get(key)?.as_bool())
                .unwrap_or(default)
        };
        if !setting(keys::CHECK_FOR_UPDATES, true) {
            return;
        }
        let updates = match self.extension_check_updates().await {
            Ok(updates) => updates,
            Err(e) => return tracing::warn!("extension update check failed: {e:#}"),
        };
        if updates.is_empty() {
            return;
        }
        if setting(keys::AUTO_UPDATE, false) {
            for summary in updates.iter().filter(|s| {
                s.update
                    .as_ref()
                    .is_some_and(|u| u.new_permissions.is_empty())
            }) {
                if let Err(e) = self.auto_update(&summary.id).await {
                    tracing::warn!("couldn't update {}: {e:#}", summary.id);
                }
            }
        }
        // The list shows what's waiting.
        let generation = self.inner.extensions().generation();
        self.inner
            .emitter
            .engine_event(EngineEvent::ExtensionsChanged { generation });
    }

    async fn auto_update(&self, id: &str) -> Result<()> {
        let plan = self
            .extension_plan_install(InstallRequest::Marketplace {
                id: id.to_owned(),
                source: None,
                version: None,
            })
            .await?;
        if !plan.new_permissions.is_empty() {
            self.inner.marketplaces.note_update(
                id,
                ExtensionUpdate {
                    version: plan.version.clone(),
                    new_permissions: plan.new_permissions,
                },
            );
            bail!("it asks for more than was granted, or changes it; it waits for consent");
        }
        self.extension_install(&plan.plan_id).await.map(|_| ())
    }

    // ---- Plans --------------------------------------------------------------

    async fn plan_marketplace(
        &self,
        id: &str,
        source: Option<&str>,
        version: Option<&str>,
    ) -> Result<(InstallPlan, PlanPayload)> {
        // An installed extension updates from where it came from, never
        // silently from another source.
        let recorded = match self.inner.extensions().state().installed.get(id) {
            Some(installed) => match &installed.source {
                ExtensionSource::Marketplace { source_id, .. } => Some(source_id.clone()),
                _ => None,
            },
            None => None,
        };
        let source = source.map(str::to_owned).or(recorded);
        let enabled = self.inner.enabled_sources(source.as_deref())?;
        self.inner.refresh_sources(&enabled, false).await;
        let found = self
            .inner
            .find_listing(id, source.as_deref(), &enabled)
            .await?;
        let app = app_version();
        let chosen = match version {
            Some(version) => found
                .entry
                .version(version)
                .ok_or_else(|| anyhow!("{} has no version {version}", found.entry.display_name))?,
            None => found.entry.newest_compatible(&app).ok_or_else(|| {
                anyhow!(
                    "{} needs Muon {}; this is {app}",
                    found.entry.display_name,
                    found.entry.versions[0].engines.muon
                )
            })?,
        };
        if chosen.yanked {
            bail!(
                "{} {} was withdrawn by its publisher",
                found.entry.display_name,
                chosen.version
            );
        }
        if !chosen.is_compatible(&app) {
            bail!(
                "{} {} needs Muon {}; this is {app}",
                found.entry.display_name,
                chosen.version,
                chosen.engines.muon
            );
        }
        let base = reqwest::Url::parse(&found.source.url)?;
        let download = index::resolve(&base, &chosen.download)?;
        let text = self
            .inner
            .marketplaces
            .fetch_text(&found.source.url, &chosen.manifest)
            .await?;
        let (manifest, value) = parse_published(&text, id, chosen)?;
        // Consent is computed from the package itself: its provider files
        // name where prompts go, and the index can't vouch for them.
        let bytes = self
            .inner
            .marketplaces
            .download(&download, chosen.size, &chosen.sha256, |_, _| {})
            .await?;
        let capabilities = {
            let expected = Expected {
                id: Some(id.to_owned()),
                version: Some(chosen.version.clone()),
                sha256: Some(chosen.sha256.clone()),
                manifest: Some(value.clone()),
                ..Expected::default()
            };
            let bytes = bytes.clone();
            tokio::task::spawn_blocking(move || -> Result<Vec<Capability>> {
                let scratch = Scratch::new()?;
                let report = install::install_archive(
                    &scratch.0,
                    &bytes,
                    &expected,
                    crate::preferences::is_core_key,
                )?;
                let (manifest, providers) = installed_manifest(&report.dir)?;
                Ok(capabilities::of_folder(&report.dir, &manifest, &providers))
            })
            .await??
        };
        let plan = InstallPlan {
            plan_id: new_plan_id(),
            id: id.to_owned(),
            display_name: manifest.display_name.clone(),
            publisher: MarketplacePublisher {
                id: found.entry.publisher.id.clone(),
                display_name: found.entry.publisher.display_name.clone(),
                verified: found.entry.publisher.verified,
            },
            version: chosen.version.clone(),
            size: chosen.size,
            source: ExtensionSource::Marketplace {
                source_id: found.source.id.clone(),
                url: found.source.url.clone(),
                sha256: chosen.sha256.clone(),
            },
            capabilities,
            new_permissions: Vec::new(),
            replaces: None,
        };
        let payload = PlanPayload::Marketplace {
            bytes,
            sha256: chosen.sha256.clone(),
            manifest: value,
        };
        Ok((plan, payload))
    }

    async fn plan_file(&self, path: &Path) -> Result<(InstallPlan, PlanPayload)> {
        let bytes = read_package(path).await?;
        let sha256 = market::sha256_hex(&bytes);
        // Unpack into a scratch folder to validate it and read what it
        // contributes; the real install unpacks it again.
        let scratch = Scratch::new()?;
        let report = {
            let dir = scratch.0.clone();
            tokio::task::spawn_blocking(move || {
                install::install_archive(
                    &dir,
                    &bytes,
                    &Expected::default(),
                    crate::preferences::is_core_key,
                )
            })
            .await??
        };
        let (manifest, providers) = installed_manifest(&report.dir)?;
        let plan = InstallPlan {
            plan_id: new_plan_id(),
            id: manifest.id.clone(),
            display_name: manifest.display_name.clone(),
            publisher: local_publisher(&manifest),
            version: manifest.version.clone(),
            size: std::fs::metadata(path)?.len(),
            source: ExtensionSource::File {
                path: path.to_string_lossy().into_owned(),
                sha256: sha256.clone(),
            },
            capabilities: capabilities::of_folder(&report.dir, &manifest, &providers),
            new_permissions: Vec::new(),
            replaces: None,
        };
        Ok((
            plan,
            PlanPayload::File {
                path: path.to_owned(),
                sha256,
            },
        ))
    }

    async fn plan_folder(&self, path: &Path) -> Result<(InstallPlan, PlanPayload)> {
        let folder = path.to_owned();
        let (manifest, providers, size) = tokio::task::spawn_blocking(move || -> Result<_> {
            let manifest = install::folder_manifest(&folder)?;
            let providers = provider_texts(&folder, &manifest)?;
            Ok((manifest, providers, folder_size(&folder)))
        })
        .await??;
        let reviewed = install::Reviewed::new(&manifest, providers.clone())?;
        let plan = InstallPlan {
            plan_id: new_plan_id(),
            id: manifest.id.clone(),
            display_name: manifest.display_name.clone(),
            publisher: local_publisher(&manifest),
            version: manifest.version.clone(),
            size,
            source: ExtensionSource::Folder {
                path: path.to_string_lossy().into_owned(),
            },
            capabilities: capabilities::of_folder(path, &manifest, &providers),
            new_permissions: Vec::new(),
            replaces: None,
        };
        Ok((
            plan,
            PlanPayload::Folder {
                path: path.to_owned(),
                reviewed,
            },
        ))
    }

    /// Linking a dev folder: the consent dialog lists what it declares now.
    async fn plan_dev(&self, path: &str) -> Result<(InstallPlan, PlanPayload)> {
        let path = path.to_owned();
        let (folder, manifest, providers, size) =
            tokio::task::spawn_blocking(move || -> Result<_> {
                let (folder, manifest) = super::extensions::dev_folder(&path)?;
                let providers = provider_texts(&folder, &manifest)?;
                let size = folder_size(&folder);
                Ok((folder, manifest, providers, size))
            })
            .await??;
        let plan = InstallPlan {
            plan_id: new_plan_id(),
            id: manifest.id.clone(),
            display_name: manifest.display_name.clone(),
            publisher: local_publisher(&manifest),
            version: manifest.version.clone(),
            size,
            source: ExtensionSource::Dev {
                path: folder.to_string_lossy().into_owned(),
            },
            capabilities: capabilities::of_folder(&folder, &manifest, &providers),
            new_permissions: Vec::new(),
            replaces: None,
        };
        Ok((plan, PlanPayload::Dev { path: folder }))
    }

    async fn install_stored(
        &self,
        plan: &InstallPlan,
        payload: PlanPayload,
        progress: &(impl Fn(InstallPhase, u64, u64, Option<String>) + Sync),
    ) -> Result<ExtensionSummary> {
        if let PlanPayload::Dev { path } = &payload {
            // Only what the dialog showed is granted; anything the folder
            // gained since keeps it off until asked again.
            let granted = plan.capabilities.iter().map(|c| c.id.clone()).collect();
            return self.inner.link_dev(path, &plan.id, granted);
        }
        let expected = Expected {
            id: Some(plan.id.clone()),
            version: Some(plan.version.clone()),
            capabilities: Some(plan.capabilities.iter().map(|c| c.id.clone()).collect()),
            ..Expected::default()
        };
        let dir = self.inner.store.extensions_dir();
        let report = match payload {
            PlanPayload::Marketplace {
                bytes,
                sha256,
                manifest,
            } => {
                progress(InstallPhase::Verifying, plan.size, plan.size, None);
                let expected = Expected {
                    sha256: Some(sha256),
                    manifest: Some(manifest),
                    ..expected
                };
                progress(InstallPhase::Installing, plan.size, plan.size, None);
                tokio::task::spawn_blocking(move || {
                    install::install_archive(
                        &dir,
                        &bytes,
                        &expected,
                        crate::preferences::is_core_key,
                    )
                })
                .await??
            }
            PlanPayload::File { path, sha256 } => {
                let bytes = read_package(&path).await?;
                progress(InstallPhase::Verifying, plan.size, plan.size, None);
                if market::sha256_hex(&bytes) != sha256 {
                    bail!(
                        "{} changed since you reviewed it; install it again",
                        path.display()
                    );
                }
                let expected = Expected {
                    sha256: Some(sha256),
                    ..expected
                };
                progress(InstallPhase::Installing, plan.size, plan.size, None);
                tokio::task::spawn_blocking(move || {
                    install::install_archive(
                        &dir,
                        &bytes,
                        &expected,
                        crate::preferences::is_core_key,
                    )
                })
                .await??
            }
            PlanPayload::Dev { .. } => unreachable!("dev links return above"),
            PlanPayload::Folder { path, reviewed } => {
                progress(InstallPhase::Installing, 0, plan.size, None);
                let expected = Expected {
                    reviewed: Some(reviewed),
                    ..expected
                };
                tokio::task::spawn_blocking(move || {
                    install::install_folder(&dir, &path, &expected, crate::preferences::is_core_key)
                })
                .await??
            }
        };
        let granted = plan.capabilities.iter().map(|c| c.id.clone()).collect();
        self.inner
            .finish_install(&report, plan.source.clone(), granted)
    }
}

/// The listing an install or detail page uses.
struct Found {
    source: MarketplaceSource,
    featured: Vec<String>,
    icons: market::Icons,
    entry: IndexEntry,
    /// The source takes star ratings.
    accepts_ratings: bool,
}

impl Inner {
    fn marketplace_sources(&self) -> Vec<MarketplaceSource> {
        sources::read(&self.store.settings_text())
    }

    fn marketplace_summaries(&self) -> Vec<MarketplaceSourceSummary> {
        self.marketplace_sources()
            .iter()
            .map(|s| self.marketplaces.summary(s))
            .collect()
    }

    fn marketplaces_changed(&self) {
        self.emitter.engine_event(EngineEvent::MarketplacesChanged {
            sources: self.marketplace_summaries(),
        });
    }

    /// Edit the source list in settings.json.
    fn change_sources(
        &self,
        change: impl FnOnce(&mut Vec<MarketplaceSource>) -> Result<()>,
    ) -> Result<()> {
        let text = self.store.settings_text();
        let mut list = sources::read(&text);
        change(&mut list)?;
        self.store
            .save_settings_text(&sources::write(&text, &list)?)
    }

    /// Enabled sources, or just `only` (which must exist and be enabled).
    fn enabled_sources(&self, only: Option<&str>) -> Result<Vec<MarketplaceSource>> {
        let all = self.marketplace_sources();
        match only {
            None => Ok(all.into_iter().filter(|s| s.enabled).collect()),
            Some(id) => {
                let source = all
                    .into_iter()
                    .find(|s| s.id == id)
                    .ok_or_else(|| anyhow!("There's no marketplace \"{id}\""))?;
                if !source.enabled {
                    bail!("The marketplace \"{}\" is turned off", source.name);
                }
                Ok(vec![source])
            }
        }
    }

    /// Refetch stale (or, with `force`, all) indexes concurrently.
    async fn refresh_sources(&self, list: &[MarketplaceSource], force: bool) {
        let refreshed = join_all(list.iter().map(|s| self.marketplaces.refresh(s, force))).await;
        if refreshed.into_iter().any(|fetched| fetched) {
            self.marketplaces_changed();
        }
    }

    /// `id` in `source`, or in the first of `enabled` that lists it. A
    /// server's extension document is revalidated (a 304 at most), so a
    /// detail page or an install never acts on a version since yanked.
    async fn find_listing(
        &self,
        id: &str,
        source: Option<&str>,
        enabled: &[MarketplaceSource],
    ) -> Result<Found> {
        for candidate in enabled
            .iter()
            .filter(|s| source.is_none_or(|want| s.id == want))
        {
            let Some((entry, snapshot)) = self.lookup(candidate, id, true).await else {
                continue;
            };
            let icons = match &snapshot.api {
                Some(_) => {
                    self.marketplaces
                        .icons_for(candidate, std::slice::from_ref(&entry))
                        .await
                }
                None => (*snapshot.icons).clone(),
            };
            return Ok(Found {
                source: candidate.clone(),
                featured: snapshot.featured().to_vec(),
                icons,
                entry,
                accepts_ratings: snapshot.api.as_ref().is_some_and(|api| api.takes_ratings()),
            });
        }
        match source {
            Some(source) => bail!("The marketplace \"{source}\" doesn't list {id}"),
            None => bail!("No enabled marketplace lists {id}"),
        }
    }

    /// `id` as `source` lists it: its extension document when the source
    /// has the server API (falling back to its index, if any), else its
    /// index entry. `revalidate` asks the server even within `max-age`.
    async fn lookup(
        &self,
        source: &MarketplaceSource,
        id: &str,
        revalidate: bool,
    ) -> Option<(IndexEntry, Snapshot)> {
        let snapshot = self.marketplaces.snapshot(source)?;
        if let Some(api) = &snapshot.api {
            match self
                .marketplaces
                .extension_doc(source, api, id, revalidate)
                .await
            {
                Ok(entry) => return Some((entry?, snapshot)),
                Err(e) if snapshot.index.is_none() => {
                    tracing::warn!("marketplace {}: {id}: {e:#}", source.id);
                    return None;
                }
                Err(e) => tracing::warn!("marketplace {}: {id}: using its index: {e:#}", source.id),
            }
        }
        let entry = snapshot.index.as_ref()?.entry(id)?.clone();
        Some((entry, snapshot))
    }

    /// Installed extension id to version.
    fn installed_versions(&self) -> HashMap<String, String> {
        self.extensions()
            .state()
            .installed
            .iter()
            .map(|(id, i)| (id.clone(), i.version.clone()))
            .collect()
    }
}

/// Each capability the plan asks about again that the installed version has
/// with other details gets those details as `previous_detail`.
fn mark_changes(plan: &mut InstallPlan, installed: &[Capability]) {
    for cap in &mut plan.capabilities {
        if !plan.new_permissions.contains(&cap.id) {
            continue;
        }
        cap.previous_detail = installed
            .iter()
            .find(|old| old.id != cap.id && base_id(&old.id) == base_id(&cap.id))
            .map(|old| old.detail.clone().unwrap_or_default());
    }
}

/// The newest compatible version above `current` that isn't yanked, if
/// any, with the permissions the index says it adds. The index lists ids
/// without detail hashes, so this is a hint; planning the update decides.
fn update_for(
    entry: &IndexEntry,
    current: &str,
    granted: &[String],
    app: &semver::Version,
) -> Option<ExtensionUpdate> {
    let current = semver::Version::parse(current).ok()?;
    let newest: &IndexVersion = entry.newest_compatible(app)?;
    if semver::Version::parse(&newest.version).ok()? <= current {
        return None;
    }
    Some(ExtensionUpdate {
        version: newest.version.clone(),
        new_permissions: newest
            .permissions
            .iter()
            .filter(|p| !granted.iter().any(|g| base_id(g) == base_id(p)))
            .cloned()
            .collect(),
    })
}

/// Parse a version's published manifest and check it names that version.
fn parse_published(
    text: &str,
    id: &str,
    version: &IndexVersion,
) -> Result<(Manifest, serde_json::Value)> {
    let value: serde_json::Value = serde_json::from_str(text)
        .map_err(|e| anyhow!("The published manifest isn't JSON: {e}"))?;
    let manifest: Manifest = serde_json::from_value(value.clone())
        .map_err(|e| anyhow!("The published manifest isn't valid: {e}"))?;
    if manifest.id != id || manifest.version != version.version {
        bail!(
            "The published manifest is {} {}, not {id} {}",
            manifest.id,
            manifest.version,
            version.version
        );
    }
    Ok((manifest, value))
}

/// Capabilities from a published manifest, for the detail page. Provider
/// files are inside the package, so their hosts aren't known before
/// download; the index's `provider:` ids stand in for them. Installing
/// computes them from the package.
fn marketplace_capabilities(manifest: &Manifest, version: &IndexVersion) -> Vec<Capability> {
    let mut list = capabilities(manifest, &[]);
    for id in &version.permissions {
        let text = if let Some(provider) = id.strip_prefix("provider:") {
            format!("Adds the {provider} model provider, which sends your prompts to its server")
        } else if id == capabilities::SKILL_SCRIPTS {
            "Includes scripts the agent can run".to_owned()
        } else {
            continue;
        };
        if !list.iter().any(|c| c.id == *id) {
            let group = if id == capabilities::SKILL_SCRIPTS {
                CapabilityGroup::Code
            } else {
                CapabilityGroup::Data
            };
            list.push(Capability {
                id: id.clone(),
                group,
                text,
                detail: None,
                previous_detail: None,
            });
        }
    }
    list
}

/// The publisher of a file or folder install, which no marketplace vouches for.
fn local_publisher(manifest: &Manifest) -> MarketplacePublisher {
    let id = manifest.id.split('.').next().unwrap_or_default().to_owned();
    MarketplacePublisher {
        display_name: manifest
            .publisher
            .as_ref()
            .map_or_else(|| id.clone(), |p| p.display_name.clone()),
        id,
        verified: false,
    }
}

/// The manifest and provider files of an unpacked package.
fn installed_manifest(dir: &Path) -> Result<(Manifest, Vec<String>)> {
    let manifest = install::folder_manifest(dir)?;
    let providers = provider_texts(dir, &manifest)?;
    Ok((manifest, providers))
}

pub(super) fn provider_texts(dir: &Path, manifest: &Manifest) -> Result<Vec<String>> {
    manifest
        .contributes
        .providers
        .iter()
        .map(|path| {
            std::fs::read_to_string(dir.join(path)).with_context(|| format!("Cannot read {path}"))
        })
        .collect()
}

async fn read_package(path: &Path) -> Result<Vec<u8>> {
    let size = tokio::fs::metadata(path)
        .await
        .with_context(|| format!("Cannot read {}", path.display()))?
        .len();
    if size > market::MAX_ARCHIVE_BYTES {
        bail!(
            "{} is larger than {} MB",
            path.display(),
            market::MAX_ARCHIVE_BYTES / 1024 / 1024
        );
    }
    tokio::fs::read(path)
        .await
        .with_context(|| format!("Cannot read {}", path.display()))
}

fn folder_size(dir: &Path) -> u64 {
    ignore::WalkBuilder::new(dir)
        .standard_filters(false)
        .build()
        .filter_map(|e| e.ok()?.metadata().ok())
        .filter(|m| m.is_file())
        .map(|m| m.len())
        .sum()
}

fn app_version() -> semver::Version {
    semver::Version::parse(env!("CARGO_PKG_VERSION")).expect("the crate version is semver")
}

fn new_plan_id() -> String {
    format!("plan-{}", uuid::Uuid::new_v4())
}

/// A temporary folder, removed when dropped.
struct Scratch(PathBuf);

impl Scratch {
    fn new() -> Result<Self> {
        let dir = std::env::temp_dir().join(format!("muon-plan-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir)?;
        Ok(Self(dir))
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[path = "marketplace_ratings.rs"]
mod ratings;

#[cfg(test)]
#[path = "marketplace_tests.rs"]
mod tests;
