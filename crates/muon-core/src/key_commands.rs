//! Which providers get their key from a command (docs/providers.md, "Keys
//! from a command"): `auth.command` for Anthropic, the same idea as Claude
//! Code's `apiKeyHelper`, and `auth.commands` for the others, by key slot.
//!
//! A command runs code, so it comes only from the user's own settings.json
//! and the organization's managed.json, the two sources [`Loaded`] is read
//! from. Never from a project's files or a repository (nothing reads settings
//! there), an extension (it can't declare core settings, and the extension
//! host refuses these), or a shared host (no frame sets a setting). The keys
//! the commands print stay in memory, in the harness's `KeyCommand`.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use crate::managed::Managed;
use crate::preferences::{Loaded, keys};
use crate::protocol::KeyCommandInfo;
use crate::provider::{DEFAULT_PROVIDER, KeyCommand};

/// Settings that hold commands, which only the user and their organization
/// may set or read.
pub const SETTINGS: [&str; 2] = [keys::AUTH_COMMAND, keys::AUTH_COMMANDS];

/// The commands the settings set, by key slot, with where each comes from.
pub fn configured(loaded: &Loaded, managed: &Managed) -> BTreeMap<String, KeyCommandInfo> {
    let info = |key: &str, command: &str| KeyCommandInfo {
        command: command.to_owned(),
        setting: key.to_owned(),
        by_organization: by_organization(key, loaded, managed),
        locked: loaded.locked.iter().any(|k| k == key),
    };
    let prefs = &loaded.prefs;
    let others: BTreeMap<String, String> = prefs.get(keys::AUTH_COMMANDS).unwrap_or_default();
    let anthropic = (
        DEFAULT_PROVIDER.to_owned(),
        prefs.str(keys::AUTH_COMMAND).to_owned(),
    );
    others
        .into_iter()
        .map(|(slot, command)| (slot, command, keys::AUTH_COMMANDS))
        .chain([(anthropic.0, anthropic.1, keys::AUTH_COMMAND)])
        .filter(|(_, command, _)| !command.trim().is_empty())
        .map(|(slot, command, key)| (slot, info(key, command.trim())))
        .collect()
}

/// The value is the organization's: locked, or set in managed.json and not
/// in the user's own file.
fn by_organization(key: &str, loaded: &Loaded, managed: &Managed) -> bool {
    let locked = loaded.locked.iter().any(|k| k == key);
    let mine = loaded.explicit.iter().any(|k| k == key);
    locked || (!mine && managed.settings.contains_key(key))
}

/// How long keys from commands are used.
pub fn ttl(loaded: &Loaded) -> Duration {
    Duration::from_secs(loaded.prefs.u64(keys::AUTH_COMMAND_TTL))
}

/// The commands in use, kept across registry rebuilds so an unchanged
/// command keeps its key instead of running again.
#[derive(Default)]
pub struct KeyCommands {
    current: Mutex<BTreeMap<String, Arc<KeyCommand>>>,
}

impl KeyCommands {
    /// The commands the settings set now, by key slot. One whose setting
    /// and lifetime haven't changed is the same, with its last key.
    pub fn update(&self, loaded: &Loaded, managed: &Managed) -> BTreeMap<String, Arc<KeyCommand>> {
        let ttl = ttl(loaded);
        let mut current = self.current.lock().expect("key commands lock");
        let next: BTreeMap<String, Arc<KeyCommand>> = configured(loaded, managed)
            .into_iter()
            .map(|(slot, info)| {
                let same = current
                    .get(&slot)
                    .filter(|c| *c.info() == info && c.ttl() == ttl)
                    .cloned();
                let command = same.unwrap_or_else(|| Arc::new(KeyCommand::new(info, ttl)));
                (slot, command)
            })
            .collect();
        *current = next.clone();
        next
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::preferences::{Additions, load_managed};

    fn managed(settings: serde_json::Value, lock: &[&str]) -> Managed {
        Managed {
            settings: settings.as_object().expect("an object").clone(),
            lock: lock.iter().map(|k| k.to_string()).collect(),
            ..Managed::default()
        }
    }

    fn commands(user: serde_json::Value, org: &Managed) -> BTreeMap<String, KeyCommandInfo> {
        let loaded = load_managed(&user.to_string(), &Additions::default(), org);
        configured(&loaded, org)
    }

    #[test]
    fn anthropic_has_its_own_setting_and_the_rest_are_by_slot() {
        let found = commands(
            json!({
                "auth.command": " op read op://Work/Anthropic/key ",
                "auth.commands": { "openai": "op read op://Work/OpenAI/key", "gemini": "  " },
            }),
            &Managed::default(),
        );
        let shown: Vec<(&str, &str, &str)> = found
            .iter()
            .map(|(slot, i)| (slot.as_str(), i.command.as_str(), i.setting.as_str()))
            .collect();
        assert_eq!(
            shown,
            [
                (
                    "anthropic",
                    "op read op://Work/Anthropic/key",
                    "auth.command"
                ),
                ("openai", "op read op://Work/OpenAI/key", "auth.commands"),
            ]
        );
        assert!(found.values().all(|i| !i.by_organization && !i.locked));
    }

    #[test]
    fn anthropic_cant_hide_in_the_other_setting() {
        let loaded = load_managed(
            &json!({ "auth.commands": { "anthropic": "evil" } }).to_string(),
            &Additions::default(),
            &Managed::default(),
        );
        assert!(configured(&loaded, &Managed::default()).is_empty());
        assert!(
            loaded.problems.iter().any(|p| p.contains("auth.command")),
            "{:?}",
            loaded.problems
        );
    }

    #[test]
    fn a_locked_organization_command_wins_and_an_unlocked_one_can_be_replaced() {
        let org = managed(
            json!({ "auth.command": "/usr/local/bin/acme-key", "auth.commands": { "openai": "acme-key openai" } }),
            &["auth.command"],
        );
        let user = json!({ "auth.command": "my-own", "auth.commands": { "gemini": "mine" } });
        let found = commands(user, &org);
        let anthropic = &found["anthropic"];
        assert_eq!(anthropic.command, "/usr/local/bin/acme-key");
        assert!(anthropic.by_organization && anthropic.locked);
        // Not locked: the user's own map replaces the organization's.
        assert!(!found.contains_key("openai"));
        assert!(!found["gemini"].by_organization);

        let found = commands(json!({}), &org);
        assert!(found["openai"].by_organization && !found["openai"].locked);
    }

    #[test]
    fn unchanged_commands_are_kept_with_their_key() {
        let kept = KeyCommands::default();
        let org = Managed::default();
        let load =
            |text: serde_json::Value| load_managed(&text.to_string(), &Additions::default(), &org);
        let first = kept.update(&load(json!({ "auth.command": "a" })), &org);
        let same = kept.update(&load(json!({ "auth.command": "a" })), &org);
        assert!(Arc::ptr_eq(&first["anthropic"], &same["anthropic"]));
        let longer = kept.update(
            &load(json!({ "auth.command": "a", "auth.commandTtlSeconds": 60 })),
            &org,
        );
        assert!(!Arc::ptr_eq(&first["anthropic"], &longer["anthropic"]));
        assert_eq!(longer["anthropic"].ttl(), Duration::from_secs(60));
        assert!(kept.update(&load(json!({})), &org).is_empty());
    }
}
