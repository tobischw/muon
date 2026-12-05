//! Marketplace sources speaking the open `muon-marketplace/1.1` protocol
//! (docs/marketplace-protocol.md): discovering whether each source is a
//! static index or has the server API, caching the index or root document
//! with its ETag, the icons lists show, downloads checked against the
//! sha256, install plans waiting for consent, and the updates last found.
//! `engine/marketplace.rs` drives it; `remote.rs` talks to server APIs,
//! `ratings.rs` sends star ratings and `feed.rs` merges every source into
//! one paged list.

pub mod api;
pub mod feed;
mod fetch;
pub mod index;
mod ratings;
mod remote;
pub mod search;
pub mod sources;
#[cfg(test)]
pub(crate) mod test_server;

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use anyhow::{Result, anyhow, bail};
use base64::Engine as _;
use reqwest::Url;
use serde::{Deserialize, Serialize};

use self::api::Api;
pub use self::fetch::check_url;
pub use super::install::{MAX_ARCHIVE_BYTES, sha256_hex};
use self::fetch::{Fetched, Fetcher};
use self::index::{Index, IndexEntry};
use crate::protocol::{
    ExtensionUpdate, InstallPlan, MarketplaceSource, MarketplaceSourceSummary, Millis, now_ms,
};

/// Entry id to its icon as a `data:` URL, for icons that are files.
pub type Icons = HashMap<String, String>;

pub const MAX_INDEX_BYTES: u64 = 8 * 1024 * 1024;
/// Manifests, READMEs, changelogs, root documents.
const MAX_TEXT_BYTES: u64 = 1024 * 1024;
const MAX_ICON_BYTES: u64 = 256 * 1024;
/// How long an index stays fresh when the source doesn't say (`max-age`).
const DEFAULT_MAX_AGE: Duration = Duration::from_secs(300);
const LONGEST_MAX_AGE: Duration = Duration::from_secs(24 * 60 * 60);
/// Consent covers a plan for this long.
pub const PLAN_LIFETIME: Duration = Duration::from_secs(10 * 60);
const ICON_FETCHES_AT_ONCE: usize = 8;

/// Every source's cached index or API, plus pending install plans.
pub struct Marketplaces {
    fetcher: Fetcher,
    /// `~/.muon/extensions/.cache/marketplaces`, one folder per source id.
    cache_dir: PathBuf,
    sources: Mutex<HashMap<String, Cached>>,
    /// Held while refetching, so concurrent searches fetch once.
    refreshing: tokio::sync::Mutex<()>,
    /// Server API responses, kept in memory only (§6.5).
    responses: Mutex<remote::Responses>,
    plans: Mutex<HashMap<String, StoredPlan>>,
    updates: Mutex<HashMap<String, ExtensionUpdate>>,
    /// Stars sent this session by (source id, extension id), for sources
    /// that can't say what this install gave (`mine` is optional).
    given: Mutex<HashMap<(String, String), u8>>,
}

/// What a source turned out to be, and so which document its ETag is for
/// and the next refresh revalidates.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
enum Kind {
    /// Not fetched yet: discover it.
    #[default]
    Unknown,
    /// `index.json` (a static source, or an index that names its API).
    Index,
    /// A root document advertising the server API (§6.1).
    Root,
}

/// One source's last good index or API, and how the last fetch went.
#[derive(Default)]
struct Cached {
    url: String,
    kind: Kind,
    index: Option<Arc<Index>>,
    api: Option<Arc<Api>>,
    /// The index's icons by entry id.
    icons: Arc<Icons>,
    /// Every icon fetched so far, keyed by `<id>@<version>`.
    icons_by_key: HashMap<String, String>,
    etag: Option<String>,
    fetched_at: Option<Millis>,
    fresh_until: Option<Instant>,
    error: Option<String>,
}

/// What's kept next to a cached `index.json` or `root.json`.
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct CacheMeta {
    url: String,
    /// Caches from before 1.1 have no kind; they hold an index.
    #[serde(default)]
    kind: Kind,
    etag: Option<String>,
    fetched_at: Millis,
}

/// A source's index or root document, as last fetched.
pub struct Probed {
    discovered: Discovered,
    bytes: Vec<u8>,
    etag: Option<String>,
}

