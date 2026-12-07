//! Pop-out windows: a dock panel in a native window of its own (`src/features/popout`). Each one
//! runs the app in single-panel mode, `index.html?window=<id>`. The main window's UI keeps what
//! each one shows and where it was, and reopens them at launch; this makes the windows and tells
//! the main window when one moves, resizes or is closed.

use serde::{Deserialize, Serialize};
use tauri::{
    AppHandle, Emitter, LogicalPosition, Manager, Runtime, WebviewUrl, WebviewWindowBuilder,
    Window, WindowEvent, Wry,
};

const LABEL_PREFIX: &str = "popout-";
/// The window that keeps the pop-outs' state.
const MAIN: &str = "main";
/// Must match POPOUT_CLOSED_CHANNEL in src/lib/api.ts.
const CLOSED_CHANNEL: &str = "muon://popout-closed";
/// Must match POPOUT_BOUNDS_CHANNEL in src/lib/api.ts.
const BOUNDS_CHANNEL: &str = "muon://popout-bounds";
/// A new pop-out's size: room for a thread's transcript.
const DEFAULT_SIZE: (f64, f64) = (760.0, 860.0);
const MIN_SIZE: (f64, f64) = (420.0, 320.0);
/// As the main window's (tauri.conf.json), so both title bars line up the same way.
const TRAFFIC_LIGHTS: (f64, f64) = (16.0, 22.0);
/// How much of a window's top edge, where it's dragged from, must be on a screen.
const GRIP: f64 = 48.0;

/// Where a window is, in logical pixels: its outer position and its content size.
/// Must match `PopoutBounds` in src/lib/api.ts.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
pub struct Bounds {
    x: f64,
    y: f64,
    width: f64,
    height: f64,
}

#[derive(Serialize, Clone)]
struct Moved<'a> {
    id: &'a str,
    bounds: Bounds,
}

/// Whether a window is a pop-out.
pub fn is_popout(label: &str) -> bool {
    label.starts_with(LABEL_PREFIX)
}

/// Opens pop-out `id`, at `bounds` when they're still on a screen. One that's already open
/// (the main window reloaded and is reopening them) stays as it is.
#[tauri::command]
pub async fn popout_open(
    app: AppHandle<Wry>,
    id: String,
    title: String,
    bounds: Option<Bounds>,
) -> Result<(), String> {
    let label = label(&id)?;
    if app.get_window(&label).is_some() {
        return Ok(());
    }
    let url = WebviewUrl::App(format!("index.html?window={id}").into());
    let builder = WebviewWindowBuilder::new(&app, &label, url)
        .title(title)
        .min_inner_size(MIN_SIZE.0, MIN_SIZE.1)
        // As the main window: drops are the page's (dock tabs, attachments), not Tauri's.
        .disable_drag_drop_handler();
    #[cfg(target_os = "macos")]
    let builder = builder
        .title_bar_style(tauri::TitleBarStyle::Overlay)
        .hidden_title(true)
        .traffic_light_position(LogicalPosition::new(TRAFFIC_LIGHTS.0, TRAFFIC_LIGHTS.1));
    let builder = match bounds.filter(|b| reachable(b, &screens(&app))) {
        Some(b) => builder.position(b.x, b.y).inner_size(b.width, b.height),
        None => builder.inner_size(DEFAULT_SIZE.0, DEFAULT_SIZE.1).center(),
    };
    builder.build().map_err(|e| e.to_string())?;
    Ok(())
}

/// Brings pop-out `id` forward; false when it isn't open.
#[tauri::command]
pub fn popout_focus(app: AppHandle<Wry>, id: String) -> Result<bool, String> {
    let Some(window) = app.get_window(&label(&id)?) else {
        return Ok(false);
    };
    let _ = window.unminimize();
    let _ = window.show();
    window.set_focus().map_err(|e| e.to_string())?;
    Ok(true)
}

/// Tells the main window about a pop-out's moves and resizes, and when it's closed. Closing
/// it forgets it; quitting closes windows without asking, so the open ones reopen at launch.
pub fn on_window_event<R: Runtime>(window: &Window<R>, event: &WindowEvent) {
    let Some(id) = window.label().strip_prefix(LABEL_PREFIX) else {
        return;
    };
    let sent = match event {
        WindowEvent::CloseRequested { .. } => window.emit_to(MAIN, CLOSED_CHANNEL, id),
        WindowEvent::Moved(_) | WindowEvent::Resized(_) => match bounds_of(window) {
            Some(bounds) => window.emit_to(MAIN, BOUNDS_CHANNEL, Moved { id, bounds }),
            None => Ok(()),
        },
        _ => Ok(()),
    };
    if let Err(e) = sent {
        tracing::warn!("couldn't tell the main window about pop-out {id}: {e}");
    }
}

