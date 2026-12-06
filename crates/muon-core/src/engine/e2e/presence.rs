//! Presence on a shared host (docs/multiplayer/protocol.md §7): where
//! someone looks reaches only the members who may see it, everyone's state
//! follows `subscribe`, a device that leaves or goes quiet is gone, extra
//! updates are dropped, and none of it is written down.

use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use serde_json::{Value, json};

use super::chamber::{Client, Echoes, Said, Setup, ip};
use crate::chamber::presence::Report;
use crate::protocol::{PermissionMode, PresenceKind, PresencePlace, Role};

/// Looking at `thread`'s diff, typing in its composer.
fn at_diff(thread: &str) -> Value {
    json!({ "t": "presence", "view": { "kind": "diff", "thread": thread }, "typing": thread })
}

/// Looking at `path` in `project`, without a thread.
fn at_file(project: &str, path: &str) -> Value {
    json!({ "t": "presence", "view": { "kind": "file", "project": project, "path": path } })
}

fn is_presence_of(message: &Value, device: &str) -> bool {
    message["t"] == "presence" && message["device"] == device
}

fn is_gone(message: &Value, device: &str) -> bool {
    message["t"] == "presenceGone" && message["device"] == device
}

/// The messages among `said` that are about `device`'s presence.
fn about(said: &[Said], device: &str) -> Vec<Value> {
    said.iter()
        .filter_map(|s| match s {
            Said::Message(m) if is_presence_of(m, device) || is_gone(m, device) => Some(m.clone()),
            _ => None,
        })
        .collect()
}

/// Wait until the host has handled everything `client` sent before.
async fn settled(client: &mut Client) {
    client.send(json!({ "t": "ping", "at": 1 }));
    client.wait_for("pong", |m| m["t"] == "pong").await;
}

/// The owner looks at `project` from their own window: every member who
/// shares a project with them hears it after whatever was queued before.
fn owner_marks(setup: &Setup, project: &str) {
    setup.chamber.report_owner_presence(Report {
        view: Some(PresencePlace {
            kind: PresenceKind::Project,
            project: Some(project.into()),
            thread: None,
            path: None,
            selection: Vec::new(),
        }),
        ..Report::default()
    });
}

async fn heard_owner(client: &mut Client, setup: &Setup) {
    let owner = setup.chamber.owner().id;
    client
        .wait_for("the owner's presence", |m| {
            m["t"] == "presence" && m["member"] == owner
        })
        .await;
}

/// Run the clock forward and let the host's tasks catch up.
async fn advance(by: Duration) {
    tokio::time::advance(by).await;
    for _ in 0..10 {
        tokio::task::yield_now().await;
    }
}

#[tokio::test]
async fn presence_reaches_only_members_who_may_see_it() {
    let setup = Setup::new(Arc::new(Echoes)).await;
    let mut ana = setup
        .join(&setup.shop, Role::Collaborator, "Ana", ip(1))
        .await;
    let mut kim = setup.join(&setup.shop, Role::Viewer, "Kim", ip(2)).await;
    let mut sam = setup.join(&setup.blog, Role::Viewer, "Sam", ip(3)).await;
    for client in [&mut ana, &mut kim, &mut sam] {
        client.subscribe(0).await;
    }
    let thread = setup
        .start(&setup.shop, "hello", PermissionMode::AutoEdit)
        .await;
    setup.wait_idle(&thread).await;

    ana.send(at_diff(&thread));
    let device = ana.device();
    let seen = kim
        .wait_for("Ana's presence", |m| is_presence_of(m, &device))
        .await;
    assert_eq!(seen["member"], ana.member());
    assert_eq!(seen["view"]["kind"], "diff");
    // The host names the project, so Kim's Muon can place it.
    assert_eq!(seen["view"]["project"], setup.shop.id);
    assert_eq!(seen["typing"], thread);

    // Sam is in another project: he hears the owner, and nothing of Ana.
    owner_marks(&setup, &setup.blog.id);
    heard_owner(&mut sam, &setup).await;
    assert!(about(&sam.drain(), &device).is_empty());
    // Nobody hears their own presence.
    heard_owner(&mut ana, &setup).await;
    assert!(about(&ana.drain(), &device).is_empty());
}

#[tokio::test]
async fn a_view_outside_your_projects_is_idle() {
    let setup = Setup::new(Arc::new(Echoes)).await;
    let ana = setup
        .join(&setup.shop, Role::Collaborator, "Ana", ip(1))
        .await;
    let mut kim = setup.join(&setup.shop, Role::Viewer, "Kim", ip(2)).await;
    kim.subscribe(0).await;
    let blog = setup
        .start(&setup.blog, "hello", PermissionMode::AutoEdit)
        .await;

    ana.send(at_diff(&blog));
    let device = ana.device();
    let seen = kim
        .wait_for("Ana's presence", |m| is_presence_of(m, &device))
        .await;
    assert_eq!(seen.get("view"), None, "{seen}");
    assert_eq!(seen.get("typing"), None, "{seen}");
    assert!(!seen.to_string().contains(&blog), "{seen}");
}

