//! A tiny HTTP server for marketplace tests: files by path, routes that
//! answer from code (a server API, POSTs with JSON bodies too), strong ETags
//! with 304s, and a request log. Good for one request per connection.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

/// A route's answer.
pub struct Reply {
    pub status: u16,
    pub body: Vec<u8>,
    pub headers: Vec<(&'static str, String)>,
}

impl Reply {
    pub fn json(value: &serde_json::Value) -> Self {
        Self {
            status: 200,
            body: value.to_string().into_bytes(),
            headers: Vec::new(),
        }
    }

    pub fn status(status: u16) -> Self {
        Self {
            status,
            body: br#"{"error":{"code":"test","message":"test"}}"#.to_vec(),
            headers: Vec::new(),
        }
    }
}

/// Answers a request's path and query parameters, or passes with `None`.
type Route = Arc<dyn Fn(&str, &HashMap<String, String>) -> Option<Reply> + Send + Sync>;
/// Answers a POST's path and JSON body (`null` when it isn't JSON).
type PostRoute = Arc<dyn Fn(&str, &serde_json::Value) -> Option<Reply> + Send + Sync>;

#[derive(Clone, Default)]
pub struct TestServer {
    files: Arc<Mutex<HashMap<String, Vec<u8>>>>,
    routes: Arc<Mutex<Vec<Route>>>,
    post_routes: Arc<Mutex<Vec<PostRoute>>>,
    requests: Arc<Mutex<Vec<String>>>,
    port: u16,
}

impl TestServer {
    pub async fn start() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let server = Self {
            port: listener.local_addr().expect("address").port(),
            ..Self::default()
        };
        let handle = server.clone();
        tokio::spawn(async move {
            while let Ok((stream, _)) = listener.accept().await {
                let handle = handle.clone();
                tokio::spawn(async move { handle.serve(stream).await });
            }
        });
        server
    }

    /// `http://127.0.0.1:<port>/<path>` without a trailing slash.
    pub fn url(&self, path: &str) -> String {
        format!("http://127.0.0.1:{}/{}", self.port, path.trim_matches('/'))
    }

    pub fn put(&self, path: &str, body: impl Into<Vec<u8>>) {
        self.files
            .lock()
            .unwrap()
            .insert(format!("/{}", path.trim_start_matches('/')), body.into());
    }

    /// Answer requests from code before files are looked up.
    pub fn route(
        &self,
        route: impl Fn(&str, &HashMap<String, String>) -> Option<Reply> + Send + Sync + 'static,
    ) {
        self.routes.lock().unwrap().push(Arc::new(route));
    }

    /// Answer POSTs from code; anything else gets a 405.
    pub fn post_route(
        &self,
        route: impl Fn(&str, &serde_json::Value) -> Option<Reply> + Send + Sync + 'static,
    ) {
        self.post_routes.lock().unwrap().push(Arc::new(route));
    }

    /// Requests so far, as `<path and query> <status>`, with `POST ` in
    /// front of POSTs.
    pub fn requests(&self) -> Vec<String> {
        self.requests.lock().unwrap().clone()
    }

    async fn serve(&self, mut stream: tokio::net::TcpStream) {
        let mut buffer = Vec::new();
        let mut chunk = [0u8; 4096];
        while !buffer.windows(4).any(|w| w == b"\r\n\r\n") {
            match stream.read(&mut chunk).await {
                Ok(0) | Err(_) => return,
                Ok(n) => buffer.extend_from_slice(&chunk[..n]),
            }
        }
        let end = buffer
            .windows(4)
            .position(|w| w == b"\r\n\r\n")
            .expect("a head")
            + 4;
        let head = String::from_utf8_lossy(&buffer[..end]).into_owned();
        let method = head.split_whitespace().next().unwrap_or("GET").to_owned();
        let target = head.split_whitespace().nth(1).unwrap_or("/").to_owned();
        let header = |wanted: &str| {
            head.lines().find_map(|line| {
                let (name, value) = line.split_once(':')?;
                name.eq_ignore_ascii_case(wanted)
                    .then(|| value.trim().to_owned())
            })
        };
        let if_none_match = header("if-none-match");
        let reply = if method == "POST" {
            let length: usize = header("content-length").map_or(0, |n| n.parse().unwrap_or(0));
            let mut body = buffer[end..].to_vec();
            while body.len() < length {
                match stream.read(&mut chunk).await {
                    Ok(0) | Err(_) => return,
                    Ok(n) => body.extend_from_slice(&chunk[..n]),
                }
            }
            self.answer_post(&target, &body)
        } else {
            self.answer(&target)
        };
        let target = if method == "POST" {
            format!("POST {target}")
        } else {
            target
        };
        let mut headers: String = reply
            .headers
            .iter()
            .map(|(name, value)| format!("{name}: {value}\r\n"))
            .collect();
        let (status, body) = if reply.status == 200 {
            let etag = format!("\"{}\"", &super::sha256_hex(&reply.body)[..16]);
            headers.push_str(&format!(
                "ETag: {etag}\r\nCache-Control: public, max-age=300\r\n"
            ));
            if if_none_match.as_deref() == Some(etag.as_str()) {
                (304, Vec::new())
            } else {
                (200, reply.body)
            }
        } else {
            (reply.status, reply.body)
        };
        self.requests
            .lock()
            .unwrap()
            .push(format!("{target} {status}"));
        let response = format!(
            "HTTP/1.1 {status} {}\r\n{headers}Content-Length: {}\r\nConnection: close\r\n\r\n",
            reason(status),
            body.len()
        );
        let _ = stream.write_all(response.as_bytes()).await;
        let _ = stream.write_all(&body).await;
        let _ = stream.shutdown().await;
    }

    fn answer_post(&self, target: &str, body: &[u8]) -> Reply {
        let url = reqwest::Url::parse(&format!("http://test{target}")).expect("a request target");
        let body = serde_json::from_slice(body).unwrap_or(serde_json::Value::Null);
        let routes = self.post_routes.lock().unwrap().clone();
        routes
            .iter()
            .find_map(|route| route(url.path(), &body))
            .unwrap_or_else(|| Reply::status(405))
    }

    fn answer(&self, target: &str) -> Reply {
        let url = reqwest::Url::parse(&format!("http://test{target}")).expect("a request target");
        let query: HashMap<String, String> = url.query_pairs().into_owned().collect();
        let routes = self.routes.lock().unwrap().clone();
        if let Some(reply) = routes.iter().find_map(|route| route(url.path(), &query)) {
            return reply;
        }
        match self.files.lock().unwrap().get(target) {
            Some(body) => Reply {
                status: 200,
                body: body.clone(),
                headers: Vec::new(),
            },
            None => Reply::status(404),
        }
    }
}

fn reason(status: u16) -> &'static str {
    match status {
        200 => "OK",
        304 => "Not Modified",
        404 => "Not Found",
        405 => "Method Not Allowed",
        429 => "Too Many Requests",
        _ => "Status",
    }
}
