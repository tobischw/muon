//! Managed settings, for IT (docs/multiplayer/teams.md, "Managed
//! settings"): an admin-owned `managed.json` that sets settings, locks some
//! of them, and lists extensions to install.
//!
//! ```json
//! { "settings": { "multiplayer.relays": ["wss://relay.acme.dev"] },
//!   "lock": ["multiplayer.relays"],
//!   "extensions": [{ "id": "acme.team", "source": "/Library/Application Support/Muon/acme.team.tgz" }] }
//! ```
//!
//! The file is read once, when Muon starts, and only if root owns it and
//! nobody else can write it; otherwise it's ignored with a problem in
//! Settings. Its settings are checked against the settings registry like
//! settings.json's, so it can only set what the registry declares, never a
//! key or other secret (those live in config.json, which this never reads
//! or writes).

use std::path::{Path, PathBuf};

use serde::Deserialize;
use serde_json::{Map, Value};

/// Where the file lives on a Mac.
#[cfg_attr(
    test,
    expect(dead_code, reason = "tests read the file in their data folder")
)]
#[cfg(target_os = "macos")]
pub const SYSTEM_PATH: &str = "/Library/Application Support/Muon/managed.json";
/// Where the file lives on Linux.
#[cfg_attr(
    test,
    expect(dead_code, reason = "tests read the file in their data folder")
)]
#[cfg(not(target_os = "macos"))]
pub const SYSTEM_PATH: &str = "/etc/muon/managed.json";

/// In debug builds only: read this file instead, which may also be owned
/// by the current user. Release builds never look at it, so nothing that
/// can set Muon's environment can install extensions without asking.
#[cfg_attr(
    test,
    expect(dead_code, reason = "tests read the file in their data folder")
)]
pub const OVERRIDE_ENV: &str = "MUON_MANAGED_FILE";

/// What the organization set; empty when there's no file or it can't be trusted.
#[derive(Debug, Clone, Default)]
pub struct Managed {
    /// Setting values, checked against the registry when settings load.
    pub settings: Map<String, Value>,
    /// Keys the user can't change.
    pub lock: Vec<String>,
    /// Extensions to install, and keep installed while listed.
    pub extensions: Vec<ManagedExtension>,
    /// Why the file was ignored, for Settings' problems.
    pub problem: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ManagedExtension {
    pub id: String,
    /// A path to a packaged extension (`.tgz`) or a folder; or the id of a
    /// marketplace in `extensions.marketplaces`; or nothing, for the first
    /// enabled marketplace that has it.
    #[serde(default)]
    pub source: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct File {
    #[serde(default)]
    settings: Map<String, Value>,
    #[serde(default)]
    lock: Vec<String>,
    #[serde(default)]
    extensions: Vec<ManagedExtension>,
}

/// Who may own the file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Owner {
    /// Only root: the real location.
    Root,
    /// Root or the user running Muon: the debug override and tests.
    RootOrCurrentUser,
}

impl Managed {
    pub fn is_locked(&self, key: &str) -> bool {
        self.lock.iter().any(|k| k == key)
    }

    pub fn lists_extension(&self, id: &str) -> bool {
        self.extensions.iter().any(|e| e.id == id)
    }
}

/// Where to read the file, and who may own it.
#[cfg_attr(
    test,
    expect(dead_code, reason = "tests read the file in their data folder")
)]
pub fn location() -> (PathBuf, Owner) {
    if cfg!(debug_assertions)
        && let Some(path) = std::env::var_os(OVERRIDE_ENV).filter(|p| !p.is_empty())
    {
        return (PathBuf::from(path), Owner::RootOrCurrentUser);
    }
    (PathBuf::from(SYSTEM_PATH), Owner::Root)
}

/// The file at `path`: nothing when it doesn't exist, and nothing but a
/// problem when it can't be trusted or read.
pub fn read(path: &Path, owner: Owner) -> Managed {
    match read_trusted(path, owner) {
        Ok(Some(text)) => parse(&text).unwrap_or_else(|why| ignored(path, why)),
        Ok(None) => Managed::default(),
        Err(why) => ignored(path, why),
    }
}

