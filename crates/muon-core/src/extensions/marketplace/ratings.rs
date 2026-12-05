//! Star ratings on sources that take them (docs/marketplace-protocol.md
//! §6.8): posting this install's rating and reading it back. The install id
//! sent with them is a random UUID; the caller decides when a rating may be
//! sent at all.

use anyhow::{Context, Result, anyhow, bail};
use serde::Deserialize;

use super::api::Api;
use super::fetch::http_status;
use super::index::Rating;
use super::{MAX_TEXT_BYTES, Marketplaces};
use crate::protocol::MarketplaceSource;

/// What a source answers a rating with.
#[derive(Deserialize)]
struct Rated {
    rating: Rating,
}

/// What `{ratings}/mine` answers.
#[derive(Deserialize)]
struct Mine {
    stars: Option<u8>,
}

impl Marketplaces {
    /// Send `client`'s rating of `id` (installed at `version`) to `source`,
    /// replacing any earlier one. Returns the source's new summary.
    pub async fn rate(
        &self,
        source: &MarketplaceSource,
        api: &Api,
        id: &str,
        version: &str,
        stars: u8,
        client: &str,
    ) -> Result<Rating> {
        if !(1..=5).contains(&stars) {
            bail!("A rating is 1 to 5 stars, not {stars}");
        }
        let url = api.ratings_url(id)?;
        let body = serde_json::json!({ "stars": stars, "version": version, "client": client });
        let bytes = self
            .fetcher
            .post_json(&url, &body, MAX_TEXT_BYTES)
            .await
            .map_err(|e| match http_status(&e).map(|s| s.status) {
                Some(429) => anyhow!("{} asked Muon to slow down; rate again later", source.name),
                _ => e.context(format!("{} didn't take the rating", source.name)),
            })?;
        let rated: Rated = serde_json::from_slice(&bytes)
            .with_context(|| format!("{url} answered with something other than a rating"))?;
        self.given
            .lock()
            .expect("ratings lock")
            .insert((source.id.clone(), id.to_owned()), stars);
        // Cached searches and documents still carry the old summary.
        self.forget_responses(source);
        Ok(rated.rating)
    }

    /// The stars `client` gave `id` on `source`, if any. A source without
    /// `mine` (it's optional) leaves only what this session sent.
    pub async fn my_rating(
        &self,
        source: &MarketplaceSource,
        api: &Api,
        id: &str,
        client: &str,
    ) -> Result<Option<u8>> {
        let sent = self
            .given
            .lock()
            .expect("ratings lock")
            .get(&(source.id.clone(), id.to_owned()))
            .copied();
        let url = api.my_rating_url(id, client)?;
        match self.fetcher.get_bytes(&url, MAX_TEXT_BYTES).await {
            Ok(bytes) => {
                let mine: Mine = serde_json::from_slice(&bytes)
                    .with_context(|| format!("{url} isn't a rating"))?;
                Ok(mine.stars.filter(|s| (1..=5).contains(s)).or(sent))
            }
            Err(e) if http_status(&e).is_some_and(|s| s.status == 404) => Ok(sent),
            Err(e) => Err(e),
        }
    }
}
