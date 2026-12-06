//! The desktop's runners: declared in settings.json (`runners.list`,
//! `runners.defaultTarget`), their tokens in config.json only. Shared hosts
//! are runners too, with the host key pinned when joining (docs/multiplayer/
//! protocol.md §2.6); the device key is Chamber's, in config.json.

use anyhow::{Result, anyhow, bail};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::chamber::PublicKey;
use crate::engine::Engine;
use crate::preferences::{self, Additions, keys};
use crate::protocol::{LOCAL_RUNNER, RunnerId, RunnerKind};
use crate::store::Store;

/// One entry of `runners.list`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RunnerEntry {
    pub id: RunnerId,
    /// For a shared host, the name the person accepted when joining; a
    /// name the host gives itself later is only a suggestion.
    pub name: String,
    pub url: String,
    #[serde(default, skip_serializing_if = "is_own")]
    pub kind: RunnerKind,
    /// A shared host's key, pinned when joining: every later session must present it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub host_key: Option<PublicKey>,
}

fn is_own(kind: &RunnerKind) -> bool {
    *kind == RunnerKind::Own
}

fn setting(store: &Store, key: &str) -> Option<Value> {
    // Runner settings are core keys, so extensions' additions don't matter.
    let loaded = store.load_prefs(&Additions::default());
    loaded.prefs.values().get(key).cloned()
}

fn set_setting(store: &Store, key: &str, value: Value) -> Result<()> {
    let text = preferences::with_setting(
        &store.settings_text(),
        key,
        Some(value),
        &Additions::default(),
    )
    .map_err(|e| anyhow!(e))?;
    store.save_settings_text(&text)
}

/// Sharing or joining a project turns shared projects on: the person said
/// yes in the dialog (docs/multiplayer/ux.md §3–4). Until then Muon stays
/// single-player; Settings keeps the switch to turn them off. When the
/// organization's managed settings hold them off, nothing turns them on.
pub fn turn_on_multiplayer(engine: &Engine) -> Result<()> {
    if engine.preference_on(keys::MULTIPLAYER_ENABLED) {
        return Ok(());
    }
    if engine
        .store()
        .managed()
        .is_locked(keys::MULTIPLAYER_ENABLED)
    {
        bail!("Your organization turned shared projects off on this Mac.");
    }
    engine.set_preference(keys::MULTIPLAYER_ENABLED, Some(Value::Bool(true)))?;
    Ok(())
}

pub fn entries(store: &Store) -> Vec<RunnerEntry> {
    setting(store, keys::RUNNERS)
        .and_then(|v| serde_json::from_value(v).ok())
        .unwrap_or_default()
}

pub fn save_entries(store: &Store, entries: &[RunnerEntry]) -> Result<()> {
    set_setting(store, keys::RUNNERS, serde_json::to_value(entries)?)
}

/// Where new threads go: `local`, or a runner that's still in the list.
pub fn default_target(store: &Store) -> RunnerId {
    let target = setting(store, keys::DEFAULT_RUNNER)
        .and_then(|v| v.as_str().map(str::to_owned))
        .unwrap_or_default();
    if entries(store).iter().any(|e| e.id == target) {
        target
    } else {
        LOCAL_RUNNER.to_owned()
    }
}

pub fn set_default_target(store: &Store, id: &str) -> Result<()> {
    set_setting(store, keys::DEFAULT_RUNNER, Value::from(id))
}

fn token_key(id: &str) -> String {
    format!("runner:{id}")
}

pub fn token(store: &Store, id: &str) -> Option<String> {
    store.config().api_keys.get(&token_key(id)).cloned()
}

pub fn set_token(store: &Store, id: &str, token: Option<&str>) -> Result<()> {
    store.update_config(|config| match token {
        Some(token) => config.api_keys.insert(token_key(id), token.to_owned()),
        None => config.api_keys.remove(&token_key(id)),
    })?;
    Ok(())
}
