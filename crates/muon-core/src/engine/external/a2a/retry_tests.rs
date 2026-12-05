//! Retries and resumes against a scripted local agent: one answer per
//! connection, and a log of the requests it got.

use std::collections::VecDeque;
use std::sync::{Arc, Mutex};

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

use super::*;

/// What the agent does with one connection.
enum Answer {
    Status(u16, Option<&'static str>),
    /// SSE results, then the end of the body.
    Events(Vec<Value>),
    /// SSE results, then the connection breaks with the body unfinished.
    EventsThenDrop(Vec<Value>),
    /// A JSON-RPC result.
    Json(Value),
    /// A JSON-RPC error.
    RpcError(Value),
}

#[derive(Clone, Default)]
struct Agent {
    answers: Arc<Mutex<VecDeque<Answer>>>,
    /// Each request's JSON-RPC body.
    requests: Arc<Mutex<Vec<Value>>>,
}

impl Agent {
    fn new(answers: Vec<Answer>) -> Self {
        Self {
            answers: Arc::new(Mutex::new(answers.into())),
            ..Self::default()
        }
    }

    /// Answer on `port` from now on.
    async fn serve_on(&self, port: u16) {
        self.serve_with(TcpListener::bind(("127.0.0.1", port)).await.unwrap());
    }

    fn serve_with(&self, listener: TcpListener) {
        let agent = self.clone();
        tokio::spawn(async move {
            while let Ok((socket, _)) = listener.accept().await {
                agent.serve(socket).await;
            }
        });
    }

    /// Listens on a port of its own: binding port 0 and keeping the listener, so a test running
    /// alongside can't take the port between choosing it and binding it.
    async fn start(answers: Vec<Answer>) -> (Self, Endpoint) {
        let agent = Self::new(answers);
        let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
        let port = listener.local_addr().unwrap().port();
        agent.serve_with(listener);
        (agent, endpoint(port))
    }

    fn methods(&self) -> Vec<String> {
        let requests = self.requests.lock().unwrap();
        requests
            .iter()
            .map(|r| r["method"].as_str().unwrap_or_default().to_owned())
            .collect()
    }

    async fn serve(&self, mut socket: TcpStream) {
        let Some(body) = read_request(&mut socket).await else {
            return;
        };
        self.requests.lock().unwrap().push(body);
        let answer = self.answers.lock().unwrap().pop_front();
        let (head, body) = match answer {
            None => (
                "HTTP/1.1 404 Not Found\r\nContent-Length: 0".to_owned(),
                String::new(),
            ),
            Some(Answer::Status(status, retry_after)) => {
                let retry_after = retry_after
                    .map(|s| format!("\r\nRetry-After: {s}"))
                    .unwrap_or_default();
                (
                    format!("HTTP/1.1 {status} Status{retry_after}\r\nContent-Length: 0"),
                    String::new(),
                )
            }
            Some(Answer::Json(result)) => json_reply(envelope(result)),
            Some(Answer::RpcError(error)) => {
                json_reply(json!({ "jsonrpc": "2.0", "id": "1", "error": error }))
            }
            Some(Answer::Events(results)) => {
                let body = sse(results);
                (
                    format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}",
                        body.len()
                    ),
                    body,
                )
            }
            Some(Answer::EventsThenDrop(results)) => {
                let body = sse(results);
                // Promise more than is sent, so closing reads as a broken body.
                (
                    format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}",
                        body.len() + 1000
                    ),
                    body,
                )
            }
        };
        let response = format!("{head}\r\nConnection: close\r\n\r\n{body}");
        let _ = socket.write_all(response.as_bytes()).await;
        let _ = socket.flush().await;
    }
}

/// The request's JSON body.
async fn read_request(socket: &mut TcpStream) -> Option<Value> {
    let mut buffer = Vec::new();
    let mut chunk = [0u8; 4096];
    let head_end = loop {
        if let Some(i) = buffer.windows(4).position(|w| w == b"\r\n\r\n") {
            break i + 4;
        }
        match socket.read(&mut chunk).await {
            Ok(0) | Err(_) => return None,
            Ok(n) => buffer.extend_from_slice(&chunk[..n]),
        }
    };
    let head = String::from_utf8_lossy(&buffer[..head_end]).to_ascii_lowercase();
    let length: usize = head
        .lines()
        .find_map(|l| l.strip_prefix("content-length:"))
        .and_then(|v| v.trim().parse().ok())
        .unwrap_or(0);
    while buffer.len() < head_end + length {
        match socket.read(&mut chunk).await {
            Ok(0) | Err(_) => return None,
            Ok(n) => buffer.extend_from_slice(&chunk[..n]),
        }
    }
    serde_json::from_slice(&buffer[head_end..head_end + length]).ok()
}