enum Discovered {
    Index(Arc<Index>),
    Root(Arc<Api>),
}

impl Probed {
    /// The source's `name`, its suggested id.
    pub fn name(&self) -> &str {
        match &self.discovered {
            Discovered::Index(index) => &index.name,
            Discovered::Root(api) => &api.name,
        }
    }

    pub fn display_name(&self) -> &str {
        match &self.discovered {
            Discovered::Index(index) => &index.display_name,
            Discovered::Root(api) => &api.display_name,
        }
    }
}

/// What a search, a detail page or an install reads from a source.
#[derive(Clone)]
pub struct Snapshot {
    /// A static source's index (or an index that also names an API).
    pub index: Option<Arc<Index>>,
    /// Present when the source has the server API: use it instead.
    pub api: Option<Arc<Api>>,
    /// The index's icons by entry id.
    pub icons: Arc<Icons>,
}

impl Snapshot {
    /// Ids listed first when browsing.
    pub fn featured(&self) -> &[String] {
        match (&self.api, &self.index) {
            (Some(api), _) => &api.featured,
            (None, Some(index)) => &index.featured,
            (None, None) => &[],
        }
    }
}

/// A plan the user hasn't confirmed yet.
#[derive(Debug, Clone)]
pub struct StoredPlan {
    pub plan: InstallPlan,
    pub payload: PlanPayload,
    created: Instant,
}

/// Where a plan's bytes come from, and what they must match.
#[derive(Debug, Clone)]
pub enum PlanPayload {
    /// Downloaded and checked when planned, so consent covers the package
    /// itself, including its provider files.
    Marketplace {
        bytes: Vec<u8>,
        sha256: String,
        /// The published manifest consent was given for.
        manifest: serde_json::Value,
    },
    File {
        path: PathBuf,
        sha256: String,
    },
    Folder {
        path: PathBuf,
        /// What the consent dialog was built from; the copy must match it.
        reviewed: crate::extensions::install::Reviewed,
    },
    /// Link a dev folder, granting the plan's capabilities and no others.
    Dev {
        path: PathBuf,
    },
}

impl Marketplaces {
    pub fn new(cache_dir: PathBuf) -> Self {
        Self {
            fetcher: Fetcher::default(),
            cache_dir,
            sources: Mutex::new(HashMap::new()),
            refreshing: tokio::sync::Mutex::new(()),
            responses: Mutex::new(remote::Responses::default()),
            plans: Mutex::new(HashMap::new()),
            updates: Mutex::new(HashMap::new()),
            given: Mutex::new(HashMap::new()),
        }
    }

    pub fn summary(&self, source: &MarketplaceSource) -> MarketplaceSourceSummary {
        let mut sources = self.sources.lock().expect("marketplaces lock");
        let cached = self.cached(&mut sources, source);
        let count = match (&cached.api, &cached.index) {
            (Some(api), _) if api.extension_count.is_some() => api.extension_count,
            (_, Some(index)) => Some(index.extensions.len() as u32),
            _ => None,
        };
        MarketplaceSourceSummary {
            source: source.clone(),
            extension_count: count,
            fetched_at: cached.fetched_at,
            error: cached.error.clone(),
        }
    }

    /// What a source last offered: its index, its API, or both.
    pub fn snapshot(&self, source: &MarketplaceSource) -> Option<Snapshot> {
        let mut sources = self.sources.lock().expect("marketplaces lock");
        let cached = self.cached(&mut sources, source);
        if cached.index.is_none() && cached.api.is_none() {
            return None;
        }
        Some(Snapshot {
            index: cached.index.clone(),
            api: cached.api.clone(),
            icons: cached.icons.clone(),
        })
    }

