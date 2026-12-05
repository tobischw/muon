//! The optional server API of `muon-marketplace/1.1`
//! (docs/marketplace-protocol.md §6): the root document that advertises it,
//! search pages, and the URLs a client builds. No I/O here; `remote.rs`
//! fetches.

use anyhow::{Result, anyhow, bail};
use reqwest::Url;
use serde::Deserialize;

use super::index::{self, Capabilities, Index, SCHEMA_VERSION};
use crate::protocol::MarketplaceSort;

/// Servers cap pages at 50 (§6.2); asking for the cap keeps page
/// boundaries fixed, so overlapping windows hit the response cache.
pub const SERVER_PAGE_SIZE: u32 = 50;

/// A source's server API, from its root document or its index.
#[derive(Debug, Clone)]
pub struct Api {
    pub name: String,
    pub display_name: String,
    pub extension_count: Option<u32>,
    /// Ids listed first when browsing, in order.
    pub featured: Vec<String>,
    base: Url,
    search: Url,
    /// The extension document's resource, `{id}` not yet replaced.
    extension: String,
    /// The ratings resource (§6.8), `{id}` not yet replaced; `None` when
    /// the source doesn't take ratings.
    ratings: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RootDocument {
    schema_version: u32,
    name: String,
    display_name: String,
    #[serde(default)]
    extension_count: Option<u32>,
    #[serde(default)]
    featured: Vec<String>,
    capabilities: Capabilities,
}

/// The API a root document advertises, or `None` when `bytes` aren't a
/// root document (a static host's HTML page, say): the client then falls
/// back to `index.json`.
pub fn parse_root(bytes: &[u8], base: &Url) -> Option<Api> {
    let root: RootDocument = serde_json::from_slice(bytes).ok()?;
    if root.schema_version != SCHEMA_VERSION || !index::is_slug(&root.name) {
        return None;
    }
    Api::new(
        base,
        root.name,
        root.display_name,
        root.extension_count,
        root.featured,
        &root.capabilities,
    )
    .map_err(|e| tracing::warn!("{base}: ignoring its server API: {e:#}"))
    .ok()
}

/// The API an index advertises in `capabilities`, if any.
pub fn from_index(index: &Index, base: &Url) -> Option<Api> {
    let capabilities = index.capabilities.as_ref()?;
    Api::new(
        base,
        index.name.clone(),
        index.display_name.clone(),
        Some(index.extensions.len() as u32),
        index.featured.clone(),
        capabilities,
    )
    .map_err(|e| tracing::warn!("{base}: ignoring its server API: {e:#}"))
    .ok()
}

/// What a search asks the server for; filters the server can't know
/// (installed, the source) stay with the client.
#[derive(Debug, Clone, Copy)]
pub struct RemoteQuery<'a> {
    pub text: &'a str,
    pub category: Option<&'a str>,
    /// Only entries contributing one of these kinds; empty for all.
    pub contributes: &'a [String],
    /// Only entries this Muon version can run.
    pub muon: Option<&'a semver::Version>,
    pub sort: MarketplaceSort,
}

/// One page of search results. Items stay raw so that one bad entry is
/// skipped without losing its place in the page.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SearchPage {
    pub items: Vec<serde_json::Value>,
    pub total: u32,
    pub page: u32,
    pub page_size: u32,
    #[serde(default)]
    pub next_page: Option<u32>,
}

pub fn parse_search(bytes: &[u8]) -> Result<SearchPage> {
    let page: SearchPage = serde_json::from_slice(bytes)
        .map_err(|e| anyhow!("the search response isn't valid: {e}"))?;
    if page.page == 0 || page.page_size == 0 {
        bail!(
            "the search response has page {} of size {}",
            page.page,
            page.page_size
        );
    }
    Ok(page)
}

