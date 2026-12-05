//! The A2A client subset Muon needs (docs/external-agents.md §1): read the
//! Agent Card, send one message, follow the reply's stream, cancel it.
//!
//! Muon speaks A2A 1.0 over the JSON-RPC binding. It also talks to 0.3
//! agents: chosen from the card, or after a 1.0 method name is unknown.
//! Responses of both versions are normalized here, so the rest of Muon sees
//! one shape.

use std::sync::LazyLock;
use std::time::Duration;

use base64::Engine as _;
use base64::engine::general_purpose::{STANDARD, URL_SAFE};
use futures::StreamExt;
use reqwest::header::{CONTENT_TYPE, RETRY_AFTER};
use serde_json::{Value, json};
use tokio::time::Instant;
use tokio_util::sync::CancellationToken;

use crate::http_guard;
use crate::net::{self, Retries, RetryPolicy};
use crate::protocol::ExternalReplyStatus;
use crate::provider::sse::SseDecoder;

#[cfg(test)]
mod retry_tests;

const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
/// Give up when the stream goes silent this long.
const IDLE_TIMEOUT: Duration = Duration::from_secs(120);
const CARD_TIMEOUT: Duration = Duration::from_secs(10);
const CANCEL_TIMEOUT: Duration = Duration::from_secs(5);
const METHOD_NOT_FOUND: i64 = -32601;
/// `UnsupportedOperationError`, e.g. streaming on an agent that doesn't stream.
const UNSUPPORTED_OPERATION: i64 = -32004;
/// `VersionNotSupportedError` (1.0): the agent doesn't speak the `A2A-Version` sent.
const VERSION_NOT_SUPPORTED: i64 = -32009;

/// The most of one reply read off the wire, files included, so an agent
/// can't fill memory with an endless stream.
const MAX_REPLY_BYTES: usize = 32 * 1024 * 1024;
/// The most of a task or extended card read in one response.
const MAX_RESULT_BYTES: usize = 4 * 1024 * 1024;

/// For URLs the user or an extension gave: they may be on this computer.
/// Redirects stay on their origin, so credentials never follow to another.
pub(super) fn client() -> &'static reqwest::Client {
    static HTTP: LazyLock<reqwest::Client> = LazyLock::new(|| {
        http_guard::builder()
            .connect_timeout(CONNECT_TIMEOUT)
            .build()
            .expect("HTTP client configuration is valid")
    });
    &HTTP
}

/// For URLs only an Agent Card gave, on another host than the card's: it
/// reaches public addresses only, so a card can't point Muon at this
/// computer, the local network or a cloud metadata service.
pub(super) fn public_client() -> &'static reqwest::Client {
    static HTTP: LazyLock<reqwest::Client> = LazyLock::new(|| {
        http_guard::public_builder()
            .connect_timeout(CONNECT_TIMEOUT)
            .build()
            .expect("HTTP client configuration is valid")
    });
    &HTTP
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Dialect {
    V1,
    V03,
}

/// The A2A methods Muon calls, named as in 1.0.
#[derive(Debug, Clone, Copy)]
enum Method {
    SendMessage,
    SendStreamingMessage,
    SubscribeToTask,
    GetTask,
    CancelTask,
    GetExtendedAgentCard,
}

impl Dialect {
    fn method(self, method: Method) -> &'static str {
        match (self, method) {
            (Self::V1, Method::SendMessage) => "SendMessage",
            (Self::V1, Method::SendStreamingMessage) => "SendStreamingMessage",
            (Self::V1, Method::SubscribeToTask) => "SubscribeToTask",
            (Self::V1, Method::GetTask) => "GetTask",
            (Self::V1, Method::CancelTask) => "CancelTask",
            (Self::V1, Method::GetExtendedAgentCard) => "GetExtendedAgentCard",
            (Self::V03, Method::SendMessage) => "message/send",
            (Self::V03, Method::SendStreamingMessage) => "message/stream",
            (Self::V03, Method::SubscribeToTask) => "tasks/resubscribe",
            (Self::V03, Method::GetTask) => "tasks/get",
            (Self::V03, Method::CancelTask) => "tasks/cancel",
            (Self::V03, Method::GetExtendedAgentCard) => "agent/getAuthenticatedExtendedCard",
        }
    }

    fn header(self) -> &'static str {
        match self {
            Self::V1 => "1.0",
            Self::V03 => "0.3",
        }
    }
}

/// Where and how to talk to one agent, from its card (or the declared URL);
/// see `discovery`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Endpoint {
    pub url: String,
    pub dialect: Dialect,
    pub streaming: bool,
    /// Sent as `tenant` with 1.0 requests, when the card's interface has one.
    pub tenant: Option<String>,
    /// The media types its card accepts; empty when it doesn't say.
    pub accepts: Vec<String>,
    /// Only its card named it, on another host: see [`public_client`].
    pub public_only: bool,
}

impl Endpoint {
    fn client(&self) -> &'static reqwest::Client {
        match self.public_only {
            true => public_client(),
            false => client(),
        }
    }
}

/// The agent's extended card (`GetExtendedAgentCard`), for a client that
/// sends credentials.
pub async fn extended_card(
    endpoint: &Endpoint,
    headers: &[(String, String)],
) -> Result<Value, String> {
    let body = rpc(endpoint, Method::GetExtendedAgentCard, json!({}));
    let response = post(endpoint, headers, &body, false)
        .timeout(CARD_TIMEOUT)
        .send()
        .await
        .map_err(|e| describe(&e))?;
    if !response.status().is_success() {
        return Err(match status_failure(response.status().as_u16()) {
            Failure::Message(message) => message,
            other => format!("{other:?}"),
        });
    }
    let body = http_guard::read_capped(response, MAX_RESULT_BYTES).await?;
    let envelope: Value = serde_json::from_slice(&body).map_err(|e| e.to_string())?;
    match rpc_result(&envelope) {
        Ok(card) if card.is_object() => Ok(card),
        Ok(_) => Err("it answered without a card".into()),
        Err(Failure::Message(message)) => Err(message),
        Err(_) => Err("it doesn't offer one over JSON-RPC".into()),
    }
}

