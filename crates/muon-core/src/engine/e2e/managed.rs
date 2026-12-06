//! An organization's managed.json: its values override the user's unless
//! the user changed one that isn't locked, locked ones can't be changed,
//! it can't add secrets, and the extensions it lists install and stay.

use std::path::Path;
use std::sync::Arc;

use serde_json::json;

use super::{Recorder, bundled_extensions};
use crate::engine::Engine;
use crate::preferences::keys;

fn example() -> String {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../docs/examples/team-extension")
        .canonicalize()
        .unwrap()
        .to_string_lossy()
        .into_owned()
}

#[tokio::test(flavor = "multi_thread")]
async fn managed_settings_override_lock_and_install() {
    let home = tempfile::tempdir().unwrap();
    std::fs::write(
        home.path().join("settings.json"),
        json!({
            "multiplayer.relays": ["wss://mine.example.org"],
            "multiplayer.enabled": false,
        })
        .to_string(),
    )
    .unwrap();
    // In tests the file lives in the data folder, owned by whoever runs them.
    std::fs::write(
        home.path().join("managed.json"),
        json!({
            "settings": {
                "multiplayer.enabled": true,
                "multiplayer.relays": ["wss://relay.acme.dev"],
                "multiplayer.keepAwake": false,
                "providers.anthropic.apiKey": "sk-ant-not-a-setting",
            },
            "lock": ["multiplayer.relays"],
            "extensions": [{ "id": "acme.team", "source": example() }],
        })
        .to_string(),
    )
    .unwrap();
    let engine = Engine::open(
        home.path().to_path_buf(),
        bundled_extensions(),
        Arc::new(Recorder::default()),
    )
    .unwrap();

    let prefs = engine.preferences();
    // Locked: the organization's value, whatever the user's file says.
    assert_eq!(
        prefs.values[keys::MULTIPLAYER_RELAYS],
        json!(["wss://relay.acme.dev"])
    );
    // Not locked: the organization's value replaces the default...
    assert_eq!(prefs.values[keys::MULTIPLAYER_KEEP_AWAKE], json!(false));
    // ...and the user's own choice still wins.
    assert_eq!(prefs.values[keys::MULTIPLAYER_ENABLED], json!(false));
    assert_eq!(prefs.locked, [keys::MULTIPLAYER_RELAYS]);
    let problems = prefs.problems.join("\n");
    assert!(
        problems.contains("\"multiplayer.relays\" is set by your organization"),
        "{problems}"
    );
    // Keys aren't settings, so it can't add one; nothing reaches config.json.
    assert!(
        problems.contains("providers.anthropic.apiKey"),
        "{problems}"
    );
    assert!(!home.path().join("config.json").exists());

    let refused = engine
        .set_preference(keys::MULTIPLAYER_RELAYS, Some(json!([])))
        .unwrap_err();
    assert!(refused.to_string().contains("set by your organization"));
    engine
        .set_preference(keys::MULTIPLAYER_ENABLED, Some(json!(true)))
        .unwrap();

    // The listed extension installs, once, and stays.
    assert!(engine.install_managed_extensions().await.is_empty());
    assert_eq!(engine.teams()[0].id, "acme.team/acme");
    let listed = engine.extensions(None).unwrap();
    let acme = listed
        .extensions
        .iter()
        .find(|e| e.id == "acme.team")
        .unwrap();
    assert!(acme.by_organization);
    let error = engine.extension_uninstall("acme.team").unwrap_err();
    assert!(error.to_string().contains("installed by your organization"));
    engine
        .extension_set_enabled("acme.team", false, None)
        .unwrap();
    assert!(engine.teams().is_empty());
    assert!(engine.install_managed_extensions().await.is_empty());
    assert!(
        engine.teams().is_empty(),
        "a disabled one isn't turned back on"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_managed_file_others_can_write_is_ignored() {
    use std::os::unix::fs::PermissionsExt;
    let home = tempfile::tempdir().unwrap();
    let file = home.path().join("managed.json");
    std::fs::write(&file, r#"{ "lock": ["multiplayer.relays"] }"#).unwrap();
    std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o666)).unwrap();
    let engine = Engine::open(
        home.path().to_path_buf(),
        bundled_extensions(),
        Arc::new(Recorder::default()),
    )
    .unwrap();
    let prefs = engine.preferences();
    assert!(prefs.locked.is_empty());
    assert!(
        prefs
            .problems
            .iter()
            .any(|p| p.contains("others can write"))
    );
    engine
        .set_preference(keys::MULTIPLAYER_RELAYS, Some(json!([])))
        .unwrap();
}