fn ignored(path: &Path, why: String) -> Managed {
    tracing::warn!("ignoring {}: {why}", path.display());
    Managed {
        problem: Some(format!("{} is ignored: {why}", path.display())),
        ..Managed::default()
    }
}

fn parse(text: &str) -> Result<Managed, String> {
    let file: File = serde_json::from_str(text).map_err(|e| format!("it isn't valid: {e}"))?;
    Ok(Managed {
        settings: file.settings,
        lock: file.lock,
        extensions: file.extensions,
        problem: None,
    })
}

/// The file's text, checked on the open handle so it can't be swapped
/// between the check and the read.
#[cfg(unix)]
fn read_trusted(path: &Path, owner: Owner) -> Result<Option<String>, String> {
    use std::io::Read;
    use std::os::unix::fs::MetadataExt;

    let mut file = match std::fs::File::open(path) {
        Ok(file) => file,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(format!("couldn't open it: {e}")),
    };
    let meta = file.metadata().map_err(|e| e.to_string())?;
    if !meta.is_file() {
        return Err("it isn't a file".into());
    }
    // SAFETY: getuid has no preconditions and can't fail.
    let me = unsafe { libc::getuid() };
    trusted(meta.uid(), meta.mode(), owner, me)?;
    let mut text = String::new();
    file.read_to_string(&mut text)
        .map_err(|e| format!("couldn't read it: {e}"))?;
    Ok(Some(text))
}

#[cfg(not(unix))]
fn read_trusted(_path: &Path, _owner: Owner) -> Result<Option<String>, String> {
    Ok(None)
}

/// Whether a file owned by `uid` with `mode` may set managed settings:
/// owned by root (or, for `RootOrCurrentUser`, by `me`), and writable by
/// nobody else.
fn trusted(uid: u32, mode: u32, owner: Owner, me: u32) -> Result<(), String> {
    let owned = uid == 0 || (owner == Owner::RootOrCurrentUser && uid == me);
    if !owned {
        return Err("it must be owned by root".into());
    }
    if mode & 0o022 != 0 {
        return Err("others can write to it; it must be writable only by its owner".into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_root_owned_files_nobody_else_can_write_count() {
        assert!(trusted(0, 0o100644, Owner::Root, 501).is_ok());
        assert!(trusted(501, 0o100644, Owner::Root, 501).is_err());
        assert!(trusted(0, 0o100664, Owner::Root, 501).is_err());
        assert!(trusted(0, 0o100646, Owner::Root, 501).is_err());
        assert!(trusted(501, 0o100600, Owner::RootOrCurrentUser, 501).is_ok());
        assert!(trusted(502, 0o100600, Owner::RootOrCurrentUser, 501).is_err());
    }

    #[cfg(unix)]
    #[test]
    fn a_file_the_user_owns_is_ignored_at_the_real_location() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("managed.json");
        std::fs::write(&path, r#"{ "lock": ["multiplayer.relays"] }"#).unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o644)).unwrap();
        let managed = read(&path, Owner::Root);
        assert!(managed.lock.is_empty());
        assert!(managed.problem.unwrap().contains("owned by root"));
        assert!(read(&path, Owner::RootOrCurrentUser).is_locked("multiplayer.relays"));

        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o666)).unwrap();
        let managed = read(&path, Owner::RootOrCurrentUser);
        assert!(managed.lock.is_empty());
        assert!(managed.problem.unwrap().contains("others can write"));
    }

    #[test]
    fn a_missing_file_is_no_problem_and_a_broken_one_is() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("managed.json");
        assert!(read(&path, Owner::Root).problem.is_none());
        std::fs::write(&path, r#"{ "secrets": {} }"#).unwrap();
        assert!(
            read(&path, Owner::RootOrCurrentUser)
                .problem
                .unwrap()
                .contains("isn't valid")
        );
    }
}