impl Api {
    fn new(
        base: &Url,
        name: String,
        display_name: String,
        extension_count: Option<u32>,
        featured: Vec<String>,
        capabilities: &Capabilities,
    ) -> Result<Self> {
        if !capabilities.extension.contains("{id}") {
            bail!("capabilities.extension has no {{id}}");
        }
        let mut api = Self {
            name,
            display_name,
            extension_count,
            featured,
            base: base.clone(),
            search: index::resolve(base, &capabilities.search)?,
            extension: capabilities.extension.clone(),
            ratings: capabilities.ratings.clone(),
        };
        api.extension_url("publisher.name")?;
        // Broken ratings cost the source its ratings, not its API.
        if let Some(Err(e)) = api
            .ratings
            .is_some()
            .then(|| api.ratings_url("publisher.name"))
        {
            tracing::warn!("{base}: ignoring its ratings: {e:#}");
            api.ratings = None;
        }
        Ok(api)
    }

    /// Whether the source takes star ratings.
    pub fn takes_ratings(&self) -> bool {
        self.ratings.is_some()
    }

    /// `GET {search}?…` for one page. Empty parameters are left out.
    pub fn search_url(&self, query: &RemoteQuery, page: u32, page_size: u32) -> Url {
        let mut url = self.search.clone();
        {
            let mut params = url.query_pairs_mut();
            if !query.text.trim().is_empty() {
                params.append_pair("q", query.text.trim());
            }
            if let Some(category) = query.category {
                params.append_pair("category", category);
            }
            if !query.contributes.is_empty() {
                params.append_pair("contributes", &query.contributes.join(","));
            }
            if let Some(muon) = query.muon {
                params.append_pair("muon", &muon.to_string());
            }
            // A source without ratings has nothing to rank by them, and
            // may not know the value: its entries are all unrated, so by name.
            let sort = match query.sort {
                MarketplaceSort::Rating if !self.takes_ratings() => MarketplaceSort::Name,
                sort => sort,
            };
            params.append_pair("sort", sort_name(sort));
            params.append_pair("page", &page.to_string());
            params.append_pair("pageSize", &page_size.to_string());
        }
        url
    }

    /// The extension document of `id`, which must be a valid extension id
    /// (so it needs no escaping).
    pub fn extension_url(&self, id: &str) -> Result<Url> {
        if !index::is_extension_id(id) {
            bail!("\"{id}\" isn't an extension id");
        }
        index::resolve(&self.base, &self.extension.replace("{id}", id))
    }

    /// Where ratings of `id` are posted (§6.8).
    pub fn ratings_url(&self, id: &str) -> Result<Url> {
        let Some(template) = &self.ratings else {
            bail!("{} doesn't take ratings", self.display_name);
        };
        if !template.contains("{id}") {
            bail!("capabilities.ratings has no {{id}}");
        }
        if !index::is_extension_id(id) {
            bail!("\"{id}\" isn't an extension id");
        }
        index::resolve(&self.base, &template.replace("{id}", id))
    }

    /// `GET {ratings}/mine?client=…`: the stars `client` gave `id`.
    pub fn my_rating_url(&self, id: &str, client: &str) -> Result<Url> {
        let mut url = self.ratings_url(id)?;
        url.set_path(&format!("{}/mine", url.path().trim_end_matches('/')));
        url.query_pairs_mut().append_pair("client", client);
        Ok(url)
    }
}