/// One message to send.
pub struct Outgoing<'a> {
    /// The shared conversation; sent as its own text part.
    pub context: Option<&'a str>,
    /// What was sent and held back, as a text part (`metadata.muon.part: "files"`).
    pub files_note: Option<&'a str>,
    pub text: &'a str,
    /// Tags the text part (`metadata.muon.part`), e.g. `fileResponse`.
    pub text_kind: Option<&'static str>,
    /// A data part, e.g. `{ "muonFileResponse": … }`.
    pub data: Option<Value>,
    pub files: &'a [OutFile],
    pub context_id: Option<&'a str>,
    /// Continues a task that asked for input.
    pub task_id: Option<&'a str>,
    pub metadata: Value,
}

/// A file sent as a file part.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OutFile {
    /// Worktree-relative or `artifact:`; the part's `filename`.
    pub path: String,
    pub media_type: &'static str,
    pub bytes: Vec<u8>,
}

/// A file part the agent sent with bytes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InFile {
    pub name: Option<String>,
    pub media_type: Option<String>,
    pub bytes: Vec<u8>,
}

/// The agent asked for files from the thread (docs/external-agents.md §8):
/// `input-required` with a `muonFileRequest` data part, or the text line
/// `muon-file-request: <paths>`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileRequest {
    /// Worktree paths or globs.
    pub paths: Vec<String>,
    pub reason: Option<String>,
}

/// The most paths one request may name.
const MAX_REQUESTED_PATHS: usize = 20;
const TEXT_REQUEST_PREFIX: &str = "muon-file-request:";

/// How a reply ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Reply {
    pub text: String,
    pub status: ExternalReplyStatus,
    pub error: Option<String>,
    pub context_id: Option<String>,
    pub task_id: Option<String>,
    pub files: Vec<InFile>,
    /// Set only with `InputRequired`.
    pub file_request: Option<FileRequest>,
}

/// The reply text grew (`replace: false`, `text` is the addition) or changed.
pub struct TextUpdate {
    pub text: String,
    pub replace: bool,
}

/// Send `message` and follow the reply until it ends, `deadline` passes or
/// `cancel` fires. Never fails: problems end the reply as `Failed`.
///
/// A message the agent didn't take is sent again: while it can't be reached
/// (an outage is waited out) and while it answers that it's busy. A reply
/// whose connection drops part way is picked up again from its task; one
/// that can't be is `Failed` with what text arrived.
pub async fn send(
    endpoint: &Endpoint,
    headers: &[(String, String)],
    message: &Outgoing<'_>,
    deadline: Instant,
    cancel: &CancellationToken,
    on_text: OnText<'_>,
) -> (Reply, Option<Endpoint>) {
    let mut call = Call {
        endpoint,
        headers,
        deadline,
        cancel,
        retries: Retries::new(RetryPolicy::STANDARD),
    };
    let mut reader = Reader::default();
    let first = call.exchange(message, &mut reader, on_text).await;
    let learned = match first {
        // A 0.3 agent doesn't know 1.0's method names: say it again in 0.3.
        Err(Failure::MethodNotFound) if endpoint.dialect == Dialect::V1 => Endpoint {
            dialect: Dialect::V03,
            ..endpoint.clone()
        },
        // It doesn't stream after all: ask for the whole reply at once.
        Err(Failure::Unsupported) if endpoint.streaming => Endpoint {
            streaming: false,
            ..endpoint.clone()
        },
        first => return (reader.finish(first), None),
    };
    let mut call = Call {
        endpoint: &learned,
        ..call
    };
    let mut reader = Reader::default();
    let second = call.exchange(message, &mut reader, on_text).await;
    (reader.finish(second), Some(learned))
}

/// Ask the agent to stop a task. Best effort: errors are only logged.
pub async fn cancel_task(endpoint: &Endpoint, headers: &[(String, String)], task_id: &str) {
    let body = rpc(endpoint, Method::CancelTask, json!({ "id": task_id }));
    let request = post(endpoint, headers, &body, false).timeout(CANCEL_TIMEOUT);
    if let Err(e) = request.send().await {
        tracing::debug!("cancelling external task {task_id} failed: {e}");
    }
}

type OnText<'a> = &'a mut (dyn FnMut(TextUpdate) + Send);

#[derive(Debug, PartialEq, Eq)]
enum Failure {
    /// Or the version sent isn't one it speaks.
    MethodNotFound,
    /// It doesn't do what was asked, like streaming.
    Unsupported,
    Cancelled,
    TimedOut,
    /// The connection broke during the reply, and it couldn't be picked up again.
    Dropped,
    Message(String),
}

fn post(
    endpoint: &Endpoint,
    headers: &[(String, String)],
    body: &Value,
    stream: bool,
) -> reqwest::RequestBuilder {
    let mut request = endpoint
        .client()
        .post(&endpoint.url)
        .header("A2A-Version", endpoint.dialect.header())
        .header(
            "Accept",
            if stream {
                "text/event-stream"
            } else {
                "application/json"
            },
        )
        .json(body);
    for (name, value) in headers {
        request = request.header(name, value);
    }
    request
}

