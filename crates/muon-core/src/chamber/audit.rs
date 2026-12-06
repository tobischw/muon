//! The host's audit log (docs/multiplayer/protocol.md §10.4): who did what
//! to whom, one JSON object per line in `audit.jsonl` (owner-only). Each
//! line carries the SHA-256 of the line before it, so a removed or edited
//! line breaks the chain. That catches accidents and later tampering with
//! the file, not the host's owner, who can rewrite the whole chain.

use std::fs::{File, OpenOptions};
use std::io::{BufRead, BufReader, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};

use crate::protocol::{Millis, ProjectId, now_ms};
use crate::store::OWNER_ONLY;

/// What the first line chains to.
const GENESIS: &str = "0000000000000000000000000000000000000000000000000000000000000000";

/// One entry. `details` names ids and outcomes, never secrets or content.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AuditEntry {
    pub at: Millis,
    /// A member id, or `host` for what the host did on its own.
    pub by: String,
    /// E.g. `sessionOpened`, `inviteCreated`, `admitted`, `roleChanged`,
    /// `permissionResolved`, `refused`.
    pub action: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project: Option<ProjectId>,
    #[serde(default, skip_serializing_if = "Value::is_null")]
    pub details: Value,
}

impl AuditEntry {
    pub fn new(by: impl Into<String>, action: impl Into<String>) -> Self {
        Self {
            at: now_ms(),
            by: by.into(),
            action: action.into(),
            project: None,
            details: Value::Null,
        }
    }

    pub fn project(mut self, project: impl Into<ProjectId>) -> Self {
        self.project = Some(project.into());
        self
    }

    pub fn details(mut self, details: Value) -> Self {
        self.details = details;
        self
    }
}

/// A line as written: the entry and the hash of the line before.
#[derive(Serialize, Deserialize)]
struct Line {
    #[serde(flatten)]
    entry: AuditEntry,
    prev: String,
}

/// The host and `muon-runner`'s commands both append, from two processes,
/// so each append locks the file and chains to the line last written there.
pub struct AuditLog {
    path: PathBuf,
    /// Serializes this process's appends and reads.
    held: Mutex<()>,
}

impl AuditLog {
    /// Open `path`, checking the chain so appends continue it.
    pub fn open(path: PathBuf) -> Result<Self> {
        verify(&path)?;
        Ok(Self {
            path,
            held: Mutex::new(()),
        })
    }

    pub fn append(&self, entry: AuditEntry) -> Result<()> {
        let _held = self.held.lock().expect("audit lock");
        let mut file = open_append(&self.path)?;
        let _locked = Locked::exclusive(&file)?;
        let prev = last_line(&mut file)?.map_or_else(|| GENESIS.to_owned(), |line| hash(&line));
        let line = serde_json::to_string(&Line { entry, prev })?;
        file.write_all(format!("{line}\n").as_bytes())
            .with_context(|| format!("cannot write {}", self.path.display()))
    }

    /// Entries for `project`, newest first: the `limit` before `before`
    /// (an `at`), for the `auditLog` command.
    pub fn read(
        &self,
        project: &str,
        before: Option<Millis>,
        limit: usize,
    ) -> Result<Vec<AuditEntry>> {
        let _held = self.held.lock().expect("audit lock");
        let mut entries: Vec<AuditEntry> = lines(&self.path)?
            .into_iter()
            .filter_map(|text| serde_json::from_str::<Line>(&text).ok())
            .map(|line| line.entry)
            .filter(|entry| entry.project.as_deref() == Some(project))
            .filter(|entry| before.is_none_or(|before| entry.at < before))
            .collect();
        entries.reverse();
        entries.truncate(limit);
        Ok(entries)
    }
}

/// Check the chain of the log at `path`; answers the hash of its last line.
pub fn verify(path: &Path) -> Result<String> {
    let mut last = GENESIS.to_owned();
    for (number, text) in lines(path)?.iter().enumerate() {
        let line: Line = serde_json::from_str(text)
            .with_context(|| format!("line {} of {} isn't valid", number + 1, path.display()))?;
        if line.prev != last {
            bail!(
                "{} was changed: line {} doesn't follow the line before it",
                path.display(),
                number + 1
            );
        }
        last = hash(text);
    }
    Ok(last)
}

fn lines(path: &Path) -> Result<Vec<String>> {
    let file = match File::open(path) {
        Ok(file) => file,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(e).with_context(|| format!("cannot read {}", path.display())),
    };
    let mut lines = Vec::new();
    for line in BufReader::new(file).lines() {
        let line = line?;
        if !line.is_empty() {
            lines.push(line);
        }
    }
    Ok(lines)
}