    /// Refetch `source`'s index or root document if it's stale (or always,
    /// with `force`). A failure is recorded in the summary and what was
    /// cached stays in use. Returns whether the source was contacted.
    pub async fn refresh(&self, source: &MarketplaceSource, force: bool) -> bool {
        let _one_at_a_time = self.refreshing.lock().await;
        let (kind, etag) = {
            let mut sources = self.sources.lock().expect("marketplaces lock");
            let cached = self.cached(&mut sources, source);
            let fresh = cached
                .fresh_until
                .is_some_and(|until| Instant::now() < until);
            if fresh && !force {
                return false;
            }
            (cached.kind, cached.etag.clone())
        };
        let outcome = self
            .discover(&source.url, kind, etag.as_deref(), force)
            .await;
        let icons = match &outcome {
            Ok((Some(probed), _)) => match &probed.discovered {
                Discovered::Index(index) if index.capabilities.is_none() => {
                    Some(self.fetch_icons(source, &index.extensions).await)
                }
                _ => None,
            },
            _ => None,
        };
        let mut sources = self.sources.lock().expect("marketplaces lock");
        let cached = self.cached(&mut sources, source);
        match outcome {
            Ok((fetched, max_age)) => {
                cached.fresh_until = Some(Instant::now() + max_age);
                cached.fetched_at = Some(now_ms());
                cached.error = None;
                if let Some(probed) = fetched {
                    self.save_cache(source, &probed);
                    cached.store(probed, icons.unwrap_or_default());
                } else {
                    self.save_meta(source, cached.kind, cached.etag.as_deref());
                }
            }
            Err(error) => {
                tracing::warn!("marketplace {}: {error:#}", source.id);
                cached.error = Some(format!("{error:#}"));
                // Try again on the next search rather than hammering it.
                cached.fresh_until = Some(Instant::now() + Duration::from_secs(30));
            }
        }
        true
    }

    /// Record why a source's API failed (or that it works again), for its
    /// summary. Returns whether that changed the summary.
    pub fn set_error(&self, source: &MarketplaceSource, error: Option<String>) -> bool {
        let mut sources = self.sources.lock().expect("marketplaces lock");
        let cached = self.cached(&mut sources, source);
        let changed = cached.error != error;
        cached.error = error;
        changed
    }

    /// Fetch and check a source that isn't saved yet.
    pub async fn probe(&self, url: &str) -> Result<Probed> {
        match self.discover(url, Kind::Unknown, None, true).await? {
            (Some(probed), _) => Ok(probed),
            (None, _) => unreachable!("no ETag was sent"),
        }
    }

    /// Keep a probed source as `source`'s cache, so it isn't fetched twice.
    pub async fn adopt(&self, source: &MarketplaceSource, probed: Probed) {
        let icons = match &probed.discovered {
            Discovered::Index(index) if index.capabilities.is_none() => {
                self.fetch_icons(source, &index.extensions).await
            }
            _ => Icons::new(),
        };
        self.save_cache(source, &probed);
        let mut sources = self.sources.lock().expect("marketplaces lock");
        let cached = self.cached(&mut sources, source);
        cached.store(probed, icons);
        cached.fetched_at = Some(now_ms());
        cached.fresh_until = Some(Instant::now() + DEFAULT_MAX_AGE);
        cached.error = None;
    }

    /// Drop a removed source's cache.
    pub fn forget(&self, source_id: &str) {
        self.sources
            .lock()
            .expect("marketplaces lock")
            .remove(source_id);
        let _ = std::fs::remove_dir_all(self.cache_dir.join(source_id));
    }

    /// A text resource of a source (a manifest, README or changelog).
    pub async fn fetch_text(&self, base: &str, resource: &str) -> Result<String> {
        let url = index::resolve(&parse_base(base)?, resource)?;
        let bytes = self.fetcher.get_bytes(&url, MAX_TEXT_BYTES).await?;
        String::from_utf8(bytes).map_err(|_| anyhow!("{url} isn't UTF-8 text"))
    }

    /// Download a package and check it against the index before anything
    /// touches the disk.
    pub async fn download(
        &self,
        url: &Url,
        size: u64,
        sha256: &str,
        progress: impl FnMut(u64, u64),
    ) -> Result<Vec<u8>> {
        let limit = size.min(MAX_ARCHIVE_BYTES);
        let bytes = match self.fetcher.get(url, None, limit, progress).await? {
            Fetched::Body { bytes, .. } => bytes,
            Fetched::NotModified => unreachable!("no ETag was sent"),
        };
        verify_sha256(&bytes, sha256)?;
        Ok(bytes)
    }

    // ---- Plans ------------------------------------------------------------

