//! Company sign-in on a team server (docs/multiplayer/sso.md), against a
//! fake identity provider: a device brings back a code, the host redeems
//! it and enrolls the device, the projects a rule covers open at once, and
//! when the provider stops vouching the next check removes the person.

use std::sync::Arc;

use serde_json::{Value, json};

use super::chamber::{Client, Echoes, Setup, ip};
use crate::chamber::host::Checked;
use crate::chamber::keys::KeyPair;
use crate::chamber::sso::fake_issuer::{FakeIssuer, Person};
use crate::chamber::sso::nonce;
use crate::protocol::{Project, ProjectPolicy, TurnMode};
use crate::runners::Command;

const CLIENT: &str = "muon-desktop";

/// A host whose sign-in trusts `issuer`: people from acme.com in eng or
/// design; eng opens shop as a collaborator. Blog is listed for the team.
async fn signing_in(setup: &Setup, issuer: &FakeIssuer) {
    let settings = json!({
        "context.projectContext": false,
        "multiplayer.sso": {
            "issuer": issuer.issuer,
            "clientId": CLIENT,
            "domains": ["acme.com"],
            "groups": ["eng", "design"],
            "rules": [{ "group": "eng", "projects": [setup.shop.id], "role": "collaborator" }]
        }
    });
    std::fs::write(
        setup.home.path().join("settings.json"),
        settings.to_string(),
    )
    .unwrap();
    list(setup, &setup.blog).await;
}

