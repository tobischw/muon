//! What stays one person's in a shared project (docs/multiplayer/protocol.md
//! §4.2, §4.4, §5.1): the terminals they open and their pins. A member's
//! Muon, joined over a localhost session, never hears of the owner's
//! terminal or pins. On a sandboxed host whose policy allows it, admins open
//! terminals of their own, which nobody else in the project hears of
//! either; elsewhere only the owner opens terminals.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::{Value, json};

use super::chamber::{Client, Echoes, Setup, init_repo, ip, text_of};
use super::{bundled_extensions, use_model};
use crate::chamber::wire::HostAbout;
use crate::engine::{Engine, EventSink, NewThread};
use crate::protocol::{
    AgentEvent, AgentOptions, Effort, EngineEvent, Envelope, PermissionMode, ProcessInfo,
    ProjectPolicy, Role, TurnMode,
};
use crate::runners::{Command, DesktopHost, Hub};

/// Everything a desktop's window hears.
#[derive(Default)]
struct Window {
    events: Mutex<Vec<Envelope>>,
    news: Mutex<Vec<EngineEvent>>,
}

impl EventSink for Window {
    fn emit(&self, envelope: &Envelope) {
        self.events.lock().unwrap().push(envelope.clone());
    }

    fn engine_event(&self, event: &EngineEvent) {
        self.news.lock().unwrap().push(event.clone());
    }
}

