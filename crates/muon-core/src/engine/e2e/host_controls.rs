//! A shared project's host acting quickly on the people in it (docs/
//! multiplayer/ux.md §10–11): disconnecting someone, who stays a member;
//! removing them, who can't come back; and stopping sharing, which closes
//! everyone out, revokes open invites and keeps members for sharing again.
//! Each is checked on the host's side and on the other person's Muon.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::{Value, json};

use super::chamber::{Client, Echoes, Setup, ip};
use super::{bundled_extensions, git, use_model};
use crate::chamber::client::{Target, connect};
use crate::chamber::keys::KeyPair;
use crate::chamber::noise::Expect;
use crate::chamber::session::{NoiseSession, SessionClosed, close};
use crate::chamber::{Incoming, Session};
use crate::engine::EventSink;
use crate::protocol::{
    EngineEvent, Envelope, HostNoticeKind, Project, ProjectPolicy, Role, RunnerState, TurnMode,
};
use crate::runners::{Command, DesktopHost, Hub};

const PATIENCE: Duration = Duration::from_secs(20);

fn disconnect(project: &Project, member: &str) -> Command {
    Command::DisconnectMember {
        project: project.id.clone(),
        member: member.into(),
    }
}

fn remove(project: &Project, member: &str) -> Command {
    Command::RemoveMember {
        project: project.id.clone(),
        member: member.into(),
    }
}

/// The audit log's actions for `project`, newest first.
async fn audited(setup: &Setup, project: &Project) -> Vec<String> {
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
        .map(|e| e["action"].as_str().unwrap_or_default().to_owned())
        .collect()
}

fn is_notice(message: &Value) -> bool {
    message["t"] == "notice"
}

#[tokio::test]
async fn a_disconnected_member_is_closed_out_and_can_come_back() {
    let setup = Setup::new(Arc::new(Echoes)).await;
    let mut ana = setup
        .join(&setup.shop, Role::Collaborator, "Ana", ip(1))
        .await;
    let member = ana.member();

    setup
        .chamber
        .call_as_owner(disconnect(&setup.shop, &member))
        .await
        .unwrap();
    let notice = ana.wait_for("a notice", is_notice).await;
    assert_eq!(notice["code"], "disconnected");
    assert_eq!(notice["byName"], setup.chamber.owner().label.as_str());
    assert_eq!(ana.closed().await, close::DISCONNECTED);

    // Still a member: the same device is welcomed back, in the project.
    let back = Client::connect(&setup.chamber, ana.key.clone(), ip(1)).await;
    assert_eq!(back.welcome["you"]["status"], "member");
    assert_eq!(back.member(), member);
    assert!(
        setup
            .chamber
            .members()
            .list(&setup.shop.id)
            .iter()
            .any(|l| l.info.id == member)
    );
    assert!(
        audited(&setup, &setup.shop)
            .await
            .contains(&"memberDisconnected".to_owned())
    );
}

#[tokio::test]
async fn a_removed_member_hears_it_is_closed_out_and_is_refused_after() {
    let setup = Setup::new(Arc::new(Echoes)).await;
    let mut ana = setup
        .join(&setup.shop, Role::Collaborator, "Ana", ip(1))
        .await;
    let member = ana.member();
    ana.subscribe(0).await;

    setup
        .chamber
        .call_as_owner(remove(&setup.shop, &member))
        .await
        .unwrap();
    // Their own removal comes first, as an item, so their Muon drops the
    // project; then the notice naming it and who; then the close.
    let first = ana
        .wait_for("their removal", |m| {
            is_notice(m) || (m["t"] == "project" && m["event"]["type"] == "memberRemoved")
        })
        .await;
    assert_eq!(first["event"]["member"], member.as_str(), "{first}");
    let notice = ana.wait_for("a notice", is_notice).await;
    assert_eq!(notice["code"], "removed");
    assert_eq!(notice["project"], setup.shop.id.as_str());
    assert_eq!(notice["projectName"], setup.shop.name.as_str());
    assert_eq!(notice["byName"], setup.chamber.owner().label.as_str());
    assert_eq!(ana.closed().await, close::REVOKED);

    // Reconnecting is refused.
    let mut again = Client::open(&setup.chamber, ana.key.clone(), ip(1));
    assert_eq!(again.closed().await, close::REVOKED);
}