fn rpc(endpoint: &Endpoint, method: Method, mut params: Value) -> Value {
    if let Some(tenant) = endpoint
        .tenant
        .as_ref()
        .filter(|_| endpoint.dialect == Dialect::V1)
    {
        params["tenant"] = json!(tenant);
    }
    json!({
        "jsonrpc": "2.0",
        "id": request_id(),
        "method": endpoint.dialect.method(method),
        "params": params,
    })
}

/// The requests behind one reply. They share the deadline and one retry
/// budget, so re-sends and resumes together can't go on forever.
struct Call<'a> {
    endpoint: &'a Endpoint,
    headers: &'a [(String, String)],
    deadline: Instant,
    cancel: &'a CancellationToken,
    retries: Retries,
}

impl Call<'_> {
    async fn exchange(
        &mut self,
        message: &Outgoing<'_>,
        reader: &mut Reader,
        on_text: OnText<'_>,
    ) -> Result<(), Failure> {
        let dialect = self.endpoint.dialect;
        let method = if self.endpoint.streaming {
            Method::SendStreamingMessage
        } else {
            Method::SendMessage
        };
        // Built once, so a re-send carries the same message id and an agent
        // that did get the first one can tell.
        let body = rpc(self.endpoint, method, params(dialect, message));
        let response = self.open(&body, self.endpoint.streaming).await?;
        match self.follow(response, reader, on_text).await {
            Err(Failure::Dropped) => self.resume(reader, on_text).await,
            outcome => outcome,
        }
    }

    /// POST `body` until the agent takes it: a network that can't be reached
    /// is waited out, and a busy agent is asked again.
    async fn open(&mut self, body: &Value, stream: bool) -> Result<reqwest::Response, Failure> {
        loop {
            let request = post(self.endpoint, self.headers, body, stream);
            let sent = tokio::select! {
                sent = request.send() => sent,
                _ = tokio::time::sleep_until(self.deadline) => return Err(Failure::TimedOut),
                _ = self.cancel.cancelled() => return Err(Failure::Cancelled),
            };
            let (wait, error) = match sent {
                Ok(response) if response.status().is_success() => return Ok(response),
                Ok(response) => {
                    let status = response.status().as_u16();
                    let wait = is_busy(status)
                        .then(|| {
                            self.retries
                                .next(net::Failure::Transient, retry_after(&response))
                        })
                        .flatten();
                    (wait, status_failure(status))
                }
                Err(e) => {
                    let wait = net::is_offline(&e)
                        .then(|| self.retries.next(net::Failure::Offline, None))
                        .flatten();
                    (wait, Failure::Message(describe(&e)))
                }
            };
            if !self.pause(wait, &error).await? {
                return Err(error);
            }
        }
    }

    /// Read the reply off `response` into `reader` until it ends.
    async fn follow(
        &self,
        response: reqwest::Response,
        reader: &mut Reader,
        on_text: OnText<'_>,
    ) -> Result<(), Failure> {
        let is_stream = response
            .headers()
            .get(CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .is_some_and(|v| v.starts_with("text/event-stream"));
        let mut bytes = response.bytes_stream();
        let mut decoder = SseDecoder::default();
        let mut body = Vec::new();
        let mut read = 0;
        loop {
            let idle = (Instant::now() + IDLE_TIMEOUT).min(self.deadline);
            let chunk = tokio::select! {
                chunk = bytes.next() => chunk,
                _ = tokio::time::sleep_until(idle) => return Err(Failure::TimedOut),
                _ = self.cancel.cancelled() => return Err(Failure::Cancelled),
            };
            let Some(chunk) = chunk else { break };
            let chunk = chunk.map_err(|e| {
                tracing::info!(
                    "the reply from {} broke off: {}",
                    http_guard::loggable(&self.endpoint.url),
                    net::describe(&e)
                );
                Failure::Dropped
            })?;
            read += chunk.len();
            if read > MAX_REPLY_BYTES {
                let limit = MAX_REPLY_BYTES >> 20;
                return Err(Failure::Message(format!(
                    "the reply is larger than {limit} MB"
                )));
            }
            if !is_stream {
                body.extend_from_slice(&chunk);
                continue;
            }
            for sse in decoder.push(&chunk) {
                let Ok(envelope) = serde_json::from_str::<Value>(&sse.data) else {
                    continue;
                };
                rpc_result(&envelope).and_then(|result| reader.read(&result, on_text))?;
                if reader.ended() {
                    return Ok(());
                }
            }
        }
        if !is_stream {
            let envelope: Value = serde_json::from_slice(&body)
                .map_err(|e| Failure::Message(format!("unreadable reply: {e}")))?;
            rpc_result(&envelope).and_then(|result| reader.read(&result, on_text))?;
        }
        Ok(())
    }

    /// Pick up a reply whose connection dropped: subscribe to its task again
    /// (`SubscribeToTask`, 0.3's `tasks/resubscribe`). When the agent won't,
    /// say because the task ended meanwhile, read where the task got to.
    async fn resume(&mut self, reader: &mut Reader, on_text: OnText<'_>) -> Result<(), Failure> {
        let Some(task) = reader.task_id.clone().filter(|_| self.endpoint.streaming) else {
            return Err(Failure::Dropped);
        };
        loop {
            let wait = self.retries.next(net::Failure::Transient, None);
            if !self.pause(wait, &Failure::Dropped).await? {
                return Err(Failure::Dropped);
            }
            let body = rpc(
                self.endpoint,
                Method::SubscribeToTask,
                json!({ "id": task }),
            );
            let outcome = match self.open(&body, true).await {
                Ok(response) => self.follow(response, reader, on_text).await,
                Err(failure) => Err(failure),
            };
            match outcome {
                Err(Failure::Dropped) => continue,
                Err(Failure::Message(_) | Failure::MethodNotFound | Failure::Unsupported) => {
                    return self.settle(&task, reader, on_text).await;
                }
                outcome => return outcome,
            }
        }
    }

    /// Read `task` once: the reply ends with it if the task has ended.
    async fn settle(
        &mut self,
        task: &str,
        reader: &mut Reader,
        on_text: OnText<'_>,
    ) -> Result<(), Failure> {
        let body = rpc(self.endpoint, Method::GetTask, json!({ "id": task }));
        let result = async {
            let response = self.open(&body, false).await?;
            let read = http_guard::read_capped(response, MAX_RESULT_BYTES);
            let envelope = tokio::select! {
                body = read => serde_json::from_slice::<Value>(&body.map_err(|_| Failure::Dropped)?)
                    .map_err(|_| Failure::Dropped)?,
                _ = tokio::time::sleep_until(self.deadline) => return Err(Failure::TimedOut),
                _ = self.cancel.cancelled() => return Err(Failure::Cancelled),
            };
            rpc_result(&envelope)
        }
        .await;
        match result {
            // `GetTask` answers with the bare task.
            Ok(task) => reader.read(&json!({ "task": task }), on_text)?,
            Err(failure @ (Failure::Cancelled | Failure::TimedOut)) => return Err(failure),
            Err(_) => return Err(Failure::Dropped),
        }
        if reader.ended() {
            Ok(())
        } else {
            Err(Failure::Dropped)
        }
    }

    /// Sleep out `wait` before trying again after `failure`. False when
    /// there's no wait left, or it would end past the deadline.
    async fn pause(&self, wait: Option<net::Wait>, failure: &Failure) -> Result<bool, Failure> {
        let Some(wait) = wait else {
            return Ok(false);
        };
        if Instant::now() + wait.delay >= self.deadline {
            return Ok(false);
        }
        tracing::info!(
            "retrying {} in {:?} after {failure:?}",
            http_guard::loggable(&self.endpoint.url),
            wait.delay
        );
        if !net::wait(wait.delay, self.cancel).await {
            return Err(Failure::Cancelled);
        }
        Ok(true)
    }
}

