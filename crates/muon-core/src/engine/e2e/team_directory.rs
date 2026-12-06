//! A team server's directory (docs/multiplayer/protocol.md §12.6,
//! `listJoinable` and `requestJoin`): a stranger sees nothing and can only
//! ask to be let in to the host; a member of the host sees the projects
//! listed for the team, by name and description only, and asks to join
//! one through the waiting room, with the verification code as always.

use std::sync::Arc;

use serde_json::{Value, json};

use super::chamber::{Client, Echoes, Setup, ip};
use crate::chamber::invites::Terms;
use crate::chamber::keys::KeyPair;
use crate::chamber::members::verification_code;
use crate::protocol::{PermissionMode, Project, ProjectPolicy, Role, TurnMode};
use crate::runners::Command;

/// `project` listed for the team, with `description`.
async fn list(setup: &Setup, project: &Project, description: &str) {
    let policy = ProjectPolicy {
        turns: TurnMode::Host,
        discoverable: true,
        description: Some(description.into()),
        ..ProjectPolicy::default()
    };
    setup
        .chamber
        .call_as_owner(Command::SetProjectPolicy {
            project: project.id.clone(),
            policy,
        })
        .await
        .unwrap();
}

/// The error code of a request that must fail.
async fn refused(client: &mut Client, message: Value) -> String {
    match client.request(message.clone()).await {
        Ok(value) => panic!("{message} wasn't refused: {value}"),
        Err(error) => error["code"].as_str().unwrap_or_default().to_owned(),
    }
}

/// A stranger asks to be let in to the host, and the owner admits them.
async fn let_in_to_the_host(setup: &Setup, name: &str, last: u8) -> Client {
    let key = Arc::new(KeyPair::generate().unwrap());
    let mut client = Client::connect(&setup.chamber, key, ip(last)).await;
    let waiting = client
        .request(json!({ "t": "requestJoin", "name": name }))
        .await
        .unwrap();
    assert_eq!(waiting["code"], verification_code(&client.hash));
    admit(setup, &client).await;
    let admitted = client.wait_for("admitted", |m| m["t"] == "admitted").await;
    client.welcome["you"]["member"] = admitted["member"].clone();
    client
}

async fn admit(setup: &Setup, client: &Client) {
    setup
        .chamber
        .call_as_owner(Command::Admit {
            device: client.device(),
        })
        .await
        .unwrap();
}

#[tokio::test]
async fn a_stranger_sees_nothing_and_can_only_ask_a_host_that_lists_something() {
    let setup = Setup::new(Arc::new(Echoes)).await;
    let key = Arc::new(KeyPair::generate().unwrap());
    let mut stranger = Client::connect(&setup.chamber, key, ip(1)).await;
    assert_eq!(
        stranger.refused(json!({ "method": "listJoinable" })).await,
        "not_admitted"
    );
    // Nothing is listed yet: this host isn't a team server.
    let ask = json!({ "t": "requestJoin", "name": "Ana" });
    assert_eq!(refused(&mut stranger, ask.clone()).await, "not_found");
    list(&setup, &setup.shop, "Storefront and checkout").await;
    // A project can't be asked for without being a member of the host,
    // listed or not.
    let for_shop = json!({ "t": "requestJoin", "project": setup.shop.id, "name": "Ana" });
    assert_eq!(refused(&mut stranger, for_shop).await, "not_found");
    assert_eq!(
        stranger.refused(json!({ "method": "listJoinable" })).await,
        "not_admitted"
    );
    // Asking for the host itself now waits for the owner.
    let waiting = stranger.request(ask).await.unwrap();
    assert_eq!(waiting["status"], "waiting");
    assert_eq!(waiting["code"], verification_code(&stranger.hash));
}

#[tokio::test]
async fn a_member_of_the_host_sees_listed_projects_by_name_only_and_asks_to_join() {
    let setup = Setup::new(Arc::new(Echoes)).await;
    list(&setup, &setup.shop, "Storefront and checkout").await;
    // Something happens in both projects, so there'd be something to leak.
    for project in [&setup.shop, &setup.blog] {
        let thread = setup
            .start(project, "secret-plans-q7", PermissionMode::AutoEdit)
            .await;
        setup.wait_idle(&thread).await;
    }

    let mut ana = let_in_to_the_host(&setup, "Ana", 2).await;
    let listed = ana.call(json!({ "method": "listJoinable" })).await.unwrap();
    assert_eq!(
        listed,
        json!([{ "id": setup.shop.id, "name": setup.shop.name, "description": "Storefront and checkout" }])
    );
    // In no project, nothing of either reaches them, and asking about
    // either looks like nothing.
    let (items, _) = ana.subscribe(0).await;
    let seen = serde_json::to_string(&items).unwrap();
    assert!(!seen.contains("secret-plans-q7"), "{seen}");
    assert!(
        !seen.contains(&setup.blog.id) && !seen.contains(&setup.shop.id),
        "{seen}"
    );
    let members = json!({ "method": "listMembers", "project": setup.shop.id });
    assert_eq!(ana.refused(members).await, "not_found");
    // Only listed projects can be asked for.
    let for_blog = json!({ "t": "requestJoin", "project": setup.blog.id });
    assert_eq!(refused(&mut ana, for_blog).await, "not_found");

    // Asking for shop lands in its waiting room, with the code; admitted,
    // they're in it with the least role, and it's no longer listed.
    let for_shop = json!({ "t": "requestJoin", "project": setup.shop.id });
    let waiting = ana.request(for_shop.clone()).await.unwrap();
    assert_eq!(waiting["code"], verification_code(&ana.hash));
    let room = setup.chamber.members().waiting(Some(&setup.shop.id));
    assert_eq!(room.len(), 1);
    assert_eq!(
        (room[0].label.as_str(), room[0].role),
        ("Ana", Role::Viewer)
    );
    assert_eq!(room[0].invite, None);
    admit(&setup, &ana).await;
    ana.wait_for("admitted", |m| m["t"] == "admitted").await;
    let directory = setup.chamber.members();
    assert_eq!(
        crate::chamber::Directory::role(&**directory, &ana.member(), &setup.shop.id),
        Some(Role::Viewer)
    );
    let listed = ana.call(json!({ "method": "listJoinable" })).await.unwrap();
    assert_eq!(listed, json!([]));
    assert_eq!(refused(&mut ana, for_shop).await, "already_member");
}