#[tokio::test]
async fn removed_from_one_project_a_member_stays_connected_for_the_other() {
    let setup = Setup::new(Arc::new(Echoes)).await;
    let mut ana = setup
        .join(&setup.shop, Role::Collaborator, "Ana", ip(1))
        .await;
    let member = ana.member();
    // In blog too, with an invite to it from the same device.
    let link = setup.invite(&setup.blog, Role::Viewer, "Ana in blog").await;
    let redeem = json!({ "t": "redeem", "invite": link, "name": "Ana" });
    ana.request(redeem).await.unwrap();
    setup
        .chamber
        .call_as_owner(Command::Admit {
            device: ana.device(),
        })
        .await
        .unwrap();
    ana.subscribe(0).await;

    setup
        .chamber
        .call_as_owner(remove(&setup.shop, &member))
        .await
        .unwrap();
    let item = ana
        .wait_for("their removal", |m| m["event"]["type"] == "memberRemoved")
        .await;
    assert_eq!(item["projectId"], setup.shop.id.as_str());
    let notice = ana.wait_for("a notice", is_notice).await;
    assert_eq!(notice["code"], "removed");
    assert_eq!(notice["projectName"], setup.shop.name.as_str());
    // The session stays, and blog is still theirs to see.
    let members = json!({ "method": "listMembers", "project": setup.blog.id });
    assert!(ana.call(members).await.is_ok());
    let shop = json!({ "method": "listMembers", "project": setup.shop.id });
    assert_eq!(ana.refused(shop).await, "not_found");
}

#[tokio::test]
async fn admins_act_only_on_people_below_them_and_only_the_owner_stops_sharing() {
    let setup = Setup::new(Arc::new(Echoes)).await;
    let mut sam = setup.join(&setup.shop, Role::Admin, "Sam", ip(1)).await;
    let ana = setup.join(&setup.shop, Role::Admin, "Ana", ip(2)).await;
    let mut bo = setup
        .join(&setup.shop, Role::Collaborator, "Bo", ip(3))
        .await;
    let owner = setup.chamber.owner().id;
    let as_json = |command: Command| serde_json::to_value(command).unwrap();

    // Nobody touches the owner; admins don't touch admins or themselves.
    for target in [&owner, &ana.member(), &sam.member()] {
        let refused = sam.refused(as_json(disconnect(&setup.shop, target))).await;
        assert_eq!(refused, "forbidden", "disconnecting {target}");
    }
    assert_eq!(
        sam.refused(as_json(remove(&setup.shop, &owner))).await,
        "forbidden"
    );
    // A collaborator can't disconnect anyone.
    let refused = bo.refused(as_json(disconnect(&setup.shop, &sam.member())));
    assert_eq!(refused.await, "forbidden");
    // Stopping a share isn't something anyone can ask the host for: it's
    // the owner's, on the computer that shares.
    let unshare = json!({ "method": "unshareProject", "project": setup.shop.id });
    assert_eq!(sam.refused(unshare).await, "invalid");
    assert!(setup.chamber.shared().is_shared(&setup.shop.id));

    // An admin disconnects a collaborator, and is named for it.
    sam.call(as_json(disconnect(&setup.shop, &bo.member())))
        .await
        .unwrap();
    let notice = bo.wait_for("a notice", is_notice).await;
    assert_eq!(notice["byName"], "Sam");
    assert_eq!(bo.closed().await, close::DISCONNECTED);
}

