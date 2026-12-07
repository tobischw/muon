//! Presence on a shared host (docs/multiplayer/protocol.md §7): where
//! someone looks reaches only the members who may see it, everyone's state
//! follows `subscribe`, a device that leaves or goes quiet is gone, extra
//! updates are dropped, and none of it is written down. On a desktop that
//! shares, the owner's window hears it all.

use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::{Value, json};

use super::chamber::{Client, Echoes, Said, Setup, init_repo, ip};
use super::use_model;
use crate::chamber::presence::Report;
use crate::engine::{EventSink, NewThread};
use crate::protocol::{
    AgentOptions, Effort, EngineEvent, Envelope, LOCAL_RUNNER, PermissionMode, PresenceEntry,
    PresenceKind, PresencePlace, ProjectPolicy, Role,
};
use crate::runners::{Command, DesktopHost, Hub};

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
            item_at: None,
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

/// What a desktop's window hears of engine news.
#[derive(Default)]
struct Window(Mutex<Vec<EngineEvent>>);

impl EventSink for Window {
    fn emit(&self, _: &Envelope) {}

    fn engine_event(&self, event: &EngineEvent) {
        self.0.lock().unwrap().push(event.clone());
    }
}

impl Window {
    /// The first entry of this Mac's presence that `found` matches.
    async fn presence(&self, what: &str, found: impl Fn(&PresenceEntry) -> bool) -> PresenceEntry {
        for _ in 0..500 {
            let news = self.0.lock().unwrap().clone();
            let entry = news.into_iter().find_map(|event| match event {
                EngineEvent::Presence { runner, entries } if runner == LOCAL_RUNNER => {
                    entries.into_iter().find(&found)
                }
                _ => None,
            });
            if let Some(entry) = entry {
                return entry;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        panic!("the window never heard {what}");
    }
}

/// Wait until `what` holds.
async fn until(what: &str, holds: impl Fn() -> bool) {
    for _ in 0..500 {
        if holds() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    panic!("never: {what}");
}

/// A desktop that shares a project, with its own window, and another
/// desktop let in to it: the owner's window shows where the member is, down
/// to the row of the transcript, and keeps them as here, idle, while they
/// look elsewhere.
#[tokio::test]
async fn the_owners_window_follows_a_member_of_a_project_it_shares() {
    let home = tempfile::tempdir().unwrap();
    let settings = r#"{ "context.projectContext": false, "multiplayer.enabled": true,
                        "multiplayer.listen": "127.0.0.1:0", "multiplayer.lan": false }"#;
    std::fs::write(home.path().join("settings.json"), settings).unwrap();
    let window = Arc::new(Window::default());
    let hub = Hub::open(
        home.path().to_path_buf(),
        super::bundled_extensions(),
        window.clone(),
    )
    .unwrap();
    use_model(hub.local(), Arc::new(Echoes));
    let repo = tempfile::tempdir().unwrap();
    init_repo(repo.path()).await;
    let project = hub
        .local()
        .add_project(repo.path().to_str().unwrap())
        .await
        .unwrap();
    let options = AgentOptions {
        model: "test".into(),
        effort: Effort::Low,
        mode: PermissionMode::AutoEdit,
    };
    let thread = hub
        .local()
        .create_thread(NewThread {
            project_id: project.id.clone(),
            prompt: "hello".into(),
            options,
            attachments: Vec::new(),
            share_with: Vec::new(),
            focus_file: None,
        })
        .await
        .unwrap();
    let desktop = DesktopHost::new(hub.clone());
    desktop
        .share(&project.id, ProjectPolicy::default())
        .await
        .unwrap();
    let chamber = desktop.chamber().await.unwrap();
    let invite = desktop
        .call_as_owner(Command::CreateInvite {
            project: project.id.clone(),
            role: Role::Collaborator,
            label: "Ana".into(),
            expires_in: None,
            uses: None,
            admit: None,
            member: None,
        })
        .await
        .unwrap();

    // Ana's desktop joins and is let in.
    let elsewhere = tempfile::tempdir().unwrap();
    std::fs::write(elsewhere.path().join("settings.json"), "{}").unwrap();
    let ana = Hub::open(
        elsewhere.path().to_path_buf(),
        super::bundled_extensions(),
        Arc::new(Window::default()),
    )
    .unwrap();
    let link = invite["link"].as_str().unwrap();
    let asked = ana.join_project(link, None, "Ana").await.unwrap();
    until("Ana waits", || !chamber.members().waiting(None).is_empty()).await;
    let device = chamber.members().waiting(None)[0].device.clone();
    desktop
        .call_as_owner(Command::Admit { device })
        .await
        .unwrap();
    let admitted = ana.await_admission(&asked.runner).await.unwrap();
    let member = admitted.you.unwrap().id;
    // Once the thread reaches her, the host knows it too.
    until("the thread reaches Ana", || {
        ana.snapshot().events.iter().any(|e| e.agent_id == thread)
    })
    .await;

    // In the thread, scrolled to the row from 1234.
    let place = |item_at| PresencePlace {
        kind: PresenceKind::Thread,
        project: Some(project.id.clone()),
        thread: Some(thread.clone()),
        path: None,
        selection: Vec::new(),
        item_at,
    };
    ana.report_presence(&Report {
        view: Some(place(None)),
        focus: Some(PresencePlace {
            project: None,
            ..place(Some(1234))
        }),
        typing: None,
    });
    let seen = window
        .presence("Ana's view", |e| e.member == member && e.view.is_some())
        .await;
    let view = seen.view.unwrap();
    assert_eq!(view.thread.as_deref(), Some(thread.as_str()));
    assert_eq!(view.project.as_deref(), Some(project.id.as_str()));
    // Where she is in its transcript, placed in the project too.
    let focus = seen.focus.unwrap();
    assert_eq!(focus.item_at, Some(1234));
    assert_eq!(focus.project.as_deref(), Some(project.id.as_str()));

    // Away from her window she's idle, and each heartbeat keeps her here.
    ana.report_presence(&Report::default());
    let idle = window
        .presence("Ana idle", |e| e.member == member && e.view.is_none())
        .await;
    tokio::time::sleep(Duration::from_millis(20)).await;
    ana.report_presence(&Report::default());
    window
        .presence("Ana's heartbeat", |e| {
            e.member == member && e.view.is_none() && e.at > idle.at
        })
        .await;
    desktop.shutdown().await;
    ana.shutdown();
    hub.shutdown();
}
