//! Search and the cross-source merge, over static indexes.

use std::collections::HashMap;

use super::*;
use crate::extensions::marketplace::index::{Index, parse, parse_entry, tests::version};

fn entry(
    id: &str,
    name: &str,
    description: &str,
    keywords: &[&str],
    downloads: u64,
    engines: &str,
) -> serde_json::Value {
    serde_json::json!({
        "id": id, "displayName": name, "description": description,
        "publisher": { "id": id.split('.').next().unwrap(), "displayName": "P" },
        "categories": [if name.contains("theme") || name.contains("Paper") { "themes" } else { "tools" }],
        "keywords": keywords, "downloads": downloads, "updatedAt": format!("2026-12-0{}T00:00:00Z", downloads % 9 + 1),
        "versions": [version("1.0.0", engines, &["theme"])]
    })
}

fn index(name: &str, featured: &[&str], entries: Vec<serde_json::Value>) -> Index {
    let text = serde_json::json!({
        "schemaVersion": 1, "name": name, "displayName": name, "generatedAt": "2026-12-05T00:00:00Z",
        "featured": featured, "extensions": entries
    });
    parse(text.to_string().as_bytes()).unwrap()
}

fn fixtures() -> (Index, Index) {
    let main = index(
        "main",
        &["s.guardrails"],
        vec![
            entry(
                "s.paper",
                "Paper",
                "A warm light and dark theme.",
                &["light", "warm"],
                1200,
                "*",
            ),
            entry(
                "s.guardrails",
                "Guardrails",
                "Blocks dangerous shell commands.",
                &["safety"],
                4000,
                "*",
            ),
            entry(
                "s.format",
                "Format on edit",
                "Runs your formatter after edits; paper-thin hook.",
                &[],
                3000,
                "*",
            ),
            entry(
                "s.future",
                "Future tool",
                "Needs a newer Muon.",
                &[],
                50,
                ">=99.0.0",
            ),
        ],
    );
    let other = index(
        "other",
        &[],
        vec![entry(
            "s.paper",
            "Paper",
            "A fork of the warm theme.",
            &[],
            10,
            "*",
        )],
    );
    (main, other)
}

fn run(
    main: &Index,
    other: &Index,
    query: MarketplaceQuery,
    installed: &HashMap<String, String>,
) -> MarketplaceResults {
    run_sources(&[("main", main), ("other", other)], query, installed)
}

/// What `feed::search` does for static sources: one window per source,
/// then the merge.
fn run_sources(
    sources: &[(&str, &Index)],
    query: MarketplaceQuery,
    installed: &HashMap<String, String>,
) -> MarketplaceResults {
    let no_icons = HashMap::new();
    let app = semver::Version::new(0, 1, 0);
    let ctx = SearchContext {
        app: &app,
        installed,
    };
    let cursor = Cursor::decode(query.cursor.as_deref()).unwrap();
    let size = query.page_size.map_or(PAGE_SIZE, |n| n as usize);
    let windows = sources
        .iter()
        .enumerate()
        .filter(|(_, (id, _))| query.source.as_deref().is_none_or(|s| s == *id))
        .map(|(rank, (id, index))| {
            let listing = Listing {
                source_id: id,
                featured: &index.featured,
                icons: &no_icons,
            };
            let hits = search_index(&listing, &index.extensions, &ctx, &query, rank);
            Window::slice(id, hits, cursor.taken(id), size)
        })
        .collect();
    merge(
        windows,
        cursor,
        query.sort,
        query.text.trim().is_empty(),
        size,
    )
}

fn ids(results: &MarketplaceResults) -> Vec<String> {
    results
        .entries
        .iter()
        .map(|e| format!("{}@{}", e.id, e.source))
        .collect()
}

#[test]
fn merges_sources_and_lists_featured_first() {
    let (main, other) = fixtures();
    let results = run(&main, &other, MarketplaceQuery::default(), &HashMap::new());
    assert_eq!(
        ids(&results),
        [
            "s.guardrails@main",
            "s.format@main",
            "s.paper@main",
            "s.paper@other"
        ]
    );
    assert!(results.entries[0].featured);
    assert_eq!(
        results.total, 4,
        "the incompatible entry is hidden by default"
    );
}

#[test]
fn scores_name_prefix_above_description() {
    let (main, other) = fixtures();
    let query = MarketplaceQuery {
        text: "paper".into(),
        ..Default::default()
    };
    let results = run(&main, &other, query, &HashMap::new());
    assert_eq!(
        ids(&results),
        ["s.paper@main", "s.paper@other", "s.format@main"]
    );
    let query = MarketplaceQuery {
        text: "warm light".into(),
        ..Default::default()
    };
    assert_eq!(
        ids(&run(&main, &other, query, &HashMap::new())),
        ["s.paper@main"],
        "every term must match"
    );
}

