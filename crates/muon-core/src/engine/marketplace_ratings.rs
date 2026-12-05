//! Star ratings (docs/marketplace-protocol.md §6.8): which source a rating
//! goes to, and when Muon sends one at all. A rating needs the extension
//! installed from that source, or an earlier rating there to change. The
//! install id is made on the first rating, so nothing identifying this
//! install reaches any source before the user rates something.

use std::sync::Arc;

use anyhow::{Result, anyhow, bail};

use super::app_version;
use crate::engine::{Engine, Inner};
use crate::extensions::marketplace::api::Api;
use crate::protocol::{ExtensionSource, MarketplaceRating, MarketplaceSource};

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
        let version = match target.installed {
            Some(version) => version,
            None => {
                let rated_before = match self.inner.store.install_id() {
                    Some(client) => markets
                        .my_rating(&target.source, &target.api, id, &client)
                        .await?
                        .is_some(),
                    None => false,
                };
                if !rated_before {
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
        let client = self.inner.store.ensure_install_id()?;
        markets
            .rate(&target.source, &target.api, id, &version, stars, &client)
            .await
    }

    /// The stars this install gave `id` on the source it would rate it on
    /// (see [`Self::rate_extension`]). `None` before this install has rated
    /// anything: then there's no id to ask with, and nothing is sent.
    pub async fn my_extension_rating(&self, id: &str, source: Option<&str>) -> Result<Option<u8>> {
        let Some(client) = self.inner.store.install_id() else {
            return Ok(None);
        };
        let target = self.inner.rating_target(id, source).await?;
        self.inner
            .marketplaces
            .my_rating(&target.source, &target.api, id, &client)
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