/// Statuses that say the agent didn't take the message, so sending it again
/// doesn't ask for the work twice: it timed out reading the request, it's
/// rate limiting, or a gateway has no agent behind it. Narrower than
/// [`net::is_retryable_status`]: a 500 may come after the agent started work.
fn is_busy(status: u16) -> bool {
    matches!(status, 408 | 429 | 502 | 503 | 504)
}

/// `Retry-After` in seconds; a date is left to the backoff.
fn retry_after(response: &reqwest::Response) -> Option<Duration> {
    let value = response.headers().get(RETRY_AFTER)?.to_str().ok()?;
    value.trim().parse().ok().map(Duration::from_secs)
}

fn status_failure(status: u16) -> Failure {
    Failure::Message(match status {
        401 | 403 => format!("it refused the credentials (HTTP {status})"),
        _ => format!("HTTP {status}"),
    })
}

pub(super) fn describe(error: &reqwest::Error) -> String {
    if error.is_connect() {
        "couldn't connect".into()
    } else if error.is_timeout() {
        "the connection timed out".into()
    } else {
        net::describe(error)
    }
}

fn request_id() -> String {
    format!("muon-{}", &uuid::Uuid::new_v4().simple().to_string()[..12])
}

/// A JSON-RPC response's `result`, or its error as a failure.
fn rpc_result(envelope: &Value) -> Result<Value, Failure> {
    if let Some(error) = envelope.get("error") {
        match error["code"].as_i64() {
            Some(METHOD_NOT_FOUND | VERSION_NOT_SUPPORTED) => return Err(Failure::MethodNotFound),
            Some(UNSUPPORTED_OPERATION) => return Err(Failure::Unsupported),
            _ => {}
        }
        let message = error["message"].as_str().unwrap_or("unknown error");
        return Err(Failure::Message(message.to_owned()));
    }
    Ok(envelope.get("result").cloned().unwrap_or(Value::Null))
}

fn params(dialect: Dialect, message: &Outgoing) -> Value {
    let mut parts = Vec::new();
    let text_part = |text: &str, kind: Option<&str>| {
        let mut part = match dialect {
            Dialect::V1 => json!({ "text": text }),
            Dialect::V03 => json!({ "kind": "text", "text": text }),
        };
        if let Some(kind) = kind {
            part["metadata"] = json!({ "muon": { "part": kind } });
            if dialect == Dialect::V1 {
                part["mediaType"] = json!("text/plain");
            }
        }
        part
    };
    if let Some(context) = message.context {
        parts.push(text_part(context, Some("context")));
    }
    if let Some(note) = message.files_note {
        parts.push(text_part(note, Some("files")));
    }
    parts.push(text_part(message.text, message.text_kind));
    if let Some(data) = &message.data {
        parts.push(match dialect {
            Dialect::V1 => json!({ "data": data, "mediaType": "application/json" }),
            Dialect::V03 => json!({ "kind": "data", "data": data }),
        });
    }
    for file in message.files {
        let bytes = STANDARD.encode(&file.bytes);
        let mut part = match dialect {
            Dialect::V1 => {
                json!({ "raw": bytes, "filename": file.path, "mediaType": file.media_type })
            }
            Dialect::V03 => json!({ "kind": "file", "file": {
                "name": file.path, "mimeType": file.media_type, "bytes": bytes } }),
        };
        part["metadata"] = json!({ "muon": { "part": "file", "path": file.path } });
        parts.push(part);
    }
    let mut out = json!({
        "messageId": format!("muon-{}", uuid::Uuid::new_v4().simple()),
        "role": if dialect == Dialect::V1 { "ROLE_USER" } else { "user" },
        "parts": parts,
        "metadata": message.metadata,
    });
    if dialect == Dialect::V03 {
        out["kind"] = json!("message");
    }
    if let Some(id) = message.context_id {
        out["contextId"] = json!(id);
    }
    if let Some(id) = message.task_id {
        out["taskId"] = json!(id);
    }
    json!({
        "message": out,
        "configuration": { "acceptedOutputModes": [
            "text/plain", "text/markdown", "application/json", "image/*", "application/pdf"
        ] },
    })
}

