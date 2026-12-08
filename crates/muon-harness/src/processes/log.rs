//! Each process's output on disk (`threads/<id>/processes/<process>.log`),
//! so it can be read back after Muon restarts.

use std::fs::{self, File};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

use crate::protocol::ProcessLog;

/// Logs stop growing here; the latest output stays in memory while Muon runs.
const MAX_LOG_BYTES: u64 = 64 * 1024 * 1024;
/// How much of a log is read back from each end.
const READ_HEAD_BYTES: u64 = 128 * 1024;
const READ_TAIL_BYTES: u64 = 2 * 1024 * 1024;

/// Appends output to a log file, created on the first write so commands that
/// print nothing leave nothing behind. Failures are logged and then ignored:
/// the log is a convenience, never a reason to fail a command.
pub struct LogWriter {
    path: PathBuf,
    file: Option<File>,
    written: u64,
    failed: bool,
}

impl LogWriter {
    pub fn new(path: PathBuf) -> Self {
        Self {
            path,
            file: None,
            written: 0,
            failed: false,
        }
    }

    pub fn write(&mut self, bytes: &[u8]) {
        let room = MAX_LOG_BYTES.saturating_sub(self.written) as usize;
        if self.failed || room == 0 {
            return;
        }
        let bytes = &bytes[..bytes.len().min(room)];
        let result = self.file().and_then(|file| file.write_all(bytes));
        match result {
            Ok(()) => self.written += bytes.len() as u64,
            Err(e) => {
                tracing::warn!("can't write the log {}: {e}", self.path.display());
                self.failed = true;
            }
        }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    fn file(&mut self) -> std::io::Result<&mut File> {
        if self.file.is_none() {
            if let Some(dir) = self.path.parent() {
                fs::create_dir_all(dir)?;
            }
            self.file = Some(File::create(&self.path)?);
        }
        Ok(self.file.as_mut().expect("just opened"))
    }
}

/// At most `max` bytes of a log from `from` on; empty when there's no log.
pub fn read_at(path: &Path, from: u64, max: usize) -> Vec<u8> {
    let read = || -> std::io::Result<Vec<u8>> {
        let mut file = File::open(path)?;
        file.seek(SeekFrom::Start(from))?;
        let mut bytes = Vec::new();
        file.take(max as u64).read_to_end(&mut bytes)?;
        Ok(bytes)
    };
    read().unwrap_or_default()
}

/// A log's start and latest part; empty when there's no log.
pub fn read(path: &Path) -> ProcessLog {
    read_ends(path).unwrap_or_default()
}

fn read_ends(path: &Path) -> std::io::Result<ProcessLog> {
    let mut file = File::open(path)?;
    let len = file.metadata()?.len();
    if len <= READ_HEAD_BYTES + READ_TAIL_BYTES {
        let mut all = Vec::new();
        file.read_to_end(&mut all)?;
        return Ok(ProcessLog {
            head: String::from_utf8_lossy(&all).into_owned(),
            end: all.len() as u64,
            ..ProcessLog::default()
        });
    }
    let mut head = vec![0; READ_HEAD_BYTES as usize];
    file.read_exact(&mut head)?;
    file.seek(SeekFrom::Start(len - READ_TAIL_BYTES))?;
    let mut tail = Vec::new();
    file.read_to_end(&mut tail)?;
    Ok(ProcessLog {
        head: String::from_utf8_lossy(&head).into_owned(),
        tail: String::from_utf8_lossy(&tail).into_owned(),
        omitted: len - READ_HEAD_BYTES - READ_TAIL_BYTES,
        end: len,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writes_lazily_and_reads_back() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("processes/p.log");
        let mut log = LogWriter::new(path.clone());
        assert!(!path.exists());
        log.write(b"hello ");
        log.write(b"world\n");
        let read_back = read(&path);
        assert_eq!(read_back.head, "hello world\n");
        assert_eq!((read_back.omitted, read_back.end), (0, 12));
        assert_eq!(read(&dir.path().join("missing.log")).end, 0);
        assert_eq!(read_at(&path, 3, 5), b"lo wo");
        assert!(read_at(&dir.path().join("missing.log"), 0, 5).is_empty());
    }

    #[test]
    fn long_logs_read_back_both_ends() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("p.log");
        let mut bytes = vec![b'a'; (READ_HEAD_BYTES + READ_TAIL_BYTES) as usize];
        bytes.extend_from_slice(b"0123456789");
        bytes[0] = b'S';
        fs::write(&path, &bytes).unwrap();
        let log = read(&path);
        assert!(log.head.starts_with('S'));
        assert!(log.tail.ends_with("0123456789"));
        assert_eq!(log.omitted, 10);
        assert_eq!(log.end, bytes.len() as u64);
    }
}
