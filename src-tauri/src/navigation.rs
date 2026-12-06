//! Keeps the app's webview and its frames on Muon's own pages. A sandboxed preview
//! or extension frame can still navigate itself, so without this a frame
//! could carry data out in a URL. WebKit asks about subframe navigations too
//! (wry passes no main-frame flag), so frames' own schemes and loopback dev
//! servers, which web previews show, stay allowed.

use tauri::plugin::{Builder, TauriPlugin};
use tauri::{Runtime, Url};

/// Schemes the app registers for itself (macOS and Linux form).
const APP_SCHEMES: [&str; 3] = ["tauri", "muon-ext", "muon-preview"];
/// The same pages on Windows, where custom schemes are served over http.
const APP_HOSTS: [&str; 3] = [
    "tauri.localhost",
    "muon-ext.localhost",
    "muon-preview.localhost",
];
/// Loopback: the dev server in development, and dev servers the agents run.
const LOOPBACK_HOSTS: [&str; 4] = ["localhost", "127.0.0.1", "0.0.0.0", "[::1]"];

pub fn guard<R: Runtime>() -> TauriPlugin<R> {
    Builder::new("navigation-guard")
        .on_navigation(|webview, url| {
            // Browser panel pages go anywhere on the web; their own guard
            // (`browser::guard`) keeps them off the app's pages.
            if crate::browser::is_browser(webview.label()) {
                return true;
            }
            let ok = allowed(url);
            if !ok {
                tracing::warn!(
                    "blocked a navigation to {}",
                    url.origin().ascii_serialization()
                );
            }
            ok
        })
        .build()
}

/// Whether the window or a frame may load `url`.
fn allowed(url: &Url) -> bool {
    match url.scheme() {
        scheme if APP_SCHEMES.contains(&scheme) => true,
        // An iframe starts out blank before its `src` loads.
        "about" => url.path() == "blank",
        "http" | "https" => url
            .host_str()
            .is_some_and(|host| APP_HOSTS.contains(&host) || LOOPBACK_HOSTS.contains(&host)),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ok(url: &str) -> bool {
        allowed(&Url::parse(url).unwrap())
    }

    #[test]
    fn allows_the_apps_own_pages_and_loopback() {
        for url in [
            "tauri://localhost/index.html",
            "http://tauri.localhost/",
            "http://localhost:1420/",
            "muon-ext://localhost/acme.ext/1.0.0/panel.html",
            "http://muon-ext.localhost/acme.ext/1.0.0/panel.html",
            "muon-preview://localhost/t_1/artifact%3Aa.html?v=1",
            "http://muon-preview.localhost/t_1/a.html",
            "http://127.0.0.1:5173/",
            "http://0.0.0.0:3000/",
            "http://[::1]:8080/",
            "https://localhost:8443/",
            "about:blank",
        ] {
            assert!(ok(url), "{url}");
        }
    }

    #[test]
    fn refuses_everything_else() {
        for url in [
            "https://example.com/?d=secret",
            "http://evil.com/",
            "http://localhost.evil.com/",
            "http://tauri.localhost.evil.com/",
            "file:///etc/passwd",
            "data:text/html,<script>1</script>",
            "javascript:alert(1)",
            "about:srcdoc",
            "blob:https://example.com/abc",
        ] {
            assert!(!ok(url), "{url}");
        }
    }
}
