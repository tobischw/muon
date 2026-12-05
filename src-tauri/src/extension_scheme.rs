//! The `muon-ext` scheme: serves extension files and the SDK to sandboxed
//! extension frames (docs/extensions-design.md §7).
//!
//! - `muon-ext://localhost/<id>/<version>/<path>` is a file of an active
//!   extension at that version, read through `Engine::extension_asset`, which
//!   keeps the path inside the extension. `http://muon-ext.localhost/…` on Windows.
//! - `muon-ext://localhost/_sdk/<file>` is the SDK (`muon.js`, `muon.css`,
//!   `ui.js`, `react.js`, their `.d.ts` files and fonts), from the app's
//!   `extension-sdk` resource folder.
//!
//! Every response carries a strict CSP: frames load code and styles only
//! from this scheme, and can't connect anywhere (`connect-src 'none'`), so
//! network access goes through `muon.net.fetch` and its permission check.
//! Frames can't reach Tauri IPC: they're sandboxed without
//! `allow-same-origin`, Tauri injects its IPC script and invoke key into
//! the main frame only, and the CSP blocks `fetch("ipc://…")`. The security
//! notes in §18 explain each layer.

use std::path::{Component, Path, PathBuf};

use muon_core::Engine;
use tauri::http::{Request, Response, StatusCode, header};
use tauri::{Manager, Runtime, UriSchemeContext, UriSchemeResponder};

pub const SCHEME: &str = "muon-ext";

/// The path segment the SDK is served under, in place of an extension id.
const SDK_SEGMENT: &str = "_sdk";

/// The manifest, read to see whether the extension opts out of `muon.css`.
const MANIFEST_FILE: &str = "muon-extension.json";

/// What every response allows. Images may also be `data:` and `blob:` URLs
/// the frame makes itself; nothing may be fetched, framed or submitted.
const CONTENT_SECURITY_POLICY: &str = "default-src 'none'; \
    script-src {origin} 'unsafe-inline'; \
    style-src {origin} 'unsafe-inline'; \
    img-src {origin} data: blob:; \
    font-src {origin}; \
    connect-src 'none'; \
    frame-src 'none'; \
    form-action 'none'; \
    base-uri 'none'";

/// The scheme's origin as frames see it.
fn origin() -> &'static str {
    // WebView2 only routes custom schemes through `http://<scheme>.localhost`.
    if cfg!(windows) {
        "http://muon-ext.localhost"
    } else {
        "muon-ext://localhost"
    }
}

fn content_security_policy() -> String {
    CONTENT_SECURITY_POLICY.replace("{origin}", origin())
}

/// What a request path names.
#[derive(Debug, PartialEq, Eq)]
enum Asset {
    Sdk {
        file: String,
    },
    Extension {
        id: String,
        version: String,
        path: String,
    },
}

/// `/<id>/<version>/<path>` or `/_sdk/<file>`, percent-decoded. `None` for
/// anything else, including paths that try to leave their folder.
fn parse_path(raw: &str) -> Option<Asset> {
    let decoded = percent_decode(raw)?;
    let path = decoded.strip_prefix('/')?;
    if path.contains('\\') || path.contains('\0') {
        return None;
    }
    let (first, rest) = path.split_once('/')?;
    if first == SDK_SEGMENT {
        return is_relative(rest).then(|| Asset::Sdk { file: rest.into() });
    }
    let (version, file) = rest.split_once('/')?;
    (!first.is_empty() && !version.is_empty() && is_relative(file)).then(|| Asset::Extension {
        id: first.into(),
        version: version.into(),
        path: file.into(),
    })
}

/// A non-empty relative path with only normal components.
fn is_relative(path: &str) -> bool {
    !path.is_empty()
        && Path::new(path)
            .components()
            .all(|c| matches!(c, Component::Normal(_)))
}

pub(crate) fn percent_decode(text: &str) -> Option<String> {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' {
            let hex = std::str::from_utf8(bytes.get(i + 1..i + 3)?).ok()?;
            out.push(u8::from_str_radix(hex, 16).ok()?);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8(out).ok()
}

fn mime_for(path: &str) -> &'static str {
    let ext = path.rsplit_once('.').map_or("", |(_, ext)| ext);
    match ext {
        "html" => "text/html; charset=utf-8",
        "js" | "mjs" => "text/javascript; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "json" => "application/json",
        "ts" | "md" | "txt" => "text/plain; charset=utf-8",
        "svg" => "image/svg+xml",
        "png" => "image/png",
        "woff2" => "font/woff2",
        "woff" => "font/woff",
        _ => "application/octet-stream",
    }
}

/// Link `muon.css` first in an HTML document, so the frame looks like Muon
/// before any script runs and the author's own styles still win.
fn with_sdk_stylesheet(html: &str) -> String {
    let link = format!(
        "<link rel=\"stylesheet\" href=\"{}/{SDK_SEGMENT}/muon.css\">",
        origin()
    );
    // After `<head>`, else `<html>`, else the doctype: never before the doctype, which
    // would put the page in quirks mode.
    let insert_at = ["head", "html", "!doctype"]
        .iter()
        .find_map(|tag| end_of_open_tag(html, tag))
        .unwrap_or(0);
    format!("{}{link}{}", &html[..insert_at], &html[insert_at..])
}

