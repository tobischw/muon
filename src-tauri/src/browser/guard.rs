//! Where a browser panel's page may go. Anywhere on the web, but never to a
//! page Tauri would treat as the app's own: those get the app's IPC rights, so
//! keeping the pages off them is what makes Tauri refuse every command a page
//! sends (it refuses all commands from remote origins).

use tauri::Url;

#[derive(Debug, PartialEq, Eq)]
pub enum Decision {
    Allow,
    /// Handed to the system, as a browser would: Mail, FaceTime and so on.
    External,
    Block,
}

const EXTERNAL_SCHEMES: [&str; 4] = ["mailto", "tel", "sms", "facetime"];

/// The app's own pages and Tauri's IPC and asset endpoints, as Windows serves
/// them (`<scheme>.localhost`). On macOS they're custom schemes, blocked below.
const APP_HOSTS: [&str; 5] = [
    "tauri.localhost",
    "ipc.localhost",
    "asset.localhost",
    "muon-ext.localhost",
    "muon-preview.localhost",
];

/// Whether a page (or a frame in it) may load `url`. `dev_server` is the app's
/// dev server in development, which Tauri also treats as the app.
pub fn decide(url: &Url, dev_server: Option<&Url>) -> Decision {
    match url.scheme() {
        "http" | "https" => {
            let app_host = url.host_str().is_some_and(|h| APP_HOSTS.contains(&h));
            let dev = dev_server.is_some_and(|d| d.origin() == url.origin());
            if app_host || dev {
                Decision::Block
            } else {
                Decision::Allow
            }
        }
        "about" if matches!(url.path(), "blank" | "srcdoc") => Decision::Allow,
        // Pages make these for themselves; they carry the page's own origin.
        "blob" | "data" => Decision::Allow,
        scheme if EXTERNAL_SCHEMES.contains(&scheme) => Decision::External,
        _ => Decision::Block,
    }
}

/// An address the UI asks a page to open: a web page, or a blank one.
pub fn page_url(raw: &str, dev_server: Option<&Url>) -> Result<Url, String> {
    let url = Url::parse(raw).map_err(|_| format!("Not a web address: {raw}"))?;
    if !matches!(url.scheme(), "http" | "https" | "about") {
        return Err(format!(
            "The browser opens web pages, not {}: links",
            url.scheme()
        ));
    }
    match decide(&url, dev_server) {
        Decision::Allow => Ok(url),
        _ => Err("Muon's own pages don't open in the browser".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn decision(url: &str) -> Decision {
        let dev = Url::parse("http://localhost:1420").unwrap();
        decide(&Url::parse(url).unwrap(), Some(&dev))
    }

    #[test]
    fn the_web_and_local_dev_servers_open() {
        for url in [
            "https://example.com/?q=1",
            "http://localhost:5173/",
            "http://127.0.0.1:3000/app",
            "http://app.localhost:8080/",
            "https://tauri.localhost.example.com/",
            "about:blank",
            "about:srcdoc",
            "blob:https://example.com/0f1e",
            "data:image/png;base64,AAAA",
        ] {
            assert_eq!(decision(url), Decision::Allow, "{url}");
        }
    }

    #[test]
    fn the_apps_own_pages_never_open() {
        for url in [
            "tauri://localhost/index.html",
            "http://tauri.localhost/",
            "https://tauri.localhost/",
            "http://ipc.localhost/engine_info",
            "ipc://localhost/engine_info",
            "asset://localhost/etc/passwd",
            "muon-ext://localhost/acme.ext/1.0.0/panel.html",
            "http://muon-ext.localhost/acme.ext/1.0.0/panel.html",
            "muon-preview://localhost/t_1/a.html",
            "http://muon-preview.localhost/t_1/a.html",
            // The app's dev server, which Tauri treats as the app.
            "http://localhost:1420/",
            "http://localhost:1420/src/main.tsx",
            "file:///etc/passwd",
            "javascript:alert(1)",
            "about:config",
        ] {
            assert_eq!(decision(url), Decision::Block, "{url}");
        }
    }

    #[test]
    fn mail_and_phone_links_go_to_the_system() {
        assert_eq!(decision("mailto:a@example.com"), Decision::External);
        assert_eq!(decision("tel:+15551234"), Decision::External);
    }

    #[test]
    fn the_ui_can_open_web_pages_only() {
        assert!(page_url("https://example.com", None).is_ok());
        assert!(page_url("about:blank", None).is_ok());
        assert!(page_url("mailto:a@example.com", None).is_err());
        assert!(page_url("tauri://localhost/", None).is_err());
        assert!(page_url("not a url", None).is_err());
    }
}
