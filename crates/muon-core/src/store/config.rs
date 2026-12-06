//! `config.json`: API keys and tokens, the only secrets Muon keeps.
//!
//! Every change holds one lock across reading, changing and writing, so two
//! saves can't lose each other's keys, and writes are atomic and owner-only.
//! A file that doesn't parse is never overwritten: it's copied to
//! `config.json.corrupt-<ms>`, reported as a problem, and saves are refused
//! until the user fixes or removes it. Reads meanwhile see no keys.

use std::collections::BTreeMap;
use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use anyhow::{Result, bail};
use serde::{Deserialize, Serialize};

use super::{OWNER_ONLY, write_atomic};
use crate::protocol::now_ms;

/// Secrets only. Preferences live in settings.json, which users edit.
#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Config {
    /// Keyed by provider id (and external agent token keys).
    #[serde(default)]
    pub api_keys: BTreeMap<String, String>,
    /// Secret values MCP servers reference as `${secret:NAME}`, by the
    /// server they belong to (see `mcp::secrets`), then by name.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub mcp_secrets: BTreeMap<String, BTreeMap<String, String>>,
    /// Chamber identity keys, as Ed25519 seeds in base64url, by what they
    /// identify: `host` when sharing, `device` when joining (`chamber::keys`).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub chamber_keys: BTreeMap<String, String>,
    /// Company sign-in, on a computer that hosts for a team
    /// (docs/multiplayer/sso.md).
    #[serde(default, skip_serializing_if = "SsoSecrets::is_empty")]
    pub sso: SsoSecrets,
    /// The Anthropic key from before there were other providers; moved to
    /// `api_keys` when read.
    #[serde(default, skip_serializing)]
    api_key: Option<String>,
}

/// Names which keys are set, never their values.
impl fmt::Debug for Config {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        const HIDDEN: &str = "[redacted]";
        let keys: BTreeMap<&str, &str> = self
            .api_keys
            .keys()
            .map(|name| (name.as_str(), HIDDEN))
            .collect();
        let secrets: BTreeMap<&str, Vec<&str>> = self
            .mcp_secrets
            .iter()
            .map(|(owner, values)| (owner.as_str(), values.keys().map(String::as_str).collect()))
            .collect();
        f.debug_struct("Config")
            .field("api_keys", &keys)
            .field("mcp_secrets", &secrets)
            .field(
                "chamber_keys",
                &self.chamber_keys.keys().collect::<Vec<_>>(),
            )
            .field("sso", &self.sso)
            .field("api_key", &self.api_key.as_ref().map(|_| HIDDEN))
            .finish()
    }
}

/// What a host keeps to sign people in with their company's provider.
#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SsoSecrets {
    /// The app registration's secret, for a confidential client.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub client_secret: Option<String>,
    /// Each signed-in person's refresh token, by member id, for the host's
    /// checks with the provider.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub refresh_tokens: BTreeMap<String, String>,
}

impl SsoSecrets {
    fn is_empty(&self) -> bool {
        self.client_secret.is_none() && self.refresh_tokens.is_empty()
    }
}

/// Says whether there's a secret and whose tokens are kept, never a value.
impl fmt::Debug for SsoSecrets {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SsoSecrets")
            .field(
                "client_secret",
                &self.client_secret.as_ref().map(|_| "[redacted]"),
            )
            .field(
                "refresh_tokens",
                &self.refresh_tokens.keys().collect::<Vec<_>>(),
            )
            .finish()
    }
}

pub(super) struct ConfigFile {
    path: PathBuf,
    /// Held across every read and write. Holds the copy made of an
    /// unreadable file this session, so it's copied once.
    state: Mutex<Option<PathBuf>>,
}

impl ConfigFile {
    pub fn new(path: PathBuf) -> Self {
        Self {
            path,
            state: Mutex::new(None),
        }
    }

    /// The saved config, or none at all while the file is unreadable.
    pub fn read(&self) -> Config {
        let mut backup = self.state.lock().expect("config lock");
        match self.load(&mut backup) {
            Ok(mut config) => {
                if config.api_key.is_some() {
                    move_legacy_key(&mut config);
                    if let Err(e) = self.write(&config) {
                        tracing::warn!("couldn't move the API key to the new format: {e:#}");
                    }
                }
                config
            }
            Err(problem) => {
                tracing::error!("{problem}");
                Config::default()
            }
        }
    }

