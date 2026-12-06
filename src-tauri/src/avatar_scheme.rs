//! The `muon-avatar` scheme: people's pictures in shared projects, for the
//! avatars that show them.
//!
//! `muon-avatar://localhost/<runner>/<hash>` (`http://muon-avatar.localhost/…`
//! on Windows) is the picture named `hash` on the runner whose project items
//! name it: your own, one this Mac keeps as a host, or one fetched from a
//! shared host once and kept (`Hub::member_avatar`). Pictures are named by
//! their content, so a response never changes and is cached for good; a
//! missing one isn't cached, so the avatar shows initials until it arrives.

use muon_core::avatar;
use muon_core::runners::Hub;
use tauri::http::{Request, Response, StatusCode, header};
use tauri::{Manager, Runtime, UriSchemeContext, UriSchemeResponder};

pub const SCHEME: &str = "muon-avatar";

/// Only ever an image, never run or framed.
const CONTENT_SECURITY_POLICY: &str = "default-src 'none'";

/// `/<runner>/<hash>`: a plain runner id and a picture's hash.
fn parse_path(path: &str) -> Option<(&str, &str)> {
    let (runner, hash) = path.strip_prefix('/')?.split_once('/')?;
    let plain = !runner.is_empty()
        && runner.len() <= 64
        && runner
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_');
    (plain && avatar::is_hash(hash)).then_some((runner, hash))
}

fn respond(status: StatusCode, mime: &str, cache: &str, body: Vec<u8>) -> Response<Vec<u8>> {
    Response::builder()
        .status(status)
        .header(header::CONTENT_TYPE, mime)
        .header(header::CONTENT_SECURITY_POLICY, CONTENT_SECURITY_POLICY)
        .header(header::X_CONTENT_TYPE_OPTIONS, "nosniff")
        .header(header::CACHE_CONTROL, cache)
        .body(body)
        .expect("valid response")
}

fn not_found(message: String) -> Response<Vec<u8>> {
    respond(
        StatusCode::NOT_FOUND,
        "text/plain; charset=utf-8",
        "no-store",
        message.into_bytes(),
    )
}

async fn serve(hub: Option<&Hub>, request_path: &str) -> Response<Vec<u8>> {
    let Some((runner, hash)) = parse_path(request_path) else {
        return not_found("Not a picture".into());
    };
    let Some(hub) = hub else {
        return not_found("Muon is still starting".into());
    };
    match hub.member_avatar(runner, hash).await {
        Ok(bytes) => match avatar::content_type(&bytes) {
            Some(mime) => respond(StatusCode::OK, mime, "max-age=31536000, immutable", bytes),
            None => not_found("Not a picture".into()),
        },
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
    fn only_a_runner_and_a_hash_name_a_picture() {
        let hash = "9f2c4e1a7b3d5f60c8e2a4b6d8f0e1c3a5b7d9f1e3c5a7b9d1f3e5c7a9b1d3f5";
        assert_eq!(parse_path(&format!("/local/{hash}")), Some(("local", hash)));
        assert_eq!(
            parse_path(&format!("/r_7q2mx4/{hash}")),
            Some(("r_7q2mx4", hash))
        );
        for path in [
            format!("/local/{}", hash.to_uppercase()),
            format!("/../{hash}"),
            format!("/local/{hash}/x"),
            format!("//{hash}"),
            "/local/..%2Fconfig.json".to_owned(),
            "/local".to_owned(),
        ] {
            assert_eq!(parse_path(&path), None, "{path}");
        }
    }

    #[test]
    fn anything_else_is_not_found_and_never_cached() {
        let response = tauri::async_runtime::block_on(serve(None, "/local/not-a-hash"));
        assert_eq!(response.status(), StatusCode::NOT_FOUND);
        assert_eq!(
            response.headers().get(header::CACHE_CONTROL).unwrap(),
            "no-store"
        );
    }
}
