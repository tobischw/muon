//! uv, Astral's Python package runner. `uvx` runs MCP servers and tools
//! published on PyPI, such as `mcp-server-fetch`.
//!
//! Pinned to a release at least two weeks old. The sha256 values are the
//! release's own `sha256.sum` (also on each asset as `<file>.sha256`), checked
//! against GitHub's asset digests when pinned. To update: pick a newer
//! release, copy the four lines for these files from its `sha256.sum`, and
//! change `VERSION`. Old versions are removed after the new one installs.

use super::{Asset, RuntimeSpec};

const VERSION: &str = "0.13.9";

/// `{version}` and `{file}` are filled in. Astral's official releases.
const URL_TEMPLATE: &str = "https://github.com/astral-sh/uv/releases/download/{version}/{file}";

pub fn spec() -> RuntimeSpec {
    let asset = |target: &str, sha256: &str| Asset {
        target: target.into(),
        file: format!("uv-{target}.tar.gz"),
        sha256: sha256.into(),
    };
    RuntimeSpec {
        name: "uv".into(),
        version: VERSION.into(),
        binaries: vec!["uv".into(), "uvx".into()],
        url_template: URL_TEMPLATE.into(),
        assets: vec![
            asset(
                "aarch64-apple-darwin",
                "5aeca67f2283f75235de40d0bd9c0a5bbc5fce23b6d48b3bf9fa1b2db08382ca",
            ),
            asset(
                "x86_64-apple-darwin",
                "617a3211261b0fc739562f0071aa34e9739797c510208ede8e2977c30903d041",
            ),
            asset(
                "aarch64-unknown-linux-gnu",
                "0797542018e541a9288855df555c8077eed06f7a47d206362030480e8ecc9f3d",
            ),
            asset(
                "x86_64-unknown-linux-gnu",
                "a7fbaff2b9a271d85c1bdb540941090fd1ce011797b4abeb48e4dcd39c2471d5",
            ),
        ],
        // uvx keeps the packages it runs, and any Python it downloads, in
        // these folders, so deleting `~/.muon/runtimes` removes everything.
        // Only programs that use Muon's copy get them; a user's own uv keeps
        // its own cache.
        env: vec![
            ("UV_CACHE_DIR".into(), "uv-cache".into()),
            ("UV_PYTHON_INSTALL_DIR".into(), "uv-cache/python".into()),
        ],
    }
}
