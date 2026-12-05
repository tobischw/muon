//! Downloading a runtime's archive, checking its sha256, and unpacking only
//! its programs into `<root>/<name>/<version>/`, which appears in one rename.

use std::fs;
use std::io::{Read, Write};
use std::path::{Component, Path, PathBuf};
use std::time::Duration;

use sha2::{Digest, Sha256};

use super::{Asset, Progress, RuntimeSpec};

/// Far above any runtime's archive (uv's is about 17 MB, Node's 58 MB);
/// guards the disk.
const MAX_ARCHIVE_BYTES: u64 = 256 * 1024 * 1024;
/// The same, for one unpacked program (Node's is about 150 MB).
const MAX_PROGRAM_BYTES: u64 = 256 * 1024 * 1024;
/// Progress is reported at most this often, by bytes, when the size is unknown.
const PROGRESS_STEP: u64 = 512 * 1024;
const STAGING_PREFIX: &str = ".staging-";

pub(super) fn client() -> reqwest::Client {
    reqwest::Client::builder()
        .user_agent(concat!("Muon/", env!("CARGO_PKG_VERSION")))
        .connect_timeout(Duration::from_secs(15))
        .read_timeout(Duration::from_secs(30))
        .build()
        .expect("HTTP client")
}

/// Download, verify and unpack `asset` of `spec`, then remove other versions.
pub(super) async fn install(
    client: &reqwest::Client,
    root: &Path,
    spec: &RuntimeSpec,
    asset: &Asset,
    url: &str,
    on_progress: &(dyn Fn(Progress) + Send + Sync),
) -> Result<(), String> {
    let runtime_dir = root.join(&spec.name);
    fs::create_dir_all(&runtime_dir)
        .map_err(|e| format!("Couldn't create {}: {e}", runtime_dir.display()))?;
    let staging = Staging::create(&runtime_dir)
        .map_err(|e| format!("Couldn't create a folder for {}: {e}", spec.name))?;
    let archive = staging.0.join(&asset.file);
    let name = format!("{} {}", spec.name, spec.version);
    download(client, url, &archive, on_progress)
        .await
        .map_err(|e| format!("Couldn't download {name}: {e}"))?;
    let actual = sha256_of(&archive).map_err(|e| format!("Couldn't read the download: {e}"))?;
    if !actual.eq_ignore_ascii_case(&asset.sha256) {
        return Err(format!(
            "The download of {name} doesn't match its published checksum, so it wasn't used \
             (expected sha256 {}, got {actual})",
            asset.sha256
        ));
    }
    let unpacked = staging.0.join("bin");
    extract(&archive, &spec.binaries, &unpacked)?;
    let target = runtime_dir.join(&spec.version);
    if let Err(e) = fs::rename(&unpacked, &target) {
        // Another Muon finished first; its copy is as good as ours.
        if !target.is_dir() {
            return Err(format!("Couldn't install {name}: {e}"));
        }
    }
    remove_other_versions(&runtime_dir, &spec.version);
    Ok(())
}

async fn download(
    client: &reqwest::Client,
    url: &str,
    to: &Path,
    on_progress: &(dyn Fn(Progress) + Send + Sync),
) -> Result<(), String> {
    let mut response = client
        .get(url)
        .send()
        .await
        .and_then(|r| r.error_for_status())
        .map_err(describe)?;
    let total = response.content_length().unwrap_or(0);
    if total > MAX_ARCHIVE_BYTES {
        return Err(format!("it's unexpectedly large ({total} bytes)"));
    }
    let mut file = fs::File::create(to).map_err(|e| e.to_string())?;
    let mut received = 0u64;
    let mut reported = 0u64;
    on_progress(Progress { received, total });
    while let Some(chunk) = response.chunk().await.map_err(describe)? {
        received += chunk.len() as u64;
        if received > MAX_ARCHIVE_BYTES {
            return Err("it's unexpectedly large".into());
        }
        file.write_all(&chunk).map_err(|e| e.to_string())?;
        let step = if total > 0 {
            total / 100
        } else {
            PROGRESS_STEP
        };
        if received - reported >= step.max(1) {
            reported = received;
            on_progress(Progress { received, total });
        }
    }
    file.sync_all().map_err(|e| e.to_string())?;
    on_progress(Progress { received, total });
    Ok(())
}

