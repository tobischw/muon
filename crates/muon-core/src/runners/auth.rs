//! Who may use a runner (docs/remote-runners.md §10). Each paired client
//! has its own token, stored only as a hash, so one can be revoked without
//! the others; a single user is the case with one client.

use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::SystemTime;

use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use super::wire::Action;
pub use crate::protocol::Role;
use crate::protocol::{Millis, now_ms};
use crate::store::{OWNER_ONLY, write_atomic};

/// Who a connection is.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Identity {
    pub id: String,
    pub name: String,
    pub role: Role,
}

impl Identity {
    /// The user of the desktop the runner runs inside.
    pub fn local_user() -> Self {
        Self {
            id: "local".into(),
            name: "This computer".into(),
            role: Role::Owner,
        }
    }

    /// The id that events this identity causes carry as `by`; none for the local user.
    pub fn actor(&self) -> Option<String> {
        (self.id != "local").then(|| self.id.clone())
    }
}

/// Whether `identity` may do `action` in `project`. Called for every
/// command; roles finer than `Owner` will decide per project here.
pub fn authorize(identity: &Identity, project: Option<&str>, action: Action) -> Result<()> {
    let _ = (project, action);
    match identity.role {
        Role::Owner => Ok(()),
        // Paired clients are all owners; the role table of
        // docs/multiplayer/protocol.md §4.2 replaces this (plan.md R2).
        _ => bail!("Only the owner may use this runner."),
    }
}

/// A paired client as `clients.json` keeps it.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Client {
    pub id: String,
    pub name: String,
    pub role: Role,
    /// SHA-256 of the token, hex.
    token_hash: String,
    pub created_at: Millis,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub revoked_at: Option<Millis>,
}

impl Client {
    fn identity(&self) -> Identity {
        Identity {
            id: self.id.clone(),
            name: self.name.clone(),
            role: self.role,
        }
    }
}

/// The runner's paired clients, in `<data>/clients.json` (owner-only).
/// `muon-runner pair` and `revoke` change the file while the runner
/// serves, so it's read again whenever it changed.
pub struct Clients {
    path: PathBuf,
    clients: Mutex<Loaded>,
}

struct Loaded {
    clients: Vec<Client>,
    modified: Option<SystemTime>,
}

impl Clients {
    pub fn open(path: PathBuf) -> Result<Self> {
        let loaded = load(&path)?;
        Ok(Self {
            path,
            clients: Mutex::new(loaded),
        })
    }

    /// The clients, read again first if the file changed.
    fn current(&self) -> std::sync::MutexGuard<'_, Loaded> {
        let mut loaded = self.clients.lock().expect("clients lock");
        if modified(&self.path) != loaded.modified {
            match load(&self.path) {
                Ok(fresh) => *loaded = fresh,
                Err(e) => tracing::error!("{e:#}"),
            }
        }
        loaded
    }

    /// Pair a new client. Returns it and its token, which isn't kept.
    pub fn pair(&self, name: &str) -> Result<(Client, String)> {
        let token = random_token()?;
        let client = Client {
            id: format!("c_{}", &uuid::Uuid::new_v4().simple().to_string()[..12]),
            name: name.trim().to_owned(),
            role: Role::Owner,
            token_hash: hash(&token),
            created_at: now_ms(),
            revoked_at: None,
        };
        let mut loaded = self.current();
        loaded.clients.push(client.clone());
        save(&self.path, &mut loaded)?;
        Ok((client, token))
    }

    /// Revoke a client; its token stops working at once.
    pub fn revoke(&self, id: &str) -> Result<()> {
        let mut loaded = self.current();
        let Some(client) = loaded
            .clients
            .iter_mut()
            .find(|c| c.id == id && c.revoked_at.is_none())
        else {
            bail!("No paired client {id}");
        };
        client.revoked_at = Some(now_ms());
        save(&self.path, &mut loaded)
    }

    pub fn list(&self) -> Vec<Client> {
        self.current().clients.clone()
    }

    /// Who holds `token`, if anyone does. Every live client is compared, in
    /// constant time, so timing says nothing about which one nearly matched.
    pub fn identify(&self, token: &str) -> Option<Identity> {
        let presented = hash(token);
        let loaded = self.current();
        let mut found = None;
        for client in loaded.clients.iter().filter(|c| c.revoked_at.is_none()) {
            let same = aws_lc_rs::constant_time::verify_slices_are_equal(
                presented.as_bytes(),
                client.token_hash.as_bytes(),
            )
            .is_ok();
            if same {
                found = Some(client.identity());
            }
        }
        found
    }
}

fn load(path: &Path) -> Result<Loaded> {
    let clients = match std::fs::read(path) {
        Ok(bytes) => serde_json::from_slice(&bytes)
            .with_context(|| format!("{} isn't valid", path.display()))?,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Vec::new(),
        Err(e) => return Err(e.into()),
    };
    Ok(Loaded {
        clients,
        modified: modified(path),
    })
}

fn modified(path: &Path) -> Option<SystemTime> {
    std::fs::metadata(path).and_then(|m| m.modified()).ok()
}

fn save(path: &Path, loaded: &mut Loaded) -> Result<()> {
    write_atomic(
        path,
        &serde_json::to_vec_pretty(&loaded.clients)?,
        OWNER_ONLY,
    )?;
    loaded.modified = modified(path);
    Ok(())
}

/// 256 random bits, hex.
fn random_token() -> Result<String> {
    let mut bytes = [0u8; 32];
    aws_lc_rs::rand::fill(&mut bytes).map_err(|_| anyhow::anyhow!("no randomness available"))?;
    Ok(hex(&bytes))
}

fn hash(token: &str) -> String {
    hex(&Sha256::digest(token.as_bytes()))
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tokens_identify_their_client_until_revoked() {
        let dir = tempfile::tempdir().unwrap();
        let clients = Clients::open(dir.path().join("clients.json")).unwrap();
        let (laptop, laptop_token) = clients.pair("Laptop").unwrap();
        let (_, phone_token) = clients.pair("Phone").unwrap();
        assert_eq!(laptop_token.len(), 64);
        assert_eq!(clients.identify(&laptop_token).unwrap().name, "Laptop");
        assert!(clients.identify("not a token").is_none());

        clients.revoke(&laptop.id).unwrap();
        assert!(clients.identify(&laptop_token).is_none());
        assert_eq!(clients.identify(&phone_token).unwrap().name, "Phone");

        // Only hashes are on disk, and they survive a reopen.
        let text = std::fs::read_to_string(dir.path().join("clients.json")).unwrap();
        assert!(!text.contains(&phone_token));
        let reopened = Clients::open(dir.path().join("clients.json")).unwrap();
        assert!(reopened.identify(&phone_token).is_some());
    }
}