/// The index just past the first `<tag …>` (any case), not matching longer
/// names like `<header>`.
fn end_of_open_tag(html: &str, tag: &str) -> Option<usize> {
    let lower = html.to_ascii_lowercase();
    let pattern = format!("<{tag}");
    let mut from = 0;
    while let Some(found) = lower[from..].find(&pattern) {
        let start = from + found;
        let after = start + pattern.len();
        match lower.as_bytes().get(after) {
            Some(b'>') | Some(b' ' | b'\t' | b'\n' | b'\r' | b'/') => {
                return lower[after..].find('>').map(|end| after + end + 1);
            }
            _ => from = after,
        }
    }
    None
}

/// The manifest's `"styles": "none"` opts out of the injected stylesheet.
fn wants_sdk_styles(manifest: &[u8]) -> bool {
    serde_json::from_slice::<serde_json::Value>(manifest)
        .map(|m| m["styles"] != "none")
        .unwrap_or(true)
}

fn sdk_file(sdk_dir: &Path, file: &str) -> anyhow::Result<(Vec<u8>, &'static str)> {
    // `parse_path` already refused anything but normal components.
    let bytes = std::fs::read(sdk_dir.join(file))
        .map_err(|e| anyhow::anyhow!("Can't read the SDK's {file}: {e}"))?;
    Ok((bytes, mime_for(file)))
}

fn extension_file(
    engine: &Engine,
    id: &str,
    version: &str,
    path: &str,
) -> anyhow::Result<(Vec<u8>, String)> {
    let asset = engine.extension_asset(id, version, path)?;
    let is_html = asset.mime.starts_with("text/html") || path.ends_with(".html");
    if !is_html {
        return Ok((asset.bytes, asset.mime.to_owned()));
    }
    let styled = engine
        .extension_asset(id, version, MANIFEST_FILE)
        .is_ok_and(|m| wants_sdk_styles(&m.bytes));
    let bytes = if styled {
        with_sdk_stylesheet(&String::from_utf8_lossy(&asset.bytes)).into_bytes()
    } else {
        asset.bytes
    };
    Ok((bytes, mime_for("index.html").to_owned()))
}

fn respond(status: StatusCode, mime: &str, body: Vec<u8>) -> Response<Vec<u8>> {
    Response::builder()
        .status(status)
        .header(header::CONTENT_TYPE, mime)
        .header(header::CONTENT_SECURITY_POLICY, content_security_policy())
        // Module scripts load from the frames' opaque origin.
        .header(header::ACCESS_CONTROL_ALLOW_ORIGIN, "*")
        .header(header::X_CONTENT_TYPE_OPTIONS, "nosniff")
        // Dev extensions reload in place.
        .header(header::CACHE_CONTROL, "no-cache")
        .body(body)
        .expect("valid response")
}

fn not_found(message: &str) -> Response<Vec<u8>> {
    respond(
        StatusCode::NOT_FOUND,
        "text/plain; charset=utf-8",
        message.as_bytes().to_vec(),
    )
}

fn serve(engine: Option<&Engine>, sdk_dir: &Path, request_path: &str) -> Response<Vec<u8>> {
    let result = match parse_path(request_path) {
        Some(Asset::Sdk { file }) => sdk_file(sdk_dir, &file).map(|(b, m)| (b, m.to_owned())),
        Some(Asset::Extension { id, version, path }) => match engine {
            Some(engine) => extension_file(engine, &id, &version, &path),
            None => Err(anyhow::anyhow!("Muon is still starting")),
        },
        None => return not_found("Not an extension file"),
    };
    match result {
        Ok((bytes, mime)) => respond(StatusCode::OK, &mime, bytes),
        Err(e) => {
            tracing::debug!("muon-ext {request_path}: {e:#}");
            not_found(&format!("{e:#}"))
        }
    }
}

/// Where the SDK files are: the app's `extension-sdk` resource folder.
pub fn sdk_dir<R: Runtime>(app: &tauri::AppHandle<R>) -> PathBuf {
    match app.path().resource_dir() {
        Ok(dir) => dir.join("extension-sdk"),
        Err(e) => {
            tracing::error!("no resource folder: {e}");
            PathBuf::from("extension-sdk")
        }
    }
}

