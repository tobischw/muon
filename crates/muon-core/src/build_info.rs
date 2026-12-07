//! What this engine was built from, stamped by the build scripts. The UI hashes the same protocol
//! sources when it's served; a different fingerprint means the UI is newer than the running engine
//! (as under `pnpm dev:steady`, which reloads the UI but not the engine) and needs a restart.

/// The protocol fingerprint (`muon_protocol::FINGERPRINT`).
pub const PROTOCOL: &str = muon_protocol::FINGERPRINT;

/// The package version, plus `+<short commit>` when built from a git checkout.
pub const VERSION: &str = env!("MUON_BUILD_VERSION");

/// What this Muon calls itself in Chamber handshakes.
pub fn software() -> String {
    format!("Muon {VERSION}")
}