    pub fn store_plan(&self, plan: InstallPlan, payload: PlanPayload) {
        let mut plans = self.plans.lock().expect("plans lock");
        plans.retain(|_, stored| stored.created.elapsed() < PLAN_LIFETIME);
        plans.insert(
            plan.plan_id.clone(),
            StoredPlan {
                plan,
                payload,
                created: Instant::now(),
            },
        );
    }

    /// Take a plan to carry out; each plan runs at most once.
    pub fn take_plan(&self, plan_id: &str) -> Result<StoredPlan> {
        let stored = self
            .plans
            .lock()
            .expect("plans lock")
            .remove(plan_id)
            .ok_or_else(|| {
                anyhow!("There's no install plan {plan_id}; it may have been used already")
            })?;
        if stored.created.elapsed() >= PLAN_LIFETIME {
            bail!("This install plan expired; open the install dialog again");
        }
        Ok(stored)
    }

    // ---- Updates ----------------------------------------------------------

    /// Replace what the last update check found.
    pub fn set_updates(&self, updates: HashMap<String, ExtensionUpdate>) {
        *self.updates.lock().expect("updates lock") = updates;
    }

    /// The update the last check found for an installed extension, for
    /// `ExtensionSummary.update`.
    pub fn update_for(&self, id: &str) -> Option<ExtensionUpdate> {
        self.updates.lock().expect("updates lock").get(id).cloned()
    }

    /// Record what an update of `id` needs, found by planning it.
    pub fn note_update(&self, id: &str, update: ExtensionUpdate) {
        self.updates
            .lock()
            .expect("updates lock")
            .insert(id.to_owned(), update);
    }

    pub fn forget_update(&self, id: &str) {
        self.updates.lock().expect("updates lock").remove(id);
    }

    // ---- Internals --------------------------------------------------------

    /// Find out what `url` serves (§6.1): a root document advertising the
    /// server API, else `index.json`. A source known to be static is only
    /// asked for its root again on a forced refresh, so it costs one extra
    /// request a day rather than one per search. `None`: not modified
    /// since `etag`.
    async fn discover(
        &self,
        url: &str,
        kind: Kind,
        etag: Option<&str>,
        force: bool,
    ) -> Result<(Option<Probed>, Duration)> {
        let base = parse_base(url)?;
        if force || kind != Kind::Index {
            let root_etag = etag.filter(|_| kind == Kind::Root);
            match self.fetch_root(&base, root_etag).await {
                Ok(Some(found)) => return Ok(found),
                Ok(None) => {}
                Err(e) => tracing::debug!("{url}: no root document: {e:#}"),
            }
        }
        self.fetch_index(&base, etag.filter(|_| kind == Kind::Index))
            .await
    }

    /// `GET {base}/`. `None`: it isn't a root document.
    async fn fetch_root(
        &self,
        base: &Url,
        etag: Option<&str>,
    ) -> Result<Option<(Option<Probed>, Duration)>> {
        let mut url = base.clone();
        url.set_path(&format!("{}/", base.path().trim_end_matches('/')));
        match self.fetcher.get_json(&url, etag, MAX_TEXT_BYTES).await? {
            Fetched::NotModified => Ok(Some((None, DEFAULT_MAX_AGE))),
            Fetched::Body {
                bytes,
                etag,
                max_age,
            } => Ok(api::parse_root(&bytes, base).map(|api| {
                let probed = Probed {
                    discovered: Discovered::Root(Arc::new(api)),
                    bytes,
                    etag,
                };
                (Some(probed), max_age_or_default(max_age))
            })),
        }
    }

    /// Fetch and parse `{base}/index.json`. `None`: not modified since `etag`.
    async fn fetch_index(
        &self,
        base: &Url,
        etag: Option<&str>,
    ) -> Result<(Option<Probed>, Duration)> {
        let index_url = index::resolve(base, "index.json")?;
        match self
            .fetcher
            .get(&index_url, etag, MAX_INDEX_BYTES, |_, _| {})
            .await?
        {
            Fetched::NotModified => Ok((None, DEFAULT_MAX_AGE)),
            Fetched::Body {
                bytes,
                etag,
                max_age,
            } => {
                let index = Arc::new(index::parse(&bytes)?);
                let probed = Probed {
                    discovered: Discovered::Index(index),
                    bytes,
                    etag,
                };
                Ok((Some(probed), max_age_or_default(max_age)))
            }
        }
    }