/// The handler for `Builder::register_asynchronous_uri_scheme_protocol`.
/// File reads run off the main thread.
pub fn handle<R: Runtime>(
    ctx: UriSchemeContext<'_, R>,
    request: Request<Vec<u8>>,
    responder: UriSchemeResponder,
) {
    let app = ctx.app_handle().clone();
    let path = request.uri().path().to_owned();
    tauri::async_runtime::spawn_blocking(move || {
        let engine = app.try_state::<Engine>();
        let response = serve(engine.as_deref(), &sdk_dir(&app), &path);
        responder.respond(response);
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_extension_and_sdk_paths() {
        assert_eq!(
            parse_path("/acme.meter/1.2.0/panel/index.html"),
            Some(Asset::Extension {
                id: "acme.meter".into(),
                version: "1.2.0".into(),
                path: "panel/index.html".into(),
            })
        );
        assert_eq!(
            parse_path("/_sdk/muon.js"),
            Some(Asset::Sdk {
                file: "muon.js".into()
            })
        );
        assert_eq!(
            parse_path("/acme.meter/1.0.0/my%20file.js"),
            Some(Asset::Extension {
                id: "acme.meter".into(),
                version: "1.0.0".into(),
                path: "my file.js".into(),
            })
        );
    }

    #[test]
    fn refuses_paths_that_leave_their_folder() {
        for path in [
            "/_sdk/../secrets",
            "/_sdk/%2e%2e/secrets",
            "/acme.meter/1.0.0/../../other/storage.json",
            "/acme.meter/1.0.0/a/%2E%2E/%2E%2E/x",
            "/acme.meter/1.0.0//etc/passwd",
            "/acme.meter/1.0.0/a\\..\\b",
            "/acme.meter/1.0.0/",
            "/acme.meter",
            "/_sdk/",
            "/x/1/%zz",
        ] {
            assert_eq!(parse_path(path), None, "{path}");
        }
    }

    #[test]
    fn csp_allows_only_this_scheme_and_no_connections() {
        let csp = content_security_policy();
        assert!(csp.starts_with("default-src 'none';"));
        assert!(csp.contains("connect-src 'none'"));
        assert!(csp.contains("frame-src 'none'"));
        assert!(csp.contains("form-action 'none'"));
        assert!(csp.contains(&format!("script-src {} 'unsafe-inline'", origin())));
        assert!(!csp.contains("{origin}"));
        assert!(!csp.contains("https:"));
    }

    #[test]
    fn every_response_carries_the_security_headers() {
        let sdk = std::env::temp_dir();
        for response in [
            serve(None, &sdk, "/nothing"),
            serve(None, &sdk, "/acme.x/1.0.0/index.html"),
        ] {
            let headers = response.headers();
            assert_eq!(response.status(), StatusCode::NOT_FOUND);
            assert_eq!(
                headers[header::CONTENT_SECURITY_POLICY],
                content_security_policy().as_str()
            );
            assert_eq!(headers[header::X_CONTENT_TYPE_OPTIONS], "nosniff");
            assert_eq!(headers[header::ACCESS_CONTROL_ALLOW_ORIGIN], "*");
        }
    }

    #[test]
    fn serves_sdk_files_with_their_types() {
        let dir = std::env::temp_dir().join(format!("muon-sdk-test-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("fonts")).unwrap();
        std::fs::write(dir.join("muon.js"), "export const muon = {};").unwrap();
        std::fs::write(dir.join("fonts/inter.woff2"), [0u8, 1, 2]).unwrap();

        let js = serve(None, &dir, "/_sdk/muon.js");
        assert_eq!(js.status(), StatusCode::OK);
        assert_eq!(
            js.headers()[header::CONTENT_TYPE],
            "text/javascript; charset=utf-8"
        );
        assert_eq!(js.body(), b"export const muon = {};");
        let font = serve(None, &dir, "/_sdk/fonts/inter.woff2");
        assert_eq!(font.headers()[header::CONTENT_TYPE], "font/woff2");
        assert_eq!(
            serve(None, &dir, "/_sdk/missing.js").status(),
            StatusCode::NOT_FOUND
        );
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn injects_the_stylesheet_first_in_the_head() {
        let link = format!(
            "<link rel=\"stylesheet\" href=\"{}/_sdk/muon.css\">",
            origin()
        );
        assert_eq!(
            with_sdk_stylesheet("<!doctype html><HTML><Head lang=x><title>t</title></head>"),
            format!("<!doctype html><HTML><Head lang=x>{link}<title>t</title></head>")
        );
        assert_eq!(
            with_sdk_stylesheet("<html><body></body></html>"),
            format!("<html>{link}<body></body></html>")
        );
        assert_eq!(with_sdk_stylesheet("<p>hi</p>"), format!("{link}<p>hi</p>"));
        assert_eq!(
            with_sdk_stylesheet("<!doctype html>\n<meta charset=\"utf-8\" />"),
            format!("<!doctype html>{link}\n<meta charset=\"utf-8\" />")
        );
        assert_eq!(
            with_sdk_stylesheet("<header>x</header>"),
            format!("{link}<header>x</header>")
        );
    }

    #[test]
    fn manifest_can_opt_out_of_styles() {
        assert!(wants_sdk_styles(br#"{"id": "a.b"}"#));
        assert!(wants_sdk_styles(br#"{"styles": "muon"}"#));
        assert!(wants_sdk_styles(b"not json"));
        assert!(!wants_sdk_styles(br#"{"styles": "none"}"#));
    }

    #[test]
    fn mime_types() {
        assert_eq!(mime_for("a/muon.d.ts"), "text/plain; charset=utf-8");
        assert_eq!(mime_for("x.css"), "text/css; charset=utf-8");
        assert_eq!(mime_for("noext"), "application/octet-stream");
    }
}
