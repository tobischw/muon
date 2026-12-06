//! A shared project's context document and memory, as its members see them
//! (docs/multiplayer/protocol.md §4.2, §4.4, §12.6): anyone in the project
//! reads them, redacted like everything else that leaves the host; admins
//! change them; members hear each change live and read the text again;
//! people in another project can't read them. The owner's private memory
//! never leaves the host, and a shared project's agents don't use it.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::{Value, json};

use super::chamber::{Client, Setup, ip};
use super::{ScriptedRun, bundled_extensions, calling, say};
use crate::engine::EventSink;
use crate::protocol::{
    AgentEvent, AgentKind, EngineEvent, Envelope, MemoryScope, PermissionDecision, PermissionMode,
    Project, Role,
};
use crate::runners::{Command, Hub};

const PATIENCE: Duration = Duration::from_secs(20);

/// One of the host's own secrets, which members must never receive.
const KEY: &str = "hostprovidersecret-5d1c8e7a2f";

/// What the host's context agent writes.
const DOC: &str = "## What this is\nA shop, built with Vite.";

/// The context agent writes [`DOC`]; everything else says "Done.".
fn context_writer() -> Arc<ScriptedRun> {
    Arc::new(ScriptedRun::new(|request, _| {
        let first = request.messages[0].to_string();
        if first.contains(crate::engine::project_context::BUILD_REQUEST) {
            say(DOC)
        } else {
            say("Done.")
        }
    }))
}

fn give_host_a_secret(setup: &Setup) {
    setup
        .host
        .engine()
        .store()
        .update_config(|config| config.api_keys.insert("anthropic".into(), KEY.into()))
        .unwrap();
}

/// Engine news of `kind` about `project`, as the host sends it to a member.
fn is_news(message: &Value, kind: &str, project: &Project) -> bool {
    message["t"] == "engine"
        && message["event"]["type"] == kind
        && message["event"]["projectId"] == project.id.as_str()
}

fn read_context(project: &Project) -> Value {
    json!({ "method": "projectContext", "project": project.id })
}

fn write_context(project: &Project, text: &str) -> Value {
    json!({ "method": "setProjectContext", "project": project.id, "text": text })
}

fn read_memory(project: &Project) -> Value {
    json!({ "method": "projectMemory", "project": project.id })
}

/// The audit log's actions and who did them, newest first.
async fn audited(setup: &Setup, project: &Project) -> Vec<(String, String)> {
    let log = setup
        .chamber
        .call_as_owner(Command::AuditLog {
            project: project.id.clone(),
            before: None,
            limit: None,
        })
        .await
        .unwrap();
    let entries = log.as_array().unwrap().iter();
    entries
        .map(|e| {
            let field = |name: &str| e[name].as_str().unwrap_or_default().to_owned();
            (field("action"), field("by"))
        })
        .collect()
}

/// Two round trips: news sent before them has reached `client` by the end.
async fn settle(client: &mut Client, project: &Project) {
    for _ in 0..2 {
        let _ = client
            .call(json!({ "method": "listMembers", "project": project.id }))
            .await;
    }
}

