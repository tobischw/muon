//! Star ratings end to end against a test server with the ratings API:
//! summaries per source, `sort=rating`, and when Muon sends a rating and
//! its client id (only on rating, only to a source that takes ratings, and
//! a different one for each source).

use std::sync::{Arc, Mutex};

use serde_json::{Value, json};

use super::*;

/// A server API (§6) for `entries` that takes ratings: each rating is
/// recorded, and `mine` answers from what was recorded.
fn serve_rated(server: &TestServer, entries: Vec<Value>) -> Arc<Mutex<Vec<Value>>> {
    let posted: Arc<Mutex<Vec<Value>>> = Arc::default();
    let root = json!({
        "schemaVersion": 1, "name": "rated", "displayName": "Rated marketplace",
        "capabilities": { "search": "search", "extension": "extensions/{id}", "ratings": "extensions/{id}/ratings" }
    });
    let mine = posted.clone();
    server.route(move |path, query| match path {
        "/v1/" => Some(Reply::json(&root)),
        "/v1/extensions/acme.paper/ratings/mine" => {
            let client = query.get("client")?;
            let stars = mine
                .lock()
                .unwrap()
                .iter()
                .rev()
                .find(|body| body["client"] == client.as_str())
                .map(|body| body["stars"].clone());
            Some(Reply::json(&json!({ "stars": stars })))
        }
        _ => None,
    });
    let list = entries.clone();
    server.route(move |path, _| match path {
        "/v1/search" => Some(Reply::json(&json!({
            "items": list, "total": list.len(), "page": 1, "pageSize": 50
        }))),
        _ => {
            let id = path
                .strip_prefix("/v1/extensions/")
                .filter(|id| !id.contains('/'))?;
            let found = list.iter().find(|e| e["id"] == id).cloned();
            Some(found.map_or_else(|| Reply::status(404), |e| Reply::json(&e)))
        }
    });
    let record = posted.clone();
    server.post_route(move |path, body| {
        (path == "/v1/extensions/acme.paper/ratings").then(|| {
            record.lock().unwrap().push(body.clone());
            Reply::json(
                &json!({ "rating": { "average": 4.3, "count": 3 }, "stars": body["stars"] }),
            )
        })
    });
    posted
}

#[tokio::test]
async fn rates_on_the_install_source_with_an_id_of_its_own_there() {
    let rated = TestServer::start().await;
    let plain = TestServer::start().await;
    let v1 = publish(&rated, &manifest("acme.paper", "1.0.0", false), &["theme"]);
    let mut paper = entry("acme.paper", 10, vec![v1]);
    paper["rating"] = json!({ "average": 4.0, "count": 2 });
    let mut unrated = listed("acme.ink", "Ink", 99);
    unrated["rating"] = json!({ "average": 7.5, "count": 2 });
    let posted = serve_rated(&rated, vec![paper, unrated]);
    let copy = publish(&plain, &manifest("acme.paper", "1.0.0", false), &["theme"]);
    serve_index(&plain, "plain", vec![entry("acme.paper", 5, vec![copy])]);
    let h = open(&[("rated", &rated), ("plain", &plain)]);
    let install_id = h.home.path().join("install-id");
    let sent_mine = || rated.requests().iter().any(|r| r.contains("/mine"));

    let detail = h
        .engine
        .marketplace_detail("acme.paper", Some("rated"))
        .await
        .unwrap();
    assert!(detail.accepts_ratings);
    assert_eq!(detail.entry.rating.map(|r| r.count), Some(2));
    assert_eq!(detail.also_in, ["plain"]);
    assert!(
        detail.also_rated.is_empty(),
        "the static source has no ratings"
    );
    let elsewhere = h
        .engine
        .marketplace_detail("acme.paper", Some("plain"))
        .await
        .unwrap();
    assert!(!elsewhere.accepts_ratings && elsewhere.entry.rating.is_none());
    assert_eq!(elsewhere.also_rated[0].source, "rated");

    let by_rating = MarketplaceQuery {
        sort: MarketplaceSort::Rating,
        ..Default::default()
    };
    let results = h.engine.marketplace_search(by_rating).await.unwrap();
    assert!(rated.requests().iter().any(|r| r.contains("sort=rating")));
    let ink = results.entries.iter().find(|e| e.id == "acme.ink").unwrap();
    assert_eq!(ink.rating, None, "a broken rating is no rating");

    // Before rating anything: no install id, nothing sent, and no rating
    // without installing.
    assert_eq!(
        h.engine
            .my_extension_rating("acme.paper", Some("rated"))
            .await
            .unwrap(),
        None
    );
    let refused = h
        .engine
        .rate_extension("acme.paper", Some("rated"), 5)
        .await
        .unwrap_err();
    assert!(refused.to_string().contains("Install"), "{refused}");
    assert!(!install_id.exists() && !sent_mine() && posted.lock().unwrap().is_empty());

    let plan = h
        .engine
        .extension_plan_install(marketplace_request("acme.paper", Some("rated")))
        .await
        .unwrap();
    h.engine.extension_install(&plan.plan_id).await.unwrap();
    // Installed but never rated: there's nothing to ask about.
    assert_eq!(
        h.engine
            .my_extension_rating("acme.paper", Some("rated"))
            .await
            .unwrap(),
        None
    );
    assert!(!install_id.exists() && !sent_mine());
    // The install source wins over the page's source.
    let summary = h
        .engine
        .rate_extension("acme.paper", Some("plain"), 5)
        .await
        .unwrap();
    assert_eq!((summary.average, summary.count), (4.3, 3));
    let install = std::fs::read_to_string(&install_id).unwrap();
    let client = posted.lock().unwrap()[0]["client"]
        .as_str()
        .unwrap()
        .to_owned();
    assert!(uuid::Uuid::parse_str(&client).is_ok(), "{client}");
    assert_ne!(client, install.trim(), "the source gets an id of its own");
    assert_eq!(
        posted.lock().unwrap()[0],
        json!({ "stars": 5, "version": "1.0.0", "client": client })
    );

    h.engine
        .rate_extension("acme.paper", None, 4)
        .await
        .unwrap();
    assert_eq!(
        posted.lock().unwrap()[1]["client"],
        client.as_str(),
        "the same id re-rates"
    );
    assert_eq!(
        h.engine
            .my_extension_rating("acme.paper", None)
            .await
            .unwrap(),
        Some(4)
    );
    for stars in [0, 6] {
        assert!(
            h.engine
                .rate_extension("acme.paper", None, stars)
                .await
                .is_err()
        );
    }

    // Uninstalled, it can still change the rating it gave.
    h.engine.extension_uninstall("acme.paper").unwrap();
    h.engine
        .rate_extension("acme.paper", Some("rated"), 3)
        .await
        .unwrap();
    assert_eq!(posted.lock().unwrap().len(), 3);
    assert!(
        h.engine
            .rate_extension("acme.paper", Some("plain"), 3)
            .await
            .unwrap_err()
            .to_string()
            .contains("doesn't take ratings")
    );
}
