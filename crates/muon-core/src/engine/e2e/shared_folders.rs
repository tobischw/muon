//! A shared project's sidebar folders (docs/multiplayer/protocol.md §4.2,
//! §12.5): the host's reach its members as project items and stay current;
//! collaborators change them through the host, for everyone; viewers and
//! people in other projects can't. Threads the host groups, on its own
//! model, land in the same folders on everyone's screen.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::{Value, json};

use super::chamber::{Client, Echoes, Setup, init_repo, ip};
use super::{GroupingModel, bundled_extensions, use_model, use_model_with_titles};
use crate::engine::{EventSink, NewThread};
use crate::protocol::{
    AgentEvent, AgentOptions, Effort, EngineEvent, Envelope, PermissionMode, Project,
    ProjectPolicy, Role, ThreadFolder,
};
use crate::runners::{Command, DesktopHost, Hub};

/// The folders in `message`, when it's a `foldersChanged` item about `project`.
fn folders_of(message: &Value, project: &Project) -> Option<Vec<ThreadFolder>> {
    let event = &message["event"];
    let about = message["t"] == "project"
        && message["projectId"] == project.id.as_str()
        && event["type"] == "foldersChanged";
    about
        .then(|| serde_json::from_value(event["folders"].clone()).ok())
        .flatten()
}

fn names(folders: &[ThreadFolder]) -> Vec<&str> {
    folders.iter().map(|f| f.name.as_str()).collect()
}

/// Wait until `client` hears `project`'s folders be what `found` wants.
async fn hears_folders(
    client: &mut Client,
    project: &Project,
    what: &str,
    found: impl Fn(&[ThreadFolder]) -> bool,
) -> Vec<ThreadFolder> {
    let item = client
        .wait_for(what, |m| folders_of(m, project).is_some_and(|f| found(&f)))
        .await;
    folders_of(&item, project).unwrap()
}

/// Whether `message` is `thread` moving into `folder`.
fn moved_into(message: &Value, thread: &str, folder: &str) -> bool {
    let envelope = &message["envelope"];
    message["t"] == "event"
        && envelope["agentId"] == thread
        && envelope["event"]["type"] == "movedToFolder"
        && envelope["event"]["folderId"] == folder
}

fn create(project: &Project, name: &str) -> Value {
    json!({ "method": "createFolder", "project": project.id, "name": name })
}

#[tokio::test]
async fn collaborators_change_a_shared_projects_folders_for_everyone_and_viewers_cannot() {
    let setup = Setup::new(Arc::new(Echoes)).await;
    let shop = &setup.shop;
    let engine = setup.host.engine();
    let mut ana = setup.join(shop, Role::Collaborator, "Ana", ip(1)).await;
    let mut vic = setup.join(shop, Role::Viewer, "Vic", ip(2)).await;
    let mut kim = setup.join(&setup.blog, Role::Admin, "Kim", ip(3)).await;
    vic.subscribe(0).await;
    let thread = setup.start(shop, "hello", PermissionMode::AutoEdit).await;

    // The owner makes a folder on the host: Vic hears the project's folders.
    let ui = engine.create_folder(&shop.id, "UI", None).unwrap();
    hears_folders(&mut vic, shop, "the owner's folder", |f| names(f) == ["UI"]).await;

    // Ana makes one through the host and files the owner's thread in it.
    // The host keeps both, and Vic sees both.
    let made = ana.call(create(shop, "Tests")).await.unwrap();
    let tests = made["id"].as_str().unwrap().to_owned();
    hears_folders(&mut vic, shop, "Ana's folder", |f| {
        names(f) == ["UI", "Tests"]
    })
    .await;
    let file = json!({ "method": "moveToFolder", "agentId": thread, "folderId": tests });
    ana.call(file).await.unwrap();
    vic.wait_for("the thread filed", |m| moved_into(m, &thread, &tests))
        .await;
    assert_eq!(names(&engine.folders(&shop.id).unwrap()), ["UI", "Tests"]);

    // She renames one and nests the other in it.
    let rename = json!({ "method": "renameFolder", "project": shop.id, "folderId": ui.id, "name": "Interface" });
    ana.call(rename).await.unwrap();
    let nest = json!({ "method": "moveFolder", "project": shop.id, "folderId": tests, "parentId": ui.id, "index": 0 });
    ana.call(nest).await.unwrap();
    hears_folders(&mut vic, shop, "Tests inside Interface", |f| {
        names(f) == ["Interface", "Tests"] && f[1].parent_id.as_deref() == Some(ui.id.as_str())
    })
    .await;

    // Vic may only look; Kim, in another project, sees nothing to touch.
    let changes = [
        create(shop, "Vic's"),
        json!({ "method": "renameFolder", "project": shop.id, "folderId": ui.id, "name": "x" }),
        json!({ "method": "moveFolder", "project": shop.id, "folderId": tests, "index": 0 }),
        json!({ "method": "deleteFolder", "project": shop.id, "folderId": ui.id }),
        json!({ "method": "moveToFolder", "agentId": thread, "folderId": Value::Null }),
    ];
    for change in &changes {
        assert_eq!(vic.refused(change.clone()).await, "forbidden", "{change}");
        assert_eq!(kim.refused(change.clone()).await, "not_found", "{change}");
    }
    // Pins are still each person's own.
    let pin = json!({ "method": "pin", "agentId": thread, "pinned": true });
    assert_eq!(ana.refused(pin).await, "unsupported");

    // Deleting "Interface" puts "Tests" back at the top, for everyone.
    let delete = json!({ "method": "deleteFolder", "project": shop.id, "folderId": ui.id });
    ana.call(delete).await.unwrap();
    hears_folders(&mut vic, shop, "Interface gone", |f| {
        names(f) == ["Tests"] && f[0].parent_id.is_none()
    })
    .await;
    let kept = engine.folders(&shop.id).unwrap();
    assert_eq!(names(&kept), ["Tests"]);

    // Kim's stream never carries shop's folders.
    let (items, _) = kim.subscribe(0).await;
    assert!(!items.iter().any(|m| folders_of(m, shop).is_some()));
}

