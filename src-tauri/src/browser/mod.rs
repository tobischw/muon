//! The browser panel's pages: one native webview per panel, a child of the main
//! window, laid over the panel's viewport by the UI (`src/features/browser`).
//! Most sites refuse to be framed, so an iframe can't be a browser.
//!
//! The pages are untrusted, so:
//! - they get no Tauri capabilities: capabilities name the `main` webview, never
//!   the `main` window these webviews share (see the test below);
//! - they never load a page Tauri treats as the app's own (`guard`), so every
//!   command a page sends counts as remote and is refused;
//! - their cookies and storage live in a profile of their own, apart from the app's;
//! - the main webview's navigation guard skips them (`is_browser`), and their own
//!   guard applies only to them.

mod guard;

use std::sync::Mutex;
use std::time::{Duration, Instant};

use guard::Decision;
use serde::{Deserialize, Serialize};
use tauri::webview::{NewWindowResponse, PageLoadEvent, WebviewBuilder};
use tauri::{
    AppHandle, Emitter, LogicalPosition, LogicalSize, Manager, Rect, Url, Webview, WebviewUrl, Wry,
};
use tauri_plugin_opener::OpenerExt;

const LABEL_PREFIX: &str = "browser-";
const MAIN: &str = "main";
/// Must match BROWSER_PAGE_EVENT in src/lib/api.ts.
const PAGE_EVENT: &str = "muon://browser";
/// One profile for every browser panel, so a sign-in carries across them and restarts.
const PROFILE: [u8; 16] = *b"muon.browser.v1\0";
/// WKWebView's own user agent names no browser, and some sites serve it a lesser page.
#[cfg(target_os = "macos")]
const USER_AGENT: &str = "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/26.0 Safari/605.1.15";
/// A page can't open Mail or FaceTime more often than this.
const EXTERNAL_GAP: Duration = Duration::from_secs(2);

/// Whether a webview is one of the browser's pages.
pub fn is_browser(label: &str) -> bool {
    label.starts_with(LABEL_PREFIX)
}

/// Where a page goes in the window, in CSS pixels of the main webview.
#[derive(Deserialize, Clone, Copy)]
pub struct Bounds {
    x: f64,
    y: f64,
    width: f64,
    height: f64,
}

impl From<Bounds> for Rect {
    fn from(b: Bounds) -> Self {
        Rect {
            position: LogicalPosition::new(b.x, b.y).into(),
            size: LogicalSize::new(b.width.max(1.0), b.height.max(1.0)).into(),
        }
    }
}

#[derive(Deserialize, Clone, Copy)]
#[serde(rename_all = "camelCase")]
pub enum PageCommand {
    Back,
    Forward,
    Reload,
    Stop,
}

/// What changed on a page; only the fields that did are set.
#[derive(Serialize, Clone, Default)]
#[serde(rename_all = "camelCase")]
struct PageEvent {
    id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    url: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    title: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    loading: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    favicon: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    can_go_back: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    can_go_forward: Option<bool>,
}

type Result<T> = std::result::Result<T, String>;

/// Opens a panel's page at `bounds`. Opening one that's already open (the panel
/// remounted) only moves it.
#[tauri::command]
pub async fn browser_open(
    app: AppHandle<Wry>,
    id: String,
    url: String,
    bounds: Bounds,
) -> Result<()> {
    let label = label(&id)?;
    if let Some(page) = app.get_webview(&label) {
        return place(&app, &page, Some(bounds));
    }
    let url = guard::page_url(&url, dev_server(&app).as_ref())?;
    let window = app.get_window(MAIN).ok_or("The main window is gone")?;
    let rect = Rect::from(bounds);
    // `add_child` waits on the main thread, which is why this command is async.
    window
        .add_child(builder(&app, &label, url), rect.position, rect.size)
        .map_err(|e| e.to_string())?;
    Ok(())
}

/// Moves a page and shows it, or hides it with no bounds.
#[tauri::command]
pub async fn browser_place(app: AppHandle<Wry>, id: String, bounds: Option<Bounds>) -> Result<()> {
    place(&app, &page(&app, &id)?, bounds)
}

