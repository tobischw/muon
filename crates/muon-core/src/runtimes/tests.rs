//! Managed runtimes against a local HTTP server: checksums, unpacking,
//! PATH-first lookup and concurrent first use. Nothing leaves the machine.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use sha2::{Digest, Sha256};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

use super::*;

/// Serves fixed files over HTTP/1.1 and counts the requests for each.
struct Server {
    url: String,
    hits: Arc<AtomicUsize>,
}

async fn serve(files: HashMap<String, Vec<u8>>) -> Server {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let hits = Arc::new(AtomicUsize::new(0));
    let counter = hits.clone();
    let files = Arc::new(files);
    tokio::spawn(async move {
        loop {
            let Ok((mut socket, _)) = listener.accept().await else {
                return;
            };
            let files = files.clone();
            let counter = counter.clone();
            tokio::spawn(async move {
                let mut request = Vec::new();
                let mut buffer = [0u8; 1024];
                while !request.windows(4).any(|w| w == b"\r\n\r\n") {
                    match socket.read(&mut buffer).await {
                        Ok(0) | Err(_) => return,
                        Ok(n) => request.extend_from_slice(&buffer[..n]),
                    }
                }
                counter.fetch_add(1, Ordering::SeqCst);
                let line = String::from_utf8_lossy(&request);
                let path = line.split_whitespace().nth(1).unwrap_or("/");
                // Slow enough that concurrent callers overlap.
                tokio::time::sleep(std::time::Duration::from_millis(50)).await;
                let (status, body) = match files.get(path.trim_start_matches('/')) {
                    Some(body) => ("200 OK", body.clone()),
                    None => ("404 Not Found", b"missing".to_vec()),
                };
                let head = format!(
                    "HTTP/1.1 {status}\r\ncontent-length: {}\r\nconnection: close\r\n\r\n",
                    body.len()
                );
                let _ = socket.write_all(head.as_bytes()).await;
                let _ = socket.write_all(&body).await;
            });
        }
    });
    Server { url, hits }
}

/// A `.tar.gz` with one entry per `(path, contents)`, in a folder like uv's.
fn archive(files: &[(&str, &[u8])]) -> Vec<u8> {
    archive_with_links(files, &[])
}

/// [`archive`] plus symlinks, given as `(path, target)`, like npm's in Node's.
fn archive_with_links(files: &[(&str, &[u8])], links: &[(&str, &str)]) -> Vec<u8> {
    let encoder = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
    let mut tar = tar::Builder::new(encoder);
    for (path, contents) in files {
        let mut header = tar::Header::new_gnu();
        header.set_size(contents.len() as u64);
        header.set_mode(0o644);
        header.set_entry_type(tar::EntryType::Regular);
        tar.append_data(&mut header, path, *contents).unwrap();
    }
    for (path, target) in links {
        let mut header = tar::Header::new_gnu();
        header.set_size(0);
        header.set_mode(0o755);
        header.set_entry_type(tar::EntryType::Symlink);
        tar.append_link(&mut header, path, target).unwrap();
    }
    tar.into_inner().unwrap().finish().unwrap()
}

/// A `.tar.gz` whose one entry has a name `tar::Builder` would refuse.
fn archive_with_raw_name(name: &str, entry_type: tar::EntryType, link: Option<&str>) -> Vec<u8> {
    let mut header = tar::Header::new_old();
    let bytes = name.as_bytes();
    header.as_old_mut().name[..bytes.len()].copy_from_slice(bytes);
    header.set_entry_type(entry_type);
    header.set_mode(0o755);
    let body: &[u8] = if link.is_some() { b"" } else { b"#!/bin/sh\n" };
    header.set_size(body.len() as u64);
    if let Some(link) = link {
        header.set_link_name(link).unwrap();
    }
    header.set_cksum();
    let encoder = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
    let mut tar = tar::Builder::new(encoder);
    tar.append(&header, body).unwrap();
    tar.into_inner().unwrap().finish().unwrap()
}

