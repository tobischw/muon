//! The `muon-preview` scheme: serves agent-written HTML files to the
//! sandboxed frames that preview them.
//!
//! `muon-preview://localhost/<agentId>/<path>` (`http://muon-preview.localhost/…`
//! on Windows) is an `.html` file the agent can read. The hub asks the
//! engine its thread is on, here, on a runner or on the host of a project
//! someone shares with you: `Engine::read_file` there keeps the path inside
//! its worktree and artifacts, and a shared host checks your role and
//! redacts what it sends.
//!
//! A `srcdoc` frame would inherit the app's CSP, which blocks the inline
//! scripts previews rely on. A frame loaded from this scheme gets its own
//! policy instead: scripts and styles inline only, and nothing fetched,
//! framed or submitted, so a preview can't send what it shows anywhere.
//! Frames are sandboxed without `allow-same-origin`, so they can't reach
//! the app or Tauri IPC either.

use muon_core::runners::{Command, Hub};
use tauri::http::{Request, Response, StatusCode, header};
use tauri::{Manager, Runtime, UriSchemeContext, UriSchemeResponder};

use crate::extension_scheme::percent_decode;

pub const SCHEME: &str = "muon-preview";

/// Inline code and `data:`/`blob:` resources the page makes itself; no
/// network at all.
const CONTENT_SECURITY_POLICY: &str = "default-src 'none'; \
    script-src 'unsafe-inline' 'unsafe-eval' data: blob:; \
    style-src 'unsafe-inline' data:; \
    img-src data: blob:; \
    font-src data:; \
    media-src data: blob:; \
    connect-src 'none'; \
    frame-src 'none'; \
    form-action 'none'; \
    base-uri 'none'";

/// `/<agentId>/<path>`, percent-decoded, for `.html` and `.htm` files only.
fn parse_path(raw: &str) -> Option<(String, String)> {
    let decoded = percent_decode(raw)?;
    let (agent, path) = decoded.strip_prefix('/')?.split_once('/')?;
    let lower = path.to_ascii_lowercase();
    let html = lower.ends_with(".html") || lower.ends_with(".htm");
    (!agent.is_empty() && html && !path.contains('\0')).then(|| (agent.into(), path.into()))
}

fn respond(status: StatusCode, mime: &str, body: Vec<u8>) -> Response<Vec<u8>> {
    Response::builder()
        .status(status)
        .header(header::CONTENT_TYPE, mime)
        .header(header::CONTENT_SECURITY_POLICY, CONTENT_SECURITY_POLICY)
        .header(header::X_CONTENT_TYPE_OPTIONS, "nosniff")
        .header(header::CACHE_CONTROL, "no-store")
        .body(body)
        .expect("valid response")
}

async fn serve(hub: Option<&Hub>, request_path: &str) -> Response<Vec<u8>> {
    let not_found = |message: String| {
        respond(
            StatusCode::NOT_FOUND,
            "text/plain; charset=utf-8",
            message.into_bytes(),
        )
    };
    let Some((agent, path)) = parse_path(request_path) else {
        return not_found("Not a previewable HTML file".into());
    };
    let Some(hub) = hub else {
        return not_found("Muon is still starting".into());
    };
    let read = hub.call(Command::ReadFile {
        agent_id: agent,
        path,
    });
    match read
        .await
        .and_then(|html| Ok(serde_json::from_value::<String>(html)?))
    {
        Ok(html) => respond(
            StatusCode::OK,
            "text/html; charset=utf-8",
            html.into_bytes(),
        ),
        Err(e) => not_found(format!("{e:#}")),
    }
}

/// The handler for `Builder::register_asynchronous_uri_scheme_protocol`.
pub fn handle<R: Runtime>(
    ctx: UriSchemeContext<'_, R>,
    request: Request<Vec<u8>>,
    responder: UriSchemeResponder,
) {
    let app = ctx.app_handle().clone();
    let path = request.uri().path().to_owned();
    tauri::async_runtime::spawn(async move {
        let hub = app.try_state::<Hub>();
        responder.respond(serve(hub.as_deref(), &path).await);
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn serves_only_html_files_of_an_agent() {
        assert_eq!(
            parse_path("/t_1/artifact%3Amock%20up.html"),
            Some(("t_1".into(), "artifact:mock up.html".into()))
        );
        assert_eq!(
            parse_path("/t_1/site/index.HTM"),
            Some(("t_1".into(), "site/index.HTM".into()))
        );
        for path in [
            "/t_1/notes.md",
            "/t_1/.env",
            "/t_1",
            "//x.html",
            "/t_1/%zz.html",
        ] {
            assert_eq!(parse_path(path), None, "{path}");
        }
    }

    #[test]
    fn responses_can_reach_nothing() {
        let csp = respond(StatusCode::OK, "text/html", Vec::new())
            .headers()
            .get(header::CONTENT_SECURITY_POLICY)
            .unwrap()
            .to_str()
            .unwrap()
            .to_owned();
        assert!(csp.starts_with("default-src 'none';"));
        for directive in [
            "connect-src 'none'",
            "frame-src 'none'",
            "form-action 'none'",
        ] {
            assert!(csp.contains(directive), "{directive}");
        }
        assert!(!csp.contains("http") && !csp.contains("'self'"));
    }
}