fn sort_name(sort: MarketplaceSort) -> &'static str {
    match sort {
        MarketplaceSort::Relevance => "relevance",
        MarketplaceSort::Downloads => "downloads",
        MarketplaceSort::Updated => "updated",
        MarketplaceSort::Name => "name",
        MarketplaceSort::Rating => "rating",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn base() -> Url {
        Url::parse("http://127.0.0.1:7338/v1").unwrap()
    }

    fn root(capabilities: serde_json::Value) -> Vec<u8> {
        serde_json::json!({
            "schemaVersion": 1, "protocol": "muon-marketplace/1.1", "name": "local",
            "displayName": "Local", "extensionCount": 3, "featured": ["a.b"],
            "capabilities": capabilities
        })
        .to_string()
        .into_bytes()
    }

    #[test]
    fn reads_a_root_document_and_builds_urls() {
        let api = parse_root(
            &root(serde_json::json!({ "search": "search", "extension": "extensions/{id}" })),
            &base(),
        )
        .unwrap();
        assert_eq!((api.name.as_str(), api.extension_count), ("local", Some(3)));
        let app = semver::Version::new(0, 1, 0);
        let query = RemoteQuery {
            text: " guard rails ",
            category: Some("hooks"),
            contributes: &["externalAgents".into(), "themes".into()],
            muon: Some(&app),
            sort: MarketplaceSort::Downloads,
        };
        assert_eq!(
            api.search_url(&query, 2, 50).as_str(),
            "http://127.0.0.1:7338/v1/search?q=guard+rails&category=hooks&contributes=externalAgents%2Cthemes&muon=0.1.0&sort=downloads&page=2&pageSize=50"
        );
        assert_eq!(
            api.extension_url("acme.paper").unwrap().as_str(),
            "http://127.0.0.1:7338/v1/extensions/acme.paper"
        );
        assert!(api.extension_url("../x").is_err());
        let by_rating = RemoteQuery {
            sort: MarketplaceSort::Rating,
            ..query
        };
        assert!(
            api.search_url(&by_rating, 1, 50)
                .as_str()
                .contains("sort=name"),
            "a source without ratings is never asked to sort by them"
        );
        assert!(!api.takes_ratings());
        assert!(api.ratings_url("acme.paper").is_err());
    }

    #[test]
    fn builds_rating_urls() {
        let rated = root(serde_json::json!({
            "search": "search", "extension": "extensions/{id}", "ratings": "extensions/{id}/ratings"
        }));
        let api = parse_root(&rated, &base()).unwrap();
        assert!(api.takes_ratings());
        assert_eq!(
            api.ratings_url("acme.paper").unwrap().as_str(),
            "http://127.0.0.1:7338/v1/extensions/acme.paper/ratings"
        );
        assert_eq!(
            api.my_rating_url("acme.paper", "0a1b-2c3d")
                .unwrap()
                .as_str(),
            "http://127.0.0.1:7338/v1/extensions/acme.paper/ratings/mine?client=0a1b-2c3d"
        );
        assert!(api.ratings_url("../x").is_err());
        let query = RemoteQuery {
            text: "",
            category: None,
            contributes: &[],
            muon: None,
            sort: MarketplaceSort::Rating,
        };
        assert!(
            api.search_url(&query, 1, 50)
                .as_str()
                .contains("sort=rating")
        );

        let broken = root(serde_json::json!({
            "search": "search", "extension": "extensions/{id}", "ratings": "ratings"
        }));
        let api = parse_root(&broken, &base()).expect("the rest of the API still works");
        assert!(!api.takes_ratings());
    }

    #[test]
    fn anything_else_means_a_static_source() {
        assert!(parse_root(b"<!doctype html><title>Pages</title>", &base()).is_none());
        assert!(parse_root(br#"{ "schemaVersion": 1, "name": "x" }"#, &base()).is_none());
        let no_id = root(serde_json::json!({ "search": "search", "extension": "extensions" }));
        assert!(parse_root(&no_id, &base()).is_none());
        let elsewhere =
            root(serde_json::json!({ "search": "http://example.com/s", "extension": "e/{id}" }));
        assert!(
            parse_root(&elsewhere, &base()).is_none(),
            "plain http off loopback"
        );
    }

    #[test]
    fn reads_search_pages() {
        let page = parse_search(
            br#"{ "items": [{ "id": "a.b" }], "total": 51, "page": 1, "pageSize": 50, "nextPage": 2 }"#,
        )
        .unwrap();
        assert_eq!(
            (page.items.len(), page.total, page.next_page),
            (1, 51, Some(2))
        );
        assert!(
            parse_search(br#"{ "items": [], "total": 0, "page": 0, "pageSize": 20 }"#).is_err()
        );
        assert!(parse_search(b"[]").is_err());
    }
}
