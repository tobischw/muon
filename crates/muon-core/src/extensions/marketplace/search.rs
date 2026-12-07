//! Search and paging over every enabled source (§11; protocol §7): local
//! scoring for static sources' indexes, and the k-way merge that turns each
//! source's own ordered results into one paged list.
//!
//! Each source yields a *window*: its next results in its own order (the
//! local search's, or its server's), starting where the cursor says. The
//! merge takes the best head among the windows for every slot of the page,
//! so each source's order is kept and the merged order doesn't depend on
//! how any server pages. The cursor is how many results were taken from
//! each source; filling a page of `n` never needs more than `n` results of
//! any one source.

use std::cmp::Ordering;
use std::collections::{BTreeMap, VecDeque};

use anyhow::{Result, anyhow};

use super::Icons;
use super::index::{IndexEntry, rating_score};
use crate::protocol::{
    MarketplaceEntry, MarketplacePublisher, MarketplaceQuery, MarketplaceResults, MarketplaceSort,
};

pub const PAGE_SIZE: usize = 50;
pub const MAX_PAGE_SIZE: usize = 200;

/// One source, as entries render: where they come from, what it features,
/// and its icons.
pub struct Listing<'a> {
    pub source_id: &'a str,
    pub featured: &'a [String],
    /// Entry id to its icon as a `data:` URL, for icons that are files.
    pub icons: &'a Icons,
}

/// What the results depend on besides the sources.
pub struct SearchContext<'a> {
    pub app: &'a semver::Version,
    /// Installed extension id to version.
    pub installed: &'a std::collections::HashMap<String, String>,
}

/// An index entry as the UI lists it.
pub fn to_entry(listing: &Listing, entry: &IndexEntry, ctx: &SearchContext) -> MarketplaceEntry {
    let latest = entry.latest(ctx.app);
    let icon = match &entry.icon {
        Some(icon) if icon.starts_with("lucide:") => Some(icon.clone()),
        _ => listing.icons.get(&entry.id).cloned(),
    };
    MarketplaceEntry {
        id: entry.id.clone(),
        source: listing.source_id.to_owned(),
        display_name: entry.display_name.clone(),
        description: entry.description.clone(),
        publisher: MarketplacePublisher {
            id: entry.publisher.id.clone(),
            display_name: entry.publisher.display_name.clone(),
            verified: entry.publisher.verified,
        },
        categories: entry.categories.clone(),
        keywords: entry.keywords.clone(),
        icon,
        downloads: entry.downloads,
        updated_at: entry.updated_at.clone(),
        latest: latest.version.clone(),
        compatible: entry.newest_compatible(ctx.app).is_some(),
        installed: ctx.installed.get(&entry.id).cloned(),
        featured: listing.featured.contains(&entry.id),
        permissions: latest.permissions.clone(),
        contributes: latest.contributes.clone(),
        skills: latest.skills.clone(),
        rating: entry.rating,
    }
}

/// A query's search terms, lowercased.
pub fn terms(text: &str) -> Vec<String> {
    text.split_whitespace().map(str::to_lowercase).collect()
}

/// One result, with what ordering it needs.
pub struct Hit {
    pub entry: MarketplaceEntry,
    /// Its place in its source's own order, from 0.
    pub position: u32,
    score: u32,
    /// Position in the source's `featured` list.
    featured: Option<usize>,
    /// Earlier sources win ties, so the default source comes first.
    source_rank: usize,
}

impl Hit {
    /// A result at `position` of its source. Muon scores it itself, so
    /// results from different servers compare on one scale; a server's
    /// match that Muon's terms miss scores 0 and keeps its place.
    pub fn new(
        listing: &Listing,
        entry: &IndexEntry,
        ctx: &SearchContext,
        terms: &[String],
        position: u32,
        source_rank: usize,
    ) -> Self {
        Self {
            entry: to_entry(listing, entry, ctx),
            position,
            score: score(entry, terms).unwrap_or(0),
            featured: listing.featured.iter().position(|id| id == &entry.id),
            source_rank,
        }
    }
}

/// A static source's results for `query`, in order.
pub fn search_index(
    listing: &Listing,
    entries: &[IndexEntry],
    ctx: &SearchContext,
    query: &MarketplaceQuery,
    source_rank: usize,
) -> Vec<Hit> {
    let terms = terms(&query.text);
    let mut hits: Vec<Hit> = entries
        .iter()
        .filter(|entry| passes_filters(entry, ctx, query))
        .filter(|entry| score(entry, &terms).is_some())
        .map(|entry| Hit::new(listing, entry, ctx, &terms, 0, source_rank))
        .collect();
    let browsing = terms.is_empty();
    hits.sort_by(|a, b| compare(a, b, query.sort, browsing));
    for (position, hit) in hits.iter_mut().enumerate() {
        hit.position = position as u32;
    }
    hits
}

/// One source's next results: `hits` in order, covering its positions
/// from the cursor up to `end`, out of `total`.
pub struct Window {
    pub source_id: String,
    pub hits: Vec<Hit>,
    /// Just past the last position looked at; entries a source sent but
    /// Muon couldn't read are skipped, not retried.
    pub end: u32,
    pub total: u32,
}

impl Window {
    /// The `size` results from `start` of a source's whole ordered list.
    pub fn slice(source_id: &str, hits: Vec<Hit>, start: u32, size: usize) -> Self {
        let total = hits.len() as u32;
        let hits: Vec<Hit> = hits.into_iter().skip(start as usize).take(size).collect();
        Self {
            source_id: source_id.to_owned(),
            end: start + hits.len() as u32,
            hits,
            total,
        }
    }
}