#[tauri::command]
pub async fn browser_navigate(app: AppHandle<Wry>, id: String, url: String) -> Result<()> {
    let url = guard::page_url(&url, dev_server(&app).as_ref())?;
    page(&app, &id)?.navigate(url).map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn browser_command(app: AppHandle<Wry>, id: String, command: PageCommand) -> Result<()> {
    let page = page(&app, &id)?;
    let done = match command {
        PageCommand::Back => page.eval("history.back()"),
        PageCommand::Forward => page.eval("history.forward()"),
        PageCommand::Reload => page.reload(),
        PageCommand::Stop => page.eval("window.stop()"),
    };
    done.map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn browser_close(app: AppHandle<Wry>, id: String) -> Result<()> {
    match app.get_webview(&label(&id)?) {
        Some(page) => page.close().map_err(|e| e.to_string()),
        None => Ok(()),
    }
}

/// Labels are `browser-<id>`; ids come from the UI, so they're checked.
fn label(id: &str) -> Result<String> {
    let ok =
        (1..=64).contains(&id.len()) && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-');
    if ok {
        Ok(format!("{LABEL_PREFIX}{id}"))
    } else {
        Err(format!("Not a browser id: {id}"))
    }
}

fn page(app: &AppHandle<Wry>, id: &str) -> Result<Webview<Wry>> {
    app.get_webview(&label(id)?)
        .ok_or_else(|| format!("No browser page {id}"))
}

fn place(app: &AppHandle<Wry>, page: &Webview<Wry>, bounds: Option<Bounds>) -> Result<()> {
    let done = match bounds {
        Some(bounds) => page.set_bounds(bounds.into()).and_then(|()| page.show()),
        // A hidden page that had the keyboard would keep it, and the app's menus
        // and palette, which hide pages, would get no keys.
        None => page.hide().and_then(|()| match app.get_webview(MAIN) {
            Some(main) => main.set_focus(),
            None => Ok(()),
        }),
    };
    done.map_err(|e| e.to_string())
}

/// Tauri treats the dev server as the app in development, so pages stay off it.
fn dev_server(app: &AppHandle<Wry>) -> Option<Url> {
    if cfg!(debug_assertions) {
        app.config().build.dev_url.clone()
    } else {
        None
    }
}

fn builder(app: &AppHandle<Wry>, label: &str, url: Url) -> WebviewBuilder<Wry> {
    let dev = dev_server(app);
    let opener = app.clone();
    let popups = app.clone();
    let popup_label = label.to_string();
    let last_external = std::sync::Arc::new(Mutex::new(None::<Instant>));
    let builder = WebviewBuilder::new(label, WebviewUrl::External(url))
        .profile_identifier(PROFILE)
        .on_navigation({
            let dev = dev.clone();
            move |url| match guard::decide(url, dev.as_ref()) {
                Decision::Allow => true,
                Decision::External => {
                    open_external(&opener, url, &last_external);
                    false
                }
                Decision::Block => {
                    tracing::warn!("browser: blocked a page from loading {}", url.scheme());
                    false
                }
            }
        })
        // A link that opens a new window (target=_blank, window.open) opens in the
        // same panel, which has no tabs of its own.
        .on_new_window(move |url, _| {
            if guard::decide(&url, dev.as_ref()) == Decision::Allow
                && let Some(page) = popups.get_webview(&popup_label)
            {
                // Not from inside WebKit's delegate callback.
                tauri::async_runtime::spawn(async move {
                    let _ = page.navigate(url);
                });
            }
            NewWindowResponse::Deny
        })
        .on_page_load(|page, load| {
            let loading = load.event() == PageLoadEvent::Started;
            emit(
                &page,
                PageEvent {
                    url: Some(load.url().to_string()),
                    loading: Some(loading),
                    ..PageEvent::default()
                },
            );
            if !loading {
                probe(&page);
            }
        })
        .on_document_title_changed(|page, title| {
            // Single-page apps change the title, not the page, as they route.
            let url = page.url().ok().map(|u| u.to_string());
            emit(
                &page,
                PageEvent {
                    url,
                    title: Some(title),
                    ..PageEvent::default()
                },
            );
            probe(&page);
        });
    #[cfg(target_os = "macos")]
    let builder = builder.user_agent(USER_AGENT);
    builder
}

/// Asks the page for its icon and whether it can go back or forward. The page
/// controls what comes back, so the script only ever returns a string (`'' +`
/// coerces or throws) and the answer is checked here.
fn probe(page: &Webview<Wry>) {
    const SCRIPT: &str = r#"(function () {
  try {
    var icon = document.querySelector('link[rel~="icon" i]');
    var nav = window.navigation;
    return '' + (icon ? icon.href : '') + '\n' + (nav ? nav.canGoBack : '') + '\n' + (nav ? nav.canGoForward : '');
  } catch (e) {
    return '';
  }
})()"#;
    let target = page.clone();
    let asked = page.eval_with_callback(SCRIPT, move |json| {
        let answer: String = serde_json::from_str(&json).unwrap_or_default();
        let mut lines = answer.lines();
        let (icon, back, forward) = (lines.next(), lines.next(), lines.next());
        let favicon = match answer.is_empty() {
            true => None,
            false => favicon_url(icon.unwrap_or_default(), target.url().ok()),
        };
        let flag = |s: Option<&str>| s.and_then(|s| s.parse::<bool>().ok());
        emit(
            &target,
            PageEvent {
                favicon,
                can_go_back: flag(back),
                can_go_forward: flag(forward),
                ..PageEvent::default()
            },
        );
    });
    if let Err(e) = asked {
        tracing::debug!("browser: couldn't ask the page about itself: {e}");
    }
}