#[tokio::test]
async fn members_read_the_context_live_redacted_and_only_admins_write_it() {
    let setup = Setup::new(context_writer()).await;
    give_host_a_secret(&setup);
    let shop = &setup.shop;
    let mut ana = setup.join(shop, Role::Viewer, "Ana", ip(1)).await;
    let mut sam = setup.join(shop, Role::Admin, "Sam", ip(2)).await;
    let mut kim = setup.join(&setup.blog, Role::Admin, "Kim", ip(3)).await;
    ana.subscribe(0).await;
    kim.subscribe(0).await;

    // Nothing yet.
    assert_eq!(ana.call(read_context(shop)).await.unwrap(), Value::Null);

    // The owner writes it, mentioning a key: Ana hears it changed, and what
    // she reads has the key redacted, written by the owner.
    let written = format!("Deploys use {KEY}.");
    setup
        .host
        .engine()
        .set_project_context(&shop.id, &written)
        .unwrap();
    ana.wait_for("the context changed", |m| {
        is_news(m, "contextChanged", shop)
    })
    .await;
    let read = ana.call(read_context(shop)).await.unwrap();
    assert_eq!(read["text"], "Deploys use [redacted].");
    assert_eq!(read["by"], setup.chamber.owner().id.as_str());
    assert!(read["agentId"].is_null());

    // Another project's members neither hear of it nor can read it.
    settle(&mut kim, &setup.blog).await;
    let heard = super::chamber::text_of(&kim.drain());
    assert!(!heard.contains("contextChanged"), "{heard}");
    assert_eq!(kim.refused(read_context(shop)).await, "not_found");
    assert_eq!(kim.refused(write_context(shop, "x")).await, "not_found");

    // A viewer can't write it; an admin can, and everyone hears it.
    assert_eq!(ana.refused(write_context(shop, "Ana's")).await, "forbidden");
    let saved = sam.call(write_context(shop, "Sam's notes")).await.unwrap();
    assert_eq!(saved["by"], sam.member());
    ana.wait_for("Sam's edit", |m| is_news(m, "contextChanged", shop))
        .await;
    let read = ana.call(read_context(shop)).await.unwrap();
    assert_eq!(read["text"], "Sam's notes");
    assert_eq!(read["by"], sam.member());
    let kept = setup.host.engine().project_context(&shop.id).unwrap();
    assert_eq!(kept.text, "Sam's notes");
    assert_eq!(kept.by.as_deref(), Some(sam.member().as_str()));
    assert!(
        audited(&setup, shop)
            .await
            .contains(&("contextEdited".into(), sam.member()))
    );

    // The host's context agent rebuilds it: Ana's Muon sees the agent at
    // work (its "Building context…"), hears the document changed, and
    // reads what the agent wrote.
    let agent = setup
        .host
        .engine()
        .rebuild_project_context(&shop.id)
        .await
        .unwrap();
    let spawned = ana
        .wait_for("the context agent", |m| {
            m["t"] == "event" && m["envelope"]["event"]["type"] == "spawned"
        })
        .await;
    let info = &spawned["envelope"]["event"]["agent"];
    assert_eq!(info["kind"], "context");
    assert_eq!(info["id"], agent.as_str());
    assert_eq!(info["projectId"], shop.id.as_str());
    ana.wait_for("the rebuilt context", |m| {
        is_news(m, "contextChanged", shop)
    })
    .await;
    let read = ana.call(read_context(shop)).await.unwrap();
    assert_eq!(read["text"], DOC);
    assert_eq!(read["agentId"], agent.as_str());
    assert!(read.get("by").is_none(), "{read}");
}

#[tokio::test]
async fn members_see_shared_memory_never_private_and_only_admins_change_it() {
    let setup = Setup::new(context_writer()).await;
    let shop = &setup.shop;
    let engine = setup.host.engine();
    engine
        .save_memory(&shop.id, MemoryScope::Shared, "We deploy with fly", None)
        .unwrap();
    engine
        .save_memory(&shop.id, MemoryScope::Private, "Tobi likes tabs", None)
        .unwrap();
    let mut ana = setup.join(shop, Role::Viewer, "Ana", ip(1)).await;
    let mut bo = setup.join(shop, Role::Approver, "Bo", ip(2)).await;
    let mut sam = setup.join(shop, Role::Admin, "Sam", ip(3)).await;
    let mut kim = setup.join(&setup.blog, Role::Admin, "Kim", ip(4)).await;
    ana.subscribe(0).await;

    // Everyone in the project reads MEMORY.md's entries, never the owner's own.
    let read = ana.call(read_memory(shop)).await.unwrap();
    assert_eq!(
        read,
        json!({ "shared": ["We deploy with fly"], "private": [] })
    );
    assert_eq!(kim.refused(read_memory(shop)).await, "not_found");

    // Below admin, nobody changes it by hand, private memory included.
    let save = |text: &str| json!({ "method": "saveMemory", "project": shop.id, "text": text });
    let remove = |text: &str| json!({ "method": "removeMemory", "project": shop.id, "text": text });
    assert_eq!(ana.refused(save("Use pnpm")).await, "forbidden");
    assert_eq!(bo.refused(save("Use pnpm")).await, "forbidden");
    assert_eq!(bo.refused(remove("We deploy with fly")).await, "forbidden");
    assert_eq!(kim.refused(save("Use pnpm")).await, "not_found");

    // An admin adds, replaces and removes; MEMORY.md in the host's checkout
    // changes, and members hear it and read it again.
    let saved = sam.call(save("Use pnpm")).await.unwrap();
    assert_eq!(saved["shared"], json!(["We deploy with fly", "Use pnpm"]));
    assert_eq!(saved["private"], json!([]));
    ana.wait_for("memory changed", |m| is_news(m, "memoryChanged", shop))
        .await;
    let replace = json!({ "method": "saveMemory", "project": shop.id,
                          "text": "We deploy with fly.io", "replaces": "We deploy with fly" });
    sam.call(replace).await.unwrap();
    let left = sam.call(remove("Use pnpm")).await.unwrap();
    assert_eq!(left["shared"], json!(["We deploy with fly.io"]));
    let file = std::fs::read_to_string(std::path::Path::new(&shop.path).join("MEMORY.md")).unwrap();
    assert!(
        file.contains("- We deploy with fly.io") && !file.contains("pnpm"),
        "{file}"
    );
    assert_eq!(
        engine.project_memory(&shop.id).unwrap().private,
        ["Tobi likes tabs"]
    );
    assert!(
        audited(&setup, shop)
            .await
            .contains(&("memoryEdited".into(), sam.member()))
    );

    // Nothing Ana received holds the owner's private entry.
    let (history, _) = ana.subscribe(0).await;
    let everything = format!(
        "{}{}",
        Value::Array(history),
        super::chamber::text_of(&ana.drain())
    );
    assert!(!everything.contains("Tobi likes tabs"), "{everything}");
}