    /// Change the config and save it. Refused while the file is unreadable.
    pub fn update<T>(&self, change: impl FnOnce(&mut Config) -> T) -> Result<T> {
        let mut backup = self.state.lock().expect("config lock");
        let mut config = match self.load(&mut backup) {
            Ok(config) => config,
            Err(problem) => bail!("{problem}"),
        };
        move_legacy_key(&mut config);
        let out = change(&mut config);
        self.write(&config)?;
        Ok(out)
    }

    /// Why keys can't be read or saved, if they can't.
    pub fn problem(&self) -> Option<String> {
        let mut backup = self.state.lock().expect("config lock");
        self.load(&mut backup).err()
    }

    /// Parse the file; a missing one is empty. On failure, copy the file
    /// aside (once) and say what to do.
    fn load(&self, backup: &mut Option<PathBuf>) -> Result<Config, String> {
        let shown = self.path.display();
        let bytes = match std::fs::read(&self.path) {
            Ok(bytes) => bytes,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Config::default()),
            Err(e) => {
                return Err(format!(
                    "Can't read {shown} ({e}), so API keys can't be used or saved. Fix its \
                     permissions or remove it."
                ));
            }
        };
        let error = match serde_json::from_slice(&bytes) {
            Ok(config) => return Ok(config),
            Err(e) => e,
        };
        if backup.is_none() {
            let copy = corrupt_copy_path(&self.path);
            match write_atomic(&copy, &bytes, OWNER_ONLY) {
                Ok(()) => *backup = Some(copy),
                Err(e) => tracing::error!("couldn't copy the unreadable {shown}: {e:#}"),
            }
        }
        let kept = match backup {
            Some(copy) => format!(" A copy is in {}.", copy.display()),
            None => String::new(),
        };
        Err(format!(
            "{shown} isn't valid ({error}), so API keys can't be used or saved until it's fixed \
             or removed.{kept}"
        ))
    }

    /// Created owner-only (0600) from the start, so keys are never readable by others.
    fn write(&self, config: &Config) -> Result<()> {
        let bytes = serde_json::to_vec_pretty(config)?;
        write_atomic(&self.path, &bytes, OWNER_ONLY)
    }
}

fn move_legacy_key(config: &mut Config) {
    if let Some(key) = config.api_key.take() {
        config.api_keys.entry("anthropic".into()).or_insert(key);
    }
}

fn corrupt_copy_path(path: &Path) -> PathBuf {
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    path.with_file_name(format!("{name}.corrupt-{}", now_ms()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(dir: &Path) -> ConfigFile {
        ConfigFile::new(dir.join("config.json"))
    }

    #[test]
    fn an_unreadable_file_is_kept_and_saves_are_refused() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.json");
        let broken = r#"{"apiKeys": {"openai": "sk-1",}"#;
        std::fs::write(&path, broken).unwrap();
        let config = file(dir.path());

        assert!(config.read().api_keys.is_empty());
        let problem = config.problem().unwrap();
        assert!(problem.contains("isn't valid"), "{problem}");
        let saved = config.update(|c| c.api_keys.insert("gemini".into(), "g".into()));
        assert!(
            saved
                .unwrap_err()
                .to_string()
                .contains("can't be used or saved")
        );
        assert_eq!(std::fs::read_to_string(&path).unwrap(), broken);

        let copies: Vec<_> = std::fs::read_dir(dir.path())
            .unwrap()
            .filter_map(Result::ok)
            .filter(|e| e.file_name().to_string_lossy().contains(".corrupt-"))
            .collect();
        assert_eq!(copies.len(), 1, "copied once");
        assert_eq!(std::fs::read_to_string(copies[0].path()).unwrap(), broken);

        // Fixed by hand: saves work again and keep what's there.
        std::fs::write(&path, r#"{"apiKeys": {"openai": "sk-1"}}"#).unwrap();
        config
            .update(|c| c.api_keys.insert("gemini".into(), "g".into()))
            .unwrap();
        assert_eq!(config.read().api_keys.len(), 2);
        assert!(config.problem().is_none());
    }

    #[test]
    fn concurrent_updates_keep_every_key() {
        let dir = tempfile::tempdir().unwrap();
        let config = file(dir.path());
        std::thread::scope(|scope| {
            for i in 0..16 {
                let config = &config;
                scope.spawn(move || {
                    config
                        .update(|c| c.api_keys.insert(format!("p{i}"), "k".into()))
                        .unwrap();
                });
            }
        });
        assert_eq!(config.read().api_keys.len(), 16);
    }

    #[test]
    fn debug_never_shows_keys() {
        let mut config = Config::default();
        config.api_keys.insert("openai".into(), "sk-secret".into());
        let shown = format!("{config:?}");
        assert!(
            shown.contains("openai") && !shown.contains("sk-secret"),
            "{shown}"
        );
    }
}