/// The file's last line, without its newline.
fn last_line(file: &mut File) -> Result<Option<String>> {
    let length = file.seek(SeekFrom::End(0))?;
    let mut tail = Vec::new();
    let mut at = length;
    // Read backwards a block at a time until the line before the last newline.
    while at > 0 {
        let step = at.min(4096);
        at -= step;
        let mut block = vec![0u8; step as usize];
        file.seek(SeekFrom::Start(at))?;
        file.read_exact(&mut block)?;
        block.extend_from_slice(&tail);
        tail = block;
        let body = tail.strip_suffix(b"\n").unwrap_or(&tail);
        if let Some(start) = body.iter().rposition(|b| *b == b'\n') {
            return Ok(Some(
                String::from_utf8_lossy(&body[start + 1..]).into_owned(),
            ));
        }
    }
    let body = tail.strip_suffix(b"\n").unwrap_or(&tail);
    Ok((!body.is_empty()).then(|| String::from_utf8_lossy(body).into_owned()))
}

/// An exclusive lock on an open file, released when dropped. Holds the
/// descriptor, not the file, so the file can be read and written meanwhile.
struct Locked(#[cfg(unix)] std::os::fd::RawFd);

impl Locked {
    fn exclusive(file: &File) -> Result<Self> {
        #[cfg(unix)]
        {
            use std::os::fd::AsRawFd;
            let fd = file.as_raw_fd();
            // SAFETY: the descriptor is open; the caller keeps `file` alive
            // for as long as the lock.
            if unsafe { libc::flock(fd, libc::LOCK_EX) } != 0 {
                return Err(std::io::Error::last_os_error()).context("cannot lock the audit log");
            }
            Ok(Self(fd))
        }
        #[cfg(not(unix))]
        {
            let _ = file;
            Ok(Self())
        }
    }
}

impl Drop for Locked {
    fn drop(&mut self) {
        // SAFETY: as above; unlocking the lock taken in `exclusive`.
        #[cfg(unix)]
        unsafe {
            libc::flock(self.0, libc::LOCK_UN);
        }
    }
}

fn open_append(path: &Path) -> Result<File> {
    let mut options = OpenOptions::new();
    options.create(true).read(true).append(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, OWNER_ONLY);
    options
        .open(path)
        .with_context(|| format!("cannot open {}", path.display()))
}

fn hash(line: &str) -> String {
    Sha256::digest(line.as_bytes())
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn log_with_three(dir: &Path) -> PathBuf {
        let path = dir.join("audit.jsonl");
        let log = AuditLog::open(path.clone()).unwrap();
        for action in ["inviteCreated", "admitted", "roleChanged"] {
            log.append(
                AuditEntry::new("m_aaaaaaaaaaaaaaaa", action)
                    .project("p_shop")
                    .details(json!({ "member": "m_bbbbbbbbbbbbbbbb" })),
            )
            .unwrap();
        }
        path
    }

    #[test]
    fn the_chain_detects_a_removed_or_edited_line() {
        let dir = tempfile::tempdir().unwrap();
        let path = log_with_three(dir.path());
        verify(&path).unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        let lines: Vec<&str> = text.lines().collect();

        let removed = format!("{}\n{}\n", lines[0], lines[2]);
        std::fs::write(&path, removed).unwrap();
        assert!(verify(&path).is_err());

        let edited = text.replace("roleChanged", "roleChanges");
        std::fs::write(&path, &edited).unwrap();
        verify(&path).unwrap(); // the last line has nothing after it to break
        let edited = text.replacen("admitted", "admitteD", 1);
        std::fs::write(&path, edited).unwrap();
        assert!(verify(&path).is_err());
        assert!(AuditLog::open(path).is_err());
    }

    #[test]
    fn two_writers_on_one_file_keep_one_chain() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("audit.jsonl");
        let (host, cli) = (
            AuditLog::open(path.clone()).unwrap(),
            AuditLog::open(path.clone()).unwrap(),
        );
        for i in 0..5 {
            host.append(AuditEntry::new("host", format!("h{i}")))
                .unwrap();
            cli.append(AuditEntry::new("host", format!("c{i}")))
                .unwrap();
        }
        verify(&path).unwrap();
        assert_eq!(lines(&path).unwrap().len(), 10);
    }

    #[test]
    fn appends_continue_the_chain_after_a_reopen() {
        let dir = tempfile::tempdir().unwrap();
        let path = log_with_three(dir.path());
        let log = AuditLog::open(path.clone()).unwrap();
        log.append(AuditEntry::new("host", "sessionClosed"))
            .unwrap();
        verify(&path).unwrap();
        let entries = log.read("p_shop", None, 2).unwrap();
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].action, "roleChanged");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&path).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o600);
        }
    }
}
