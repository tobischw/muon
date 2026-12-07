//! The Chamber settings in a runner's `<data>/settings.json`, for `muon-runner`'s
//! commands that don't open an engine.

use std::path::Path;

use anyhow::Result;
use serde_json::Value;

use super::relay;
use super::sso::config::SsoConfig;
use crate::preferences::{self, Additions, keys};

/// `multiplayer.relays` from the `settings.json` in `data`.
pub fn relays(data: &Path) -> Vec<String> {
    let text = std::fs::read_to_string(data.join("settings.json")).unwrap_or_default();
    let loaded = preferences::load(&text, &Additions::default());
    relay::usable(loaded.prefs.values().get(keys::MULTIPLAYER_RELAYS))
}

/// `multiplayer.sso` from the `settings.json` in `data`, for the runner's command
/// line (`muon-runner sso test`).
pub fn sso(data: &Path) -> Result<Option<SsoConfig>> {
    let text = std::fs::read_to_string(data.join("settings.json")).unwrap_or_default();
    let loaded = preferences::load(&text, &Additions::default());
    let value = loaded.prefs.values().get(keys::MULTIPLAYER_SSO);
    SsoConfig::from_setting(value.unwrap_or(&Value::Null))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn relays_come_from_the_settings_file() {
        let dir = tempfile::tempdir().unwrap();
        assert!(relays(dir.path()).is_empty());
        let settings = r#"{ "multiplayer.relays": ["wss://relay.example.org"] }"#;
        std::fs::write(dir.path().join("settings.json"), settings).unwrap();
        assert_eq!(relays(dir.path()), ["wss://relay.example.org"]);
    }
}
