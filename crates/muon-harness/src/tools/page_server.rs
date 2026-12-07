//! Serves an agent's files to the screenshot browser over loopback HTTP.
//!
//! A page opened as a `file://` URL can frame or load any other file on the
//! disk (`~/.muon/config.json` included) straight into the screenshot. Served
//! from `http://127.0.0.1`, it can't load `file:` URLs at all, and every file
//! it asks for goes through the same checks as `read_file`.

use std::convert::Infallible;
use std::path::Path;

use http_body_util::Full;
use hyper::body::Bytes;
use hyper::service::service_fn;
use hyper::{Method, Response, StatusCode, header};
use hyper_util::rt::TokioIo;
use tokio::net::TcpListener;
use tokio::task::{JoinHandle, JoinSet};

use super::Roots;
use crate::protocol::ARTIFACT_PREFIX;

/// Which root the server serves.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Root {
    Worktree,
    Artifacts,
}

impl Root {
    /// The path `Roots::resolve` takes for `relative` inside this root. A
    /// worktree path is anchored with `./`, so a request for `/artifact:x`
    /// stays in the worktree.
    fn path(self, relative: &str) -> String {
        match self {
            Root::Worktree => format!("./{relative}"),
            Root::Artifacts => format!("{ARTIFACT_PREFIX}{relative}"),
        }
    }
}

/// A running server; it stops when dropped.
pub(super) struct PageServer {
    port: u16,
    task: JoinHandle<()>,
}

impl PageServer {
    pub async fn start(roots: Roots, root: Root) -> std::io::Result<Self> {
        let listener = TcpListener::bind(("127.0.0.1", 0)).await?;
        let port = listener.local_addr()?.port();
        let task = tokio::spawn(async move {
            // Dropped with the task, which ends every open connection.
            let mut connections = JoinSet::new();
            while let Ok((stream, _)) = listener.accept().await {
                let roots = roots.clone();
                connections.spawn(async move {
                    let service = service_fn(move |request| {
                        let roots = roots.clone();
                        async move {
                            let response =
                                respond(&roots, root, request.method(), request.uri().path());
                            Ok::<_, Infallible>(response.await)
                        }
                    });
                    let _ = hyper::server::conn::http1::Builder::new()
                        .serve_connection(TokioIo::new(stream), service)
                        .await;
                });
            }
        });
        Ok(Self { port, task })
    }

    /// The URL of `relative` (a path inside the served root).
    pub fn url(&self, relative: &str) -> String {
        format!(
            "http://127.0.0.1:{}/{}",
            self.port,
            percent_encode(relative)
        )
    }
}

impl Drop for PageServer {
    fn drop(&mut self) {
        self.task.abort();
    }
}

async fn respond(roots: &Roots, root: Root, method: &Method, path: &str) -> Response<Full<Bytes>> {
    if !matches!(*method, Method::GET | Method::HEAD) {
        return status(StatusCode::METHOD_NOT_ALLOWED);
    }
    let Some(relative) = percent_decode(path) else {
        return status(StatusCode::BAD_REQUEST);
    };
    let Ok(mut path) = roots.resolve(&root.path(relative.trim_start_matches('/'))) else {
        return status(StatusCode::FORBIDDEN);
    };
    if path.is_dir() {
        path = path.join("index.html");
    }
    match tokio::fs::read(&path).await {
        Ok(bytes) => Response::builder()
            .header(header::CONTENT_TYPE, content_type(&path))
            .header(header::CACHE_CONTROL, "no-store")
            .body(Full::new(Bytes::from(bytes)))
            .unwrap_or_else(|_| status(StatusCode::INTERNAL_SERVER_ERROR)),
        Err(_) => status(StatusCode::NOT_FOUND),
    }
}

fn status(code: StatusCode) -> Response<Full<Bytes>> {
    let mut response = Response::new(Full::new(Bytes::new()));
    *response.status_mut() = code;
    response
}

fn content_type(path: &Path) -> &'static str {
    let extension = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();
    match extension.as_str() {
        "html" | "htm" => "text/html; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "js" | "mjs" => "text/javascript; charset=utf-8",
        "json" | "map" => "application/json",
        "svg" => "image/svg+xml",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "avif" => "image/avif",
        "ico" => "image/x-icon",
        "woff" => "font/woff",
        "woff2" => "font/woff2",
        "ttf" => "font/ttf",
        "otf" => "font/otf",
        "wasm" => "application/wasm",
        "txt" | "md" => "text/plain; charset=utf-8",
        "pdf" => "application/pdf",
        _ => "application/octet-stream",
    }
}

/// Every byte but unreserved characters and `/` as `%XX`.
fn percent_encode(path: &str) -> String {
    let mut out = String::with_capacity(path.len());
    for byte in path.bytes() {
        if byte.is_ascii_alphanumeric() || b"-._~/".contains(&byte) {
            out.push(byte as char);
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

/// `None` for a bad escape or a result that isn't UTF-8.
fn percent_decode(path: &str) -> Option<String> {
    let bytes = path.as_bytes();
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths_survive_the_url() {
        let path = "my pages/a+b ü.html";
        let encoded = percent_encode(path);
        assert_eq!(encoded, "my%20pages/a%2Bb%20%C3%BC.html");
        assert_eq!(percent_decode(&encoded).as_deref(), Some(path));
        assert_eq!(percent_decode("%zz"), None);
        assert_eq!(Root::Worktree.path("artifact:x"), "./artifact:x");
    }

    #[tokio::test]
    async fn serves_only_files_inside_the_root() {
        let outer = tempfile::tempdir().unwrap();
        let cwd = outer.path().join("work");
        std::fs::create_dir_all(cwd.join("site")).unwrap();
        std::fs::write(cwd.join("site/index.html"), "<p>hi</p>").unwrap();
        std::fs::write(outer.path().join("secret.txt"), "secret").unwrap();
        std::os::unix::fs::symlink(outer.path().join("secret.txt"), cwd.join("link.txt")).unwrap();
        let roots = Roots {
            cwd: cwd.clone(),
            artifacts: outer.path().join("artifacts"),
        };
        let get = |path: &'static str| {
            let roots = roots.clone();
            async move {
                respond(&roots, Root::Worktree, &Method::GET, path)
                    .await
                    .status()
            }
        };
        for escape in [
            "/../secret.txt",
            "/%2E%2E/secret.txt",
            "/link.txt",
            "//etc/passwd",
        ] {
            assert_ne!(get(escape).await, StatusCode::OK, "{escape}");
        }
        assert_eq!(get("/missing.html").await, StatusCode::NOT_FOUND);

        let server = PageServer::start(roots, Root::Worktree).await.unwrap();
        let page = reqwest::get(server.url("site/")).await.unwrap();
        assert_eq!(page.status(), 200);
        assert_eq!(
            page.headers()[header::CONTENT_TYPE],
            "text/html; charset=utf-8"
        );
        assert_eq!(page.text().await.unwrap(), "<p>hi</p>");
    }
}