#[tokio::test]
async fn a_team_invite_makes_a_member_of_the_host_that_only_the_owner_lets_in() {
    let setup = Setup::new(Arc::new(Echoes)).await;
    list(&setup, &setup.shop, "Storefront").await;
    let owner = setup.chamber.owner();
    let team = Terms {
        project: None,
        role: Role::Viewer,
        label: "Acme".into(),
        expires_in: None,
        uses: Some(50),
        member: None,
    };
    let made = setup
        .chamber
        .members()
        .create_invite(setup.chamber.key(), "Build server", vec![], &owner.id, team)
        .unwrap();
    // An admin of a project can't let anyone in to the host.
    let mut admin = setup.join(&setup.shop, Role::Admin, "Bo", ip(3)).await;
    let key = Arc::new(KeyPair::generate().unwrap());
    let mut cy = Client::connect(&setup.chamber, key, ip(4)).await;
    cy.request(json!({ "t": "redeem", "invite": made.link, "name": "Cy" }))
        .await
        .unwrap();
    let admit_cy = json!({ "method": "admit", "device": cy.device() });
    assert_eq!(admin.refused(admit_cy).await, "not_found");
    admit(&setup, &cy).await;
    let admitted = cy.wait_for("admitted", |m| m["t"] == "admitted").await;
    let member = admitted["member"]["id"].as_str().unwrap().to_owned();
    assert!(setup.chamber.members().on_team(&member));
    // In no project, they stay connected and see what's listed.
    let listed = cy.call(json!({ "method": "listJoinable" })).await.unwrap();
    assert_eq!(listed.as_array().map(Vec::len), Some(1));
    // A new session of theirs is let in as a member, too.
    let again = Client::connect(&setup.chamber, cy.key.clone(), ip(4)).await;
    assert_eq!(again.welcome["you"]["status"], "member");
}

/// Wait until `chamber`'s waiting room holds `count` entries for `project`.
async fn someone_waits(setup: &Setup, project: Option<&str>, count: usize) -> String {
    let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(20);
    loop {
        let room: Vec<_> = setup
            .chamber
            .members()
            .waiting(None)
            .into_iter()
            .filter(|w| w.project.as_deref() == project)
            .collect();
        if room.len() == count {
            return room[0].device.clone();
        }
        assert!(tokio::time::Instant::now() < deadline, "nobody waited");
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }
}

#[tokio::test]
async fn a_desktop_joins_a_team_server_from_its_directory_with_the_key_pinned() {
    let setup = Setup::new(Arc::new(Echoes)).await;
    list(&setup, &setup.shop, "Storefront").await;
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("ws://{}/chamber", listener.local_addr().unwrap());
    tokio::spawn(setup.host.clone().serve(listener));
    let server = crate::protocol::TeamServer {
        name: "Acme build server".into(),
        url,
        host_key: serde_json::to_value(setup.chamber.key().public())
            .unwrap()
            .as_str()
            .unwrap()
            .to_owned(),
    };
    let home = tempfile::tempdir().unwrap();
    std::fs::write(home.path().join("settings.json"), "{}").unwrap();
    let hub = crate::runners::Hub::open(
        home.path().to_path_buf(),
        super::bundled_extensions(),
        Arc::new(super::Recorder::default()),
    )
    .unwrap();

    let outside = hub.team_directory(&server).await.unwrap();
    assert!(!outside.member && !outside.waiting && outside.projects.is_empty());

    // Let in to the host by the owner, after comparing codes.
    let asked = hub.request_join(&server, None, "Ana").await.unwrap();
    let device = someone_waits(&setup, None, 1).await;
    setup
        .chamber
        .call_as_owner(Command::Admit { device })
        .await
        .unwrap();
    hub.await_admission(&asked.runner).await.unwrap();
    let inside = hub.team_directory(&server).await.unwrap();
    assert!(inside.member);
    let names: Vec<&str> = inside.projects.iter().map(|p| p.name.as_str()).collect();
    assert_eq!(names, [setup.shop.name.as_str()]);

    // Then into shop, from the list.
    let asked = hub
        .request_join(&server, Some(&setup.shop.id), "Ana")
        .await
        .unwrap();
    let device = someone_waits(&setup, Some(&setup.shop.id), 1).await;
    setup
        .chamber
        .call_as_owner(Command::Admit { device })
        .await
        .unwrap();
    hub.await_admission(&asked.runner).await.unwrap();
    let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(20);
    while !hub.projects().iter().any(|p| p.id == setup.shop.id) {
        assert!(tokio::time::Instant::now() < deadline, "shop never showed");
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }

    // A server that presents another key is refused before anything is said.
    let impostor = crate::protocol::TeamServer {
        host_key: serde_json::to_value(KeyPair::generate().unwrap().public())
            .unwrap()
            .as_str()
            .unwrap()
            .to_owned(),
        ..server
    };
    assert!(hub.team_directory(&impostor).await.is_err());
    hub.shutdown();
}