/// The page's declared icon, else `/favicon.ico` on its origin; web URLs only.
fn favicon_url(declared: &str, page: Option<Url>) -> Option<String> {
    let declared = Some(declared)
        .filter(|s| s.len() <= 2048)
        .unwrap_or_default();
    let url = match Url::parse(declared) {
        Ok(url) => url,
        Err(_) => page?.join("/favicon.ico").ok()?,
    };
    matches!(url.scheme(), "http" | "https").then(|| url.to_string())
}

fn open_external(app: &AppHandle<Wry>, url: &Url, last: &Mutex<Option<Instant>>) {
    let mut last = last.lock().unwrap_or_else(|e| e.into_inner());
    if last.is_some_and(|at| at.elapsed() < EXTERNAL_GAP) {
        return;
    }
    *last = Some(Instant::now());
    if let Err(e) = app.opener().open_url(url.as_str(), None::<&str>) {
        tracing::warn!("browser: couldn't open a {} link: {e}", url.scheme());
    }
}

/// Page news goes to the app's own webview only.
fn emit(page: &Webview<Wry>, event: PageEvent) {
    let id = page
        .label()
        .strip_prefix(LABEL_PREFIX)
        .unwrap_or_default()
        .to_string();
    if let Err(e) = page
        .app_handle()
        .emit_to(MAIN, PAGE_EVENT, PageEvent { id, ..event })
    {
        tracing::warn!("browser: couldn't forward page news: {e}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_become_labels_only_when_plain() {
        assert_eq!(label("a1-b2").unwrap(), "browser-a1-b2");
        assert!(is_browser(&label("a1-b2").unwrap()));
        assert!(!is_browser(MAIN));
        for bad in ["", "../main", "a b", "x:y", &"a".repeat(65)] {
            assert!(label(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn favicons_are_web_urls() {
        let page = Url::parse("https://example.com/docs/page").ok();
        assert_eq!(
            favicon_url("https://cdn.example.com/i.png", page.clone()).as_deref(),
            Some("https://cdn.example.com/i.png")
        );
        assert_eq!(
            favicon_url("", page.clone()).as_deref(),
            Some("https://example.com/favicon.ico")
        );
        assert_eq!(favicon_url("javascript:alert(1)", page), None);
        assert_eq!(favicon_url("", None), None);
    }

    /// Browser pages share the main window, so a capability that names the
    /// window (or matches their labels, or allows remote URLs) would hand them
    /// the app's commands.
    #[test]
    fn no_capability_reaches_browser_pages() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("capabilities");
        let page = label("probe").unwrap();
        for entry in std::fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            let text = std::fs::read_to_string(&path).unwrap();
            let capability: serde_json::Value = serde_json::from_str(&text).unwrap();
            let name = path.display();
            let windows = capability["windows"].as_array().map_or(0, Vec::len);
            assert_eq!(windows, 0, "{name} names windows; name webviews instead");
            assert!(
                capability.get("remote").is_none(),
                "{name} allows remote URLs"
            );
            for webview in capability["webviews"].as_array().into_iter().flatten() {
                let pattern = webview.as_str().unwrap();
                let matches = pattern == page
                    || pattern.contains('*') && page.starts_with(pattern.trim_end_matches('*'));
                assert!(!matches, "{name} reaches browser pages with {pattern}");
            }
        }
    }
}
