//! The macOS menu bar. There's deliberately no "Close Window" item: ⌘W closes
//! the current tab in the app, and the window's close button hides Muon.
//!
//! "Settings…" and "Command Palette…" are real menu items so their shortcuts
//! work everywhere, even where key events never reach the app's own handlers.
//! Commands go to the window in front, the main window or a pop-out, except
//! those about the whole app, which the main window shows.

use tauri::menu::{Menu, MenuEvent, MenuItem, PredefinedMenuItem, Submenu};
use tauri::{AppHandle, Emitter, Manager, Runtime};

/// Must match MENU_COMMAND in src/app/use-shortcuts.ts.
const MENU_COMMAND: &str = "muon://menu-command";
/// The browser panel's keys, menu items so they also work while its page has
/// the keyboard. Must match BROWSER_MENU_COMMANDS in src/features/browser/shortcuts.ts.
const BROWSER_COMMANDS: [(&str, &str, &str); 4] = [
    ("browserAddress", "Open Location…", "CmdOrCtrl+L"),
    ("browserReload", "Reload Page", "CmdOrCtrl+R"),
    ("browserBack", "Back", "CmdOrCtrl+["),
    ("browserForward", "Forward", "CmdOrCtrl+]"),
];
const APP_COMMANDS: &[&str] = &["palette", "settings", "checkForUpdates"];
/// About the whole app: the main window shows them, whichever window is in front.
const MAIN_WINDOW_COMMANDS: &[&str] = &["settings", "checkForUpdates"];
const MAIN: &str = "main";
/// Typing an address needs the keyboard back from the page.
const NEEDS_APP_FOCUS: &str = "browserAddress";

/// The web inspector, in debug builds only: release builds don't include
/// it, so nothing in the app can open it.
#[cfg(debug_assertions)]
const DEVTOOLS: &str = "devtools";

/// Forwards app commands chosen from the menu to the window, and opens the web inspector.
pub fn on_event<R: Runtime>(app: &AppHandle<R>, event: MenuEvent) {
    let id = event.id().as_ref();
    #[cfg(target_os = "macos")]
    if crate::dock::on_menu_event(app, id) {
        return;
    }
    let target = if MAIN_WINDOW_COMMANDS.contains(&id) {
        bring_main_forward(app);
        MAIN.to_string()
    } else {
        front_window(app)
    };
    #[cfg(debug_assertions)]
    if id == DEVTOOLS {
        if let Some(webview) = app.get_webview(&target) {
            webview.open_devtools();
        }
        return;
    }
    if id == NEEDS_APP_FOCUS
        && let Some(webview) = app.get_webview(&target)
        && let Err(e) = webview.set_focus()
    {
        tracing::warn!("failed to focus the app for {id}: {e}");
    }
    let forwarded = APP_COMMANDS.contains(&id) || BROWSER_COMMANDS.iter().any(|(b, ..)| *b == id);
    if forwarded && let Err(e) = app.emit_to(target.as_str(), MENU_COMMAND, id) {
        tracing::warn!("failed to forward menu command {id}: {e}");
    }
}

/// The label of the window in front: the main window or a pop-out. The app's webview in a
/// window has the window's label.
fn front_window<R: Runtime>(app: &AppHandle<R>) -> String {
    app.windows()
        .into_iter()
        .find_map(|(label, window)| window.is_focused().unwrap_or(false).then_some(label))
        .unwrap_or_else(|| MAIN.to_string())
}

/// The window, not `get_webview_window`: with browser pages in it, the main window
/// holds several webviews and is no longer a "webview window".
fn bring_main_forward<R: Runtime>(app: &AppHandle<R>) {
    if let Some(window) = app.get_window(MAIN) {
        let _ = window.unminimize();
        let _ = window.show();
        let _ = window.set_focus();
    }
}

pub fn build<R: Runtime>(app: &AppHandle<R>) -> tauri::Result<Menu<R>> {
    let separator = || PredefinedMenuItem::separator(app);
    let muon = Submenu::with_items(
        app,
        "Muon",
        true,
        &[
            &PredefinedMenuItem::about(app, Some("About Muon"), None)?,
            &MenuItem::with_id(
                app,
                "checkForUpdates",
                "Check for Updates…",
                true,
                None::<&str>,
            )?,
            &separator()?,
            &MenuItem::with_id(app, "settings", "Settings…", true, Some("CmdOrCtrl+,"))?,
            &separator()?,
            &PredefinedMenuItem::hide(app, None)?,
            &PredefinedMenuItem::hide_others(app, None)?,
            &PredefinedMenuItem::show_all(app, None)?,
            &separator()?,
            &PredefinedMenuItem::quit(app, None)?,
        ],
    )?;
    // Text fields need these items for ⌘C, ⌘V, ⌘Z and friends to work.
    let edit = Submenu::with_items(
        app,
        "Edit",
        true,
        &[
            &PredefinedMenuItem::undo(app, None)?,
            &PredefinedMenuItem::redo(app, None)?,
            &separator()?,
            &PredefinedMenuItem::cut(app, None)?,
            &PredefinedMenuItem::copy(app, None)?,
            &PredefinedMenuItem::paste(app, None)?,
            &PredefinedMenuItem::select_all(app, None)?,
        ],
    )?;
    let view = Submenu::with_items(
        app,
        "View",
        true,
        &[&MenuItem::with_id(
            app,
            "palette",
            "Command Palette…",
            true,
            Some("CmdOrCtrl+K"),
        )?],
    )?;
    view.append(&separator()?)?;
    for (id, title, keys) in BROWSER_COMMANDS {
        view.append(&MenuItem::with_id(app, id, title, true, Some(keys))?)?;
    }
    #[cfg(debug_assertions)]
    view.append_items(&[
        &separator()?,
        &MenuItem::with_id(
            app,
            DEVTOOLS,
            "Web Inspector",
            true,
            Some("Alt+CmdOrCtrl+I"),
        )?,
    ])?;
    let window = Submenu::with_items(
        app,
        "Window",
        true,
        &[
            &PredefinedMenuItem::minimize(app, None)?,
            &PredefinedMenuItem::maximize(app, None)?,
            &PredefinedMenuItem::fullscreen(app, None)?,
        ],
    )?;
    Menu::with_items(app, &[&muon, &edit, &view, &window])
}