/// Labels are `popout-<id>`; ids come from the UI, so they're checked.
fn label(id: &str) -> Result<String, String> {
    let ok =
        (1..=64).contains(&id.len()) && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-');
    if ok {
        Ok(format!("{LABEL_PREFIX}{id}"))
    } else {
        Err(format!("Not a pop-out id: {id}"))
    }
}

/// A window's place, or none while it's full screen or minimized: that isn't where it goes back.
fn bounds_of<R: Runtime>(window: &Window<R>) -> Option<Bounds> {
    if window.is_fullscreen().unwrap_or(true) || window.is_minimized().unwrap_or(true) {
        return None;
    }
    let scale = window.scale_factor().ok()?;
    let position = window.outer_position().ok()?.to_logical::<f64>(scale);
    let size = window.inner_size().ok()?.to_logical::<f64>(scale);
    Some(Bounds {
        x: position.x,
        y: position.y,
        width: size.width,
        height: size.height,
    })
}

/// The screens' usable areas, without the menu bar and the Dock, in logical pixels.
fn screens<R: Runtime>(app: &AppHandle<R>) -> Vec<Bounds> {
    let monitors = app.available_monitors().unwrap_or_default();
    monitors
        .iter()
        .map(|monitor| {
            let scale = monitor.scale_factor();
            let area = monitor.work_area();
            let position = area.position.to_logical::<f64>(scale);
            let size = area.size.to_logical::<f64>(scale);
            Bounds {
                x: position.x,
                y: position.y,
                width: size.width,
                height: size.height,
            }
        })
        .collect()
}

/// Whether a window put back at `bounds` could be dragged: enough of its top edge is on one of
/// `screens`. A screen unplugged since would leave it out of reach. With no screens known, it is.
fn reachable(bounds: &Bounds, screens: &[Bounds]) -> bool {
    screens.is_empty()
        || screens.iter().any(|screen| {
            let left = bounds.x.max(screen.x);
            let right = (bounds.x + bounds.width).min(screen.x + screen.width);
            let top_on = bounds.y >= screen.y && bounds.y <= screen.y + screen.height - GRIP;
            right - left >= GRIP && top_on
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rect(x: f64, y: f64, width: f64, height: f64) -> Bounds {
        Bounds {
            x,
            y,
            width,
            height,
        }
    }

    #[test]
    fn ids_become_labels_only_when_plain() {
        let id = "0b5c9d1e-7a2f-4c3b-9e8d-1f2a3b4c5d6e";
        assert_eq!(label(id).unwrap(), format!("popout-{id}"));
        assert!(is_popout(&label(id).unwrap()));
        assert!(!is_popout(MAIN));
        assert!(!is_popout("browser-abc"));
        for bad in [
            "",
            "../main",
            "a b",
            "x?y",
            "a&window=main",
            &"a".repeat(65),
        ] {
            assert!(label(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn windows_go_back_only_where_they_can_be_dragged() {
        let laptop = rect(0.0, 25.0, 1512.0, 920.0);
        let external = rect(1512.0, 0.0, 2560.0, 1415.0);
        let screens = [laptop, external];
        assert!(reachable(&rect(100.0, 100.0, 760.0, 860.0), &screens));
        // On the external screen, and straddling both.
        assert!(reachable(&rect(2000.0, 200.0, 760.0, 860.0), &screens));
        assert!(reachable(&rect(1400.0, 200.0, 760.0, 860.0), &screens));
        // The external screen is gone.
        assert!(!reachable(&rect(2000.0, 200.0, 760.0, 860.0), &[laptop]));
        // Only a sliver on screen, or the top edge below it.
        assert!(!reachable(&rect(1480.0, 200.0, 760.0, 860.0), &[laptop]));
        assert!(!reachable(&rect(100.0, 2000.0, 760.0, 860.0), &screens));
        // Above the top of the screen, under the menu bar.
        assert!(!reachable(&rect(100.0, -400.0, 760.0, 860.0), &[laptop]));
        assert!(reachable(&rect(100.0, 100.0, 760.0, 860.0), &[]));
    }

    /// Pop-outs run the app, so the app's capability must reach them, and still not the
    /// browser panel's pages (see `browser::tests`).
    #[test]
    fn the_app_capability_reaches_popouts() {
        let path =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("capabilities/default.json");
        let capability: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
        let popout = label("probe").unwrap();
        let reaches = capability["webviews"]
            .as_array()
            .unwrap()
            .iter()
            .any(|webview| {
                let pattern = webview.as_str().unwrap();
                pattern == popout
                    || pattern.ends_with('*') && popout.starts_with(pattern.trim_end_matches('*'))
            });
        assert!(reaches, "capabilities/default.json doesn't name {popout}");
    }
}
