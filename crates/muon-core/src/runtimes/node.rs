//! Node.js, for extensions whose hooks or MCP servers are Node scripts, like
//! the bundled Guardrails. Only the `node` program is unpacked; npm and npx
//! are links into the archive's `lib/`, which Muon doesn't keep.
//!
//! Pinned to an LTS release at least two weeks old. The sha256 values are the
//! release's `SHASUMS256.txt`, whose signature was checked against a Node.js
//! release key listed in nodejs/node's README when pinned. To update: pick a
//! newer LTS release, verify its `SHASUMS256.txt.sig`, copy the four lines for
//! these files, and change `VERSION`. Old versions are removed after the new
//! one installs.

use super::{Asset, RuntimeSpec};

const VERSION: &str = "26.13.1";

/// `{version}` and `{file}` are filled in. The Node.js project's own downloads.
const URL_TEMPLATE: &str = "https://nodejs.org/dist/v{version}/{file}";

pub fn spec() -> RuntimeSpec {
    // Node names platforms its own way: `darwin-arm64`, `linux-x64`.
    let asset = |target: &str, platform: &str, sha256: &str| Asset {
        target: target.into(),
        file: format!("node-v{VERSION}-{platform}.tar.gz"),
        sha256: sha256.into(),
    };
    RuntimeSpec {
        name: "node".into(),
        version: VERSION.into(),
        binaries: vec!["node".into()],
        url_template: URL_TEMPLATE.into(),
        assets: vec![
            asset(
                "aarch64-apple-darwin",
                "darwin-arm64",
                "aec2514ea1ceb2ba52455e9ec65986f6749a06dd759e5db2a72e6889668c9735",
            ),
            asset(
                "x86_64-apple-darwin",
                "darwin-x64",
                "82bb96078a24ca50b9c9a38f2379e6be6d87171fcd400fc14c8934b3bce96e2f",
            ),
            asset(
                "aarch64-unknown-linux-gnu",
                "linux-arm64",
                "80a330b35415382878df18d41afbd106ea89bfb3be0087d6608e289a14c5cc7d",
            ),
            asset(
                "x86_64-unknown-linux-gnu",
                "linux-x64",
                "518674de2b621728a5e4486f5fb3b7d2900bb3cc4aa97969edaa463db99f9778",
            ),
        ],
        // Node keeps no cache of its own for running a script.
        env: Vec::new(),
    }
}
