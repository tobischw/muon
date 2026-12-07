//! A team extension (docs/examples/team-extension) on a desktop: its relay
//! joins the user's own in what invites carry, its presets come first, and
//! its policy is the default for new shares.

use std::path::Path;
use std::sync::Arc;

use super::Recorder;
use crate::chamber::keys::KeyRole;
use crate::chamber::relay::client_address;
use crate::chamber::stored_keys;
use crate::protocol::{PermissionMode, TeamPolicy, TurnMode};
use crate::runners::{DesktopHost, Hub};

fn example() -> String {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../docs/examples/team-extension")
        .to_string_lossy()
        .into_owned()
}

#[tokio::test(flavor = "multi_thread")]
async fn a_team_adds_its_relay_presets_and_defaults() {
    let home = tempfile::tempdir().unwrap();
    std::fs::write(
        home.path().join("settings.json"),
        r#"{ "multiplayer.enabled": true, "multiplayer.relays": ["wss://mine.example.org"],
             "multiplayer.defaultFloor": "ask" }"#,
    )
    .unwrap();
    let hub = Hub::open(
        home.path().to_path_buf(),
        super::bundled_extensions(),
        Arc::new(Recorder::default()),
    )
    .unwrap();
    let engine = hub.local().clone();
    assert!(engine.teams().is_empty());
    engine.extension_add_dev(&example()).unwrap();

    let teams = engine.teams();
    assert_eq!(teams.len(), 1);
    assert_eq!(teams[0].id, "acme.team/acme");
    assert_eq!(teams[0].servers[0].name, "Acme build server");
    assert_eq!(teams[0].presets, ["acme.team/acme-default"]);

    // Invites name the user's relay, then the team's.
    let host = stored_keys::load_or_create(engine.store(), KeyRole::Host)
        .unwrap()
        .public()
        .host_id();
    let addresses = DesktopHost::new(hub.clone()).addresses().await;
    let mine = client_address("wss://mine.example.org", &host);
    let acme = client_address("wss://relay.acme.dev", &host);
    let at = |a: &str| addresses.iter().position(|x| x == a);
    assert!(at(&mine).unwrap() < at(&acme).unwrap(), "{addresses:?}");

    // The share dialog lists the bundled presets and the team's.
    let ui = engine.extension_contributions(None).unwrap();
    let ids: Vec<&str> = ui.sharing_presets.iter().map(|p| p.id.as_str()).collect();
    assert!(ids.contains(&"muon.sharing/pair"), "{ids:?}");
    assert!(ids.contains(&"acme.team/acme-default"), "{ids:?}");

    // A new share takes the team's floor over the setting's, unless the dialog chose one.
    let policy = hub.new_share_policy(&TeamPolicy::default()).unwrap();
    assert_eq!(policy.turns, TurnMode::Members);
    assert_eq!(policy.floor, PermissionMode::AutoEdit);
    let chosen = TeamPolicy {
        turns: Some(TurnMode::Host),
        floor: Some(PermissionMode::Ask),
        daily_budget: None,
    };
    let policy = hub.new_share_policy(&chosen).unwrap();
    assert_eq!(policy.floor, PermissionMode::Ask);
    assert_eq!(policy.budgets.member_daily, Some(10.0));
}
