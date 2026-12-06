//! Stamps the protocol fingerprint (`build/protocol_fingerprint.rs`), which the UI compares with its
//! own to notice a stale engine. It reads no git state, so a commit doesn't rebuild the workspace.

#[path = "build/protocol_fingerprint.rs"]
mod protocol_fingerprint;

use std::path::Path;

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
}