#[tokio::test]
async fn stopping_a_share_revokes_its_invites_and_sharing_again_brings_members_back() {
    let setup = Setup::new(Arc::new(Echoes)).await;
    let mut ana = setup
        .join(&setup.shop, Role::Collaborator, "Ana", ip(1))
        .await;
    let member = ana.member();
    let open_invite = setup.invite(&setup.shop, Role::Viewer, "Sam").await;
    ana.subscribe(0).await;

    setup.chamber.unshare(&setup.shop.id).unwrap();
    // They hear the project isn't shared, who stopped it, then the close
    // for a host that stopped sharing: their Muon keeps trying.
    let item = ana
        .wait_for("the unsharing", |m| m["event"]["type"] == "unshared")
        .await;
    assert_eq!(item["projectId"], setup.shop.id.as_str());
    let notice = ana.wait_for("a notice", is_notice).await;
    assert_eq!(notice["code"], "unshared");
    assert_eq!(notice["projectName"], setup.shop.name.as_str());
    assert_eq!(notice["byName"], setup.chamber.owner().label.as_str());
    assert_eq!(ana.closed().await, close::SHUTTING_DOWN);
    // Until it's shared again they're turned away, the same way.
    let mut again = Client::open(&setup.chamber, ana.key.clone(), ip(1));
    assert_eq!(again.closed().await, close::SHUTTING_DOWN);
    // The open invite is revoked; the member is kept.
    let key = Arc::new(KeyPair::generate().unwrap());
    let mut sam = Client::connect(&setup.chamber, key, ip(2)).await;
    let redeem = json!({ "t": "redeem", "invite": open_invite, "name": "Sam" });
    let refused = sam.request(redeem).await.unwrap_err();
    assert_eq!(refused["code"], "invite_revoked");
    let kept = setup.chamber.members().list(&setup.shop.id);
    assert!(kept.iter().any(|l| l.info.id == member));
    assert!(
        audited(&setup, &setup.shop)
            .await
            .contains(&"unshared".to_owned())
    );

    // Shared again: they're welcomed back, and everyone's list of the
    // project names them again.
    setup
        .chamber
        .share(&setup.shop.id, ProjectPolicy::default())
        .unwrap();
    let mut back = Client::connect(&setup.chamber, ana.key.clone(), ip(1)).await;
    assert_eq!(back.welcome["you"]["status"], "member");
    let (items, _) = back.subscribe(0).await;
    let shared_again = items
        .iter()
        .rposition(|m| m["event"]["type"] == "shared")
        .unwrap();
    let rejoined = items.iter().skip(shared_again).any(|m| {
        m["event"]["type"] == "memberJoined" && m["event"]["member"]["id"] == member.as_str()
    });
    assert!(rejoined, "{items:#?}");
}

// ---- A desktop that shares, over real localhost sessions ----------------------

/// A session's next message, skipping blobs; the error once it closes.
async fn next(session: &mut NoiseSession) -> anyhow::Result<Value> {
    loop {
        let incoming = tokio::time::timeout(PATIENCE, Session::recv(session))
            .await
            .expect("the host answered or closed")?;
        if let Incoming::Message(message) = incoming {
            return Ok(message);
        }
    }
}

/// Read until the host closes the session: what it said, and the code.
async fn until_closed(session: &mut NoiseSession) -> (Vec<Value>, u16) {
    let mut said = Vec::new();
    loop {
        match next(session).await {
            Ok(message) => said.push(message),
            Err(e) => {
                let closed = e.downcast_ref::<SessionClosed>().expect("a close");
                return (said, closed.code);
            }
        }
    }
}

async fn request(session: &mut NoiseSession, mut message: Value, id: u64) -> Value {
    message["id"] = json!(id);
    Session::send(session, &message).await.unwrap();
    loop {
        let answer = next(session).await.unwrap();
        if answer["id"] == id {
            return answer;
        }
    }
}