/// A response's head and body.
fn json_reply(envelope: Value) -> (String, String) {
    let body = envelope.to_string();
    let head = format!(
        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}",
        body.len()
    );
    (head, body)
}

fn envelope(result: Value) -> Value {
    json!({ "jsonrpc": "2.0", "id": "1", "result": result })
}

fn sse(results: Vec<Value>) -> String {
    results
        .into_iter()
        .map(|r| format!("data: {}\n\n", envelope(r)))
        .collect()
}

/// A port nothing listens on, until something binds it again.
fn free_port() -> u16 {
    std::net::TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port()
}

fn endpoint(port: u16) -> Endpoint {
    Endpoint {
        url: format!("http://127.0.0.1:{port}/a2a"),
        dialect: Dialect::V1,
        streaming: true,
        tenant: None,
        accepts: Vec::new(),
        public_only: false,
    }
}

fn message() -> Outgoing<'static> {
    Outgoing {
        context: None,
        files_note: None,
        text: "hi",
        text_kind: None,
        data: None,
        files: &[],
        context_id: None,
        task_id: None,
        metadata: json!({}),
    }
}

/// Send `hi` and wait for the reply, with what streamed in meanwhile.
async fn ask(
    endpoint: &Endpoint,
    deadline: Duration,
    cancel: &CancellationToken,
) -> (Reply, String) {
    let mut streamed = String::new();
    let mut on_text = |update: TextUpdate| match update.replace {
        true => streamed = update.text,
        false => streamed.push_str(&update.text),
    };
    let deadline = Instant::now() + deadline;
    let (reply, _) = send(endpoint, &[], &message(), deadline, cancel, &mut on_text).await;
    (reply, streamed)
}

fn working(text: &str) -> Vec<Value> {
    vec![
        json!({ "task": { "id": "t1", "contextId": "c1", "status": { "state": "TASK_STATE_WORKING" } } }),
        json!({ "artifactUpdate": { "taskId": "t1", "artifact": { "artifactId": "a", "parts": [{ "text": text }] } } }),
    ]
}

fn completed(text: &str) -> Value {
    json!({ "id": "t1", "contextId": "c1", "status": { "state": "TASK_STATE_COMPLETED" },
            "artifacts": [{ "artifactId": "a", "parts": [{ "text": text }] }] })
}

fn answered(text: &str) -> Answer {
    Answer::Events(vec![
        json!({ "message": { "role": "ROLE_AGENT", "parts": [{ "text": text }] } }),
    ])
}

const LONG: Duration = Duration::from_secs(30);

#[tokio::test]
async fn a_refused_connection_is_retried_until_the_agent_is_up() {
    let port = free_port();
    let agent = Agent::new(vec![answered("Hi")]);
    let late = agent.clone();
    tokio::spawn(async move {
        tokio::time::sleep(Duration::from_millis(40)).await;
        late.serve_on(port).await;
    });
    let (reply, streamed) = ask(&endpoint(port), LONG, &CancellationToken::new()).await;
    assert_eq!(reply.status, ExternalReplyStatus::Done, "{:?}", reply.error);
    assert_eq!(streamed, "Hi");
    assert_eq!(agent.methods(), ["SendStreamingMessage"]);
}

#[tokio::test]
async fn an_agent_that_stays_unreachable_fails_once_the_outage_budget_is_spent() {
    let (reply, _) = ask(&endpoint(free_port()), LONG, &CancellationToken::new()).await;
    assert_eq!(reply.status, ExternalReplyStatus::Failed);
    assert_eq!(reply.error.as_deref(), Some("couldn't connect"));
}

#[tokio::test]
async fn a_busy_agent_gets_the_same_message_again() {
    let (agent, endpoint) = Agent::start(vec![
        Answer::Status(429, Some("0")),
        Answer::Status(503, None),
        answered("Hi"),
    ])
    .await;
    let (reply, _) = ask(&endpoint, LONG, &CancellationToken::new()).await;
    assert_eq!(reply.status, ExternalReplyStatus::Done);
    let requests = agent.requests.lock().unwrap();
    assert_eq!(requests.len(), 3);
    let id = |n: usize| requests[n]["params"]["message"]["messageId"].clone();
    assert_eq!(
        (id(0), id(1)),
        (id(2), id(2)),
        "one message, sent three times"
    );
}

#[tokio::test]
async fn errors_that_resending_wont_fix_are_not_retried() {
    for status in [400, 401, 404, 500] {
        let (agent, endpoint) = Agent::start(vec![Answer::Status(status, None)]).await;
        let (reply, _) = ask(&endpoint, LONG, &CancellationToken::new()).await;
        assert_eq!(reply.status, ExternalReplyStatus::Failed);
        assert!(reply.error.unwrap().contains(&status.to_string()));
        assert_eq!(agent.methods().len(), 1, "{status} is sent once");
    }
}

