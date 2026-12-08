//! Tauri shell around `muon-core`: wires the hub's events to the window and
//! exposes the hub's and engine's methods as commands. No product logic lives here.

mod avatar_scheme;
mod browser;
mod commands;
#[cfg(target_os = "macos")]
mod dock;
mod extension_scheme;
mod handshake;
mod join_links;
mod opened_folders;
mod menu;
mod navigation;
mod popout;
mod preview_scheme;
mod shell_env;

use std::path::PathBuf;
use std::sync::Arc;

use muon_core::protocol::EngineEvent;
use muon_core::runners::{DesktopHost, Hub};
use muon_core::{Envelope, EventSink, Store};
use tauri::{AppHandle, Emitter, Manager};

/// Must match `EVENT_CHANNEL` in src/lib/api.ts.
const EVENT_CHANNEL: &str = "muon://event";
/// Engine-wide events (`EngineEvent`), such as `modelsChanged`.
const ENGINE_EVENT_CHANNEL: &str = "muon://engine-event";

struct WindowSink(AppHandle);

impl EventSink for WindowSink {
    fn emit(&self, envelope: &Envelope) {
        if let Err(e) = self.0.emit(EVENT_CHANNEL, envelope) {
            tracing::warn!("failed to deliver event: {e}");
        }
    }

    fn engine_event(&self, event: &EngineEvent) {
        if let Err(e) = self.0.emit(ENGINE_EVENT_CHANNEL, event) {
            tracing::warn!("failed to deliver engine event: {e}");
        }
    }
}

/// The extensions bundled with the app (`bundle.resources`), the built-in
/// providers among them. Without a resource folder, none load.
fn bundled_extensions(app: &tauri::App) -> PathBuf {
    match app.path().resource_dir() {
        Ok(dir) => dir.join("extensions"),
        Err(e) => {
            tracing::error!("no resource folder: {e}");
            PathBuf::from("resources/extensions")
        }
    }
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into()),
        )
        .init();
    // Apps launched from Finder get a minimal PATH; agents need the user's.
    shell_env::adopt_login_path();

    tauri::Builder::default()
        .manage(join_links::JoinLinks::default())
        .manage(opened_folders::OpenedFolders::default())
        .plugin(navigation::guard())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_process::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .register_asynchronous_uri_scheme_protocol(
            extension_scheme::SCHEME,
            extension_scheme::handle,
        )
        .register_asynchronous_uri_scheme_protocol(preview_scheme::SCHEME, preview_scheme::handle)
        .register_asynchronous_uri_scheme_protocol(avatar_scheme::SCHEME, avatar_scheme::handle)
        .menu(menu::build)
        .on_menu_event(menu::on_event)
        .setup(|app| {
            let sink: Arc<dyn EventSink> = Arc::new(WindowSink(app.handle().clone()));
            #[cfg(target_os = "macos")]
            let (sink, dock) = dock::observe(sink);
            let extensions = bundled_extensions(app);
            // Threads go through the hub to their runner; engine-wide calls
            // (settings, providers, extensions) go to the local engine.
            let hub = tauri::async_runtime::block_on(async {
                Hub::open(Store::default_root(), extensions, sink)
            })?;
            #[cfg(target_os = "macos")]
            dock.install(app.handle(), hub.local().clone());
            // Sharing a project from this Mac serves it from here (docs/multiplayer/),
            // and keeps the Mac awake while people use it.
            let desktop = DesktopHost::new(hub.clone()).keeping_awake();
            tauri::async_runtime::block_on(async {
                if let Err(e) = desktop.resume().await {
                    tracing::warn!("couldn't serve the shared projects again: {e:#}");
                }
                if let Some(chamber) = desktop.chamber().await {
                    hub.seed_local_shares(&chamber);
                }
            });
            app.manage(hub.local().clone());
            app.manage(hub);
            app.manage(desktop);
            Ok(())
        })
        .on_window_event(|window, event| {
            // Pop-outs close for real; the main window keeps what they showed.
            if popout::is_popout(window.label()) {
                if let tauri::WindowEvent::Destroyed = event {
                    // Nothing it showed needs watching any more.
                    let engine = window.state::<muon_core::Engine>().inner().clone();
                    let label = window.label().to_owned();
                    tauri::async_runtime::spawn_blocking(move || {
                        engine.watch_files(&label, Vec::new(), Vec::new())
                    });
                }
                popout::on_window_event(window, event);
                return;
            }
            // On macOS, closing the main window only hides it: agents keep working
            // and notifications still arrive. ⌘Q quits; the Dock icon reopens.
            #[cfg(target_os = "macos")]
            if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                api.prevent_close();
                let _ = window.hide();
            }
        })
        .invoke_handler(commands::handler())
        .build(tauri::generate_context!())
        .expect("error while building Muon")
        .run(|app, event| match event {
            #[cfg(target_os = "macos")]
            tauri::RunEvent::Reopen { .. } => {
                // The window, not `get_webview_window`: with browser pages in it,
                // the window holds several webviews and is no longer a "webview window".
                if let Some(window) = app.get_window("main") {
                    let _ = window.show();
                    let _ = window.set_focus();
                }
            }
            // `muon://join#…` links (docs/multiplayer/ux.md §4), and folders dropped on the Dock icon.
            #[cfg(target_os = "macos")]
            tauri::RunEvent::Opened { urls } => {
                join_links::opened(app, &urls);
                opened_folders::opened(app, &urls);
            }
            tauri::RunEvent::Exit => {
                tauri::async_runtime::block_on(app.state::<DesktopHost>().shutdown());
                app.state::<Hub>().shutdown();
            }
            _ => {}
        });
}