#[tokio::test]
async fn threads_grouped_on_the_host_land_in_its_folders_for_members() {
    let setup = Setup::new(Arc::new(Echoes)).await;
    // The host files new threads from their first message, on its own model.
    let model = Arc::new(GroupingModel::new("{}", "Checkout"));
    use_model_with_titles(setup.host.engine(), model.clone());
    let shop = &setup.shop;
    let mut ana = setup.join(shop, Role::Collaborator, "Ana", ip(1)).await;
    let mut vic = setup.join(shop, Role::Viewer, "Vic", ip(2)).await;
    vic.subscribe(0).await;

    let started = ana
        .call(json!({
            "method": "createThread", "projectId": shop.id, "prompt": "Fix the checkout total",
            "options": { "model": "test", "effort": "low", "mode": "autoEdit" },
        }))
        .await
        .unwrap();
    let thread = started.as_str().unwrap().to_owned();
    let folders = hears_folders(&mut vic, shop, "the Checkout folder", |f| {
        names(f) == ["Checkout"]
    })
    .await;
    vic.wait_for("Ana's thread filed", |m| {
        moved_into(m, &thread, &folders[0].id)
    })
    .await;
    assert_eq!(model.group_requests().len(), 1);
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

fn joined_names(hub: &Hub, project: &Project) -> Option<Vec<String>> {
    let folders = hub.joined_folders(&project.id)?;
    Some(folders.into_iter().map(|f| f.name).collect())
}

/// A desktop shares a project that has folders already; another desktop
/// joins over a localhost session. Its Muon shows the host's folders, with
/// the thread in its folder, changes them through the host, and still
/// shows them after a restart while the host is away.
#[tokio::test]
async fn a_members_muon_shows_the_hosts_folders_and_changes_them_through_it() {
    let home = tempfile::tempdir().unwrap();
    let settings = r#"{ "context.projectContext": false, "threads.autoGroup": false,
                        "multiplayer.enabled": true, "multiplayer.listen": "127.0.0.1:0",
                        "multiplayer.lan": false }"#;
    std::fs::write(home.path().join("settings.json"), settings).unwrap();
    let hub = Hub::open(
        home.path().to_path_buf(),
        bundled_extensions(),
        Arc::new(Window::default()),
    )
    .unwrap();
    use_model(hub.local(), Arc::new(Echoes));
    let repo = tempfile::tempdir().unwrap();
    init_repo(repo.path()).await;
    let engine = hub.local();
    let project = engine
        .add_project(repo.path().to_str().unwrap())
        .await
        .unwrap();
    let options = AgentOptions {
        model: "test".into(),
        effort: Effort::Low,
        mode: PermissionMode::AutoEdit,
    };
    let thread = engine
        .create_thread(NewThread::new(&project.id, "hello", options))
        .await
        .unwrap();
    let ui = engine.create_folder(&project.id, "UI", None).unwrap();
    engine
        .move_thread_to_folder(&thread, Some(&ui.id))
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

    let elsewhere = tempfile::tempdir().unwrap();
    std::fs::write(elsewhere.path().join("settings.json"), "{}").unwrap();
    let window = Arc::new(Window::default());
    let ana = Hub::open(
        elsewhere.path().to_path_buf(),
        bundled_extensions(),
        window.clone(),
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
    ana.await_admission(&asked.runner).await.unwrap();

    // The folder made before sharing reaches her, and the thread is in it.
    until("the host's folders", || {
        joined_names(&ana, &project) == Some(vec!["UI".into()])
    })
    .await;
    until("the thread in its folder", || {
        ana.snapshot().events.iter().any(|e| {
            e.agent_id == thread
                && matches!(&e.event, AgentEvent::MovedToFolder { folder_id: Some(id) } if *id == ui.id)
        })
    })
    .await;
    // Her window hears them as it hears its own projects' folders.
    let heard = window.0.lock().unwrap().iter().any(|e| {
        matches!(e, EngineEvent::FoldersChanged { project_id, .. } if *project_id == project.id)
    });
    assert!(heard);

    // Her new folder goes through the host, and comes back to her from it.
    let made = ana
        .call(Command::CreateFolder {
            project: project.id.clone(),
            name: "Docs".into(),
            parent_id: None,
        })
        .await
        .unwrap();
    assert_eq!(made["name"], "Docs");
    assert_eq!(names(&engine.folders(&project.id).unwrap()), ["UI", "Docs"]);
    until("Ana's folder, from the host", || {
        joined_names(&ana, &project) == Some(vec!["UI".into(), "Docs".into()])
    })
    .await;
    // This Mac's own projects aren't joined ones.
    assert!(hub.joined_folders(&project.id).is_none());

    // With the host gone, her Muon starts with the folders it last heard.
    desktop.shutdown().await;
    hub.shutdown();
    ana.shutdown();
    let again = Hub::open(
        elsewhere.path().to_path_buf(),
        bundled_extensions(),
        Arc::new(Window::default()),
    )
    .unwrap();
    assert_eq!(
        joined_names(&again, &project),
        Some(vec!["UI".into(), "Docs".into()])
    );
    again.shutdown();
}