async fn added_project(hub: &Hub, name: &str) -> (tempfile::TempDir, Project) {
    let repo = tempfile::Builder::new().prefix(name).tempdir().unwrap();
    git(repo.path(), &["init", "-q", "-b", "main"]).await;
    git(repo.path(), &["config", "user.email", "t@example.com"]).await;
    git(repo.path(), &["config", "user.name", "t"]).await;
    std::fs::write(repo.path().join("README.md"), "hello\n").unwrap();
    git(repo.path(), &["add", "-A"]).await;
    git(repo.path(), &["commit", "-qm", "init"]).await;
    let project = hub
        .local()
        .add_project(repo.path().to_str().unwrap())
        .await
        .unwrap();
    (repo, project)
}

#[tokio::test]
async fn stopping_a_share_on_a_desktop_closes_everyone_out_and_stops_listening_when_nothing_is_shared()
 {
    let home = tempfile::tempdir().unwrap();
    let settings = r#"{ "context.projectContext": false, "multiplayer.enabled": true,
                        "multiplayer.listen": "127.0.0.1:0", "multiplayer.lan": false }"#;
    std::fs::write(home.path().join("settings.json"), settings).unwrap();
    let hub = Hub::open(
        home.path().to_path_buf(),
        bundled_extensions(),
        Arc::new(super::Recorder::default()),
    )
    .unwrap();
    use_model(hub.local(), Arc::new(Echoes));
    let (_shop_repo, shop) = added_project(&hub, "shop").await;
    let (_blog_repo, blog) = added_project(&hub, "blog").await;
    let desktop = DesktopHost::new(hub.clone());
    let policy = ProjectPolicy {
        turns: TurnMode::Host,
        ..ProjectPolicy::default()
    };
    desktop.share(&shop.id, policy.clone()).await.unwrap();
    desktop.share(&blog.id, policy).await.unwrap();
    let url = desktop.addresses().await.pop().unwrap();
    let chamber = desktop.chamber().await.unwrap();

    // Ana joins shop over a real session and follows it.
    let invite = desktop
        .call_as_owner(Command::CreateInvite {
            project: shop.id.clone(),
            role: Role::Collaborator,
            label: "Ana".into(),
            expires_in: None,
            uses: None,
            admit: None,
            member: None,
        })
        .await
        .unwrap();
    let target = Target {
        url: url.clone(),
        expect: Expect::Pinned(*chamber.key().public()),
        device: Arc::new(KeyPair::generate().unwrap()),
        software: crate::build_info::software(),
    };
    let mut session = connect(&target).await.unwrap();
    next(&mut session).await.unwrap();
    let redeem = json!({ "t": "redeem", "invite": invite["link"], "name": "Ana" });
    request(&mut session, redeem, 1).await;
    let device = target.device.public().device_id();
    desktop
        .call_as_owner(Command::Admit { device })
        .await
        .unwrap();
    loop {
        if next(&mut session).await.unwrap()["t"] == "admitted" {
            break;
        }
    }
    let subscribe = json!({ "t": "subscribe", "after": 0 });
    request(&mut session, subscribe, 2).await;

    // Stopping shop closes her out at once, with the unsharing and a notice.
    desktop.unshare(&shop.id).await.unwrap();
    let (said, code) = until_closed(&mut session).await;
    assert_eq!(code, close::SHUTTING_DOWN);
    let unshared = said
        .iter()
        .position(|m| m["t"] == "project" && m["event"]["type"] == "unshared");
    let notice = said.iter().position(is_notice).expect("a notice");
    assert!(unshared.is_some_and(|u| u < notice), "{said:#?}");
    assert_eq!(said[notice]["code"], "unshared");
    assert_eq!(said[notice]["projectName"], shop.name.as_str());

    // Blog is still shared, so this Mac still listens; she's turned away.
    assert!(desktop.chamber().await.is_some());
    let mut again = connect(&target).await.unwrap();
    let (_, code) = until_closed(&mut again).await;
    assert_eq!(code, close::SHUTTING_DOWN);

    // With nothing shared, the listener stops.
    desktop.unshare(&blog.id).await.unwrap();
    assert!(desktop.chamber().await.is_none());
    assert!(connect(&target).await.is_err(), "nothing listens");
    hub.shutdown();
}