    /// `data:` URLs for `entries`' icons that are files, keyed by entry id.
    /// Icons already fetched for the same version aren't fetched again; one
    /// that fails is left out.
    async fn fetch_icons(&self, source: &MarketplaceSource, entries: &[IndexEntry]) -> Icons {
        use futures::StreamExt;
        let Ok(base) = parse_base(&source.url) else {
            return Icons::new();
        };
        let known = {
            let mut sources = self.sources.lock().expect("marketplaces lock");
            self.cached(&mut sources, source).icons_by_key.clone()
        };
        let wanted: Vec<(String, String, String)> = entries
            .iter()
            .filter_map(|e| {
                let icon = e.icon.as_ref().filter(|i| !i.starts_with("lucide:"))?;
                Some((e.id.clone(), icon_key(e), icon.clone()))
            })
            .collect();
        let fetched: Vec<(String, String, Option<String>)> = futures::stream::iter(wanted)
            .map(|(id, key, resource)| {
                let known = known.get(&key).cloned();
                let base = &base;
                async move {
                    if known.is_some() {
                        return (id, key, known);
                    }
                    let data_url = async {
                        let url = index::resolve(base, &resource).ok()?;
                        let mime = icon_mime(url.path())?;
                        let bytes = self.fetcher.get_bytes(&url, MAX_ICON_BYTES).await.ok()?;
                        let encoded = base64::engine::general_purpose::STANDARD.encode(bytes);
                        Some(format!("data:{mime};base64,{encoded}"))
                    }
                    .await;
                    (id, key, data_url)
                }
            })
            .buffer_unordered(ICON_FETCHES_AT_ONCE)
            .collect()
            .await;
        let mut by_id = Icons::new();
        let mut sources = self.sources.lock().expect("marketplaces lock");
        let cached = self.cached(&mut sources, source);
        let mut changed = false;
        for (id, key, data_url) in fetched {
            if let Some(data_url) = data_url {
                changed |= cached.icons_by_key.insert(key, data_url.clone()).is_none();
                by_id.insert(id, data_url);
            }
        }
        if changed {
            let path = self.cache_dir.join(&source.id).join("icons.json");
            let _ = write_json(&path, &cached.icons_by_key);
        }
        by_id
    }

    /// The in-memory entry for a source, loaded from disk the first time
    /// and dropped when the source's URL changed.
    fn cached<'a>(
        &self,
        sources: &'a mut HashMap<String, Cached>,
        source: &MarketplaceSource,
    ) -> &'a mut Cached {
        if sources.get(&source.id).is_some_and(|c| c.url != source.url) {
            sources.remove(&source.id);
        }
        sources
            .entry(source.id.clone())
            .or_insert_with(|| self.load_cache(source))
    }

    fn load_cache(&self, source: &MarketplaceSource) -> Cached {
        let dir = self.cache_dir.join(&source.id);
        let empty = Cached {
            url: source.url.clone(),
            ..Cached::default()
        };
        let Some(meta) =
            read_json::<CacheMeta>(&dir.join("meta.json")).filter(|m| m.url == source.url)
        else {
            return empty;
        };
        let Ok(base) = parse_base(&source.url) else {
            return empty;
        };
        let discovered = match meta.kind {
            Kind::Root => std::fs::read(dir.join("root.json"))
                .ok()
                .and_then(|b| api::parse_root(&b, &base))
                .map(|api| Discovered::Root(Arc::new(api))),
            Kind::Index | Kind::Unknown => std::fs::read(dir.join("index.json"))
                .ok()
                .and_then(|b| index::parse(&b).ok())
                .map(|index| Discovered::Index(Arc::new(index))),
        };
        let Some(discovered) = discovered else {
            return empty;
        };
        let icons_by_key =
            read_json::<HashMap<String, String>>(&dir.join("icons.json")).unwrap_or_default();
        let mut cached = Cached {
            url: source.url.clone(),
            icons_by_key,
            etag: meta.etag,
            fetched_at: Some(meta.fetched_at),
            // Stale: the next search revalidates it with the ETag.
            fresh_until: None,
            ..Cached::default()
        };
        let probed = Probed {
            discovered,
            bytes: Vec::new(),
            etag: cached.etag.clone(),
        };
        let icons = cached.index_icons(&probed);
        cached.store(probed, icons);
        cached
    }

    fn save_cache(&self, source: &MarketplaceSource, probed: &Probed) {
        let dir = self.cache_dir.join(&source.id);
        let (kind, file) = match probed.discovered {
            Discovered::Index(_) => (Kind::Index, "index.json"),
            Discovered::Root(_) => (Kind::Root, "root.json"),
        };
        let saved = std::fs::create_dir_all(&dir)
            .and_then(|()| std::fs::write(dir.join(file), &probed.bytes))
            .map_err(anyhow::Error::from);
        if let Err(e) = saved {
            tracing::warn!("can't cache marketplace {}: {e}", source.id);
        }
        self.save_meta(source, kind, probed.etag.as_deref());
    }

    fn save_meta(&self, source: &MarketplaceSource, kind: Kind, etag: Option<&str>) {
        let meta = CacheMeta {
            url: source.url.clone(),
            kind,
            etag: etag.map(str::to_owned),
            fetched_at: now_ms(),
        };
        if let Err(e) = write_json(&self.cache_dir.join(&source.id).join("meta.json"), &meta) {
            tracing::warn!("can't cache marketplace {}: {e}", source.id);
        }
    }
}