/// What one streamed result is, in either version's shape.
enum Item<'a> {
    Task(&'a Value),
    Message(&'a Value),
    Status(&'a Value),
    Artifact(&'a Value),
}

fn item(result: &Value) -> Option<Item<'_>> {
    // 1.0 wraps each item in a member named for its type.
    let member = |key: &str| result.get(key).filter(|v| v.is_object());
    if let Some(task) = member("task") {
        return Some(Item::Task(task));
    }
    if let Some(message) = member("message") {
        return Some(Item::Message(message));
    }
    if let Some(update) = member("statusUpdate") {
        return Some(Item::Status(update));
    }
    if let Some(update) = member("artifactUpdate") {
        return Some(Item::Artifact(update));
    }
    // 0.3 tags the item itself with `kind`.
    match result["kind"].as_str()? {
        "task" => Some(Item::Task(result)),
        "message" => Some(Item::Message(result)),
        "status-update" => Some(Item::Status(result)),
        "artifact-update" => Some(Item::Artifact(result)),
        _ => None,
    }
}

/// `TASK_STATE_INPUT_REQUIRED` (1.0) and `input-required` (0.3) alike, as the latter.
fn state(status: &Value) -> Option<String> {
    let raw = status["state"].as_str()?;
    let lower = raw.to_ascii_lowercase();
    let bare = lower.strip_prefix("task_state_").unwrap_or(&lower);
    Some(bare.replace('_', "-"))
}

/// What a message's or artifact's parts carry besides text.
#[derive(Default)]
struct Extras {
    files: Vec<InFile>,
    /// Files given by URL, as markdown links; Muon doesn't fetch them.
    links: Vec<String>,
    request: Option<FileRequest>,
    /// Parts Muon can't use (other data, unreadable files).
    unused: usize,
}

/// The text parts, joined; files, links and a file request go into `extras`.
fn read_parts(parts: &Value, extras: &mut Extras) -> String {
    let mut texts = Vec::new();
    for part in parts.as_array().into_iter().flatten() {
        let kind = part["kind"].as_str();
        if let Some(text) = part["text"]
            .as_str()
            .filter(|_| kind.is_none_or(|k| k == "text"))
        {
            texts.push(text);
        } else if let Some(data) = part.get("data").filter(|d| d.is_object()) {
            match file_request(data) {
                Some(request) => extras.request = Some(request),
                None => extras.unused += 1,
            }
        } else if let Some(file) = file_part(part) {
            match file {
                FilePart::Bytes(file) => extras.files.push(file),
                FilePart::Link(link) => extras.links.push(link),
            }
        } else {
            extras.unused += 1;
        }
    }
    texts.concat()
}

enum FilePart {
    Bytes(InFile),
    Link(String),
}

/// A 1.0 part with `raw` or `url`, or a 0.3 `kind: "file"` part.
fn file_part(part: &Value) -> Option<FilePart> {
    let (body, bytes_key, url_key, name_key, type_key) = match part.get("file") {
        Some(file) if part["kind"] == "file" || file.is_object() => {
            (file, "bytes", "uri", "name", "mimeType")
        }
        _ => (part, "raw", "url", "filename", "mediaType"),
    };
    let name = body[name_key].as_str().map(str::to_owned);
    if let Some(data) = body[bytes_key].as_str() {
        let bytes = STANDARD
            .decode(data)
            .or_else(|_| URL_SAFE.decode(data))
            .ok()?;
        let media_type = body[type_key].as_str().map(str::to_owned);
        return Some(FilePart::Bytes(InFile {
            name,
            media_type,
            bytes,
        }));
    }
    let url = body[url_key].as_str()?;
    let label = name.as_deref().unwrap_or(url);
    Some(FilePart::Link(format!("[{label}]({url})")))
}

/// `{ "muonFileRequest": { "paths": [...], "reason": "…" } }`.
fn file_request(data: &Value) -> Option<FileRequest> {
    let request = data.get("muonFileRequest")?;
    let paths: Vec<String> = request["paths"]
        .as_array()?
        .iter()
        .filter_map(|p| p.as_str().map(str::trim))
        .filter(|p| !p.is_empty())
        .take(MAX_REQUESTED_PATHS)
        .map(str::to_owned)
        .collect();
    let reason = request["reason"]
        .as_str()
        .map(str::trim)
        .filter(|r| !r.is_empty())
        .map(str::to_owned);
    (!paths.is_empty()).then_some(FileRequest { paths, reason })
}

/// The `muon-file-request:` line, and `text` without it.
fn text_request(text: &str) -> Option<(FileRequest, String)> {
    let mut request = None;
    let mut kept = Vec::new();
    for line in text.lines() {
        let lower = line.trim_start().to_ascii_lowercase();
        match lower.strip_prefix(TEXT_REQUEST_PREFIX) {
            Some(_) if request.is_none() => {
                let start = line.len() - line.trim_start().len() + TEXT_REQUEST_PREFIX.len();
                let paths: Vec<String> = line[start..]
                    .split([',', ' ', '\t'])
                    .map(|p| p.trim().trim_matches('`'))
                    .filter(|p| !p.is_empty())
                    .take(MAX_REQUESTED_PATHS)
                    .map(str::to_owned)
                    .collect();
                if !paths.is_empty() {
                    request = Some(FileRequest {
                        paths,
                        reason: None,
                    });
                }
            }
            _ => kept.push(line),
        }
    }
    request.map(|r| (r, kept.join("\n").trim().to_owned()))
}

/// One artifact of the task, as streamed so far.
struct ArtifactSoFar {
    id: String,
    text: String,
    files: Vec<InFile>,
}

/// Folds streamed items into the reply so far.
#[derive(Default)]
struct Reader {
    /// In the order first seen.
    artifacts: Vec<ArtifactSoFar>,
    message: Option<String>,
    status_text: Option<String>,
    state: Option<String>,
    task_id: Option<String>,
    context_id: Option<String>,
    /// Files, links and a file request from messages and statuses; unused parts from all.
    extras: Extras,
    /// What the caller was last told.
    shown: String,
}

impl Reader {
    fn read(&mut self, result: &Value, on_text: OnText<'_>) -> Result<(), Failure> {
        match item(result) {
            Some(Item::Task(task)) => {
                self.ids(task, "id");
                for artifact in task["artifacts"].as_array().into_iter().flatten() {
                    self.artifact(artifact, false);
                }
                self.status(&task["status"]);
            }
            Some(Item::Message(message)) => {
                self.ids(message, "taskId");
                self.message = Some(read_parts(&message["parts"], &mut self.extras));
                // A message on its own is the whole reply.
                if self.task_id.is_none() {
                    self.state = Some("completed".into());
                }
            }
            Some(Item::Status(update)) => {
                self.ids(update, "taskId");
                self.status(&update["status"]);
            }
            Some(Item::Artifact(update)) => {
                self.ids(update, "taskId");
                let append = update["append"].as_bool().unwrap_or(false);
                self.artifact(&update["artifact"], append);
            }
            None => {}
        }
        self.announce(on_text);
        Ok(())
    }

    fn ids(&mut self, value: &Value, task_key: &str) {
        if let Some(id) = value[task_key].as_str() {
            self.task_id = Some(id.to_owned());
        }
        if let Some(id) = value["contextId"].as_str() {
            self.context_id = Some(id.to_owned());
        }
    }

    fn status(&mut self, status: &Value) {
        if let Some(state) = state(status) {
            self.state = Some(state);
        }
        if let Some(message) = status.get("message").filter(|m| m.is_object()) {
            let text = read_parts(&message["parts"], &mut self.extras);
            if !text.is_empty() {
                self.status_text = Some(text);
            }
        }
    }

    fn artifact(&mut self, artifact: &Value, append: bool) {
        let id = artifact["artifactId"]
            .as_str()
            .unwrap_or_default()
            .to_owned();
        let mut extras = Extras::default();
        let text = read_parts(&artifact["parts"], &mut extras);
        self.extras.links.append(&mut extras.links);
        self.extras.unused += extras.unused;
        if extras.request.is_some() {
            self.extras.request = extras.request;
        }
        match self.artifacts.iter_mut().find(|a| a.id == id) {
            Some(existing) if append => {
                existing.text.push_str(&text);
                existing.files.append(&mut extras.files);
            }
            Some(existing) => {
                existing.text = text;
                existing.files = extras.files;
            }
            None => self.artifacts.push(ArtifactSoFar {
                id,
                text,
                files: extras.files,
            }),
        }
    }

    fn text(&self) -> String {
        let artifacts: Vec<&str> = self
            .artifacts
            .iter()
            .map(|a| a.text.as_str())
            .filter(|t| !t.is_empty())
            .collect();
        if !artifacts.is_empty() {
            return artifacts.join("\n\n");
        }
        self.message
            .clone()
            .or_else(|| self.status_text.clone())
            .unwrap_or_default()
    }

    fn announce(&mut self, on_text: OnText<'_>) {
        let text = self.text();
        if text == self.shown {
            return;
        }
        let update = match text.strip_prefix(self.shown.as_str()) {
            Some(more) => TextUpdate {
                text: more.to_owned(),
                replace: false,
            },
            None => TextUpdate {
                text: text.clone(),
                replace: true,
            },
        };
        self.shown = text;
        on_text(update);
    }

    /// The task reached a state that ends this reply.
    fn ended(&self) -> bool {
        matches!(
            self.state.as_deref(),
            Some(
                "completed"
                    | "failed"
                    | "canceled"
                    | "cancelled"
                    | "rejected"
                    | "input-required"
                    | "auth-required"
            )
        )
    }

    fn finish(self, outcome: Result<(), Failure>) -> Reply {
        let mut text = self.text();
        let asking = matches!(
            (&outcome, self.state.as_deref()),
            (Ok(()), Some("input-required"))
        );
        let mut file_request = self.extras.request.clone().filter(|_| asking);
        if asking && let Some((request, rest)) = text_request(&text) {
            file_request.get_or_insert(request);
            text = rest;
        }
        if !self.extras.links.is_empty() {
            let links = self.extras.links.join("\n");
            text = [text.as_str(), links.as_str()]
                .join("\n\n")
                .trim()
                .to_owned();
        }
        if self.extras.unused > 0 && !text.is_empty() {
            text.push_str("\n\n(It also sent data Muon doesn't show.)");
        }
        let (status, error) = match (outcome, self.state.as_deref()) {
            (Err(Failure::Cancelled), _) => (ExternalReplyStatus::Cancelled, None),
            (Err(Failure::Message(e)), _) => (ExternalReplyStatus::Failed, Some(e)),
            (Err(Failure::TimedOut), _) => (
                ExternalReplyStatus::Failed,
                Some("it took too long to answer".into()),
            ),
            (Err(Failure::Dropped), _) => (
                ExternalReplyStatus::Failed,
                Some("the connection dropped mid-reply. Mention it again to retry.".into()),
            ),
            (Err(Failure::MethodNotFound), _) => (
                ExternalReplyStatus::Failed,
                Some("it doesn't speak A2A message sending".into()),
            ),
            (Err(Failure::Unsupported), _) => (
                ExternalReplyStatus::Failed,
                Some("it doesn't support that request".into()),
            ),
            (Ok(()), Some("input-required")) => (ExternalReplyStatus::InputRequired, None),
            (Ok(()), Some("failed" | "rejected")) => (
                ExternalReplyStatus::Failed,
                Some(
                    self.status_text
                        .clone()
                        .unwrap_or_else(|| "it couldn't do that".into()),
                ),
            ),
            (Ok(()), Some("auth-required")) => (
                ExternalReplyStatus::Failed,
                Some("it needs you to sign in first".into()),
            ),
            (Ok(()), Some("canceled" | "cancelled")) => (ExternalReplyStatus::Cancelled, None),
            (Ok(()), _) if text.is_empty() && self.files().next().is_none() => (
                ExternalReplyStatus::Failed,
                Some("it ended without answering".into()),
            ),
            (Ok(()), _) => (ExternalReplyStatus::Done, None),
        };
        // A failure's status message is the error, not the reply.
        if status == ExternalReplyStatus::Failed
            && self.artifacts.is_empty()
            && self.message.is_none()
        {
            text.clear();
        }
        let files = self.files().cloned().collect();
        Reply {
            text,
            status,
            error,
            context_id: self.context_id,
            task_id: self.task_id,
            files,
            file_request,
        }
    }

    fn files(&self) -> impl Iterator<Item = &InFile> {
        self.artifacts
            .iter()
            .flat_map(|a| &a.files)
            .chain(&self.extras.files)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read_all(results: &[Value]) -> (Reply, Vec<(String, bool)>) {
        let mut reader = Reader::default();
        let mut updates = Vec::new();
        for result in results {
            reader
                .read(result, &mut |u: TextUpdate| {
                    updates.push((u.text, u.replace))
                })
                .unwrap();
        }
        (reader.finish(Ok(())), updates)
    }

    #[test]
    fn reads_a_streamed_1_0_reply() {
        let (reply, updates) = read_all(&[
            json!({ "task": { "id": "t1", "contextId": "c1", "status": { "state": "TASK_STATE_WORKING" } } }),
            json!({ "artifactUpdate": { "taskId": "t1", "artifact": { "artifactId": "a", "parts": [{ "text": "Looks " }] } } }),
            json!({ "artifactUpdate": { "taskId": "t1", "append": true, "artifact": { "artifactId": "a", "parts": [{ "text": "good." }] }, "lastChunk": true } }),
            json!({ "statusUpdate": { "taskId": "t1", "status": { "state": "TASK_STATE_COMPLETED" } } }),
        ]);
        assert_eq!(reply.text, "Looks good.");
        assert_eq!(reply.status, ExternalReplyStatus::Done);
        assert_eq!(reply.context_id.as_deref(), Some("c1"));
        assert_eq!(reply.task_id.as_deref(), Some("t1"));
        assert_eq!(
            updates,
            vec![("Looks ".into(), false), ("good.".into(), false)]
        );
    }

    #[test]
    fn reads_0_3_items_and_status_messages() {
        let (reply, updates) = read_all(&[
            json!({ "kind": "status-update", "taskId": "t", "contextId": "c", "final": false,
                    "status": { "state": "working", "message": { "kind": "message", "role": "agent", "parts": [{ "kind": "text", "text": "Thinking" }] } } }),
            json!({ "kind": "artifact-update", "taskId": "t", "artifact": { "artifactId": "x", "parts": [{ "kind": "text", "text": "Answer" }, { "kind": "file", "file": {} }] } }),
            json!({ "kind": "status-update", "taskId": "t", "final": true, "status": { "state": "input-required" } }),
        ]);
        assert_eq!(reply.status, ExternalReplyStatus::InputRequired);
        assert_eq!(
            reply.text,
            "Answer\n\n(It also sent data Muon doesn't show.)"
        );
        assert_eq!(reply.file_request, None);
        assert_eq!(
            updates[1],
            ("Answer".into(), true),
            "artifacts replace the status text"
        );
    }

    #[test]
    fn a_plain_message_is_the_whole_reply_and_failures_carry_the_reason() {
        let (reply, _) = read_all(&[
            json!({ "message": { "role": "ROLE_AGENT", "parts": [{ "text": "Hi" }] } }),
        ]);
        assert_eq!(
            (reply.text.as_str(), reply.status),
            ("Hi", ExternalReplyStatus::Done)
        );

        let (reply, _) = read_all(&[json!({ "statusUpdate": { "taskId": "t", "status": {
            "state": "TASK_STATE_FAILED", "message": { "parts": [{ "text": "No key" }] } } } })]);
        assert_eq!(reply.status, ExternalReplyStatus::Failed);
        assert_eq!(reply.error.as_deref(), Some("No key"));
        assert_eq!(reply.text, "");
    }

    #[test]
    fn sends_each_version_its_own_shape() {
        let files = [OutFile {
            path: "src/app.ts".into(),
            media_type: "text/plain",
            bytes: b"let x = 1;".to_vec(),
        }];
        let message = Outgoing {
            context: Some("[User] hi"),
            files_note: None,
            text: "@River thoughts?",
            text_kind: None,
            data: None,
            files: &files,
            context_id: Some("c1"),
            task_id: None,
            metadata: json!({}),
        };
        let v1 = params(Dialect::V1, &message);
        assert_eq!(v1["message"]["role"], "ROLE_USER");
        assert_eq!(
            v1["message"]["parts"][0]["metadata"]["muon"]["part"],
            "context"
        );
        assert_eq!(
            v1["message"]["parts"][1],
            json!({ "text": "@River thoughts?" })
        );
        assert_eq!(v1["message"]["contextId"], "c1");
        let file = &v1["message"]["parts"][2];
        assert_eq!(file["raw"], STANDARD.encode(b"let x = 1;"));
        assert_eq!(file["filename"], "src/app.ts");
        assert_eq!(file["mediaType"], "text/plain");
        assert_eq!(file["metadata"]["muon"]["path"], "src/app.ts");
        let v03 = params(Dialect::V03, &message);
        assert_eq!(v03["message"]["role"], "user");
        assert_eq!(v03["message"]["kind"], "message");
        assert_eq!(v03["message"]["parts"][1]["kind"], "text");
        let file = &v03["message"]["parts"][2];
        assert_eq!(file["kind"], "file");
        assert_eq!(file["file"]["name"], "src/app.ts");
        assert_eq!(file["file"]["mimeType"], "text/plain");
        assert_eq!(
            Dialect::V03.method(Method::SendStreamingMessage),
            "message/stream"
        );
        assert_eq!(
            Dialect::V03.method(Method::SubscribeToTask),
            "tasks/resubscribe"
        );
    }

    #[test]
    fn reads_file_requests_from_data_parts_and_text() {
        let (reply, _) = read_all(&[
            json!({ "artifactUpdate": { "taskId": "t", "artifact": { "artifactId": "a", "parts": [{ "text": "Let me look." }] } } }),
            json!({ "statusUpdate": { "taskId": "t", "status": { "state": "TASK_STATE_INPUT_REQUIRED", "message": { "parts": [
                { "text": "Asking for the store." },
                { "data": { "muonFileRequest": { "paths": ["src/store.ts", " src/**/*.test.ts ", ""], "reason": "To review it" } }, "mediaType": "application/json" }
            ] } } } }),
        ]);
        assert_eq!(reply.status, ExternalReplyStatus::InputRequired);
        assert_eq!(reply.text, "Let me look.");
        assert_eq!(
            reply.file_request,
            Some(FileRequest {
                paths: vec!["src/store.ts".into(), "src/**/*.test.ts".into()],
                reason: Some("To review it".into()),
            })
        );

        // 0.3, and the plain-text fallback, which is taken out of the reply.
        let (reply, _) = read_all(
            &[json!({ "kind": "status-update", "taskId": "t", "status": {
            "state": "input-required", "message": { "parts": [{ "kind": "text",
            "text": "I need the store.\nmuon-file-request: src/store.ts, `docs/*.md`" }] } } })],
        );
        assert_eq!(reply.text, "I need the store.");
        assert_eq!(
            reply.file_request.map(|r| r.paths),
            Some(vec!["src/store.ts".into(), "docs/*.md".into()])
        );

        // A request on a finished task is ignored.
        let (reply, _) = read_all(&[json!({ "statusUpdate": { "taskId": "t", "status": {
            "state": "TASK_STATE_COMPLETED", "message": { "parts": [{ "text": "muon-file-request: a.ts" }] } } } })]);
        assert_eq!(reply.file_request, None);
        assert_eq!(reply.status, ExternalReplyStatus::Done);
    }

    #[test]
    fn collects_files_in_either_dialect() {
        let (reply, _) = read_all(&[
            json!({ "artifactUpdate": { "taskId": "t", "artifact": { "artifactId": "a", "parts": [
                { "text": "Here's the plan." },
                { "raw": STANDARD.encode(b"# Plan"), "filename": "plan.md", "mediaType": "text/markdown" },
                { "url": "https://x.example/big.zip", "filename": "big.zip" }
            ] } } }),
            json!({ "kind": "artifact-update", "taskId": "t", "artifact": { "artifactId": "b", "parts": [
                { "kind": "file", "file": { "name": "a.png", "mimeType": "image/png", "bytes": STANDARD.encode([137u8, 80, 78, 71]) } }
            ] } }),
            json!({ "statusUpdate": { "taskId": "t", "status": { "state": "TASK_STATE_COMPLETED" } } }),
        ]);
        assert_eq!(reply.status, ExternalReplyStatus::Done);
        assert_eq!(
            reply.text,
            "Here's the plan.\n\n[big.zip](https://x.example/big.zip)"
        );
        let names: Vec<_> = reply.files.iter().map(|f| f.name.as_deref()).collect();
        assert_eq!(names, [Some("plan.md"), Some("a.png")]);
        assert_eq!(reply.files[0].bytes, b"# Plan");

        // A reply of only a file is an answer.
        let (reply, _) = read_all(&[json!({ "message": { "parts": [
            { "raw": STANDARD.encode(b"x"), "filename": "x.txt" } ] } })]);
        assert_eq!(reply.status, ExternalReplyStatus::Done);
    }
}