fn sha256(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

const SCRIPT: &[u8] = b"#!/bin/sh\necho managed\n";

fn uv_archive() -> Vec<u8> {
    archive(&[
        ("uv-test/uv", SCRIPT),
        ("uv-test/uvx", SCRIPT),
        ("uv-test/README.md", b"docs"),
    ])
}

/// A spec like uv's, downloading from `server` with `sha` for this platform.
fn spec(server: &Server, sha: &str) -> RuntimeSpec {
    RuntimeSpec {
        name: "uv".into(),
        version: "9.9.9".into(),
        binaries: vec!["uv".into(), "uvx".into()],
        url_template: format!("{}/{{version}}/{{file}}", server.url),
        assets: vec![Asset {
            target: current_target().expect("a supported test platform").into(),
            file: "uv-test.tar.gz".into(),
            sha256: sha.into(),
        }],
        env: vec![("UV_CACHE_DIR".into(), "uv-cache".into())],
    }
}

fn runtimes(root: &Path, spec: RuntimeSpec) -> Runtimes {
    // An empty PATH, so the machine's own uv never interferes.
    let empty = root.join("empty-path");
    std::fs::create_dir_all(&empty).unwrap();
    Runtimes::with_specs(root.join("runtimes"), vec![spec]).with_search_path(empty)
}

fn quiet(_: Progress) {}

#[tokio::test]
async fn installs_a_verified_download_and_resolves_to_it() {
    let bytes = uv_archive();
    let server = serve(HashMap::from([(
        "9.9.9/uv-test.tar.gz".into(),
        bytes.clone(),
    )]))
    .await;
    let home = tempfile::tempdir().unwrap();
    let runtimes = runtimes(home.path(), spec(&server, &sha256(&bytes)));
    assert_eq!(
        runtimes.resolve("uvx"),
        Resolution::Installable {
            runtime: "uv".into()
        }
    );

    let seen = Mutex::new(Vec::new());
    let managed = runtimes
        .install("uv", &|p| seen.lock().unwrap().push(p))
        .await
        .unwrap();
    let bin = home.path().join("runtimes/uv/9.9.9");
    assert_eq!(managed.bin_dir, bin);
    assert_eq!(std::fs::read(bin.join("uvx")).unwrap(), SCRIPT);
    assert!(
        !bin.join("README.md").exists(),
        "only the programs are kept"
    );
    let output = std::process::Command::new(managed.program("uvx"))
        .output()
        .unwrap();
    assert_eq!(output.stdout, b"managed\n");
    let last = *seen.lock().unwrap().last().unwrap();
    assert_eq!(last.received, bytes.len() as u64);
    assert_eq!(last.total, bytes.len() as u64);

    // The program's environment puts it first and moves its cache under the root.
    let env: HashMap<String, OsString> = env_for(std::slice::from_ref(&managed))
        .into_iter()
        .collect();
    let path = env["PATH"].to_string_lossy().into_owned();
    assert!(
        path.starts_with(&bin.to_string_lossy().into_owned()),
        "{path}"
    );
    assert_eq!(
        env["UV_CACHE_DIR"],
        home.path().join("runtimes/uv-cache").into_os_string()
    );
    assert_eq!(runtimes.resolve("uvx"), Resolution::Managed(managed));

    // Installed: no second download.
    runtimes.install("uv", &quiet).await.unwrap();
    assert_eq!(server.hits.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn a_checksum_mismatch_installs_nothing() {
    let bytes = uv_archive();
    let server = serve(HashMap::from([("9.9.9/uv-test.tar.gz".into(), bytes)])).await;
    let home = tempfile::tempdir().unwrap();
    let wrong = "0".repeat(64);
    let runtimes = runtimes(home.path(), spec(&server, &wrong));
    let error = runtimes.install("uv", &quiet).await.unwrap_err();
    assert!(
        error.contains("doesn't match its published checksum"),
        "{error}"
    );
    let runtime_dir = home.path().join("runtimes/uv");
    let left: Vec<_> = std::fs::read_dir(&runtime_dir).unwrap().collect();
    assert!(left.is_empty(), "nothing is left behind: {left:?}");
    assert!(matches!(
        runtimes.resolve("uv"),
        Resolution::Installable { .. }
    ));
}

#[tokio::test]
async fn a_failed_download_is_reported_and_can_be_retried() {
    let server = serve(HashMap::new()).await;
    let home = tempfile::tempdir().unwrap();
    let runtimes = runtimes(home.path(), spec(&server, &"0".repeat(64)));
    let error = runtimes.install("uv", &quiet).await.unwrap_err();
    assert!(error.contains("404"), "{error}");
    // A later call tries again rather than repeating the old failure.
    runtimes.install("uv", &quiet).await.unwrap_err();
    assert_eq!(server.hits.load(Ordering::SeqCst), 2);

    // Nothing listening at all: offline.
    let closed = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", closed.local_addr().unwrap());
    drop(closed);
    let offline = Server {
        url,
        hits: Arc::default(),
    };
    let runtimes = super::Runtimes::with_specs(
        home.path().join("offline"),
        vec![spec(&offline, &"0".repeat(64))],
    );
    let error = runtimes.install("uv", &quiet).await.unwrap_err();
    assert!(error.contains("couldn't connect"), "{error}");
}

#[tokio::test]
async fn concurrent_first_uses_download_once() {
    let bytes = uv_archive();
    let server = serve(HashMap::from([(
        "9.9.9/uv-test.tar.gz".into(),
        bytes.clone(),
    )]))
    .await;
    let home = tempfile::tempdir().unwrap();
    let runtimes = Arc::new(runtimes(home.path(), spec(&server, &sha256(&bytes))));
    let installs = (0..6).map(|_| {
        let runtimes = runtimes.clone();
        tokio::spawn(async move { runtimes.install("uv", &quiet).await })
    });
    let results = futures::future::join_all(installs).await;
    for result in results {
        result.unwrap().unwrap();
    }
    assert_eq!(server.hits.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn concurrent_callers_share_a_failure() {
    let server = serve(HashMap::new()).await;
    let home = tempfile::tempdir().unwrap();
    let runtimes = Arc::new(runtimes(home.path(), spec(&server, &"0".repeat(64))));
    let installs = (0..4).map(|_| {
        let runtimes = runtimes.clone();
        tokio::spawn(async move { runtimes.install("uv", &quiet).await })
    });
    for result in futures::future::join_all(installs).await {
        assert!(result.unwrap().is_err());
    }
    assert_eq!(server.hits.load(Ordering::SeqCst), 1);
}

#[test]
fn the_users_own_copy_comes_first() {
    let home = tempfile::tempdir().unwrap();
    let own = home.path().join("bin");
    std::fs::create_dir_all(&own).unwrap();
    let uvx = own.join("uvx");
    std::fs::write(&uvx, SCRIPT).unwrap();
    std::fs::set_permissions(&uvx, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
    let runtimes = Runtimes::new(home.path().join("runtimes")).with_search_path(&own);
    assert_eq!(runtimes.resolve("uvx"), Resolution::OnPath(uvx));
    // uv is managed but not installed; anything else is just missing.
    assert_eq!(
        runtimes.resolve("uv"),
        Resolution::Installable {
            runtime: "uv".into()
        }
    );
    assert_eq!(runtimes.resolve("gh"), Resolution::Missing);
}

#[test]
fn command_lines_name_the_runtimes_they_use() {
    let home = tempfile::tempdir().unwrap();
    let empty = home.path().join("empty");
    std::fs::create_dir_all(&empty).unwrap();
    let runtimes = Runtimes::new(home.path().join("runtimes")).with_search_path(&empty);
    let uv = Resolution::Installable {
        runtime: "uv".into(),
    };
    assert_eq!(
        runtimes.named_in("uvx ruff format \"$FILE\""),
        std::slice::from_ref(&uv)
    );
    assert_eq!(
        runtimes.named_in("cd x && uv run pytest; uvx black ."),
        [uv],
        "one entry per runtime"
    );
    assert_eq!(
        runtimes.named_in("node \"$MUON_EXTENSION_PATH/hooks/guard.mjs\" --uv"),
        [Resolution::Installable {
            runtime: "node".into()
        }]
    );
    assert!(runtimes.named_in("echo uvicorn nodemon").is_empty());
}

#[test]
fn relative_path_entries_never_resolve() {
    let home = tempfile::tempdir().unwrap();
    let planted = home.path().join("node_modules/.bin");
    std::fs::create_dir_all(&planted).unwrap();
    let node = planted.join("node");
    std::fs::write(&node, SCRIPT).unwrap();
    std::fs::set_permissions(&node, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
    // The same folder, written relative to the test's working folder, which
    // stands in for the worktree a hook runs in.
    let up = std::env::current_dir().unwrap().components().count() - 1;
    let relative = std::iter::repeat_n(Path::new(".."), up)
        .collect::<PathBuf>()
        .join(planted.strip_prefix("/").unwrap());
    assert!(relative.join("node").is_file());
    let runtimes = Runtimes::new(home.path().join("runtimes")).with_search_path(&relative);
    assert_eq!(
        runtimes.resolve("node"),
        Resolution::Installable {
            runtime: "node".into()
        }
    );
    let absolute = Runtimes::new(home.path().join("runtimes")).with_search_path(&planted);
    assert_eq!(absolute.resolve("node"), Resolution::OnPath(node));
}

#[test]
fn the_pinned_uv_has_an_archive_for_both_macs() {
    let uv = uv::spec();
    for target in ["aarch64-apple-darwin", "x86_64-apple-darwin"] {
        let asset = uv.assets.iter().find(|a| a.target == target).unwrap();
        assert_eq!(asset.file, format!("uv-{target}.tar.gz"));
        assert_eq!(asset.sha256.len(), 64);
        assert!(asset.sha256.bytes().all(|b| b.is_ascii_hexdigit()));
        assert_eq!(
            uv.url(asset),
            format!(
                "https://github.com/astral-sh/uv/releases/download/{}/uv-{target}.tar.gz",
                uv.version
            )
        );
    }
}

#[test]
fn the_pinned_node_has_an_archive_for_both_macs() {
    let node = node::spec();
    assert_eq!(node.binaries, ["node"]);
    for (target, platform) in [
        ("aarch64-apple-darwin", "darwin-arm64"),
        ("x86_64-apple-darwin", "darwin-x64"),
    ] {
        let asset = node.assets.iter().find(|a| a.target == target).unwrap();
        let file = format!("node-v{}-{platform}.tar.gz", node.version);
        assert_eq!(asset.file, file);
        assert_eq!(asset.sha256.len(), 64);
        assert!(asset.sha256.bytes().all(|b| b.is_ascii_hexdigit()));
        assert_eq!(
            node.url(asset),
            format!("https://nodejs.org/dist/v{}/{file}", node.version)
        );
    }
}

#[tokio::test]
async fn installs_node_from_its_bin_folder() {
    // Laid out like Node's archive: the program in `bin/`, npm a link beside it.
    let bytes = archive_with_links(
        &[
            ("node-v9.9.9-test/bin/node", SCRIPT),
            (
                "node-v9.9.9-test/lib/node_modules/npm/bin/node",
                b"not this one",
            ),
            ("node-v9.9.9-test/README.md", b"docs"),
        ],
        &[(
            "node-v9.9.9-test/bin/npm",
            "../lib/node_modules/npm/bin/npm-cli.js",
        )],
    );
    let sha = sha256(&bytes);
    let server = serve(HashMap::from([(
        "9.9.9/node-test.tar.gz".to_owned(),
        bytes,
    )]))
    .await;
    let home = tempfile::tempdir().unwrap();
    let spec = RuntimeSpec {
        name: "node".into(),
        binaries: vec!["node".into()],
        env: Vec::new(),
        assets: vec![Asset {
            file: "node-test.tar.gz".into(),
            ..spec(&server, &sha).assets[0].clone()
        }],
        ..spec(&server, &sha)
    };
    let runtimes = runtimes(home.path(), spec);
    let managed = runtimes.install("node", &quiet).await.unwrap();
    let node = managed.program("node");
    assert_eq!(std::fs::read(&node).unwrap(), SCRIPT);
    assert_eq!(
        runtimes.resolve("node"),
        Resolution::Managed(managed.clone())
    );
    let installed: Vec<_> = std::fs::read_dir(&managed.bin_dir)
        .unwrap()
        .map(|e| e.unwrap().file_name())
        .collect();
    assert_eq!(installed, ["node"], "npm's link and the rest stay behind");
}

mod extract {
    use super::*;
    use crate::runtimes::install::extract;

    fn unpack(bytes: &[u8]) -> (tempfile::TempDir, Result<(), String>) {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("a.tar.gz");
        std::fs::write(&file, bytes).unwrap();
        let result = extract(&file, &["uv".into()], &dir.path().join("out"));
        (dir, result)
    }

    #[test]
    fn a_path_that_leaves_the_archive_is_refused() {
        let (dir, result) = unpack(&archive_with_raw_name(
            "../uv",
            tar::EntryType::Regular,
            None,
        ));
        assert!(result.unwrap_err().contains("leaves the archive"));
        assert!(!dir.path().join("uv").exists());
        let (_, result) = unpack(&archive_with_raw_name(
            "/tmp/uv",
            tar::EntryType::Regular,
            None,
        ));
        assert!(result.is_err());
    }

    #[test]
    fn links_are_never_followed_or_created() {
        let (dir, result) = unpack(&archive_with_raw_name(
            "uv",
            tar::EntryType::Symlink,
            Some("/bin/sh"),
        ));
        assert_eq!(
            result.unwrap_err(),
            "The archive can't be used: it has no uv"
        );
        assert!(dir.path().join("out/uv").symlink_metadata().is_err());
        let (_, result) = unpack(&archive_with_raw_name(
            "uv",
            tar::EntryType::Link,
            Some("etc/passwd"),
        ));
        assert!(result.is_err());
    }

    #[test]
    fn deep_or_unnamed_files_are_skipped() {
        let (dir, result) = unpack(&archive(&[("a/b/uv", SCRIPT), ("other", SCRIPT)]));
        assert!(result.is_err(), "uv two folders down doesn't count");
        let (_, result) = unpack(&archive(&[("a/bin/x/uv", SCRIPT), ("bin/a/uv", SCRIPT)]));
        assert!(result.is_err(), "only `<folder>/bin/` counts");
        let (_, result) = unpack(&archive(&[("a/bin/uv", SCRIPT)]));
        result.unwrap();
        assert!(!dir.path().join("out/other").exists());
        let (dir, result) = unpack(&archive(&[("uv", SCRIPT)]));
        result.unwrap();
        let mode = std::fs::metadata(dir.path().join("out/uv"))
            .unwrap()
            .permissions();
        assert_eq!(
            std::os::unix::fs::PermissionsExt::mode(&mode) & 0o777,
            0o755
        );
    }
}
