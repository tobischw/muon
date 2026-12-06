//! Stamps the engine with its version (`src/build_info.rs`): the package version, plus the short
//! commit when built from a git checkout. The protocol fingerprint is muon-protocol's.

use std::path::Path;
use std::process::Command;

fn main() {
    // Without this, a build with no git checkout would rerun the script on every change.
    println!("cargo:rerun-if-changed=build.rs");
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