impl Cached {
    /// Take a newly fetched document. A root document replaces the index;
    /// an index carries its own API, if it names one.
    fn store(&mut self, probed: Probed, icons: Icons) {
        self.etag = probed.etag;
        match probed.discovered {
            Discovered::Root(api) => {
                self.kind = Kind::Root;
                self.api = Some(api);
                self.index = None;
                self.icons = Arc::default();
            }
            Discovered::Index(index) => {
                self.kind = Kind::Index;
                self.api = parse_base(&self.url)
                    .ok()
                    .and_then(|base| api::from_index(&index, &base))
                    .map(Arc::new);
                self.index = Some(index);
                self.icons = Arc::new(icons);
            }
        }
    }

    /// The icons already fetched for an index's entries, by entry id.
    fn index_icons(&self, probed: &Probed) -> Icons {
        let Discovered::Index(index) = &probed.discovered else {
            return Icons::new();
        };
        index
            .extensions
            .iter()
            .filter_map(|e| Some((e.id.clone(), self.icons_by_key.get(&icon_key(e))?.clone())))
            .collect()
    }
}

/// Icons are cached per version: a new version may change its icon.
fn icon_key(entry: &IndexEntry) -> String {
    format!("{}@{}", entry.id, entry.versions[0].version)
}

fn max_age_or_default(max_age: Option<Duration>) -> Duration {
    max_age.unwrap_or(DEFAULT_MAX_AGE).min(LONGEST_MAX_AGE)
}

/// Fail unless `bytes` hash to `expected` (lowercase hex).
pub fn verify_sha256(bytes: &[u8], expected: &str) -> Result<()> {
    let actual = sha256_hex(bytes);
    if actual != expected {
        bail!(
            "The download doesn't match the marketplace's sha256 (expected {expected}, got {actual}); nothing was installed"
        );
    }
    Ok(())
}

fn parse_base(url: &str) -> Result<Url> {
    let url = Url::parse(url).map_err(|e| anyhow!("\"{url}\" isn't a URL: {e}"))?;
    check_url(&url)?;
    Ok(url)
}

fn icon_mime(path: &str) -> Option<&'static str> {
    if path.ends_with(".svg") {
        Some("image/svg+xml")
    } else if path.ends_with(".png") {
        Some("image/png")
    } else {
        None
    }
}

fn read_json<T: serde::de::DeserializeOwned>(path: &Path) -> Option<T> {
    serde_json::from_slice(&std::fs::read(path).ok()?).ok()
}

fn write_json<T: Serialize>(path: &Path, value: &T) -> Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    std::fs::write(path, serde_json::to_vec_pretty(value)?)?;
    Ok(())
}
