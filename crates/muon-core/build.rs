//! Stamps the engine with what it was built from (`src/build_info.rs`): the protocol fingerprint,
//! which the UI compares with its own to notice a stale engine, and a version string.

#[path = "build/protocol_fingerprint.rs"]
mod protocol_fingerprint;

use std::path::Path;
use std::process::Command;

fn main() {
    let src = Path::new("src");
    let files = protocol_fingerprint::protocol_files(src).expect("read the protocol sources");
    println!(
        "cargo:rustc-env=MUON_PROTOCOL_FINGERPRINT={}",
        protocol_fingerprint::fingerprint(&files)
    );
    println!("cargo:rerun-if-changed=build/protocol_fingerprint.rs");
    println!("cargo:rerun-if-changed=src/protocol.rs");
    // Watching a path that doesn't exist would rerun this script on every build.
    if src.join("protocol").is_dir() {
        println!("cargo:rerun-if-changed=src/protocol");
    }

    let package = env!("CARGO_PKG_VERSION");
    let version = match git_short_sha() {
        Some(sha) => format!("{package}+{sha}"),
        None => package.to_string(),
    };
    println!("cargo:rustc-env=MUON_BUILD_VERSION={version}");
}

/// The checkout's short commit, when building from a git checkout with git installed.
fn git_short_sha() -> Option<String> {
    let git = Path::new("../../.git");
    if !git.exists() {
        return None;
    }
    for watched in ["HEAD", "logs/HEAD"] {
        if git.join(watched).exists() {
            println!("cargo:rerun-if-changed=../../.git/{watched}");
        }
    }
    let output = Command::new("git")
        .args(["-C", "../..", "rev-parse", "--short", "HEAD"])
        .output()
        .ok()
        .filter(|o| o.status.success())?;
    let sha = String::from_utf8(output.stdout).ok()?.trim().to_string();
    (!sha.is_empty()).then_some(sha)
}