#[test]
fn filters_by_source_category_installed_and_compatibility() {
    let (main, other) = fixtures();
    let query = MarketplaceQuery {
        source: Some("other".into()),
        ..Default::default()
    };
    assert_eq!(
        ids(&run(&main, &other, query, &HashMap::new())),
        ["s.paper@other"]
    );

    let query = MarketplaceQuery {
        category: Some("themes".into()),
        source: Some("main".into()),
        ..Default::default()
    };
    assert_eq!(
        ids(&run(&main, &other, query, &HashMap::new())),
        ["s.paper@main"]
    );

    let installed = HashMap::from([("s.format".to_owned(), "0.9.0".to_owned())]);
    let query = MarketplaceQuery {
        installed_only: true,
        ..Default::default()
    };
    let results = run(&main, &other, query, &installed);
    assert_eq!(ids(&results), ["s.format@main"]);
    assert_eq!(results.entries[0].installed.as_deref(), Some("0.9.0"));

    let query = MarketplaceQuery {
        compatible_only: false,
        text: "future".into(),
        ..Default::default()
    };
    let results = run(&main, &other, query, &HashMap::new());
    assert_eq!(ids(&results), ["s.future@main"]);
    assert!(!results.entries[0].compatible);
}

#[test]
fn sorts_and_pages() {
    let (main, other) = fixtures();
    let query = MarketplaceQuery {
        sort: MarketplaceSort::Name,
        ..Default::default()
    };
    assert_eq!(
        ids(&run(&main, &other, query, &HashMap::new())),
        [
            "s.format@main",
            "s.guardrails@main",
            "s.paper@main",
            "s.paper@other"
        ]
    );
    let query = MarketplaceQuery {
        sort: MarketplaceSort::Downloads,
        ..Default::default()
    };
    assert_eq!(
        ids(&run(&main, &other, query, &HashMap::new()))[0],
        "s.guardrails@main"
    );
    let query = MarketplaceQuery {
        page_size: Some(3),
        ..Default::default()
    };
    let first = run(&main, &other, query.clone(), &HashMap::new());
    assert_eq!(first.entries.len(), 3);
    let rest = MarketplaceQuery {
        cursor: first.next_cursor.clone(),
        ..query
    };
    let second = run(&main, &other, rest, &HashMap::new());
    assert_eq!(ids(&second), ["s.paper@other"]);
    assert_eq!((second.total, second.next_cursor), (4, None));
}

/// Many entries in two sources, paged in small pages: every page continues
/// where the last stopped, and together they are the one-page result.
#[test]
fn pages_across_sources_match_one_big_page() {
    let many = |name: &str, n: u64, offset: u64| {
        let entries = (0..n)
            .map(|i| {
                let downloads = (i * 37 + offset) % 101;
                entry(
                    &format!("{name}.e{i}"),
                    &format!("Entry {i}"),
                    "",
                    &[],
                    downloads,
                    "*",
                )
            })
            .collect();
        index(name, &[], entries)
    };
    let (a, b) = (many("a", 23, 0), many("b", 17, 5));
    for sort in [
        MarketplaceSort::Relevance,
        MarketplaceSort::Downloads,
        MarketplaceSort::Name,
    ] {
        let all = run_sources(
            &[("a", &a), ("b", &b)],
            MarketplaceQuery {
                sort,
                ..Default::default()
            },
            &HashMap::new(),
        );
        assert_eq!((all.entries.len(), all.next_cursor.as_deref()), (40, None));
        let mut paged = Vec::new();
        let mut cursor = None;
        loop {
            let page = run_sources(
                &[("a", &a), ("b", &b)],
                MarketplaceQuery {
                    sort,
                    cursor,
                    page_size: Some(7),
                    ..Default::default()
                },
                &HashMap::new(),
            );
            assert_eq!(page.total, 40);
            paged.extend(ids(&page));
            cursor = page.next_cursor;
            if cursor.is_none() {
                break;
            }
        }
        assert_eq!(paged, ids(&all), "{sort:?}");
    }
}

/// Each source keeps its own order; across sources the best head wins.
#[test]
fn the_merge_keeps_each_sources_order() {
    let hit = |source: &str, id: &str, downloads: u64, position: u32| {
        let entry = parse_entry(entry(id, id, "", &[], downloads, "*")).unwrap();
        let no_icons = HashMap::new();
        let listing = Listing {
            source_id: source,
            featured: &[],
            icons: &no_icons,
        };
        let installed = HashMap::new();
        let app = semver::Version::new(0, 1, 0);
        let ctx = SearchContext {
            app: &app,
            installed: &installed,
        };
        Hit::new(
            &listing,
            &entry,
            &ctx,
            &[],
            position,
            usize::from(source == "b"),
        )
    };
    // A server that orders by something Muon can't see: 5 before 50.
    let a = Window {
        source_id: "a".into(),
        hits: vec![hit("a", "a.low", 5, 0), hit("a", "a.high", 50, 1)],
        end: 2,
        total: 2,
    };
    let b = Window {
        source_id: "b".into(),
        hits: vec![hit("b", "b.mid", 20, 0)],
        end: 1,
        total: 3,
    };
    let page = merge(
        vec![a, b],
        Cursor::default(),
        MarketplaceSort::Downloads,
        false,
        2,
    );
    let listed: Vec<&str> = page.entries.iter().map(|e| e.id.as_str()).collect();
    assert_eq!(listed, ["b.mid", "a.low"]);
    let cursor = Cursor::decode(page.next_cursor.as_deref()).unwrap();
    assert_eq!((cursor.taken("a"), cursor.taken("b")), (1, 1));
    assert_eq!(page.total, 5);
}