#[tokio::test]
async fn everyone_present_comes_after_subscribe() {
    let setup = Setup::new(Arc::new(Echoes)).await;
    let mut ana = setup
        .join(&setup.shop, Role::Collaborator, "Ana", ip(1))
        .await;
    let mut kim = setup.join(&setup.shop, Role::Viewer, "Kim", ip(2)).await;
    ana.send(at_file(&setup.shop.id, "src/cart.ts"));
    settled(&mut ana).await;

    kim.subscribe(0).await;
    let all = kim
        .wait_for("presenceAll", |m| m["t"] == "presenceAll")
        .await;
    let entries = all["entries"].as_array().unwrap();
    let ana_entry = entries
        .iter()
        .find(|e| e["device"] == ana.device())
        .unwrap_or_else(|| panic!("{all}"));
    assert_eq!(ana_entry["view"]["path"], "src/cart.ts");
    assert_eq!(ana_entry["view"]["project"], setup.shop.id);
}

#[tokio::test]
async fn a_device_that_disconnects_is_gone() {
    let setup = Setup::new(Arc::new(Echoes)).await;
    let ana = setup
        .join(&setup.shop, Role::Collaborator, "Ana", ip(1))
        .await;
    let mut kim = setup.join(&setup.shop, Role::Viewer, "Kim", ip(2)).await;
    kim.subscribe(0).await;
    ana.send(at_file(&setup.shop.id, "README.md"));
    let device = ana.device();
    kim.wait_for("Ana's presence", |m| is_presence_of(m, &device))
        .await;

    drop(ana);
    kim.wait_for("Ana gone", |m| is_gone(m, &device)).await;
}

#[tokio::test]
async fn a_device_silent_for_30_seconds_is_gone() {
    let setup = Setup::new(Arc::new(Echoes)).await;
    let mut ana = setup
        .join(&setup.shop, Role::Collaborator, "Ana", ip(1))
        .await;
    let mut kim = setup.join(&setup.shop, Role::Viewer, "Kim", ip(2)).await;
    kim.subscribe(0).await;
    let device = ana.device();
    tokio::time::pause();

    ana.send(at_file(&setup.shop.id, "README.md"));
    kim.wait_for("Ana's presence", |m| is_presence_of(m, &device))
        .await;
    advance(Duration::from_secs(29)).await;
    // A heartbeat keeps her here.
    ana.send(at_file(&setup.shop.id, "README.md"));
    settled(&mut ana).await;
    advance(Duration::from_secs(29)).await;
    owner_marks(&setup, &setup.shop.id);
    heard_owner(&mut kim, &setup).await;
    let heard = about(&kim.drain(), &device);
    assert!(heard.iter().all(|m| !is_gone(m, &device)), "{heard:#?}");

    advance(Duration::from_secs(2)).await;
    kim.wait_for("Ana gone", |m| is_gone(m, &device)).await;
}

#[tokio::test]
async fn updates_over_ten_a_second_are_dropped() {
    let setup = Setup::new(Arc::new(Echoes)).await;
    let mut ana = setup
        .join(&setup.shop, Role::Collaborator, "Ana", ip(1))
        .await;
    let mut kim = setup.join(&setup.shop, Role::Viewer, "Kim", ip(2)).await;
    kim.subscribe(0).await;
    let device = ana.device();
    tokio::time::pause();

    for i in 0..15 {
        ana.send(at_file(&setup.shop.id, &format!("f{i}")));
    }
    // Dropped, not refused: the session stays open and answers nothing.
    settled(&mut ana).await;
    assert!(
        ana.drain()
            .iter()
            .all(|s| matches!(s, Said::Message(m) if m["t"] != "error"))
    );
    owner_marks(&setup, &setup.shop.id);
    heard_owner(&mut kim, &setup).await;
    let paths: Vec<Value> = about(&kim.drain(), &device)
        .iter()
        .map(|m| m["view"]["path"].clone())
        .collect();
    let first_ten: Vec<Value> = (0..10).map(|i| json!(format!("f{i}"))).collect();
    assert_eq!(paths, first_ten);

    advance(Duration::from_secs(1)).await;
    ana.send(at_file(&setup.shop.id, "after"));
    let seen = kim
        .wait_for("the next update", |m| is_presence_of(m, &device))
        .await;
    assert_eq!(seen["view"]["path"], "after");
}

#[tokio::test]
async fn presence_is_never_written_down() {
    const MARK: &str = "presence-is-never-written-down";
    let setup = Setup::new(Arc::new(Echoes)).await;
    let ana = setup
        .join(&setup.shop, Role::Collaborator, "Ana", ip(1))
        .await;
    let mut kim = setup.join(&setup.shop, Role::Viewer, "Kim", ip(2)).await;
    kim.subscribe(0).await;
    ana.send(at_file(&setup.shop.id, MARK));
    let device = ana.device();
    kim.wait_for("Ana's presence", |m| is_presence_of(m, &device))
        .await;
    drop(ana);
    kim.wait_for("Ana gone", |m| is_gone(m, &device)).await;

    // Reading the stream again flushes it; none of it is there.
    let (history, _) = kim.subscribe(0).await;
    assert!(!json!(history).to_string().contains(MARK));
    let written = files_containing(setup.home.path(), MARK);
    assert!(written.is_empty(), "presence written to {written:?}");
}

/// The files under `dir` that contain `needle`.
fn files_containing(dir: &Path, needle: &str) -> Vec<std::path::PathBuf> {
    let mut found = Vec::new();
    let Ok(entries) = std::fs::read_dir(dir) else {
        return found;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            found.extend(files_containing(&path, needle));
        } else if std::fs::read(&path)
            .is_ok_and(|bytes| String::from_utf8_lossy(&bytes).contains(needle))
        {
            found.push(path);
        }
    }
    found
}
