//! `muon://join#…` invite links the system opens Muon with
//! (docs/multiplayer/ux.md §4). macOS hands them over as `RunEvent::Opened`,
//! also when the link started Muon, possibly before the window has loaded.
//! So the newest link waits here until the window takes it; an event tells
//! a window that's already running to take it now. Everything else opened
//! is ignored, and nothing joins until the person clicks Join.

use std::sync::Mutex;

#[cfg(target_os = "macos")]
use muon_core::chamber::invites;
#[cfg(target_os = "macos")]
use tauri::{AppHandle, Emitter, Manager};

/// Must match `JOIN_LINK_CHANNEL` in src/lib/api.ts.
#[cfg(target_os = "macos")]
const JOIN_LINK_CHANNEL: &str = "muon://join-link";

/// The join link opened last, until the window takes it.
#[derive(Default)]
pub struct JoinLinks(Mutex<Option<String>>);

impl JoinLinks {
    pub fn take(&self) -> Option<String> {
        self.0.lock().expect("join links lock").take()
    }
}

/// URLs macOS opened Muon with: keep the last join link, bring the window
/// forward and tell it.
#[cfg(target_os = "macos")]
pub fn opened(app: &AppHandle, urls: &[tauri::Url]) {
    let Some(link) = urls
        .iter()
        .rev()
        .find_map(|url| invites::join_link(url.as_str()))
    else {
        // Files and folders are opened_folders.rs's.
        let others = urls.iter().filter(|url| url.scheme() != "file").count();
        if others > 0 {
            tracing::info!("ignored {others} opened URL(s) that aren't invite links");
        }
        return;
    };
    *app.state::<JoinLinks>().0.lock().expect("join links lock") = Some(link);
    if let Some(window) = app.get_window("main") {
        let _ = window.unminimize();
        let _ = window.show();
        let _ = window.set_focus();
    }
    if let Err(e) = app.emit(JOIN_LINK_CHANNEL, ()) {
        tracing::warn!("couldn't tell the window about a join link: {e}");
    }
}