// ---- What the other person's Muon shows -------------------------------------

/// What the joiner's window hears.
#[derive(Default)]
struct Window(Mutex<Vec<EngineEvent>>);

impl EventSink for Window {
    fn emit(&self, _: &Envelope) {}

    fn engine_event(&self, event: &EngineEvent) {
        self.0.lock().unwrap().push(event.clone());
    }
}

impl Window {
    /// The host notices heard so far: what, about which project, by whom.
    fn notices(&self) -> Vec<(HostNoticeKind, Option<String>, Option<String>)> {
        let heard = self.0.lock().unwrap();
        heard
            .iter()
            .filter_map(|e| match e {
                EngineEvent::HostNotice {
                    kind,
                    project_name,
                    by,
                    ..
                } => Some((*kind, project_name.clone(), by.clone())),
                _ => None,
            })
            .collect()
    }
}

async fn eventually(what: &str, done: impl Fn() -> bool) {
    let deadline = tokio::time::Instant::now() + PATIENCE;
    while !done() {
        assert!(tokio::time::Instant::now() < deadline, "{what}");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

#[tokio::test]
async fn the_person_hears_who_disconnected_or_removed_them_and_can_reconnect() {
    let setup = Setup::new(Arc::new(Echoes)).await;
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("ws://{}/chamber", listener.local_addr().unwrap());
    tokio::spawn(setup.host.clone().serve(listener));
    let owner = setup.chamber.owner().label;

    let home = tempfile::tempdir().unwrap();
    std::fs::write(home.path().join("settings.json"), "{}").unwrap();
    let window = Arc::new(Window::default());
    let hub = Hub::open(
        home.path().to_path_buf(),
        bundled_extensions(),
        window.clone(),
    )
    .unwrap();
    let link = setup.invite(&setup.shop, Role::Collaborator, "Ana").await;
    let joined = hub.join_project(&link, Some(&url), "Ana").await.unwrap();
    let waiting = setup.chamber.members().waiting(Some(&setup.shop.id));
    setup
        .chamber
        .call_as_owner(Command::Admit {
            device: waiting[0].device.clone(),
        })
        .await
        .unwrap();
    let runner = hub.await_admission(&joined.runner).await.unwrap().id;
    let state = |hub: &Hub| hub.runner_status(&runner).unwrap().state;
    let has_shop = |hub: &Hub| hub.projects().iter().any(|p| p.id == setup.shop.id);
    eventually("shop shows", || {
        has_shop(&hub) && state(&hub) == RunnerState::Connected
    })
    .await;
    let member = hub.runner_status(&runner).unwrap().you.unwrap().id;

    // Disconnected: one line naming who, and nothing until they reconnect.
    setup
        .chamber
        .call_as_owner(disconnect(&setup.shop, &member))
        .await
        .unwrap();
    eventually("disconnected", || state(&hub) == RunnerState::Disconnected).await;
    let notices = window.notices();
    assert_eq!(
        notices,
        [(HostNoticeKind::Disconnected, None, Some(owner.clone()))]
    );
    tokio::time::sleep(Duration::from_secs(1)).await;
    assert_eq!(
        state(&hub),
        RunnerState::Disconnected,
        "no reconnecting alone"
    );
    hub.reconnect(&runner).unwrap();
    eventually("back", || state(&hub) == RunnerState::Connected).await;
    assert!(has_shop(&hub));

    // Removed: the line names the project, the project leaves, and it stays out.
    setup
        .chamber
        .call_as_owner(remove(&setup.shop, &member))
        .await
        .unwrap();
    eventually("removed", || state(&hub) == RunnerState::AuthFailed).await;
    eventually("shop gone", || !has_shop(&hub)).await;
    let removed = (
        HostNoticeKind::Removed,
        Some(setup.shop.name.clone()),
        Some(owner),
    );
    assert_eq!(window.notices().last(), Some(&removed));
    hub.shutdown();
}
