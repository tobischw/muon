//! Star ratings (docs/marketplace-protocol.md §6.8): which source a rating
//! goes to, and when Muon sends one at all. A rating needs the extension
//! installed from that source, or an earlier rating there to change. The
//! install id is made on the first rating, so nothing identifying this
//! install reaches any source before the user rates something.
//!
//! Each source gets its own client id, derived from the install id, so two
//! sources can't match up one install's ratings. Muon asks a source for its
//! own stars only for extensions it rated there, which it remembers in
//! [`RATED_FILE`]; otherwise there's nothing to ask about.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use anyhow::{Result, anyhow, bail};
use sha2::{Digest, Sha256};

use super::app_version;
use crate::engine::{Engine, Inner};
use crate::extensions::marketplace::api::Api;
use crate::protocol::{ExtensionSource, MarketplaceRating, MarketplaceSource};
use crate::store::write_atomic;

/// The extensions this install rated, by source URL, in the extensions folder.
const RATED_FILE: &str = ".rated.json";

/// Where a rating of one extension goes.
struct Target {
    source: MarketplaceSource,
    api: Arc<Api>,
    /// The version installed from `source`, if it is.
    installed: Option<String>,
}

impl Engine {
    /// Rate `id` 1 to 5 stars, replacing this install's earlier rating.
    /// It goes to the source `id` was installed from, else to `source`
    /// (the detail page's) when this install rated it there before.
    /// Returns that source's new summary.
    pub async fn rate_extension(
        &self,
        id: &str,
        source: Option<&str>,
        stars: u8,
    ) -> Result<MarketplaceRating> {
        let target = self.inner.rating_target(id, source).await?;
        let markets = &self.inner.marketplaces;
        let rated = rated_path(&self.inner.store.extensions_dir());
        let version = match target.installed {
            Some(version) => version,
            None => {
                if !was_rated(&rated, &target.source, id) {
                    bail!("Install {id} from {} to rate it", target.source.name);
                }
                let (entry, _) = self
                    .inner
                    .lookup(&target.source, id, true)
                    .await
                    .ok_or_else(|| anyhow!("{} doesn't list {id}", target.source.name))?;
                entry.latest(&app_version()).version.clone()
            }
        };
        let client = client_id(&self.inner.store.ensure_install_id()?, &target.source);
        let summary = markets
            .rate(&target.source, &target.api, id, &version, stars, &client)
            .await?;
        remember_rated(&rated, &target.source, id)?;
        Ok(summary)
    }

    /// The stars this install gave `id` on the source it would rate it on
    /// (see [`Self::rate_extension`]). `None`, with nothing sent, unless
    /// this install rated it on that source.
    pub async fn my_extension_rating(&self, id: &str, source: Option<&str>) -> Result<Option<u8>> {
        let Some(install) = self.inner.store.install_id() else {
            return Ok(None);
        };
        let target = self.inner.rating_target(id, source).await?;
        let rated = rated_path(&self.inner.store.extensions_dir());
        if !was_rated(&rated, &target.source, id) {
            return Ok(None);
        }
        self.inner
            .marketplaces
            .my_rating(
                &target.source,
                &target.api,
                id,
                &client_id(&install, &target.source),
            )
            .await
    }
}

impl Inner {
    /// The source a rating of `id` goes to: the one it was installed from,
    /// else `source`. It must be enabled and take ratings.
    async fn rating_target(&self, id: &str, source: Option<&str>) -> Result<Target> {
        let installed = self
            .extensions()
            .state()
            .installed
            .get(id)
            .and_then(|i| match &i.source {
                ExtensionSource::Marketplace { source_id, .. } => {
                    Some((source_id.clone(), i.version.clone()))
                }
                _ => None,
            });
        let source_id = match (&installed, source) {
            (Some((from, _)), _) => from.clone(),
            (None, Some(source)) => source.to_owned(),
            (None, None) => bail!("{id} wasn't installed from a marketplace"),
        };
        let source = self
            .enabled_sources(Some(&source_id))?
            .pop()
            .expect("one source, or an error");
        self.refresh_sources(std::slice::from_ref(&source), false)
            .await;
        let api = self
            .marketplaces
            .snapshot(&source)
            .and_then(|snapshot| snapshot.api)
            .filter(|api| api.takes_ratings())
            .ok_or_else(|| anyhow!("{} doesn't take ratings", source.name))?;
        Ok(Target {
            installed: installed.map(|(_, version)| version),
            source,
            api,
        })
    }
}

/// The client id `source` knows this install by: a hash of the install id
/// and the source's URL, shaped like a UUID. Stable for one source, and
/// unrelated between sources.
fn client_id(install_id: &str, source: &MarketplaceSource) -> String {
    let digest = Sha256::digest(format!("{install_id}\n{}", source.url));
    let bytes: [u8; 16] = digest[..16].try_into().expect("a sha256 is 32 bytes");
    uuid::Uuid::from_bytes(bytes).hyphenated().to_string()
}

fn rated_path(extensions_dir: &Path) -> PathBuf {
    extensions_dir.join(RATED_FILE)
}

type Rated = BTreeMap<String, BTreeSet<String>>;

/// Missing or unreadable counts as nothing rated.
fn read_rated(path: &Path) -> Rated {
    std::fs::read_to_string(path)
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default()
}

fn was_rated(path: &Path, source: &MarketplaceSource, id: &str) -> bool {
    read_rated(path)
        .get(&source.url)
        .is_some_and(|ids| ids.contains(id))
}

fn remember_rated(path: &Path, source: &MarketplaceSource, id: &str) -> Result<()> {
    let mut rated = read_rated(path);
    if !rated
        .entry(source.url.clone())
        .or_default()
        .insert(id.to_owned())
    {
        return Ok(());
    }
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    write_atomic(path, &serde_json::to_vec_pretty(&rated)?, 0o600)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn source(url: &str) -> MarketplaceSource {
        MarketplaceSource {
            id: "s".into(),
            name: "S".into(),
            url: url.into(),
            enabled: true,
        }
    }

    #[test]
    fn each_source_gets_its_own_client_id() {
        let install = "3f1c9a52-7d0e-4b8a-9c61-2f5e8d4a7b10";
        let a = client_id(install, &source("https://a.dev/market"));
        let b = client_id(install, &source("https://b.dev/market"));
        assert_ne!(a, b);
        assert_ne!(a, install);
        assert_eq!(a, client_id(install, &source("https://a.dev/market")));
        assert!(uuid::Uuid::parse_str(&a).is_ok(), "{a}");
    }

    #[test]
    fn rated_extensions_are_remembered_per_source() {
        let dir = tempfile::tempdir().unwrap();
        let path = rated_path(dir.path());
        let (a, b) = (source("https://a.dev"), source("https://b.dev"));
        assert!(!was_rated(&path, &a, "acme.paper"));
        remember_rated(&path, &a, "acme.paper").unwrap();
        remember_rated(&path, &a, "acme.paper").unwrap();
        assert!(was_rated(&path, &a, "acme.paper"));
        assert!(!was_rated(&path, &b, "acme.paper"));
        assert!(!was_rated(&path, &a, "acme.ink"));
    }
}