#[tokio::test]
async fn a_shared_projects_agents_keep_nobodys_private_memory() {
    // The thread tries to remember privately, then for the team.
    let systems = Arc::new(Mutex::new(Vec::new()));
    let seen = systems.clone();
    let model = Arc::new(ScriptedRun::new(move |request, steps| {
        seen.lock().unwrap().push(request.system.clone());
        match steps {
            0 => calling(
                "m1",
                "remember",
                json!({ "text": "Prefers dark mode", "scope": "private" }),
            ),
            1 => calling(
                "m2",
                "remember",
                json!({ "text": "We test with vitest", "scope": "shared" }),
            ),
            _ => say("Noted."),
        }
    }));
    let setup = Setup::new(model.clone()).await;
    let shop = &setup.shop;
    let engine = setup.host.engine();
    engine
        .save_memory(&shop.id, MemoryScope::Shared, "We deploy with fly", None)
        .unwrap();
    engine
        .save_memory(&shop.id, MemoryScope::Private, "Tobi likes tabs", None)
        .unwrap();
    let mut ana = setup.join(shop, Role::Viewer, "Ana", ip(1)).await;
    ana.subscribe(0).await;

    let thread = setup
        .start(shop, "Remember how we work", PermissionMode::AutoEdit)
        .await;
    // Shared memory asks first, as it always does; the owner allows it.
    let asked = ana
        .wait_for("the shared memory prompt", |m| {
            m["t"] == "event" && m["envelope"]["event"]["type"] == "permissionRequested"
        })
        .await;
    let request = asked["envelope"]["event"]["request"]["id"]
        .as_str()
        .unwrap();
    setup
        .chamber
        .call_as_owner(Command::ResolvePermission {
            request_id: request.into(),
            decision: PermissionDecision::AllowOnce,
        })
        .await
        .unwrap();
    // The "Remembered" row is a thread event: every member's Muon shows it.
    let remembered = ana
        .wait_for("the remembered row", |m| {
            m["t"] == "event"
                && m["envelope"]["agentId"] == thread.as_str()
                && m["envelope"]["event"]["type"] == "memoryChanged"
        })
        .await;
    let event = &remembered["envelope"]["event"];
    assert_eq!(event["scope"], "shared");
    assert_eq!(event["text"], "We test with vitest");
    setup.wait_idle(&thread).await;

    // Its prompt held MEMORY.md's entries and not the owner's own, and the
    // private save was refused.
    let first = systems.lock().unwrap()[0].clone();
    assert!(first.contains("We deploy with fly"), "{first}");
    assert!(!first.contains("Tobi likes tabs"), "{first}");
    let requests = model.requests().join("\n");
    assert!(
        requests.contains("keep nobody's private memory"),
        "{requests}"
    );
    let kept = engine.project_memory(&shop.id).unwrap();
    assert_eq!(kept.private, ["Tobi likes tabs"]);
    assert_eq!(kept.shared, ["We deploy with fly", "We test with vitest"]);
}

// ---- Through a member's Muon, over a localhost WebSocket ------------------------

/// A member's window: the engine news it hears.
#[derive(Default)]
struct Heard(Mutex<Vec<EngineEvent>>);

