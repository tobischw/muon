//! A local stand-in for a model API, for tests of what the network does to
//! a request: replies streamed whole, streams that break off part way, error
//! statuses, and a server that isn't listening yet. Speaks just enough
//! HTTP/1.1 for one request per connection, and keeps each request's
//! headers for tests of what was sent.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

/// How the server answers one request.
pub enum Reply {
    /// A complete SSE body.
    Stream(String),
    /// The start of an SSE body, then the connection drops mid-response.
    BreakAfter(String),
    /// A status with a JSON body, and the headers given.
    Status(u16, String, Vec<(&'static str, String)>),
}

/// A request's header lines, names in lowercase.
pub type Head = [(String, String)];

type Handler = Arc<dyn Fn(&Head, &str) -> Reply + Send + Sync>;

pub struct FakeApi {
    port: u16,
    requests: Arc<AtomicUsize>,
    heads: Heads,
}

/// Each request's header lines, in the order the requests arrived.
type Heads = Arc<Mutex<Vec<Vec<(String, String)>>>>;

impl FakeApi {
    /// Listen now; `handler` answers each request from its body.
    pub async fn start(handler: impl Fn(&str) -> Reply + Send + Sync + 'static) -> Self {
        Self::start_with_headers(move |_, body| handler(body)).await
    }

    /// Listen now; `handler` answers each request from its headers and body.
    pub async fn start_with_headers(
        handler: impl Fn(&Head, &str) -> Reply + Send + Sync + 'static,
    ) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let port = listener.local_addr().expect("address").port();
        let api = Self {
            port,
            requests: Arc::default(),
            heads: Heads::default(),
        };
        let counters = (api.requests.clone(), api.heads.clone());
        tokio::spawn(serve(listener, Arc::new(handler), counters));
        api
    }

    /// Refuse connections (nothing listens) for `offline`, then answer like [`Self::start`].
    pub async fn start_after(
        offline: Duration,
        handler: impl Fn(&str) -> Reply + Send + Sync + 'static,
    ) -> Self {
        let port = unused_port();
        let api = Self {
            port,
            requests: Arc::default(),
            heads: Heads::default(),
        };
        let handler: Handler = Arc::new(move |_: &Head, body: &str| handler(body));
        let counters = (api.requests.clone(), api.heads.clone());
        tokio::spawn(async move {
            tokio::time::sleep(offline).await;
            let listener = TcpListener::bind(("127.0.0.1", port))
                .await
                .expect("rebind");
            serve(listener, handler, counters).await;
        });
        api
    }

    /// A base URL where nothing ever listens.
    pub fn unreachable_url() -> String {
        format!("http://127.0.0.1:{}/v1", unused_port())
    }

    pub fn base_url(&self) -> String {
        format!("http://127.0.0.1:{}/v1", self.port)
    }

    /// Requests answered so far.
    pub fn requests(&self) -> usize {
        self.requests.load(Ordering::SeqCst)
    }

    /// The value of header `name` (any case) in each request so far, in
    /// order; `None` where a request didn't send it.
    pub fn header(&self, name: &str) -> Vec<Option<String>> {
        let heads = self.heads.lock().expect("heads lock");
        heads
            .iter()
            .map(|head| {
                head.iter()
                    .find(|(n, _)| n.eq_ignore_ascii_case(name))
                    .map(|(_, value)| value.clone())
            })
            .collect()
    }
}

/// A port nothing listens on: bound, then let go.
fn unused_port() -> u16 {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("bind");
    listener.local_addr().expect("address").port()
}

async fn serve(
    listener: TcpListener,
    handler: Handler,
    (requests, heads): (Arc<AtomicUsize>, Heads),
) {
    while let Ok((mut stream, _)) = listener.accept().await {
        let (handler, requests, heads) = (handler.clone(), requests.clone(), heads.clone());
        tokio::spawn(async move {
            let Some((head, body)) = read_request(&mut stream).await else {
                return;
            };
            let reply = handler(&head, &body);
            heads.lock().expect("heads lock").push(head);
            requests.fetch_add(1, Ordering::SeqCst);
            let _ = answer(&mut stream, reply).await;
        });
    }
}

/// The request's header lines and body, once it has fully arrived.
async fn read_request(stream: &mut TcpStream) -> Option<(Vec<(String, String)>, String)> {
    let mut buffer = Vec::new();
    let mut chunk = [0u8; 8192];
    loop {
        let n = stream.read(&mut chunk).await.ok()?;
        if n == 0 {
            return None;
        }
        buffer.extend_from_slice(&chunk[..n]);
        let Some(end) = buffer.windows(4).position(|w| w == b"\r\n\r\n") else {
            continue;
        };
        let head: Vec<(String, String)> = String::from_utf8_lossy(&buffer[..end])
            .lines()
            .skip(1)
            .filter_map(|line| line.split_once(':'))
            .map(|(name, value)| (name.trim().to_lowercase(), value.trim().to_owned()))
            .collect();
        let length: usize = head
            .iter()
            .find(|(name, _)| name == "content-length")
            .and_then(|(_, v)| v.parse().ok())
            .unwrap_or(0);
        if let Some(body) = buffer.get(end + 4..end + 4 + length) {
            return Some((head, String::from_utf8_lossy(body).into_owned()));
        }
    }
}

async fn answer(stream: &mut TcpStream, reply: Reply) -> std::io::Result<()> {
    match reply {
        Reply::Stream(body) => {
            let head = format!(
                "HTTP/1.1 200 OK\r\ncontent-type: text/event-stream\r\ncontent-length: {}\r\nconnection: close\r\n\r\n",
                body.len()
            );
            stream.write_all(head.as_bytes()).await?;
            stream.write_all(body.as_bytes()).await?;
        }
        Reply::BreakAfter(body) => {
            // Chunked, and cut before the last chunk: the client sees a broken body.
            let head = "HTTP/1.1 200 OK\r\ncontent-type: text/event-stream\r\ntransfer-encoding: chunked\r\nconnection: close\r\n\r\n";
            stream.write_all(head.as_bytes()).await?;
            let chunk = format!("{:x}\r\n{body}\r\n", body.len());
            stream.write_all(chunk.as_bytes()).await?;
            stream.flush().await?;
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        Reply::Status(status, body, headers) => {
            let mut head = format!(
                "HTTP/1.1 {status} Error\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n",
                body.len()
            );
            for (name, value) in headers {
                head.push_str(&format!("{name}: {value}\r\n"));
            }
            head.push_str("\r\n");
            stream.write_all(head.as_bytes()).await?;
            stream.write_all(body.as_bytes()).await?;
        }
    }
    stream.shutdown().await
}

/// Anthropic Messages SSE for `events`.
pub fn anthropic_sse(events: &[Value]) -> String {
    events
        .iter()
        .map(|e| {
            format!(
                "event: {}\ndata: {e}\n\n",
                e["type"].as_str().unwrap_or("message")
            )
        })
        .collect()
}

/// The start of an Anthropic reply: `text` streamed in the given pieces, unfinished.
pub fn anthropic_start(pieces: &[&str]) -> Vec<Value> {
    let mut events = vec![
        json!({"type": "message_start", "message": {"usage": {"input_tokens": 10}}}),
        json!({"type": "content_block_start", "index": 0, "content_block": {"type": "text", "text": ""}}),
    ];
    events.extend(pieces.iter().map(|piece| {
        json!({"type": "content_block_delta", "index": 0, "delta": {"type": "text_delta", "text": piece}})
    }));
    events
}

/// A whole Anthropic reply of `text`.
pub fn anthropic_reply(text: &str) -> String {
    let mut events = anthropic_start(&[text]);
    events.extend([
        json!({"type": "content_block_stop", "index": 0}),
        json!({"type": "message_delta", "delta": {"stop_reason": "end_turn"}, "usage": {"output_tokens": 5}}),
        json!({"type": "message_stop"}),
    ]);
    anthropic_sse(&events)
}

/// An Anthropic error body, as a status or an SSE `error` event carries it.
pub fn anthropic_error(kind: &str, message: &str) -> Value {
    json!({"type": "error", "error": {"type": kind, "message": message}})
}

/// A provider that speaks Anthropic Messages to `base_url`, without a key.
pub fn anthropic_provider(base_url: &str) -> Arc<dyn super::Provider> {
    let def = super::definition::parse(&anthropic_definition(base_url)).expect("valid definition");
    super::connect(
        Arc::new(def),
        super::http::Credential::None,
        None,
        Arc::default(),
    )
}

/// A provider file that sends Anthropic requests to `base_url`.
pub fn anthropic_definition(base_url: &str) -> String {
    json!({
        "id": "anthropic",
        "name": "Anthropic",
        "api": "anthropic-messages",
        "baseUrl": base_url,
        "auth": null,
    })
    .to_string()
}
