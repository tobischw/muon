//! What this engine was built from, stamped by `build.rs`. The UI hashes the same protocol sources
//! when it's served; a different fingerprint means the UI is newer than the running engine (as
//! under `pnpm dev:steady`, which reloads the UI but not the engine) and needs a restart.

/// The protocol fingerprint (`build/protocol_fingerprint.rs`).
pub const PROTOCOL: &str = env!("MUON_PROTOCOL_FINGERPRINT");

/// The package version, plus `+<short commit>` when built from a git checkout.
pub const VERSION: &str = env!("MUON_BUILD_VERSION");

#[cfg(test)]
#[path = "../build/protocol_fingerprint.rs"]
mod protocol_fingerprint;

#[cfg(test)]
mod tests {
    use std::path::Path;

    use serde::Deserialize;

    use super::protocol_fingerprint::{fingerprint, protocol_files};

    /// The fixture `vite/protocol-fingerprint.test.ts` hashes too: both must reach `fingerprint`.
    #[derive(Deserialize)]
    struct Fixture {
        files: Vec<FixtureFile>,
        fingerprint: String,
    }

    #[derive(Deserialize)]
    struct FixtureFile {
        path: String,
        contents: String,
    }

    #[test]
    fn fingerprint_matches_the_shared_fixture() {
        let fixture: Fixture =
            serde_json::from_str(include_str!("../build/protocol_fingerprint.fixture.json"))
                .unwrap();
        let files: Vec<_> = fixture
            .files
            .into_iter()
            .map(|f| (f.path, f.contents.into_bytes()))
            .collect();
        assert_eq!(fingerprint(&files), fixture.fingerprint);
    }

    #[test]
    fn fingerprint_ignores_file_order_but_not_framing() {
        let a = ("a.rs".to_string(), b"xy".to_vec());
        let b = ("b.rs".to_string(), b"z".to_vec());
        assert_eq!(
            fingerprint(&[a.clone(), b.clone()]),
            fingerprint(&[b.clone(), a.clone()])
        );
        let moved = [
            ("a.rs".to_string(), b"x".to_vec()),
            ("b.rs".to_string(), b"yz".to_vec()),
        ];
        assert_ne!(fingerprint(&[a, b]), fingerprint(&moved));
    }

    #[test]
    fn the_stamped_fingerprint_is_of_the_current_sources() {
        let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        assert_eq!(super::PROTOCOL, fingerprint(&protocol_files(&src).unwrap()));
    }
}