#[tokio::test]
async fn cancelling_ends_a_retry_wait_at_once() {
    let (_agent, endpoint) = Agent::start(vec![Answer::Status(503, Some("60"))]).await;
    let cancel = CancellationToken::new();
    let stop = cancel.clone();
    tokio::spawn(async move {
        tokio::time::sleep(Duration::from_millis(50)).await;
        stop.cancel();
    });
    let started = std::time::Instant::now();
    let (reply, _) = ask(&endpoint, Duration::from_secs(120), &cancel).await;
    assert_eq!(reply.status, ExternalReplyStatus::Cancelled);
    assert!(started.elapsed() < Duration::from_secs(5));
}

#[tokio::test]
async fn a_wait_past_the_deadline_gives_up_with_the_status() {
    let (agent, endpoint) = Agent::start(vec![Answer::Status(503, Some("60"))]).await;
    let started = std::time::Instant::now();
    let (reply, _) = ask(
        &endpoint,
        Duration::from_secs(10),
        &CancellationToken::new(),
    )
    .await;
    assert_eq!(reply.error.as_deref(), Some("HTTP 503"));
    assert!(started.elapsed() < Duration::from_secs(5));
    assert_eq!(agent.methods().len(), 1);
}

#[tokio::test]
async fn a_dropped_stream_resumes_from_its_task() {
    let mut rest = working("Hel");
    rest.push(json!({ "artifactUpdate": { "taskId": "t1", "append": true,
        "artifact": { "artifactId": "a", "parts": [{ "text": "lo" }] } } }));
    rest.push(json!({ "statusUpdate": { "taskId": "t1", "status": { "state": "TASK_STATE_COMPLETED" } } }));
    let (agent, endpoint) = Agent::start(vec![
        Answer::EventsThenDrop(working("Hel")),
        // A resubscription starts with the task as it is.
        Answer::Events(rest),
    ])
    .await;
    let (reply, streamed) = ask(&endpoint, LONG, &CancellationToken::new()).await;
    assert_eq!(reply.status, ExternalReplyStatus::Done, "{:?}", reply.error);
    assert_eq!((reply.text.as_str(), streamed.as_str()), ("Hello", "Hello"));
    assert_eq!(agent.methods(), ["SendStreamingMessage", "SubscribeToTask"]);
    assert_eq!(agent.requests.lock().unwrap()[1]["params"]["id"], "t1");
}

#[tokio::test]
async fn a_task_that_ended_while_disconnected_is_read_back() {
    let (agent, endpoint) = Agent::start(vec![
        Answer::EventsThenDrop(working("Hel")),
        Answer::RpcError(json!({ "code": -32004, "message": "Task is in a terminal state" })),
        Answer::Json(completed("Hello")),
    ])
    .await;
    let (reply, _) = ask(&endpoint, LONG, &CancellationToken::new()).await;
    assert_eq!(reply.status, ExternalReplyStatus::Done, "{:?}", reply.error);
    assert_eq!(reply.text, "Hello");
    assert_eq!(
        agent.methods(),
        ["SendStreamingMessage", "SubscribeToTask", "GetTask"]
    );
}

#[tokio::test]
async fn a_reply_that_cant_be_resumed_fails_and_keeps_what_arrived() {
    let (agent, endpoint) = Agent::start(vec![
        Answer::EventsThenDrop(working("Hel")),
        Answer::Status(404, None),
        Answer::Status(404, None),
    ])
    .await;
    let (reply, _) = ask(&endpoint, LONG, &CancellationToken::new()).await;
    assert_eq!(reply.status, ExternalReplyStatus::Failed);
    assert_eq!(
        reply.error.as_deref(),
        Some("the connection dropped mid-reply. Mention it again to retry.")
    );
    assert_eq!(reply.text, "Hel");
    assert_eq!(
        agent.methods(),
        ["SendStreamingMessage", "SubscribeToTask", "GetTask"]
    );
}

#[tokio::test]
async fn a_drop_before_the_task_is_known_is_not_sent_again() {
    let (agent, endpoint) = Agent::start(vec![Answer::EventsThenDrop(Vec::new())]).await;
    let (reply, _) = ask(&endpoint, LONG, &CancellationToken::new()).await;
    assert_eq!(
        reply.error.as_deref(),
        Some("the connection dropped mid-reply. Mention it again to retry.")
    );
    assert_eq!(agent.methods(), ["SendStreamingMessage"]);
}
