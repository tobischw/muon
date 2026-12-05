//! The Marketplace list across sources: every enabled source contributes a
//! window of its own ordered results, searched locally in its cached index
//! or on its server, and `search::merge` interleaves them into one page
//! (docs/marketplace-protocol.md §7, "Paging across sources").

use anyhow::Result;
use futures::future::join_all;

use super::api::{Api, RemoteQuery, SERVER_PAGE_SIZE};
use super::index::{self, IndexEntry};
use super::search::{self, Cursor, Hit, Listing, MAX_PAGE_SIZE, PAGE_SIZE, SearchContext, Window};
use super::{Marketplaces, Snapshot};
use crate::protocol::{MarketplaceQuery, MarketplaceResults, MarketplaceSource};

/// One page of `query`'s results from `sources`, in their listed order of
/// precedence. A source that fails is left out of the page and shows its
/// error on its summary; the second value says whether any summary's error
/// changed.
pub async fn search(
    markets: &Marketplaces,
    sources: &[MarketplaceSource],
    ctx: &SearchContext<'_>,
    query: &MarketplaceQuery,
) -> Result<(MarketplaceResults, bool)> {
    let size = query
        .page_size
        .map_or(PAGE_SIZE, |n| (n as usize).clamp(1, MAX_PAGE_SIZE));
    let cursor = Cursor::decode(query.cursor.as_deref())?;
    let windows = join_all(sources.iter().enumerate().map(|(rank, source)| {
        let ask = Ask {
            ctx,
            query,
            rank,
            start: cursor.taken(&source.id),
            size,
        };
        window(markets, source, ask)
    }))
    .await;
    let mut errors_changed = false;
    let mut found = Vec::new();
    for (window, error_changed) in windows {
        errors_changed |= error_changed;
        found.extend(window);
    }
    let browsing = query.text.trim().is_empty();
    Ok((
        search::merge(found, cursor, query.sort, browsing, size),
        errors_changed,
    ))
}

/// What one source is asked for: `size` results of `query` from its
/// position `start`.
#[derive(Clone, Copy)]
struct Ask<'q, 'c> {
    ctx: &'q SearchContext<'c>,
    query: &'q MarketplaceQuery,
    /// The source's place in the list, for ties.
    rank: usize,
    start: u32,
    size: usize,
}

/// `source`'s window. A source with the server API is searched there; if
/// that fails and it also has an index, the index is searched instead.
async fn window(
    markets: &Marketplaces,
    source: &MarketplaceSource,
    ask: Ask<'_, '_>,
) -> (Option<Window>, bool) {
    let Some(snapshot) = markets.snapshot(source) else {
        return (None, false);
    };
    if let Some(api) = &snapshot.api {
        let found = if ask.query.installed_only {
            installed_window(markets, source, api, ask).await
        } else {
            remote_window(markets, source, api, ask).await
        };
        match found {
            Ok(window) => return (Some(window), markets.set_error(source, None)),
            Err(e) if snapshot.index.is_none() => {
                tracing::warn!("marketplace {}: {e:#}", source.id);
                return (None, markets.set_error(source, Some(format!("{e:#}"))));
            }
            Err(e) => tracing::warn!(
                "marketplace {}: searching its index instead: {e:#}",
                source.id
            ),
        }
    }
    (local_window(&snapshot, source, ask), false)
}

fn local_window(snapshot: &Snapshot, source: &MarketplaceSource, ask: Ask) -> Option<Window> {
    let Ask {
        ctx,
        query,
        rank,
        start,
        size,
    } = ask;
    let index = snapshot.index.as_ref()?;
    let listing = Listing {
        source_id: &source.id,
        featured: &index.featured,
        icons: &snapshot.icons,
    };
    let hits = search::search_index(&listing, &index.extensions, ctx, query, rank);
    Some(Window::slice(&source.id, hits, start, size))
}

/// The server's results from `start`, fetched a page of 50 at a time (or
/// the server's own cap): at most `size / 50 + 1` pages, usually cached.
async fn remote_window(
    markets: &Marketplaces,
    source: &MarketplaceSource,
    api: &Api,
    ask: Ask<'_, '_>,
) -> Result<Window> {
    let Ask {
        ctx,
        query,
        rank,
        start,
        size,
    } = ask;
    let remote = RemoteQuery {
        text: &query.text,
        category: query.category.as_deref(),
        contributes: &query.contributes,
        muon: query.compatible_only.then_some(ctx.app),
        sort: query.sort,
    };
    let end = start + size as u32;
    let mut page_size = SERVER_PAGE_SIZE;
    let mut page = markets
        .search_page(source, api, &remote, start / page_size + 1, page_size)
        .await?;
    if page.page_size != page_size {
        // The server caps pages lower: ask again on its boundaries.
        page_size = page.page_size;
        page = markets
            .search_page(source, api, &remote, start / page_size + 1, page_size)
            .await?;
    }
    let mut total = page.total;
    let mut items = Vec::new();
    loop {
        let first = (page.page - 1) * page.page_size;
        let next = page.next_page;
        items.extend((first..).zip(page.items));
        match next {
            Some(next) if first + page.page_size < end => {
                page = markets
                    .search_page(source, api, &remote, next, page_size)
                    .await?;
                total = page.total;
            }
            _ => break,
        }
    }
    items.retain(|(position, _)| (start..end).contains(position));
    let looked_at = items.last().map_or(start, |(position, _)| position + 1);
    let entries: Vec<(u32, IndexEntry)> = items
        .into_iter()
        .filter_map(|(position, item)| match index::parse_entry(item) {
            // Checked again here: a server from before the `contributes`
            // parameter ignores it, and then lists fewer per page, not wrong ones.
            Ok(entry) if !entry.contributes_any(ctx.app, &query.contributes) => None,
            Ok(entry) => Some((position, entry)),
            Err(e) => {
                tracing::warn!("marketplace {}: skipping a result: {e:#}", source.id);
                None
            }
        })
        .collect();
    let icons = markets
        .icons_for(
            source,
            &entries.iter().map(|(_, e)| e.clone()).collect::<Vec<_>>(),
        )
        .await;
    let listing = Listing {
        source_id: &source.id,
        featured: &api.featured,
        icons: &icons,
    };
    let terms = search::terms(&query.text);
    let hits: Vec<Hit> = entries
        .iter()
        .map(|(position, entry)| Hit::new(&listing, entry, ctx, &terms, *position, rank))
        .collect();
    Ok(Window {
        source_id: source.id.clone(),
        hits,
        end: looked_at,
        total,
    })
}

/// "Installed only" on a server source: the server doesn't know what's
/// installed, so fetch each installed extension's document and search
/// those locally.
async fn installed_window(
    markets: &Marketplaces,
    source: &MarketplaceSource,
    api: &Api,
    ask: Ask<'_, '_>,
) -> Result<Window> {
    let Ask {
        ctx,
        query,
        rank,
        start,
        size,
    } = ask;
    let docs = join_all(
        ctx.installed
            .keys()
            .map(|id| markets.extension_doc(source, api, id, false)),
    )
    .await;
    let mut entries = Vec::new();
    for doc in docs {
        entries.extend(doc?);
    }
    let icons = markets.icons_for(source, &entries).await;
    let listing = Listing {
        source_id: &source.id,
        featured: &api.featured,
        icons: &icons,
    };
    let hits = search::search_index(&listing, &entries, ctx, query, rank);
    Ok(Window::slice(&source.id, hits, start, size))
}
