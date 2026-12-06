//! Folders dropped on Muon's Dock icon (or opened with it from Finder) open as
//! projects. macOS hands them over as `RunEvent::Opened` file URLs, also when
//! the drop started Muon, possibly before the window has loaded. So they wait
//! here until the window takes them; an event tells a running window to take
//! them now. Info.plist declares folders with `LSHandlerRank` None, so Muon
//! accepts them without ever becoming the default app for folders.

use std::sync::Mutex;

#[cfg(target_os = "macos")]
use tauri::{AppHandle, Emitter, Manager};

/// Must match `OPENED_FOLDERS_CHANNEL` in src/lib/api.ts.
#[cfg(target_os = "macos")]
const OPENED_FOLDERS_CHANNEL: &str = "muon://opened-folders";

/// Folders opened with Muon, until the window takes them.
#[derive(Default)]
pub struct OpenedFolders(Mutex<Vec<String>>);

impl OpenedFolders {
    pub fn take(&self) -> Vec<String> {
        std::mem::take(&mut *self.0.lock().expect("opened folders lock"))
    }
}

/// Keep the folders among `urls`, bring the window forward and tell it.
#[cfg(target_os = "macos")]
pub fn opened(app: &AppHandle, urls: &[tauri::Url]) {
    let folders: Vec<String> = urls
        .iter()
        .filter(|url| url.scheme() == "file")
        .filter_map(|url| url.to_file_path().ok())
        .filter(|path| path.is_dir())
        .filter_map(|path| path.to_str().map(str::to_owned))
        .collect();
    if folders.is_empty() {
        return;
    }
    app.state::<OpenedFolders>()
        .0
        .lock()
        .expect("opened folders lock")
        .extend(folders);
    if let Some(window) = app.get_window("main") {
        let _ = window.unminimize();
        let _ = window.show();
        let _ = window.set_focus();
    }
    if let Err(e) = app.emit(OPENED_FOLDERS_CHANNEL, ()) {
        tracing::warn!("couldn't tell the window about opened folders: {e}");
    }
}