#[test]
fn unreadable_cursors_are_refused() {
    assert!(Cursor::decode(Some("nope")).is_err());
    assert_eq!(Cursor::decode(None).unwrap(), Cursor::default());
}

#[test]
fn filters_by_what_the_offered_version_contributes() {
    use serde_json::json;
    let with = |id: &str, versions: &[(&str, &str, serde_json::Value)]| {
        let mut e = entry(id, id, "", &[], 1, "*");
        e["versions"] = versions
            .iter()
            .map(|(number, engines, contributes)| {
                let mut v = version(number, engines, &[]);
                v["contributes"] = contributes.clone();
                v
            })
            .collect();
        e
    };
    let main = index(
        "main",
        &[],
        vec![
            with("s.mika", &[("1.0.0", "*", json!({ "externalAgents": 1 }))]),
            with("s.paper", &[("1.0.0", "*", json!({ "themes": 2 }))]),
            with(
                "s.both",
                &[("1.0.0", "*", json!({ "themes": 1, "mcpServers": 1 }))],
            ),
            with("s.none", &[("1.0.0", "*", json!({}))]),
            // Agents only in an older version: the newest is what's offered.
            with(
                "s.dropped",
                &[
                    ("2.0.0", "*", json!({ "themes": 1 })),
                    ("1.0.0", "*", json!({ "externalAgents": 1 })),
                ],
            ),
            // The newest needs a later Muon: this one offers 1.0.0.
            with(
                "s.later",
                &[
                    ("2.0.0", ">=99.0.0", json!({ "externalAgents": 1 })),
                    ("1.0.0", "*", json!({ "previews": 1 })),
                ],
            ),
        ],
    );
    let find = |kinds: &[&str]| {
        let query = MarketplaceQuery {
            contributes: kinds.iter().map(|k| k.to_string()).collect(),
            sort: MarketplaceSort::Name,
            ..Default::default()
        };
        ids(&run_sources(&[("main", &main)], query, &HashMap::new()))
    };
    assert_eq!(find(&["externalAgents"]), ["s.mika@main"]);
    assert_eq!(
        find(&["themes", "externalAgents"]),
        [
            "s.both@main",
            "s.dropped@main",
            "s.mika@main",
            "s.paper@main"
        ],
        "at least one of the kinds"
    );
    assert_eq!(find(&["previews"]), ["s.later@main"]);
    assert_eq!(find(&[]).len(), 6, "no kinds: no filter");
    assert!(find(&["noSuchKind"]).is_empty());
}

/// `sort=rating` across sources: the Bayesian score, so one 5-star
/// rating ranks below 200 ratings of 4.6; unrated entries last; each
/// source keeps its own rating; a broken rating is just missing.
#[test]
fn sorts_by_rating_with_a_bayesian_average() {
    use serde_json::json;
    let rated = |id: &str, name: &str, rating: serde_json::Value| {
        let mut e = entry(id, name, "", &[], 1, "*");
        e["rating"] = rating;
        e
    };
    let main = index(
        "main",
        &[],
        vec![
            rated("s.one", "One", json!({ "average": 5.0, "count": 1 })),
            rated("s.many", "Many", json!({ "average": 4.6, "count": 200 })),
            entry("s.none", "None", "", &[], 1, "*"),
            rated("s.broken", "Broken", json!({ "average": 9.0, "count": 3 })),
        ],
    );
    let other = index(
        "other",
        &[],
        vec![rated(
            "s.one",
            "One",
            json!({ "average": 4.0, "count": 40 }),
        )],
    );
    let query = MarketplaceQuery {
        sort: MarketplaceSort::Rating,
        ..Default::default()
    };
    let results = run(&main, &other, query, &HashMap::new());
    assert_eq!(
        ids(&results),
        [
            "s.many@main",
            "s.one@other",
            "s.one@main",
            "s.broken@main",
            "s.none@main"
        ]
    );
    let rating = |key: &str| {
        results
            .entries
            .iter()
            .find(|e| format!("{}@{}", e.id, e.source) == key)
            .unwrap()
            .rating
    };
    assert_eq!(rating("s.one@main").map(|r| r.count), Some(1));
    assert_eq!(rating("s.one@other").map(|r| r.count), Some(40));
    assert_eq!(rating("s.broken@main"), None);
}
