//! The protocol handshake: the UI asks what the engine was built from, and offers a restart when
//! the engine is older than the UI (`pnpm dev:steady` reloads the UI on ⌘R, never the engine).
//!
//! Relaunching the same binary wouldn't help: the engine has to be rebuilt. `pnpm dev:steady`
//! runs `tools/dev-steady.mjs`, which sets `MUON_RESTART_FLAG` to a file path; creating that file
//! and quitting makes it run `tauri dev` again, which rebuilds the engine first.

use std::ffi::OsString;

use muon_core::build_info;
use muon_core::protocol::EngineInfo;
use tauri::{AppHandle, Wry};

const RESTART_FLAG: &str = "MUON_RESTART_FLAG";

fn restart_flag() -> Option<OsString> {
    std::env::var_os(RESTART_FLAG).filter(|path| !path.is_empty())
}

#[tauri::command]
pub fn engine_info() -> EngineInfo {
    EngineInfo {
        protocol: build_info::PROTOCOL.to_string(),
        version: build_info::VERSION.to_string(),
        can_restart: restart_flag().is_some(),
    }
}

/// Quits so the launcher rebuilds and reopens Muon.
#[tauri::command]
pub fn restart_app(app: AppHandle<Wry>) -> Result<(), String> {
    let flag =
        restart_flag().ok_or("Muon wasn't started with `pnpm dev:steady`: quit and reopen it")?;
    std::fs::write(&flag, b"").map_err(|e| format!("Couldn't ask the launcher to restart: {e}"))?;
    app.exit(0);
    Ok(())
}
