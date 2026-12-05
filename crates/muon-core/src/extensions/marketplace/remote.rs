//! Talking to a source's server API (docs/marketplace-protocol.md §6):
//! search pages and extension documents, kept in memory with their ETags
//! so scrolling back or re-running a query costs a 304 at most, and a
//! source that answered 429 left alone until its `Retry-After`.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use anyhow::{Result, bail};
use reqwest::Url;

use super::api::{self, Api, RemoteQuery, SearchPage};
use super::fetch::{Fetched, http_status};
use super::index::{self, IndexEntry};
use super::{Icons, MAX_INDEX_BYTES, Marketplaces};
use crate::protocol::MarketplaceSource;

/// Responses kept at most; past it, the oldest half goes.
const MAX_RESPONSES: usize = 256;
/// How long a response is fresh when the server doesn't say.
const DEFAULT_MAX_AGE: Duration = Duration::from_secs(60);
/// A 429 without `Retry-After` pauses the source this long.
const DEFAULT_RETRY_AFTER: Duration = Duration::from_secs(30);

#[derive(Default)]
pub(super) struct Responses {
    by_url: HashMap<Url, Response>,
    /// Source id to when its API may be called again.
    blocked_until: HashMap<String, Instant>,
}

struct Response {
    body: Arc<Vec<u8>>,
    etag: Option<String>,
    fresh_until: Instant,
}

impl Marketplaces {
    /// One page of `query`'s results, 1-based, with the server's page size
    /// capped at `page_size`.
    pub async fn search_page(
        &self,
        source: &MarketplaceSource,
        api: &Api,
        query: &RemoteQuery<'_>,
        page: u32,
        page_size: u32,
    ) -> Result<SearchPage> {
        let url = api.search_url(query, page, page_size);
        api::parse_search(&self.api_get(source, &url, false).await?)
    }

    /// `id`'s extension document with every version, or `None` when the
    /// source doesn't list it. `revalidate` skips the freshness window, for
    /// update checks.
    pub async fn extension_doc(
        &self,
        source: &MarketplaceSource,
        api: &Api,
        id: &str,
        revalidate: bool,
    ) -> Result<Option<IndexEntry>> {
        let url = api.extension_url(id)?;
        let body = match self.api_get(source, &url, revalidate).await {
            Ok(body) => body,
            Err(e) if http_status(&e).is_some_and(|s| s.status == 404) => return Ok(None),
            Err(e) => return Err(e),
        };
        let value: serde_json::Value = serde_json::from_slice(&body)
            .map_err(|e| anyhow::anyhow!("{url} isn't valid JSON: {e}"))?;
        let entry = index::parse_entry(value)?;
        if entry.id != id {
            bail!("{url} describes {}, not {id}", entry.id);
        }
        Ok(Some(entry))
    }

    /// Icons for entries a server returned, by entry id.
    pub async fn icons_for(&self, source: &MarketplaceSource, entries: &[IndexEntry]) -> Icons {
        self.fetch_icons(source, entries).await
    }

    /// Drop `source`'s cached API responses, after something changed them.
    pub(super) fn forget_responses(&self, source: &MarketplaceSource) {
        let prefix = source.url.trim_end_matches('/');
        self.responses
            .lock()
            .expect("responses lock")
            .by_url
            .retain(|url, _| !url.as_str().starts_with(prefix));
    }

    /// GET an API document: from memory while fresh, else revalidated
    /// with its ETag.
    async fn api_get(
        &self,
        source: &MarketplaceSource,
        url: &Url,
        revalidate: bool,
    ) -> Result<Arc<Vec<u8>>> {
        let known = {
            let mut responses = self.responses.lock().expect("responses lock");
            if let Some(until) = responses.blocked_until.get(&source.id) {
                let wait = until.saturating_duration_since(Instant::now());
                if !wait.is_zero() {
                    bail!(
                        "{} asked Muon to slow down; trying again in {}s",
                        source.name,
                        wait.as_secs().max(1)
                    );
                }
                responses.blocked_until.remove(&source.id);
            }
            match responses.by_url.get(url) {
                Some(hit) if !revalidate && Instant::now() < hit.fresh_until => {
                    return Ok(hit.body.clone());
                }
                Some(hit) => hit.etag.clone().map(|etag| (etag, hit.body.clone())),
                None => None,
            }
        };
        let etag = known.as_ref().map(|(etag, _)| etag.as_str());
        let fetched = self.fetcher.get_json(url, etag, MAX_INDEX_BYTES).await;
        let mut responses = self.responses.lock().expect("responses lock");
        match fetched {
            Ok(Fetched::NotModified) => {
                let (etag, body) = known.expect("a 304 only answers a request with an ETag");
                responses.insert(
                    url.clone(),
                    Response {
                        body: body.clone(),
                        etag: Some(etag),
                        fresh_until: Instant::now() + DEFAULT_MAX_AGE,
                    },
                );
                Ok(body)
            }
            Ok(Fetched::Body {
                bytes,
                etag,
                max_age,
            }) => {
                let body = Arc::new(bytes);
                let max_age = max_age.unwrap_or(DEFAULT_MAX_AGE).min(DEFAULT_MAX_AGE);
                responses.insert(
                    url.clone(),
                    Response {
                        body: body.clone(),
                        etag,
                        fresh_until: Instant::now() + max_age,
                    },
                );
                Ok(body)
            }
            Err(e) => {
                if let Some(status) = http_status(&e).filter(|s| s.status == 429) {
                    let wait = status.retry_after.unwrap_or(DEFAULT_RETRY_AFTER);
                    responses
                        .blocked_until
                        .insert(source.id.clone(), Instant::now() + wait);
                }
                Err(e)
            }
        }
    }
}

impl Responses {
    fn insert(&mut self, url: Url, response: Response) {
        if self.by_url.len() >= MAX_RESPONSES {
            let now = Instant::now();
            self.by_url.retain(|_, r| r.fresh_until > now);
            if self.by_url.len() >= MAX_RESPONSES {
                let mut ages: Vec<Instant> = self.by_url.values().map(|r| r.fresh_until).collect();
                ages.sort();
                let cutoff = ages[ages.len() / 2];
                self.by_url.retain(|_, r| r.fresh_until > cutoff);
            }
        }
        self.by_url.insert(url, response);
    }
}