impl Window {
    fn heard(&self, found: impl Fn(&AgentEvent) -> bool) -> bool {
        self.events.lock().unwrap().iter().any(|e| found(&e.event))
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

/// Wait until process `id` on the host has printed `text`.
async fn printed(engine: &Engine, id: &str, text: &str) {
    for _ in 0..200 {
        let log = engine.process_output(id).unwrap();
        if format!("{}{}", log.head, log.tail).contains(text) {
            return;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    panic!("{id} never printed {text:?}");
}

fn options() -> AgentOptions {
    AgentOptions {
        model: "test".into(),
        effort: Effort::Low,
        mode: PermissionMode::AutoEdit,
    }
}

fn is_retitled(message: &Value, thread: &str) -> bool {
    message["t"] == "event"
        && message["envelope"]["agentId"] == thread
        && message["envelope"]["event"]["type"] == "retitled"
}

/// The processes `client` is told of in `thread`.
async fn listed(client: &mut Client, thread: &str) -> Vec<ProcessInfo> {
    let list = json!({ "method": "listProcesses", "threadId": thread });
    serde_json::from_value(client.call(list).await.unwrap()).unwrap()
}

#[tokio::test]
async fn a_members_muon_never_hears_of_the_owners_terminal_or_pins() {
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
    let thread = engine
        .create_thread(NewThread::new(&project.id, "hello", options()))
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
    // The agent's own command reaches her, as processes do.
    until("the agent's command", || {
        window.heard(|e| matches!(e, AgentEvent::ProcessUpdated { process } if !process.terminal))
    })
    .await;

    // The owner opens a terminal in the thread, runs something there,
    // shares it with the agent, and pins the thread.
    let terminal = engine.open_terminal(&thread).unwrap();
    engine
        .write_process_input(&terminal.id, "echo owners-own-output\n")
        .await
        .unwrap();
    printed(engine, &terminal.id, "\nowners-own-output").await;
    engine.share_terminal(&terminal.id, true).unwrap();
    engine.pin_thread(&thread, true).await.unwrap();
    // Then something everyone hears, after all that on the stream.
    engine.rename_thread(&thread, "Checked").await.unwrap();
    until("the rename", || {
        window.heard(|e| matches!(e, AgentEvent::Retitled { title, .. } if title == "Checked"))
    })
    .await;

    // Her Muon heard nothing of the terminal or the pin.
    assert!(!window.heard(|e| matches!(
        e,
        AgentEvent::ProcessUpdated { process } if process.terminal
    )));
    assert!(!window.heard(|e| matches!(
        e,
        AgentEvent::TerminalShared { .. } | AgentEvent::Pinned { .. }
    )));
    let news = window.news.lock().unwrap().clone();
    assert!(!news.iter().any(|n| matches!(
        n,
        EngineEvent::ProcessOutput { process_id, .. } if *process_id == terminal.id
    )));

    // Asking the host finds nothing either.
    let processes = |thread_id| Command::ListProcesses { thread_id };
    for list in [processes(Some(thread.clone())), processes(None)] {
        let listed: Vec<ProcessInfo> =
            serde_json::from_value(ana.call(list).await.unwrap()).unwrap();
        assert!(!listed.is_empty() && listed.iter().all(|p| !p.terminal));
    }
    let output = Command::ProcessOutput {
        process_id: terminal.id.clone(),
    };
    let refused = ana.call(output).await.unwrap_err().to_string();
    assert!(!refused.contains("owners-own-output"), "{refused}");

    // Terminals are the owner's to open here, and pins each person's own.
    let open = Command::OpenTerminal {
        thread_id: thread.clone(),
    };
    assert!(ana.call(open).await.is_err());
    let pin = Command::Pin {
        agent_id: thread.clone(),
        pinned: true,
    };
    assert!(ana.call(pin).await.is_err());
    let terminals = engine.list_processes(Some(&thread));
    assert_eq!(terminals.iter().filter(|p| p.terminal).count(), 1);

    desktop.shutdown().await;
    hub.shutdown();
    ana.shutdown();
}

#[tokio::test]
async fn terminals_are_their_openers_and_admins_open_them_only_on_a_sandboxed_host() {
    let setup = Setup::new(Arc::new(Echoes)).await;
    let shop = &setup.shop;
    let engine = setup.host.engine();
    // Shop's policy lets admins use terminals, and the host is sandboxed.
    let policy = ProjectPolicy {
        turns: TurnMode::Host,
        shell: Role::Admin,
        ..ProjectPolicy::default()
    };
    setup.chamber.share(&shop.id, policy).unwrap();
    setup.chamber.set_about(HostAbout {
        profile: None,
        sandboxed: true,
    });
    let mut kim = setup.join(shop, Role::Admin, "Kim", ip(1)).await;
    let mut ana = setup.join(shop, Role::Admin, "Ana", ip(2)).await;
    let mut vic = setup.join(shop, Role::Viewer, "Vic", ip(3)).await;
    let thread = setup.start(shop, "hello", PermissionMode::AutoEdit).await;
    setup.wait_idle(&thread).await;
    for client in [&mut kim, &mut ana, &mut vic] {
        client.subscribe(0).await;
    }

    // The owner opens a terminal, and so does Kim, an admin.
    let owners = engine.open_terminal(&thread).unwrap();
    let opened = kim
        .call(json!({ "method": "openTerminal", "threadId": thread }))
        .await
        .unwrap();
    let kims: ProcessInfo = serde_json::from_value(opened).unwrap();
    assert!(kims.terminal);
    assert_eq!(kims.opened_by, Some(kim.member()));
    let typed = json!({ "method": "writeProcessInput", "processId": kims.id, "text": "echo kims-own-output\n" });
    kim.call(typed).await.unwrap();
    engine
        .write_process_input(&owners.id, "echo owners-own-output\n")
        .await
        .unwrap();
    printed(engine, &kims.id, "\nkims-own-output").await;
    printed(engine, &owners.id, "\nowners-own-output").await;
    engine.pin_thread(&thread, true).await.unwrap();
    // Something everyone hears marks where those frames would have been.
    engine.rename_thread(&thread, "Checked").await.unwrap();

    // Kim hears her own terminal and nothing of the owner's.
    kim.wait_for("the rename", |m| is_retitled(m, &thread))
        .await;
    let kim_heard = text_of(&kim.drain());
    assert!(kim_heard.contains("kims-own-output"), "{kim_heard}");
    assert!(!kim_heard.contains(&owners.id), "{kim_heard}");
    // Ana, an admin too, and Vic hear of neither; nobody hears the pin.
    for client in [&mut ana, &mut vic] {
        client
            .wait_for("the rename", |m| is_retitled(m, &thread))
            .await;
        let heard = text_of(&client.drain());
        for kept in [&kims.id, &owners.id, "own-output", r#""type":"pinned""#] {
            assert!(!heard.contains(kept), "{kept} reached them: {heard}");
        }
    }
    assert!(!kim_heard.contains(r#""type":"pinned""#));

    // Asking finds only your own.
    let mine: Vec<String> = listed(&mut kim, &thread)
        .await
        .into_iter()
        .filter(|p| p.terminal)
        .map(|p| p.id)
        .collect();
    assert_eq!(mine, std::slice::from_ref(&kims.id));
    assert!(listed(&mut ana, &thread).await.iter().all(|p| !p.terminal));
    for id in [&kims.id, &owners.id] {
        let asks = [
            json!({ "method": "processOutput", "processId": id }),
            json!({ "method": "stopProcess", "processId": id }),
            json!({ "method": "writeProcessInput", "processId": id, "text": "ls\n" }),
            json!({ "method": "shareTerminal", "processId": id, "shared": true }),
        ];
        for ask in asks {
            assert_eq!(ana.refused(ask.clone()).await, "not_found", "{ask}");
        }
    }
    let open = json!({ "method": "openTerminal", "threadId": thread });
    assert_eq!(vic.refused(open.clone()).await, "forbidden");

    // On a host that isn't sandboxed, terminals are the owner's alone.
    setup.chamber.set_about(HostAbout::default());
    assert_eq!(kim.refused(open).await, "forbidden");
}