/// How far each source's results have been taken. Opaque to the UI.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Cursor(BTreeMap<String, u32>);

impl Cursor {
    pub fn decode(text: Option<&str>) -> Result<Self> {
        match text {
            None | Some("") => Ok(Self::default()),
            Some(text) => serde_json::from_str(text)
                .map(Self)
                .map_err(|_| anyhow!("That page of results has expired; search again")),
        }
    }

    pub fn encode(&self) -> String {
        serde_json::to_string(&self.0).expect("a map of counts serializes")
    }

    /// Results already taken from `source_id`.
    pub fn taken(&self, source_id: &str) -> u32 {
        self.0.get(source_id).copied().unwrap_or(0)
    }
}

/// One page of `size` from the sources' windows, continuing `cursor`.
pub fn merge(
    windows: Vec<Window>,
    mut cursor: Cursor,
    sort: MarketplaceSort,
    browsing: bool,
    size: usize,
) -> MarketplaceResults {
    let mut heads: Vec<VecDeque<Hit>> = Vec::with_capacity(windows.len());
    let mut windows = windows;
    for window in &mut windows {
        heads.push(std::mem::take(&mut window.hits).into());
    }
    let mut entries = Vec::with_capacity(size);
    while entries.len() < size {
        let best = heads
            .iter()
            .enumerate()
            .filter_map(|(i, head)| Some((i, head.front()?)))
            .min_by(|(_, a), (_, b)| compare(a, b, sort, browsing))
            .map(|(i, _)| i);
        let Some(best) = best else { break };
        let hit = heads[best].pop_front().expect("the best head exists");
        cursor
            .0
            .insert(windows[best].source_id.clone(), hit.position + 1);
        entries.push(hit.entry);
    }
    // A window used up was looked at to its end, unreadable entries too.
    for (window, head) in windows.iter().zip(&heads) {
        if head.is_empty() && window.end > cursor.taken(&window.source_id) {
            cursor.0.insert(window.source_id.clone(), window.end);
        }
    }
    let total = windows.iter().map(|w| w.total).sum();
    let more = windows.iter().any(|w| cursor.taken(&w.source_id) < w.total);
    MarketplaceResults {
        entries,
        total,
        next_cursor: more.then(|| cursor.encode()),
    }
}

fn passes_filters(entry: &IndexEntry, ctx: &SearchContext, query: &MarketplaceQuery) -> bool {
    query
        .category
        .as_ref()
        .is_none_or(|c| entry.categories.contains(c))
        && (!query.installed_only || ctx.installed.contains_key(&entry.id))
        && entry.contributes_any(ctx.app, &query.contributes)
        && (!query.compatible_only || entry.newest_compatible(ctx.app).is_some())
}

/// The relevance of `entry`, or `None` when some term matches nothing.
/// Per term: exact id 100, display name prefix 50, a display name word 30,
/// a keyword 20, the description 10.
fn score(entry: &IndexEntry, terms: &[String]) -> Option<u32> {
    let id = entry.id.to_lowercase();
    let name = entry.display_name.to_lowercase();
    let description = entry.description.to_lowercase();
    let mut total = 0;
    for term in terms {
        let mut points = 0;
        if id == *term || id.split_once('.').is_some_and(|(_, n)| n == term) {
            points += 100;
        }
        if name.starts_with(term.as_str()) {
            points += 50;
        } else if name
            .split(|c: char| !c.is_alphanumeric())
            .any(|w| w.starts_with(term.as_str()))
        {
            points += 30;
        }
        if entry
            .keywords
            .iter()
            .any(|k| k.to_lowercase().starts_with(term.as_str()))
        {
            points += 20;
        }
        if description.contains(term.as_str()) {
            points += 10;
        }
        if points == 0 {
            return None;
        }
        total += points;
    }
    Some(total)
}

fn compare(a: &Hit, b: &Hit, sort: MarketplaceSort, browsing: bool) -> Ordering {
    let by_name = || {
        a.entry
            .display_name
            .to_lowercase()
            .cmp(&b.entry.display_name.to_lowercase())
            .then_with(|| a.entry.id.cmp(&b.entry.id))
    };
    let primary = match sort {
        // Browsing (no text): featured first, in the source's order.
        MarketplaceSort::Relevance if browsing => {
            let rank = |hit: &Hit| hit.featured.unwrap_or(usize::MAX);
            rank(a)
                .cmp(&rank(b))
                .then(b.entry.downloads.cmp(&a.entry.downloads))
        }
        MarketplaceSort::Relevance => b
            .score
            .cmp(&a.score)
            .then(b.entry.downloads.cmp(&a.entry.downloads)),
        MarketplaceSort::Downloads => b.entry.downloads.cmp(&a.entry.downloads),
        MarketplaceSort::Updated => b.entry.updated_at.cmp(&a.entry.updated_at),
        MarketplaceSort::Name => Ordering::Equal,
        MarketplaceSort::Rating => by_rating(a, b),
    };
    primary
        .then_with(by_name)
        .then(a.source_rank.cmp(&b.source_rank))
}

/// Best rated first by the Bayesian score (protocol §6.2), more ratings
/// first on a tie, and unrated entries after every rated one.
fn by_rating(a: &Hit, b: &Hit) -> Ordering {
    match (a.entry.rating, b.entry.rating) {
        (Some(a), Some(b)) => rating_score(&b)
            .total_cmp(&rating_score(&a))
            .then(b.count.cmp(&a.count)),
        (Some(_), None) => Ordering::Less,
        (None, Some(_)) => Ordering::Greater,
        (None, None) => Ordering::Equal,
    }
}

#[cfg(test)]
#[path = "search_tests.rs"]
mod tests;