impl EventSink for Heard {
    fn emit(&self, _: &Envelope) {}
    fn engine_event(&self, event: &EngineEvent) {
        self.0.lock().unwrap().push(event.clone());
    }
}

impl Heard {
    fn count(&self, matches: impl Fn(&EngineEvent) -> bool) -> usize {
        self.0.lock().unwrap().iter().filter(|e| matches(e)).count()
    }
}

async fn eventually(what: &str, mut done: impl FnMut() -> bool) {
    let deadline = tokio::time::Instant::now() + PATIENCE;
    while !done() {
        assert!(tokio::time::Instant::now() < deadline, "{what}");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

fn context_changed(project: &Project) -> impl Fn(&EngineEvent) -> bool + '_ {
    move |e| matches!(e, EngineEvent::ContextChanged { project_id } if *project_id == project.id)
}

fn memory_changed(project: &Project) -> impl Fn(&EngineEvent) -> bool + '_ {
    move |e| matches!(e, EngineEvent::MemoryChanged { project_id } if *project_id == project.id)
}

#[tokio::test]
async fn a_members_muon_reads_the_hosts_context_and_memory_and_hears_changes() {
    let setup = Setup::new(context_writer()).await;
    give_host_a_secret(&setup);
    let shop = &setup.shop;
    let engine = setup.host.engine();
    engine
        .set_project_context(&shop.id, &format!("Uses {KEY}."))
        .unwrap();
    engine
        .save_memory(&shop.id, MemoryScope::Shared, "We deploy with fly", None)
        .unwrap();
    engine
        .save_memory(&shop.id, MemoryScope::Private, "Tobi likes tabs", None)
        .unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("ws://{}/chamber", listener.local_addr().unwrap());
    tokio::spawn(setup.host.clone().serve(listener));

    // Ana's Muon joins as a viewer.
    let home = tempfile::tempdir().unwrap();
    std::fs::write(home.path().join("settings.json"), "{}").unwrap();
    let heard = Arc::new(Heard::default());
    let hub = Hub::open(
        home.path().to_path_buf(),
        bundled_extensions(),
        heard.clone(),
    )
    .unwrap();
    let link = setup.invite(shop, Role::Viewer, "Ana").await;
    let joined = hub.join_project(&link, Some(&url), "Ana").await.unwrap();
    let device = setup.chamber.members().waiting(Some(&shop.id))[0]
        .device
        .clone();
    setup
        .chamber
        .call_as_owner(Command::Admit { device })
        .await
        .unwrap();
    hub.await_admission(&joined.runner).await.unwrap();

    // Once her Muon has the project, what its Project panel asks goes to
    // the host, which answers redacted.
    let read = Command::ProjectContext {
        project: shop.id.clone(),
    };
    eventually("the project arrives", || hub.is_for_shared_host(&read)).await;
    let context = hub.call(read.clone()).await.unwrap();
    assert_eq!(context["text"], "Uses [redacted].");
    let memory = hub
        .call(Command::ProjectMemory {
            project: shop.id.clone(),
        })
        .await
        .unwrap();
    assert_eq!(
        memory,
        json!({ "shared": ["We deploy with fly"], "private": [] })
    );
    let write = Command::SetProjectContext {
        project: shop.id.clone(),
        text: "Ana's".into(),
    };
    assert!(hub.call(write).await.is_err());

    // The owner's edits reach her window as news to read again.
    engine.set_project_context(&shop.id, "Fresh").unwrap();
    eventually("the context changed", || {
        heard.count(context_changed(shop)) > 0
    })
    .await;
    assert_eq!(hub.call(read.clone()).await.unwrap()["text"], "Fresh");
    engine
        .save_memory(&shop.id, MemoryScope::Shared, "Use pnpm", None)
        .unwrap();
    eventually("the memory changed", || {
        heard.count(memory_changed(shop)) > 0
    })
    .await;

    // A rebuild shows as the host's context agent at work, then as a new document.
    let before = heard.count(context_changed(shop));
    engine.rebuild_project_context(&shop.id).await.unwrap();
    eventually("the context agent shows", || {
        hub.snapshot().events.iter().any(|e| {
            matches!(&e.event, AgentEvent::Spawned { agent }
                if agent.kind == AgentKind::Context && agent.project_id == shop.id)
        })
    })
    .await;
    eventually("the rebuilt context", || {
        heard.count(context_changed(shop)) > before
    })
    .await;
    assert_eq!(hub.call(read).await.unwrap()["text"], DOC);
    hub.shutdown();
}