/// Plain words for the usual failures: offline, a timeout, a bad status.
fn describe(error: reqwest::Error) -> String {
    if error.is_connect() {
        "Muon couldn't connect. Check your internet connection".into()
    } else if error.is_timeout() {
        "the connection timed out".into()
    } else if let Some(status) = error.status() {
        format!("the server answered {status}")
    } else {
        error.to_string()
    }
}

pub(super) fn sha256_of(path: &Path) -> std::io::Result<String> {
    let mut file = fs::File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buffer = vec![0u8; 64 * 1024];
    loop {
        let n = file.read(&mut buffer)?;
        if n == 0 {
            break;
        }
        hasher.update(&buffer[..n]);
    }
    Ok(format!("{:x}", hasher.finalize()))
}

/// Unpack only the regular files named `binaries` from a `.tar.gz`, at the
/// top level, one folder down (`uv-<target>/uvx`) or in that folder's `bin`
/// (`node-v<version>-<platform>/bin/node`), into `into`, executable.
/// Links, devices and every other file are skipped, so the archive can't
/// write anywhere else; a path that tries to leave it is refused outright.
pub(super) fn extract(archive: &Path, binaries: &[String], into: &Path) -> Result<(), String> {
    let refuse = |why: String| format!("The archive can't be used: {why}");
    let file = fs::File::open(archive).map_err(|e| refuse(e.to_string()))?;
    let mut tar = tar::Archive::new(flate2::read::GzDecoder::new(file));
    fs::create_dir_all(into).map_err(|e| refuse(e.to_string()))?;
    let mut found: Vec<&str> = Vec::new();
    for entry in tar.entries().map_err(|e| refuse(e.to_string()))? {
        let mut entry = entry.map_err(|e| refuse(e.to_string()))?;
        let path = entry
            .path()
            .map_err(|e| refuse(e.to_string()))?
            .into_owned();
        if !path.components().all(|c| matches!(c, Component::Normal(_))) {
            return Err(refuse(format!("{} leaves the archive", path.display())));
        }
        let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        let wanted = binaries.iter().find(|b| *b == name);
        let Some(binary) =
            wanted.filter(|_| is_program_place(&path) && entry.header().entry_type().is_file())
        else {
            continue;
        };
        if entry.size() > MAX_PROGRAM_BYTES {
            return Err(refuse(format!("{binary} is unexpectedly large")));
        }
        write_program(&mut entry, &into.join(binary)).map_err(|e| refuse(e.to_string()))?;
        found.push(binary);
    }
    match binaries.iter().find(|b| !found.contains(&b.as_str())) {
        Some(missing) => Err(refuse(format!("it has no {missing}"))),
        None => Ok(()),
    }
}

/// Where an archive keeps its programs: `<name>`, `<folder>/<name>` or
/// `<folder>/bin/<name>`.
fn is_program_place(path: &Path) -> bool {
    let parts: Vec<_> = path.components().collect();
    match parts.len() {
        1 | 2 => true,
        3 => parts[1].as_os_str() == "bin",
        _ => false,
    }
}

fn write_program(from: &mut impl Read, to: &Path) -> std::io::Result<()> {
    use std::os::unix::fs::OpenOptionsExt;
    let mut file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o755)
        .open(to)?;
    std::io::copy(&mut from.take(MAX_PROGRAM_BYTES), &mut file)?;
    file.sync_all()
}

/// A folder to download and unpack into, removed when dropped.
struct Staging(PathBuf);

impl Staging {
    fn create(runtime_dir: &Path) -> std::io::Result<Self> {
        let dir = runtime_dir.join(format!("{STAGING_PREFIX}{}", uuid::Uuid::new_v4()));
        fs::create_dir(&dir)?;
        Ok(Self(dir))
    }
}

impl Drop for Staging {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// Versions left from before an update, and staging folders a crash left.
fn remove_other_versions(runtime_dir: &Path, keep: &str) {
    let Ok(entries) = fs::read_dir(runtime_dir) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let name = name.to_string_lossy();
        // Staging folders are in use by this or another install; each goes when dropped.
        if name == keep || name.starts_with(STAGING_PREFIX) {
            continue;
        }
        let _ = fs::remove_dir_all(entry.path());
    }
}