async fn list(setup: &Setup, project: &Project) {
    let policy = ProjectPolicy {
        turns: TurnMode::Host,
        discoverable: true,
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

async fn issuer() -> FakeIssuer {
    let issuer = FakeIssuer::start(CLIENT).await;
    issuer.add(Person::new("00u1ana", "Ana Lopes", "ana@acme.com").in_groups(&["eng"]));
    issuer.add(Person::new("00u2bo", "Bo", "bo@acme.com").in_groups(&["sales"]));
    issuer.add(Person::new("00u3cy", "Cy", "cy@acme.com").in_groups(&["eng"]));
    issuer.add(Person::new("00u4eve", "Eve", "eve@evil.example").in_groups(&["eng"]));
    issuer
}

/// A new device, connected as a stranger.
async fn device(setup: &Setup, last: u8) -> Client {
    let key = Arc::new(KeyPair::generate().unwrap());
    Client::connect(&setup.chamber, key, ip(last)).await
}

/// `client` signs in as `sub`, as if it came back from the browser with a
/// code for its own session's nonce.
async fn sign_in(client: &mut Client, issuer: &FakeIssuer, sub: &str) -> Result<Value, Value> {
    let (code, verifier, redirect_uri) = issuer.code_for(sub, &nonce(&client.hash));
    client
        .request(json!({ "t": "signIn", "code": code, "verifier": verifier, "redirectUri": redirect_uri }))
        .await
}

/// The member a sign-in or a join answered with.
fn member_id(answer: &Value) -> String {
    answer["member"]["id"].as_str().unwrap().to_owned()
}

fn code(error: Result<Value, Value>) -> String {
    error.unwrap_err()["code"]
        .as_str()
        .unwrap_or_default()
        .to_owned()
}

#[tokio::test]
async fn signing_in_enrolls_the_device_and_rules_open_projects_at_once() {
    let setup = Setup::new(Arc::new(Echoes)).await;
    let issuer = issuer().await;
    signing_in(&setup, &issuer).await;

    let mut ana = device(&setup, 1).await;
    assert_eq!(ana.welcome["you"]["status"], "stranger");
    assert_eq!(ana.welcome["host"]["sso"]["issuer"], json!(issuer.issuer));
    let signed_in = sign_in(&mut ana, &issuer, "00u1ana").await.unwrap();
    assert_eq!(signed_in["status"], "member");
    assert_eq!(signed_in["email"], "ana@acme.com");
    assert_eq!(signed_in["member"]["label"], "Ana Lopes");
    assert_eq!(signed_in["member"]["projects"], json!([]));

    // The rule covers shop, unlisted; blog is listed, for asking.
    let listed = ana.call(json!({ "method": "listJoinable" })).await.unwrap();
    let listed: std::collections::BTreeMap<String, Value> = listed
        .as_array()
        .unwrap()
        .iter()
        .map(|p| (p["id"].as_str().unwrap().to_owned(), p["role"].clone()))
        .collect();
    let expected = std::collections::BTreeMap::from([
        (setup.shop.id.clone(), json!("collaborator")),
        (setup.blog.id.clone(), Value::Null),
    ]);
    assert_eq!(listed, expected);

    // Opening shop joins at once; blog goes to its waiting room as before.
    let joined = ana
        .request(json!({ "t": "requestJoin", "project": setup.shop.id }))
        .await
        .unwrap();
    assert_eq!(joined["status"], "member");
    assert_eq!(
        joined["member"]["projects"],
        json!([{ "id": setup.shop.id, "name": setup.shop.name, "role": "collaborator" }])
    );
    let asked = ana
        .request(json!({ "t": "requestJoin", "project": setup.blog.id }))
        .await
        .unwrap();
    assert_eq!(asked["status"], "waiting");
    let (items, _) = ana.subscribe(0).await;
    assert!(
        items.iter().any(|i| i["event"]["type"] == "memberJoined"
            && i["event"]["member"]["label"] == "Ana Lopes"),
        "{items:#?}"
    );

    // A second device of Ana's is another device of the same member.
    let mut laptop = device(&setup, 2).await;
    let again = sign_in(&mut laptop, &issuer, "00u1ana").await.unwrap();
    assert_eq!(again["member"]["id"], signed_in["member"]["id"]);
    assert_eq!(
        setup
            .chamber
            .members()
            .devices_of(&member_id(&signed_in))
            .len(),
        2
    );

    // Signing out forgets that device; the other stays.
    laptop.request(json!({ "t": "signOut" })).await.unwrap();
    assert_eq!(
        setup
            .chamber
            .members()
            .devices_of(&member_id(&signed_in))
            .len(),
        1
    );

    let audit = std::fs::read_to_string(setup.home.path().join("audit.jsonl")).unwrap();
    for entry in ["ssoSignedIn", "ssoJoined", "ssoSignedOut"] {
        assert!(audit.contains(entry), "no {entry} in the audit log");
    }
    assert!(!audit.contains("eyJ"), "a token reached the audit log");
}

#[tokio::test]
async fn the_provider_decides_and_only_for_this_session() {
    let setup = Setup::new(Arc::new(Echoes)).await;
    let issuer = issuer().await;
    signing_in(&setup, &issuer).await;

    // Outside the host's groups, or its domains: nothing is enrolled.
    let mut bo = device(&setup, 1).await;
    assert_eq!(
        code(sign_in(&mut bo, &issuer, "00u2bo").await),
        "not_admitted"
    );
    let mut eve = device(&setup, 2).await;
    assert_eq!(
        code(sign_in(&mut eve, &issuer, "00u4eve").await),
        "not_admitted"
    );

    // A code for another session's nonce, as a relaying host would bring.
    let mut ana = device(&setup, 3).await;
    let (code_, verifier, redirect) = issuer.code_for("00u1ana", &nonce(&[7; 32]));
    let relayed = ana
        .request(
            json!({ "t": "signIn", "code": code_, "verifier": verifier, "redirectUri": redirect }),
        )
        .await;
    assert_eq!(code(relayed), "invalid");
    // A redirect that isn't to the device itself.
    let (code_, verifier, _) = issuer.code_for("00u1ana", &nonce(&ana.hash));
    let elsewhere = ana
        .request(json!({ "t": "signIn", "code": code_, "verifier": verifier, "redirectUri": "https://evil.example/cb" }))
        .await;
    assert_eq!(code(elsewhere), "invalid");
    assert_eq!(
        ana.refused(json!({ "method": "listJoinable" })).await,
        "not_admitted"
    );
    assert!(setup.chamber.members().sso_members().is_empty());

    // A device that's already someone else's (an invite) isn't taken over.
    let mut invited = setup
        .join(&setup.shop, crate::protocol::Role::Viewer, "Gisela", ip(4))
        .await;
    assert_eq!(
        code(sign_in(&mut invited, &issuer, "00u1ana").await),
        "already_member"
    );

    // Without a sign-in setting, the host says so.
    std::fs::write(setup.home.path().join("settings.json"), "{}").unwrap();
    let mut late = device(&setup, 5).await;
    assert!(late.welcome["host"].get("sso").is_none());
    assert_eq!(
        code(sign_in(&mut late, &issuer, "00u1ana").await),
        "unsupported"
    );
}

#[tokio::test]
async fn checks_follow_the_provider_and_remove_whoever_it_drops() {
    let setup = Setup::new(Arc::new(Echoes)).await;
    let issuer = issuer().await;
    signing_in(&setup, &issuer).await;

    let mut ana = device(&setup, 1).await;
    let ana_id = member_id(&sign_in(&mut ana, &issuer, "00u1ana").await.unwrap());
    let mut cy = device(&setup, 2).await;
    let cy_id = member_id(&sign_in(&mut cy, &issuer, "00u3cy").await.unwrap());
    for client in [&mut ana, &mut cy] {
        let joined = client
            .request(json!({ "t": "requestJoin", "project": setup.shop.id }))
            .await
            .unwrap();
        assert_eq!(joined["status"], "member");
    }

    // Cy moves from eng to design: still let in, but the rule that opened
    // shop no longer covers them.
    issuer.set_groups("00u3cy", &["design"]);
    let checked = setup.chamber.check_signed_in_now().await;
    assert!(
        checked.contains(&(cy_id.clone(), Checked::Vouched)),
        "{checked:?}"
    );
    let roles = setup.chamber.members().roles_of(&cy_id);
    assert!(roles.is_empty(), "{roles:?}");
    let notice = cy.wait_for("a notice", |m| m["t"] == "notice").await;
    assert_eq!(notice["code"], "removed");

    // The provider stops vouching for Ana: the next check removes her from
    // the host and closes her session.
    issuer.stop_vouching("00u1ana");
    let checked = setup.chamber.check_signed_in_now().await;
    assert!(
        checked.contains(&(ana_id.clone(), Checked::Removed)),
        "{checked:?}"
    );
    assert_eq!(ana.closed().await, 4003);
    let reconnected = Client::connect(&setup.chamber, ana.key.clone(), ip(1)).await;
    assert_eq!(reconnected.welcome["you"]["status"], "stranger");
    assert!(
        setup
            .chamber
            .members()
            .record(&ana_id)
            .unwrap()
            .removed
            .is_some()
    );
    let audit = std::fs::read_to_string(setup.home.path().join("audit.jsonl")).unwrap();
    assert!(audit.contains("ssoDeprovisioned"));
}

#[tokio::test]
async fn a_lapsed_sign_in_signs_in_again_to_the_same_member() {
    let setup = Setup::new(Arc::new(Echoes)).await;
    let issuer = issuer().await;
    signing_in(&setup, &issuer).await;
    let mut ana = device(&setup, 1).await;
    let ana_id = member_id(&sign_in(&mut ana, &issuer, "00u1ana").await.unwrap());
    let key = ana.key.clone();
    drop(ana);

    // A week later: the device signed in long ago.
    let book = setup.home.path().join("members.json");
    let text = std::fs::read_to_string(&book).unwrap();
    let mut members: Value = serde_json::from_str(&text).unwrap();
    for member in members["members"].as_array_mut().unwrap() {
        for device in member["devices"].as_array_mut().unwrap() {
            if device.get("signedIn").is_some() {
                device["signedIn"] = json!(1);
            }
        }
    }
    std::fs::write(&book, members.to_string()).unwrap();

    let mut again = Client::connect(&setup.chamber, key, ip(1)).await;
    assert_eq!(again.welcome["you"]["status"], "stranger");
    assert_eq!(again.welcome["you"]["signInAgain"], true);
    let signed_in = sign_in(&mut again, &issuer, "00u1ana").await.unwrap();
    assert_eq!(member_id(&signed_in), ana_id);
}
