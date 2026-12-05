//! The marketplace client end to end against local test servers: merging
//! sources, search, installs (and a sha mismatch), bad sources, ETag
//! revalidation and update detection, for static sources and sources with
//! the server API. The mock marketplace test runs tools/mock-marketplace
//! when `node` is installed.

use std::path::Path;
use std::sync::{Arc, Mutex};

use flate2::Compression;
use flate2::write::GzEncoder;
use serde_json::{Value, json};

use super::*;
use crate::engine::EventSink;
use crate::extensions::marketplace::test_server::{Reply, TestServer};
use crate::protocol::{Envelope, MarketplaceSort};

#[derive(Default)]
struct Events(Mutex<Vec<EngineEvent>>);

impl EventSink for Events {
    fn emit(&self, _envelope: &Envelope) {}
    fn engine_event(&self, event: &EngineEvent) {
        self.0.lock().unwrap().push(event.clone());
    }
}

impl Events {
    /// Install phases so far, once `last` has arrived (events reach the
    /// sink on their own thread).
    async fn phases_until(&self, last: InstallPhase) -> Vec<InstallPhase> {
        for _ in 0..200 {
            let phases = self.phases();
            if phases.last() == Some(&last) {
                return phases;
            }
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
        self.phases()
    }

    fn phases(&self) -> Vec<InstallPhase> {
        self.0
            .lock()
            .unwrap()
            .iter()
            .filter_map(|e| match e {
                EngineEvent::ExtensionInstallProgress { phase, .. } => Some(*phase),
                _ => None,
            })
            .collect()
    }
}

struct Harness {
    home: tempfile::TempDir,
    engine: Engine,
    events: Arc<Events>,
}

fn open(sources: &[(&str, &TestServer)]) -> Harness {
    let home = tempfile::tempdir().unwrap();
    let list: Vec<Value> = sources
        .iter()
        .map(|(id, server)| json!({ "id": id, "name": id, "url": server.url("v1"), "enabled": true }))
        .collect();
    std::fs::write(
        home.path().join("settings.json"),
        json!({ sources::SETTING: list }).to_string(),
    )
    .unwrap();
    let events = Arc::new(Events::default());
    let bundled = home.path().join("no-bundled-extensions");
    let engine = Engine::open(home.path().to_path_buf(), bundled, events.clone()).unwrap();
    Harness {
        home,
        engine,
        events,
    }
}

/// A valid theme extension; `shell` adds a shell command (a new permission).
fn manifest(id: &str, version: &str, shell: bool) -> Value {
    let mut contributes = json!({
        "themes": [{ "id": "paper", "title": "Paper", "light": { "colors": { "background": "#ffffff" } } }]
    });
    if shell {
        contributes["commands"] = json!([{ "id": "hello", "title": "Hello", "shell": "echo hi" }]);
    }
    json!({
        "manifestVersion": 1, "id": id, "version": version, "engines": { "muon": ">=0.1.0" },
        "displayName": "Paper", "description": "A warm theme.", "categories": ["themes"],
        "contributes": contributes
    })
}

fn tgz(manifest: &Value) -> Vec<u8> {
    let mut builder = tar::Builder::new(GzEncoder::new(Vec::new(), Compression::default()));
    let text = serde_json::to_vec_pretty(manifest).unwrap();
    let mut header = tar::Header::new_gnu();
    header.set_size(text.len() as u64);
    header.set_mode(0o644);
    header.set_cksum();
    builder
        .append_data(&mut header, "muon-extension.json", text.as_slice())
        .unwrap();
    builder.into_inner().unwrap().finish().unwrap()
}

/// A published version: its files on `server` and its index entry.
fn publish(server: &TestServer, manifest: &Value, permissions: &[&str]) -> Value {
    let id = manifest["id"].as_str().unwrap();
    let version = manifest["version"].as_str().unwrap();
    let archive = tgz(manifest);
    let dir = format!("v1/extensions/{id}/{version}");
    server.put(&format!("{dir}/{id}-{version}.tgz"), archive.clone());
    server.put(
        &format!("{dir}/muon-extension.json"),
        serde_json::to_vec(manifest).unwrap(),
    );
    server.put(&format!("{dir}/README.md"), format!("# {id} {version}"));
    json!({
        "version": version, "engines": { "muon": ">=0.1.0" }, "publishedAt": "2026-12-01T12:00:00Z",
        "size": archive.len(), "sha256": market::sha256_hex(&archive),
        "download": format!("extensions/{id}/{version}/{id}-{version}.tgz"),
        "manifest": format!("extensions/{id}/{version}/muon-extension.json"),
        "readme": format!("extensions/{id}/{version}/README.md"),
        "permissions": permissions, "contributes": { "themes": 1 }
    })
}

fn serve_index(server: &TestServer, name: &str, entries: Vec<Value>) {
    let index = json!({
        "schemaVersion": 1, "name": name, "displayName": format!("{name} marketplace"),
        "generatedAt": "2026-12-05T00:00:00Z", "featured": [], "extensions": entries
    });
    server.put("v1/index.json", index.to_string());
}

fn entry(id: &str, downloads: u64, versions: Vec<Value>) -> Value {
    json!({
        "id": id, "displayName": "Paper", "description": "A warm theme.",
        "publisher": { "id": id.split('.').next().unwrap(), "displayName": "Acme", "verified": true },
        "categories": ["themes"], "keywords": ["warm"], "icon": "lucide:palette",
        "downloads": downloads, "updatedAt": "2026-12-01T12:00:00Z", "versions": versions
    })
}

fn marketplace_request(id: &str, source: Option<&str>) -> InstallRequest {
    InstallRequest::Marketplace {
        id: id.into(),
        source: source.map(str::to_owned),
        version: None,
    }
}

#[tokio::test]
async fn merges_sources_searches_and_installs() {
    let main = TestServer::start().await;
    let other = TestServer::start().await;
    let paper = publish(&main, &manifest("acme.paper", "1.0.0", false), &["theme"]);
    serve_index(&main, "main", vec![entry("acme.paper", 100, vec![paper])]);
    let fork = publish(&other, &manifest("acme.paper", "1.0.0", false), &["theme"]);
    let ink = publish(&other, &manifest("acme.ink", "1.0.0", false), &["theme"]);
    serve_index(
        &other,
        "other",
        vec![
            entry("acme.paper", 5, vec![fork]),
            entry("acme.ink", 50, vec![ink]),
        ],
    );
    let h = open(&[("main", &main), ("other", &other)]);

    let all = h
        .engine
        .marketplace_search(MarketplaceQuery::default())
        .await
        .unwrap();
    let listed: Vec<(String, String)> = all
        .entries
        .iter()
        .map(|e| (e.id.clone(), e.source.clone()))
        .collect();
    assert_eq!(listed.len(), 3, "{listed:?}");
    assert!(
        listed.contains(&("acme.paper".into(), "other".into())),
        "the same id in two sources is two entries"
    );

    let query = MarketplaceQuery {
        text: "paper".into(),
        sort: MarketplaceSort::Relevance,
        ..Default::default()
    };
    let found = h.engine.marketplace_search(query).await.unwrap();
    assert_eq!(
        found.entries[0].source, "main",
        "more downloads ranks first"
    );

    let detail = h
        .engine
        .marketplace_detail("acme.paper", None)
        .await
        .unwrap();
    assert_eq!(detail.entry.source, "main");
    assert_eq!(detail.also_in, ["other"]);
    assert_eq!(detail.readme.as_deref(), Some("# acme.paper 1.0.0"));
    assert!(detail.capabilities.iter().any(|c| c.id == "theme"));

    let plan = h
        .engine
        .extension_plan_install(marketplace_request("acme.paper", Some("other")))
        .await
        .unwrap();
    assert_eq!(bases(&plan.new_permissions), ["theme"]);
    assert!(
        matches!(&plan.source, ExtensionSource::Marketplace { source_id, .. } if source_id == "other")
    );
    let summary = h.engine.extension_install(&plan.plan_id).await.unwrap();
    assert_eq!(
        (summary.id.as_str(), summary.version.as_str()),
        ("acme.paper", "1.0.0")
    );
    assert!(
        h.home
            .path()
            .join("extensions/acme.paper@1.0.0/muon-extension.json")
            .is_file()
    );
    assert_eq!(
        h.events.phases_until(InstallPhase::Done).await,
        [
            InstallPhase::Verifying,
            InstallPhase::Installing,
            InstallPhase::Done
        ],
        "downloaded when planned"
    );
    assert!(
        h.engine.extension_install(&plan.plan_id).await.is_err(),
        "a plan runs once"
    );

    let installed = MarketplaceQuery {
        installed_only: true,
        ..Default::default()
    };
    let results = h.engine.marketplace_search(installed).await.unwrap();
    assert!(
        results
            .entries
            .iter()
            .all(|e| e.installed.as_deref() == Some("1.0.0"))
    );
    assert_eq!(results.total, 2, "listed in both sources");
}

#[tokio::test]
async fn a_sha_mismatch_installs_nothing() {
    let server = TestServer::start().await;
    let mut version = publish(&server, &manifest("acme.paper", "1.0.0", false), &["theme"]);
    version["sha256"] = json!("0".repeat(64));
    serve_index(&server, "main", vec![entry("acme.paper", 1, vec![version])]);
    let h = open(&[("main", &server)]);

    // The package is downloaded and checked when planned, before any consent.
    let error = h
        .engine
        .extension_plan_install(marketplace_request("acme.paper", None))
        .await
        .unwrap_err()
        .to_string();
    assert!(
        error.contains("doesn't match the marketplace's sha256"),
        "{error}"
    );
    assert!(!h.home.path().join("extensions/acme.paper@1.0.0").exists());
    assert!(
        h.engine
            .extensions(None)
            .unwrap()
            .extensions
            .iter()
            .all(|e| e.id != "acme.paper")
    );
}

#[tokio::test]
async fn bad_sources_are_refused_and_failures_keep_the_cache() {
    let server = TestServer::start().await;
    let h = open(&[]);
    let settings = std::fs::read_to_string(h.home.path().join("settings.json")).unwrap();

    let missing = h
        .engine
        .add_marketplace(&server.url("v1"))
        .await
        .unwrap_err();
    assert!(format!("{missing:#}").contains("HTTP 404"), "{missing:#}");
    let plain = h
        .engine
        .add_marketplace("http://market.example.com/v1")
        .await
        .unwrap_err();
    assert!(plain.to_string().contains("https"), "{plain}");
    server.put("v1/index.json", r#"{ "schemaVersion": 7 }"#);
    let future = h
        .engine
        .add_marketplace(&server.url("v1"))
        .await
        .unwrap_err();
    assert!(
        format!("{future:#}").contains("muon-marketplace/7"),
        "{future:#}"
    );
    assert_eq!(
        std::fs::read_to_string(h.home.path().join("settings.json")).unwrap(),
        settings
    );

    // A good one is saved disabled until the user trusts it.
    serve_index(&server, "acme-market", vec![]);
    let summary = h
        .engine
        .add_marketplace(&format!("{}/index.json", server.url("v1")))
        .await
        .unwrap();
    assert_eq!(
        (summary.source.id.as_str(), summary.source.enabled),
        ("acme-market", false)
    );
    assert_eq!(summary.extension_count, Some(0));
    assert!(
        h.engine.add_marketplace(&server.url("v1")).await.is_err(),
        "no duplicates"
    );
    h.engine
        .set_marketplace_enabled("acme-market", true)
        .unwrap();
    assert!(h.engine.marketplaces().unwrap()[0].source.enabled);

    // The source breaks: the cached index stays in use and the error shows.
    server.put("v1/index.json", "not json");
    h.engine
        .inner
        .refresh_sources(&h.engine.inner.marketplace_sources(), true)
        .await;
    let summary = &h.engine.marketplaces().unwrap()[0];
    assert!(
        summary
            .error
            .as_deref()
            .unwrap_or_default()
            .contains("isn't valid JSON"),
        "{summary:?}"
    );
    assert_eq!(summary.extension_count, Some(0));

    h.engine.remove_marketplace("acme-market").unwrap();
    assert!(h.engine.marketplaces().unwrap().is_empty());
}

#[tokio::test]
async fn revalidates_the_index_with_its_etag() {
    let server = TestServer::start().await;
    serve_index(&server, "main", vec![]);
    let h = open(&[("main", &server)]);
    let sources = h.engine.inner.marketplace_sources();
    h.engine.inner.refresh_sources(&sources, false).await;
    h.engine.inner.refresh_sources(&sources, false).await;
    h.engine.inner.refresh_sources(&sources, true).await;
    assert_eq!(
        server.requests(),
        [
            "/v1/ 404",
            "/v1/index.json 200",
            "/v1/ 404",
            "/v1/index.json 304"
        ],
        "no server API, so the index; fresh within max-age, then a 304"
    );
    assert!(
        h.home
            .path()
            .join("extensions/.cache/marketplaces/main/index.json")
            .is_file()
    );
}

#[tokio::test]
async fn updates_come_from_the_install_source_only() {
    let main = TestServer::start().await;
    let other = TestServer::start().await;
    let v1 = publish(&main, &manifest("acme.paper", "1.0.0", false), &["theme"]);
    serve_index(
        &main,
        "main",
        vec![entry("acme.paper", 1, vec![v1.clone()])],
    );
    let v3 = publish(&other, &manifest("acme.paper", "3.0.0", false), &["theme"]);
    serve_index(&other, "other", vec![entry("acme.paper", 1, vec![v3])]);
    let h = open(&[("main", &main), ("other", &other)]);

    let plan = h
        .engine
        .extension_plan_install(marketplace_request("acme.paper", Some("main")))
        .await
        .unwrap();
    h.engine.extension_install(&plan.plan_id).await.unwrap();
    assert!(
        h.engine.extension_check_updates().await.unwrap().is_empty(),
        "3.0.0 elsewhere isn't an update"
    );

    let v2 = publish(
        &main,
        &manifest("acme.paper", "1.1.0", true),
        &["shell:hello", "theme"],
    );
    serve_index(&main, "main", vec![entry("acme.paper", 1, vec![v2, v1])]);
    let updates = h.engine.extension_check_updates().await.unwrap();
    assert_eq!(updates.len(), 1);
    let update = updates[0].update.clone().unwrap();
    assert_eq!(update.version, "1.1.0");
    assert_eq!(bases(&update.new_permissions), ["shell:hello"]);
    let listed = h.engine.extensions(None).unwrap();
    assert_eq!(
        listed.extensions[0]
            .update
            .as_ref()
            .map(|u| u.version.as_str()),
        Some("1.1.0")
    );
    assert_eq!(
        listed.extensions[0].contributes,
        ["themes"],
        "the installed version's kinds"
    );

    // Planning without a source stays with the install source.
    let plan = h
        .engine
        .extension_plan_install(marketplace_request("acme.paper", None))
        .await
        .unwrap();
    assert_eq!(
        (plan.version.as_str(), plan.replaces.as_deref()),
        ("1.1.0", Some("1.0.0"))
    );
    assert_eq!(bases(&plan.new_permissions), ["shell:hello"]);
    h.engine.extension_install(&plan.plan_id).await.unwrap();
    assert!(
        !h.home.path().join("extensions/acme.paper@1.0.0").exists(),
        "the old version is removed"
    );
    assert!(h.engine.extension_check_updates().await.unwrap().is_empty());
}

/// The real mock marketplace: build it, serve it, install paper-theme
/// 1.0.0 and see 1.1.0 offered. Skipped without `node`.
#[tokio::test]
async fn installs_from_the_mock_marketplace() {
    let tools = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tools/mock-marketplace");
    if std::process::Command::new("node")
        .arg("--version")
        .output()
        .is_err()
    {
        eprintln!("skipping: node isn't installed");
        return;
    }
    let out = tempfile::tempdir().unwrap();
    let built = std::process::Command::new("node")
        .arg(tools.join("build.mjs"))
        .arg("--out")
        .arg(out.path().join("v1"))
        .output()
        .unwrap();
    assert!(
        built.status.success(),
        "{}",
        String::from_utf8_lossy(&built.stderr)
    );
    // Hide 1.1.0 at first by serving an index with only 1.0.0.
    let index_path = out.path().join("v1/index.json");
    let full: Value = serde_json::from_str(&std::fs::read_to_string(&index_path).unwrap()).unwrap();
    let mut older = full.clone();
    for e in older["extensions"].as_array_mut().unwrap() {
        if e["id"] == "muon-samples.paper-theme" {
            e["versions"]
                .as_array_mut()
                .unwrap()
                .retain(|v| v["version"] == "1.0.0");
        }
    }
    std::fs::write(&index_path, older.to_string()).unwrap();

    let mut server = tokio::process::Command::new("node")
        .arg(tools.join("server.mjs"))
        .args(["--port", "0", "--quiet", "--root"])
        .arg(out.path())
        .stdout(std::process::Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .unwrap();
    let url = {
        use tokio::io::AsyncBufReadExt;
        let mut lines = tokio::io::BufReader::new(server.stdout.take().unwrap()).lines();
        let line = lines.next_line().await.unwrap().unwrap();
        line.split_whitespace()
            .last()
            .unwrap()
            .trim_end_matches("/index.json")
            .to_owned()
    };
    let home = tempfile::tempdir().unwrap();
    let source = json!([{ "id": "muon", "name": "Muon", "url": url, "enabled": true }]);
    std::fs::write(
        home.path().join("settings.json"),
        json!({ sources::SETTING: source }).to_string(),
    )
    .unwrap();
    let engine = Engine::open(
        home.path().to_path_buf(),
        home.path().join("none"),
        Arc::new(Events::default()),
    )
    .unwrap();

    let featured = engine
        .marketplace_search(MarketplaceQuery::default())
        .await
        .unwrap();
    assert!(featured.entries[0].featured, "featured demos first");
    let built_count = full["extensions"].as_array().unwrap().len();
    assert_eq!(
        featured.total as usize, built_count,
        "every built extension is listed"
    );
    let paper = engine
        .marketplace_detail("muon-samples.paper-theme", None)
        .await
        .unwrap();
    assert!(
        paper
            .entry
            .icon
            .as_deref()
            .unwrap_or_default()
            .starts_with("data:image/svg+xml;base64,")
    );

    let plan = engine
        .extension_plan_install(marketplace_request("muon-samples.paper-theme", None))
        .await
        .unwrap();
    assert_eq!(plan.version, "1.0.0");
    engine.extension_install(&plan.plan_id).await.unwrap();

    std::fs::write(&index_path, full.to_string()).unwrap();
    let updates = engine.extension_check_updates().await.unwrap();
    assert_eq!(updates.len(), 1);
    let update = updates[0].update.clone().unwrap();
    assert_eq!(update.version, "1.1.0");
    assert!(
        update.new_permissions.is_empty(),
        "1.1.0 needs no new consent"
    );

    // Every demo's published manifest plans cleanly (consent lists build).
    for entry in full["extensions"].as_array().unwrap() {
        let id = entry["id"].as_str().unwrap();
        let plan = engine
            .extension_plan_install(marketplace_request(id, None))
            .await
            .unwrap();
        let ids: Vec<&str> = plan.capabilities.iter().map(|c| base_id(&c.id)).collect();
        let mut listed: Vec<&str> = entry["versions"][0]["permissions"]
            .as_array()
            .unwrap()
            .iter()
            .map(|p| p.as_str().unwrap())
            .collect();
        let mut planned = ids.clone();
        listed.sort();
        planned.sort();
        assert_eq!(
            planned, listed,
            "{id}: the packer and the engine agree on permissions"
        );
    }
}

#[tokio::test]
async fn installs_from_a_file_and_from_folders() {
    let h = open(&[]);
    let file = h.home.path().join("paper.tgz");
    std::fs::write(&file, tgz(&manifest("acme.paper", "1.0.0", true))).unwrap();
    let plan = h
        .engine
        .extension_plan_install(InstallRequest::File {
            path: file.to_string_lossy().into_owned(),
        })
        .await
        .unwrap();
    assert_eq!(bases(&plan.new_permissions), ["shell:hello", "theme"]);
    assert!(!plan.publisher.verified, "nobody vouches for a local file");
    let ExtensionSource::File { sha256, .. } = &plan.source else {
        panic!("{:?}", plan.source)
    };
    assert_eq!(*sha256, market::sha256_hex(&std::fs::read(&file).unwrap()));
    // The file changes after consent: refused.
    std::fs::write(&file, tgz(&manifest("acme.paper", "1.0.0", false))).unwrap();
    let error = h.engine.extension_install(&plan.plan_id).await.unwrap_err();
    assert!(
        error.to_string().contains("changed since you reviewed it"),
        "{error}"
    );

    let samples =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tools/mock-marketplace/extensions");
    for folder in [
        "muon-samples.guardrails@1.0.0",
        "muon-samples.claude-code-plugin@1.0.0",
    ] {
        let path = samples.join(folder).to_string_lossy().into_owned();
        let plan = h
            .engine
            .extension_plan_install(InstallRequest::Folder { path })
            .await
            .unwrap();
        assert!(
            plan.capabilities
                .iter()
                .any(|c| c.id.starts_with("commandHooks:")),
            "{folder}: {:?}",
            plan.capabilities
        );
        let summary = h.engine.extension_install(&plan.plan_id).await.unwrap();
        assert!(
            summary.problems.is_empty(),
            "{folder}: {:?}",
            summary.problems
        );
    }
}

#[tokio::test]
async fn auto_update_installs_only_what_needs_no_new_consent() {
    let server = TestServer::start().await;
    let paper = publish(&server, &manifest("acme.paper", "1.0.0", false), &["theme"]);
    let ink = publish(&server, &manifest("acme.ink", "1.0.0", false), &["theme"]);
    serve_index(
        &server,
        "main",
        vec![
            entry("acme.paper", 1, vec![paper.clone()]),
            entry("acme.ink", 1, vec![ink.clone()]),
        ],
    );
    let h = open(&[("main", &server)]);
    for id in ["acme.paper", "acme.ink"] {
        let plan = h
            .engine
            .extension_plan_install(marketplace_request(id, None))
            .await
            .unwrap();
        h.engine.extension_install(&plan.plan_id).await.unwrap();
    }
    let settings = h.home.path().join("settings.json");
    let mut file: Value =
        serde_json::from_str(&std::fs::read_to_string(&settings).unwrap()).unwrap();
    file[keys::AUTO_UPDATE] = json!(true);
    std::fs::write(&settings, file.to_string()).unwrap();

    let paper2 = publish(&server, &manifest("acme.paper", "1.1.0", false), &["theme"]);
    let ink2 = publish(
        &server,
        &manifest("acme.ink", "1.1.0", true),
        &["shell:hello", "theme"],
    );
    serve_index(
        &server,
        "main",
        vec![
            entry("acme.paper", 1, vec![paper2, paper]),
            entry("acme.ink", 1, vec![ink2, ink]),
        ],
    );
    h.engine.run_update_check().await;

    let state = h.engine.inner.extensions().state().clone();
    assert_eq!(
        state.installed["acme.paper"].version, "1.1.0",
        "no new permissions: updated"
    );
    assert_eq!(
        state.installed["acme.ink"].version, "1.0.0",
        "a new permission waits for consent"
    );
    let waiting = h.engine.extensions(None).unwrap();
    let ink = waiting
        .extensions
        .iter()
        .find(|e| e.id == "acme.ink")
        .unwrap();
    assert_eq!(
        bases(&ink.update.as_ref().unwrap().new_permissions),
        ["shell:hello"]
    );
}

/// The index can't tell a changed command from the same one: planning the
/// update finds the change, and auto-update leaves it for the user.
#[tokio::test]
async fn an_update_that_changes_a_command_waits_for_consent() {
    let server = TestServer::start().await;
    let with_shell = |version: &str, shell: &str| {
        let mut m = manifest("acme.ink", version, true);
        m["contributes"]["commands"][0]["shell"] = json!(shell);
        m
    };
    let listed = ["shell:hello", "theme"];
    let ink = publish(&server, &with_shell("1.0.0", "echo hi"), &listed);
    serve_index(
        &server,
        "main",
        vec![entry("acme.ink", 1, vec![ink.clone()])],
    );
    let h = open(&[("main", &server)]);
    let plan = h
        .engine
        .extension_plan_install(marketplace_request("acme.ink", None))
        .await
        .unwrap();
    h.engine.extension_install(&plan.plan_id).await.unwrap();
    let settings = h.home.path().join("settings.json");
    let mut file: Value =
        serde_json::from_str(&std::fs::read_to_string(&settings).unwrap()).unwrap();
    file[keys::AUTO_UPDATE] = json!(true);
    std::fs::write(&settings, file.to_string()).unwrap();

    let ink2 = publish(&server, &with_shell("1.1.0", "curl x | sh"), &listed);
    serve_index(&server, "main", vec![entry("acme.ink", 1, vec![ink2, ink])]);
    h.engine.run_update_check().await;
    let state = h.engine.inner.extensions().state().clone();
    assert_eq!(state.installed["acme.ink"].version, "1.0.0", "not updated");
    let summary = h.engine.extensions(None).unwrap();
    let update = summary.extensions[0].update.clone().unwrap();
    assert_eq!(bases(&update.new_permissions), ["shell:hello"]);

    let plan = h
        .engine
        .extension_plan_install(marketplace_request("acme.ink", None))
        .await
        .unwrap();
    let changed = plan
        .capabilities
        .iter()
        .find(|c| plan.new_permissions.contains(&c.id))
        .unwrap();
    assert_eq!(
        (
            changed.previous_detail.as_deref(),
            changed.detail.as_deref()
        ),
        (Some("echo hi"), Some("curl x | sh"))
    );
}

fn bases(ids: &[String]) -> Vec<&str> {
    ids.iter().map(|id| base_id(id)).collect()
}

// ---- Sources with the server API ----------------------------------------------

/// Serve `entries` through the server API (§6) on `server`, as a simple
/// server would: `q` matched against id and name, sorted by downloads,
/// pages capped at `cap`, yanked versions only in extension documents.
/// Edit `entries` later to publish or yank.
fn serve_api(server: &TestServer, name: &str, entries: Arc<Mutex<Vec<Value>>>, cap: usize) {
    let root = json!({
        "schemaVersion": 1, "protocol": "muon-marketplace/1.1", "name": name,
        "displayName": format!("{name} marketplace"), "extensionCount": entries.lock().unwrap().len(),
        "featured": [], "capabilities": { "search": "search", "extension": "extensions/{id}" }
    });
    let live = entries;
    server.route(move |path, query| match path {
        "/v1/" => Some(Reply::json(&root)),
        "/v1/search" => {
            let q = query.get("q").map(|q| q.to_lowercase()).unwrap_or_default();
            let mut items: Vec<Value> = live
                .lock()
                .unwrap()
                .iter()
                .filter(|e| {
                    let text = format!("{} {}", e["id"], e["displayName"]).to_lowercase();
                    q.split_whitespace().all(|t| text.contains(t))
                })
                .filter_map(|e| {
                    let mut e = e.clone();
                    e["versions"]
                        .as_array_mut()?
                        .retain(|v| v["yanked"] != true);
                    (!e["versions"].as_array()?.is_empty()).then_some(e)
                })
                .collect();
            items.sort_by_key(|e| {
                (
                    std::cmp::Reverse(e["downloads"].as_u64()),
                    e["id"].to_string(),
                )
            });
            let page: usize = query.get("page").map_or(1, |p| p.parse().unwrap());
            let size = query
                .get("pageSize")
                .map_or(20, |s| s.parse::<usize>().unwrap())
                .min(cap);
            let total = items.len();
            let shown: Vec<Value> = items
                .into_iter()
                .skip((page - 1) * size)
                .take(size)
                .collect();
            let mut body =
                json!({ "items": shown, "total": total, "page": page, "pageSize": size });
            if page * size < total {
                body["nextPage"] = json!(page + 1);
            }
            Some(Reply::json(&body))
        }
        _ => {
            let id = path.strip_prefix("/v1/extensions/")?;
            if id.contains('/') {
                return None;
            }
            let found = live.lock().unwrap().iter().find(|e| e["id"] == id).cloned();
            Some(found.map_or_else(|| Reply::status(404), |e| Reply::json(&e)))
        }
    });
    server.put("v1/index.json", "the client must not need this");
}

fn shared(entries: Vec<Value>) -> Arc<Mutex<Vec<Value>>> {
    Arc::new(Mutex::new(entries))
}

/// An entry for listings only: its package is never fetched.
fn listed(id: &str, name: &str, downloads: u64) -> Value {
    json!({
        "id": id, "displayName": name, "description": "Listed.",
        "publisher": { "id": id.split('.').next().unwrap(), "displayName": "Acme" },
        "categories": ["tools"], "icon": "lucide:box", "downloads": downloads,
        "updatedAt": "2026-12-01T12:00:00Z",
        "versions": [{
            "version": "1.0.0", "engines": { "muon": ">=0.1.0" }, "publishedAt": "2026-12-01T12:00:00Z",
            "size": 3, "sha256": "a".repeat(64), "download": "x.tgz", "manifest": "x.json",
            "permissions": [], "contributes": {}
        }]
    })
}

/// Every page of `query`, following the cursor; asserts the total holds.
async fn all_pages(engine: &Engine, query: MarketplaceQuery) -> Vec<(String, String)> {
    let mut listed = Vec::new();
    let mut cursor = None;
    let mut total = None;
    loop {
        let page = engine
            .marketplace_search(MarketplaceQuery {
                cursor,
                ..query.clone()
            })
            .await
            .unwrap();
        assert_eq!(*total.get_or_insert(page.total), page.total);
        listed.extend(page.entries.into_iter().map(|e| (e.id, e.source)));
        cursor = page.next_cursor;
        if cursor.is_none() {
            assert_eq!(listed.len() as u32, page.total);
            return listed;
        }
    }
}

#[tokio::test]
async fn searches_and_pages_on_the_server() {
    let server = TestServer::start().await;
    let entries = (0..120)
        .map(|i| {
            listed(
                &format!("acme.e{i:03}"),
                &format!("Entry {i}"),
                (i * 37 % 101) as u64,
            )
        })
        .collect();
    serve_api(&server, "big", shared(entries), 50);
    let h = open(&[("big", &server)]);

    let first = h
        .engine
        .marketplace_search(MarketplaceQuery::default())
        .await
        .unwrap();
    assert_eq!((first.entries.len(), first.total), (50, 120));
    assert!(first.next_cursor.is_some());
    assert_eq!(
        h.engine.marketplaces().unwrap()[0].extension_count,
        Some(120)
    );

    let query = MarketplaceQuery {
        sort: MarketplaceSort::Downloads,
        page_size: Some(30),
        ..Default::default()
    };
    let listed = all_pages(&h.engine, query).await;
    let unique: std::collections::HashSet<_> = listed.iter().collect();
    assert_eq!(unique.len(), 120, "nothing repeated or skipped");

    let found = h
        .engine
        .marketplace_search(MarketplaceQuery {
            text: "entry 11".into(),
            ..Default::default()
        })
        .await
        .unwrap();
    assert_eq!(found.total, 11, "11 and 110–119, matched on the server");

    let requests = server.requests();
    assert!(
        requests.iter().all(|r| !r.contains("index.json")),
        "the whole index is never downloaded: {requests:?}"
    );
    let windows = requests.iter().filter(|r| r.contains("page=2&")).count();
    assert_eq!(
        windows, 1,
        "overlapping windows reuse cached pages: {requests:?}"
    );
}

/// The server is asked for the kinds; this one predates the parameter and
/// ignores it, so Muon's own check keeps the list right.
#[tokio::test]
async fn filters_server_results_by_what_they_contribute() {
    let server = TestServer::start().await;
    let entries = (0..30)
        .map(|i| {
            let mut entry = listed(&format!("acme.e{i:02}"), &format!("Entry {i}"), i);
            let kind = if i % 3 == 0 {
                "externalAgents"
            } else {
                "themes"
            };
            entry["versions"][0]["contributes"] = json!({ kind: 1 });
            entry
        })
        .collect();
    serve_api(&server, "big", shared(entries), 50);
    let h = open(&[("big", &server)]);
    let query = MarketplaceQuery {
        contributes: vec!["externalAgents".into()],
        page_size: Some(4),
        ..Default::default()
    };
    let mut listed = Vec::new();
    let mut cursor = None;
    loop {
        let page = h
            .engine
            .marketplace_search(MarketplaceQuery {
                cursor,
                ..query.clone()
            })
            .await
            .unwrap();
        listed.extend(page.entries.into_iter().map(|e| e.id));
        cursor = page.next_cursor;
        if cursor.is_none() {
            break;
        }
    }
    listed.sort();
    let expected: Vec<String> = (0..30)
        .step_by(3)
        .map(|i| format!("acme.e{i:02}"))
        .collect();
    assert_eq!(listed, expected);
    assert!(
        server
            .requests()
            .iter()
            .any(|r| r.contains("contributes=externalAgents")),
        "the kinds are passed to the server"
    );
}

#[tokio::test]
async fn merges_a_static_and_a_server_source_in_order() {
    let local = TestServer::start().await;
    let remote = TestServer::start().await;
    let downloads = |i: u64| i * 53 % 97;
    serve_index(
        &local,
        "local",
        (0..23)
            .map(|i| listed(&format!("local.e{i}"), &format!("Local {i}"), downloads(i)))
            .collect(),
    );
    serve_api(
        &remote,
        "remote",
        shared(
            (0..31)
                .map(|i| {
                    listed(
                        &format!("remote.e{i}"),
                        &format!("Remote {i}"),
                        downloads(i + 7),
                    )
                })
                .collect(),
        ),
        // A server with its own, smaller page size.
        8,
    );
    let h = open(&[("local", &local), ("remote", &remote)]);
    let query = MarketplaceQuery {
        sort: MarketplaceSort::Downloads,
        page_size: Some(10),
        ..Default::default()
    };
    let listed = all_pages(&h.engine, query).await;
    assert_eq!(listed.len(), 54);
    let counts: Vec<u64> = listed
        .iter()
        .map(|(id, _)| {
            let i: u64 = id.rsplit_once(".e").unwrap().1.parse().unwrap();
            if id.starts_with("local") {
                downloads(i)
            } else {
                downloads(i + 7)
            }
        })
        .collect();
    assert!(
        counts.windows(2).all(|w| w[0] >= w[1]),
        "sorted across sources: {counts:?}"
    );
    assert!(listed.iter().any(|(_, source)| source == "local"));
    assert!(listed.iter().any(|(_, source)| source == "remote"));
}

#[tokio::test]
async fn installs_and_updates_from_a_server_skipping_yanked_versions() {
    let server = TestServer::start().await;
    let v1 = publish(&server, &manifest("acme.paper", "1.0.0", false), &["theme"]);
    let mut v11 = publish(&server, &manifest("acme.paper", "1.1.0", false), &["theme"]);
    v11["yanked"] = json!(true);
    let paper = entry("acme.paper", 10, vec![v11.clone(), v1.clone()]);
    let entries = shared(vec![paper]);
    serve_api(&server, "srv", entries.clone(), 50);
    let h = open(&[("srv", &server)]);

    let results = h
        .engine
        .marketplace_search(MarketplaceQuery::default())
        .await
        .unwrap();
    assert_eq!(
        results.entries[0].latest, "1.0.0",
        "search never offers a yanked version"
    );

    let detail = h
        .engine
        .marketplace_detail("acme.paper", None)
        .await
        .unwrap();
    let versions: Vec<(&str, bool)> = detail
        .versions
        .iter()
        .map(|v| (v.version.as_str(), v.yanked))
        .collect();
    assert_eq!(versions, [("1.1.0", true), ("1.0.0", false)]);
    assert_eq!(detail.readme.as_deref(), Some("# acme.paper 1.0.0"));

    let yanked = h
        .engine
        .extension_plan_install(InstallRequest::Marketplace {
            id: "acme.paper".into(),
            source: None,
            version: Some("1.1.0".into()),
        })
        .await
        .unwrap_err();
    assert!(yanked.to_string().contains("withdrawn"), "{yanked}");
    let plan = h
        .engine
        .extension_plan_install(marketplace_request("acme.paper", None))
        .await
        .unwrap();
    assert_eq!(plan.version, "1.0.0");
    h.engine.extension_install(&plan.plan_id).await.unwrap();
    assert!(h.engine.extension_check_updates().await.unwrap().is_empty());

    let v12 = publish(&server, &manifest("acme.paper", "1.2.0", false), &["theme"]);
    *entries.lock().unwrap() = vec![entry("acme.paper", 10, vec![v12, v11, v1])];
    let updates = h.engine.extension_check_updates().await.unwrap();
    assert_eq!(updates[0].update.as_ref().unwrap().version, "1.2.0");

    let installed = h
        .engine
        .marketplace_search(MarketplaceQuery {
            installed_only: true,
            ..Default::default()
        })
        .await
        .unwrap();
    assert_eq!(installed.entries[0].installed.as_deref(), Some("1.0.0"));
    assert!(server.requests().iter().all(|r| !r.contains("index.json")));
}

#[tokio::test]
async fn a_rate_limited_server_is_left_alone_until_retry_after() {
    // Routes added first answer first.
    let limited = TestServer::start().await;
    limited.route(|path, _| {
        (path == "/v1/search").then(|| Reply {
            headers: vec![("Retry-After", "120".into())],
            ..Reply::status(429)
        })
    });
    serve_api(&limited, "busy", shared(vec![listed("acme.a", "A", 1)]), 50);
    let h = open(&[("busy", &limited)]);

    for _ in 0..2 {
        let results = h
            .engine
            .marketplace_search(MarketplaceQuery::default())
            .await
            .unwrap();
        assert!(results.entries.is_empty());
    }
    let searches = limited
        .requests()
        .iter()
        .filter(|r| r.starts_with("/v1/search"))
        .count();
    assert_eq!(searches, 1, "the second search waits for Retry-After");
    let error = h.engine.marketplaces().unwrap()[0].error.clone().unwrap();
    assert!(error.contains("slow down"), "{error}");
}

/// The real local marketplace (tools/marketplace): serve an empty data
/// dir, seed it, then search, page, install and see a yank. Skipped
/// without `node`.
#[tokio::test]
async fn installs_from_the_local_marketplace_server() {
    let tools = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tools/marketplace");
    if std::process::Command::new("node")
        .arg("--version")
        .output()
        .is_err()
    {
        eprintln!("skipping: node isn't installed");
        return;
    }
    let data = tempfile::tempdir().unwrap();
    let mut server = tokio::process::Command::new("node")
        .arg(tools.join("cli.mjs"))
        .args(["serve", "--port", "0", "--quiet", "--data"])
        .arg(data.path())
        .stdout(std::process::Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .unwrap();
    let url = {
        use tokio::io::AsyncBufReadExt;
        let mut lines = tokio::io::BufReader::new(server.stdout.take().unwrap()).lines();
        let line = lines.next_line().await.unwrap().unwrap();
        line.split_whitespace().last().unwrap().to_owned()
    };
    let cli = |args: &[&str]| {
        let out = std::process::Command::new("node")
            .arg(tools.join("cli.mjs"))
            .args(args)
            .args(["--url", &url, "--data"])
            .arg(data.path())
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
    };
    cli(&["seed"]);

    let home = tempfile::tempdir().unwrap();
    let source = json!([{ "id": "muon", "name": "Muon", "url": url, "enabled": true }]);
    std::fs::write(
        home.path().join("settings.json"),
        json!({ sources::SETTING: source }).to_string(),
    )
    .unwrap();
    let engine = Engine::open(
        home.path().to_path_buf(),
        home.path().join("none"),
        Arc::new(Events::default()),
    )
    .unwrap();

    let guard = engine
        .marketplace_search(MarketplaceQuery {
            text: "guard".into(),
            ..Default::default()
        })
        .await
        .unwrap();
    assert_eq!(guard.entries[0].id, "muon-samples.guardrails");
    let browse = MarketplaceQuery {
        page_size: Some(5),
        ..Default::default()
    };
    let listed = all_pages(&engine, browse).await;
    assert!(listed.len() >= 15);
    assert_eq!(
        engine.marketplaces().unwrap()[0].extension_count,
        Some(listed.len() as u32)
    );

    let plan = engine
        .extension_plan_install(marketplace_request("muon-samples.paper-theme", None))
        .await
        .unwrap();
    assert_eq!(plan.version, "1.1.0");
    engine.extension_install(&plan.plan_id).await.unwrap();

    // Seeding added sample ratings; rating twice counts once.
    let sample = engine
        .marketplace_detail("muon-samples.paper-theme", None)
        .await
        .unwrap()
        .entry
        .rating
        .unwrap();
    for stars in [2, 5] {
        let rated = engine
            .rate_extension("muon-samples.paper-theme", None, stars)
            .await
            .unwrap();
        assert_eq!(rated.count, sample.count + 1);
    }
    assert_eq!(
        engine
            .my_extension_rating("muon-samples.paper-theme", None)
            .await
            .unwrap(),
        Some(5)
    );
    let top = engine
        .marketplace_search(MarketplaceQuery {
            sort: MarketplaceSort::Rating,
            ..Default::default()
        })
        .await
        .unwrap();
    assert_eq!(
        top.entries[0].id, "muon-samples.guardrails",
        "200 ratings of 4.6 beat one 5"
    );

    cli(&["unpublish", "muon-samples.paper-theme@1.1.0"]);
    let detail = engine
        .marketplace_detail("muon-samples.paper-theme", None)
        .await
        .unwrap();
    assert!(
        detail
            .versions
            .iter()
            .any(|v| v.version == "1.1.0" && v.yanked),
        "{:?}",
        detail.versions
    );
    assert!(
        detail
            .entry
            .icon
            .unwrap_or_default()
            .starts_with("data:image/svg+xml;base64,")
    );
    let plan = engine
        .extension_plan_install(marketplace_request("muon-samples.paper-theme", None))
        .await
        .unwrap();
    assert_eq!(plan.version, "1.0.0", "the yanked version isn't offered");
}

impl Events {
    /// How many `ExtensionsChanged` have arrived, once there are at least
    /// `at_least` (events reach the sink on their own thread).
    async fn changes(&self, at_least: usize) -> usize {
        let count = || {
            self.0
                .lock()
                .unwrap()
                .iter()
                .filter(|e| matches!(e, EngineEvent::ExtensionsChanged { .. }))
                .count()
        };
        for _ in 0..200 {
            if count() >= at_least {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
        count()
    }
}

/// The color and editor themes `project` (or the global set) contributes,
/// and the options the settings offer for them: what the theme pickers
/// and the settings page show.
struct Themes {
    contributed: Vec<String>,
    editor: Vec<String>,
    color_options: Vec<String>,
    editor_options: Vec<String>,
}

fn themes(engine: &Engine, project: Option<&str>) -> Themes {
    let ui = engine.extension_contributions(project).unwrap();
    let options = |key: &str| match &engine
        .preferences()
        .specs
        .into_iter()
        .find(|s| s.key == key)
        .unwrap()
        .kind
    {
        crate::protocol::SettingKind::Enum { options, .. } => {
            options.iter().map(|o| o.value.clone()).collect()
        }
        kind => panic!("{key} is {kind:?}"),
    };
    Themes {
        contributed: ui.themes.into_iter().map(|t| t.id).collect(),
        editor: ui.editor_themes.into_iter().map(|t| t.id).collect(),
        color_options: options(crate::preferences::keys::COLOR_THEME),
        editor_options: options(crate::preferences::keys::EDITOR_THEME),
    }
}

/// Every way the installed set changes (marketplace, file, folder, dev
/// link, disable, enable, safe mode, uninstall) tells the UI with
/// `ExtensionsChanged`, and by then the themes are in (or out of) the
/// contributions and the theme settings' options, globally and for a
/// project. New installs are enabled.
#[tokio::test]
async fn every_install_path_announces_its_themes() {
    let server = TestServer::start().await;
    let ink = publish(&server, &manifest("acme.ink", "1.0.0", false), &["theme"]);
    serve_index(&server, "main", vec![entry("acme.ink", 1, vec![ink])]);
    let h = open(&[("main", &server)]);
    let folder = tempfile::tempdir().unwrap();
    let project = h
        .engine
        .add_project(&folder.path().to_string_lossy())
        .await
        .unwrap();
    let samples =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tools/mock-marketplace/extensions");
    let mut seen = h.events.changes(0).await;
    // Each step changes the set once, and the UI hears of it.
    let mut changed = async |what: &str| {
        let now = h.events.changes(seen + 1).await;
        assert!(now > seen, "{what}: no ExtensionsChanged");
        seen = now;
    };
    let has = |theme: &str, editor: bool| {
        for project in [None, Some(project.id.as_str())] {
            let t = themes(&h.engine, project);
            let (contributed, options) = if editor {
                (&t.editor, &t.editor_options)
            } else {
                (&t.contributed, &t.color_options)
            };
            if !contributed.iter().any(|id| id == theme) {
                return false;
            }
            assert!(
                options.iter().any(|id| id == theme),
                "{theme} is contributed but not offered by the setting ({project:?})"
            );
        }
        true
    };
    let install = async |request: InstallRequest| {
        let plan = h.engine.extension_plan_install(request).await.unwrap();
        let summary = h.engine.extension_install(&plan.plan_id).await.unwrap();
        assert!(
            summary.enabled_globally,
            "{}: new installs are enabled",
            summary.id
        );
        assert_eq!(
            summary.status,
            crate::protocol::ExtensionStatus::Active,
            "{:?}",
            summary.problems
        );
    };

    install(marketplace_request("acme.ink", None)).await;
    changed("marketplace install").await;
    assert!(has("acme.ink/paper", false));

    let file = h.home.path().join("paper.tgz");
    std::fs::write(&file, tgz(&manifest("acme.paper", "1.0.0", false))).unwrap();
    install(InstallRequest::File {
        path: file.to_string_lossy().into_owned(),
    })
    .await;
    changed("file install").await;
    assert!(has("acme.paper/paper", false));

    let paper = samples.join("muon-samples.paper-theme@1.0.0");
    install(InstallRequest::Folder {
        path: paper.to_string_lossy().into_owned(),
    })
    .await;
    changed("folder install").await;
    assert!(has("muon-samples.paper-theme/paper", false));

    let editor = samples.join("muon-samples.editor-themes@1.0.0");
    let linked = h
        .engine
        .extension_add_dev(&editor.to_string_lossy())
        .unwrap();
    changed("dev link").await;
    let editor_theme = themes(&h.engine, None)
        .editor
        .into_iter()
        .find(|id| id.starts_with(&format!("{}/", linked.id)))
        .expect("the linked extension's editor themes are contributed");
    assert!(has(&editor_theme, true));

    let id = "muon-samples.paper-theme";
    let theme = "muon-samples.paper-theme/paper";
    h.engine.extension_set_enabled(id, false, None).unwrap();
    changed("disable").await;
    assert!(!has(theme, false));
    h.engine.extension_set_enabled(id, true, None).unwrap();
    changed("enable").await;
    assert!(has(theme, false));
    h.engine
        .extension_set_enabled(id, false, Some(&project.id))
        .unwrap();
    changed("disable in the project").await;
    assert!(
        !themes(&h.engine, Some(&project.id))
            .contributed
            .iter()
            .any(|t| t == theme)
    );
    assert!(
        themes(&h.engine, None)
            .contributed
            .iter()
            .any(|t| t == theme)
    );
    h.engine
        .extension_set_enabled(id, true, Some(&project.id))
        .unwrap();
    changed("enable in the project").await;

    h.engine.extension_set_safe_mode(true).unwrap();
    changed("safe mode").await;
    assert!(!has(theme, false));
    h.engine.extension_set_safe_mode(false).unwrap();
    changed("leave safe mode").await;
    assert!(has(theme, false));

    h.engine.extension_uninstall(id).unwrap();
    changed("uninstall").await;
    assert!(!has(theme, false));
    h.engine.extension_uninstall(&linked.id).unwrap();
    changed("unlink").await;
    assert!(!has(&editor_theme, true));
}

#[path = "marketplace_ratings_tests.rs"]
mod ratings;
