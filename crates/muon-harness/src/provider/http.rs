//! What every translator shares: authenticated requests to the provider's
//! base URL, retries with backoff, and reading a streamed response.

use std::sync::{Arc, LazyLock};
use std::time::{Duration, Instant};

use futures::StreamExt;
use reqwest::{Method, RequestBuilder};
use serde_json::Value;
use tokio_util::sync::CancellationToken;

use super::definition::{Auth, ModelDef, ProviderDef};
use super::event_stream::EventStreamDecoder;
use super::key_command::KeyCommand;
use super::sse::{SseDecoder, SseMessage};
use super::{ListedModel, ModelResponse, ProviderError, StreamEvent};
use super::{aws, limits};
use crate::http_guard;
use crate::net::{self, Failure, Retries, RetryPolicy};
use crate::protocol::now_ms;

/// Give up on an answer whose headers haven't arrived after this long. Long,
/// because a local model may read a big prompt before it answers at all.
const FIRST_BYTE_TIMEOUT: Duration = Duration::from_secs(300);
/// Give up if the stream goes silent this long between chunks (the APIs send
/// keep-alives). Neither limit caps a long reply's total time.
const IDLE_TIMEOUT: Duration = Duration::from_secs(300);
/// How long an error response's body may take, and how much of it is read:
/// it only feeds the error message.
const ERROR_BODY_TIMEOUT: Duration = Duration::from_secs(15);
const MAX_ERROR_BODY_BYTES: usize = 64 * 1024;
/// Error types (Anthropic, OpenAI) and statuses (Gemini) that mean the
/// request itself is wrong or not allowed: sending it again gets the same answer.
const FATAL_ERROR_TYPES: &[&str] = &[
    "invalid_request_error",
    "authentication_error",
    "permission_error",
    "not_found_error",
    "invalid_api_key",
    "insufficient_quota",
    "context_length_exceeded",
    "INVALID_ARGUMENT",
    "UNAUTHENTICATED",
    "PERMISSION_DENIED",
    "NOT_FOUND",
    "FAILED_PRECONDITION",
];
/// Replaced in `baseUrl` by the provider's region.
const REGION_PLACEHOLDER: &str = "{region}";

fn client() -> &'static reqwest::Client {
    static HTTP: LazyLock<reqwest::Client> = LazyLock::new(|| {
        // Same-origin redirects only: a key header must never follow a
        // redirect to another host.
        http_guard::builder()
            .connect_timeout(Duration::from_secs(30))
            .build()
            .expect("HTTP client configuration is valid")
    });
    &HTTP
}

/// An error response's body, for its message: what arrives within
/// [`ERROR_BODY_TIMEOUT`], up to [`MAX_ERROR_BODY_BYTES`].
async fn error_body(response: reqwest::Response) -> String {
    let read = http_guard::read_capped(response, MAX_ERROR_BODY_BYTES);
    match tokio::time::timeout(ERROR_BODY_TIMEOUT, read).await {
        Ok(Ok(bytes)) => String::from_utf8_lossy(&bytes).into_owned(),
        _ => String::new(),
    }
}

/// Where the key in a provider's `auth` header comes from.
pub(super) enum Credential {
    /// Saved in Settings, or read from the environment.
    Key(String),
    /// Printed by a command, fetched when a request goes out.
    Command(Arc<KeyCommand>),
    /// No key: AWS signing, or no `auth` at all.
    None,
}

/// A provider definition bound to its credentials and the models it offers.
pub(super) struct Endpoint {
    pub def: Arc<ProviderDef>,
    credential: Credential,
    /// For providers on AWS: the region, and SigV4 signing when there's no key.
    aws: Option<Arc<aws::Session>>,
    models: Arc<Vec<ModelDef>>,
}

/// A request ready to send, and the key from a command it carries, so a
/// refusal can renew that key.
struct Authorized {
    request: reqwest::Request,
    command_key: Option<String>,
}

/// The provider refused a key a command printed: renewed once per request.
struct Refused {
    key: String,
    at: Instant,
    error: ProviderError,
}

impl Endpoint {
    pub fn new(
        def: Arc<ProviderDef>,
        credential: Credential,
        aws: Option<Arc<aws::Session>>,
        models: Arc<Vec<ModelDef>>,
    ) -> Self {
        Self {
            def,
            credential,
            aws,
            models,
        }
    }

    /// What's known about a model, also when the list didn't have it.
    pub fn model(&self, id: &str) -> ModelDef {
        self.models
            .iter()
            .find(|m| m.id == id)
            .cloned()
            .unwrap_or_else(|| {
                self.def.describe(&ListedModel {
                    id: id.to_owned(),
                    ..ListedModel::default()
                })
            })
    }

    /// The base URL without a trailing slash, with its `{region}` filled in.
    pub async fn base_url(&self) -> Result<String, ProviderError> {
        let base = self.def.base_url.trim_end_matches('/');
        if !base.contains(REGION_PLACEHOLDER) {
            return Ok(base.to_owned());
        }
        let region = match (&self.aws, &self.def.region) {
            (Some(aws), _) => aws.region().await?,
            (None, Some(region)) => region.clone(),
            (None, None) => {
                return Err(ProviderError::Api(format!(
                    "{}: baseUrl has {REGION_PLACEHOLDER} but the provider file sets no \"region\"",
                    self.def.name
                )));
            }
        };
        Ok(base.replace(REGION_PLACEHOLDER, &region))
    }

    /// A request to `path` under the base URL, with auth and extra headers.
    pub async fn request(
        &self,
        method: Method,
        path: &str,
    ) -> Result<RequestBuilder, ProviderError> {
        let url = format!("{}/{path}", self.base_url().await?);
        self.request_url(method, &url)
    }

    /// A request to any URL of the provider, with auth and extra headers.
    /// A key from a command is added when the request goes out.
    pub fn request_url(&self, method: Method, url: &str) -> Result<RequestBuilder, ProviderError> {
        let mut builder = client().request(method, url);
        if let Some(auth) = &self.def.auth {
            match (&self.credential, &self.aws) {
                (Credential::Key(_) | Credential::Command(_), _)
                    if http_guard::is_plain_http_off_loopback(url) =>
                {
                    return Err(ProviderError::Api(format!(
                        "{}: Muon sends API keys only over https (or plain http to this computer). Use an https baseUrl.",
                        self.def.name
                    )));
                }
                (Credential::Key(key), _) => {
                    builder = builder.header(&auth.header, format!("{}{key}", auth.prefix));
                }
                // Signed or given its key when sent, once the body is final.
                (Credential::Command(_), _) | (Credential::None, Some(_)) => {}
                (Credential::None, None) => {
                    return Err(ProviderError::MissingApiKey(self.def.name.clone()));
                }
            }
        }
        for (name, value) in &self.def.headers {
            builder = builder.header(name, value);
        }
        Ok(builder)
    }

    /// The request as it goes out: built, with the key a command prints
    /// (`renewed`, right after a refusal), or signed if it goes to AWS without
    /// a key. Doing this per attempt keeps retries within the time a signature
    /// is valid, and uses refreshed credentials.
    async fn authorize(
        &self,
        request: RequestBuilder,
        renewed: Option<String>,
    ) -> Result<Authorized, ProviderError> {
        let mut request = request
            .build()
            .map_err(|e| ProviderError::Api(format!("Invalid request: {e}")))?;
        let Some(auth) = &self.def.auth else {
            return Ok(Authorized {
                request,
                command_key: None,
            });
        };
        let command_key = match (&self.credential, &self.aws) {
            (Credential::Command(command), _) => {
                let key = match renewed {
                    Some(key) => key,
                    None => command
                        .key(&self.def.id)
                        .await
                        .map_err(|e| self.command_failed(e))?,
                };
                self.set_key(&mut request, auth, &key)?;
                Some(key)
            }
            (Credential::None, Some(aws)) => {
                aws.sign(&mut request).await?;
                None
            }
            _ => None,
        };
        Ok(Authorized {
            request,
            command_key,
        })
    }

    fn set_key(
        &self,
        request: &mut reqwest::Request,
        auth: &Auth,
        key: &str,
    ) -> Result<(), ProviderError> {
        let name = reqwest::header::HeaderName::try_from(auth.header.as_str()).map_err(|_| {
            ProviderError::Api(format!(
                "{}: auth.header isn't a valid header name",
                self.def.name
            ))
        })?;
        // The command's output was checked to be visible ASCII; a prefix may not be.
        let mut value = reqwest::header::HeaderValue::try_from(format!("{}{key}", auth.prefix))
            .map_err(|_| {
                ProviderError::Api(format!(
                    "{}: auth.prefix can't go in a header",
                    self.def.name
                ))
            })?;
        value.set_sensitive(true);
        request.headers_mut().insert(name, value);
        Ok(())
    }

    fn command_failed(&self, why: String) -> ProviderError {
        ProviderError::Api(format!(
            "{}: couldn't get a key from its command. {why}",
            self.def.name
        ))
    }

    /// After the provider refused a key a command printed: a new key to try
    /// once more with, unless this request already tried one.
    async fn renew(&self, refused: Refused, tried: &mut bool) -> Result<String, ProviderError> {
        let Credential::Command(command) = &self.credential else {
            return Err(refused.error);
        };
        if std::mem::replace(tried, true) {
            return Err(refused.error);
        }
        command
            .renew(&self.def.id, &refused.key, refused.at)
            .await
            .map_err(|e| self.command_failed(e))
    }

    /// GET a JSON document, for model lists. Lists refresh in the background
    /// and the cached one stays in use meanwhile, so failures get only a
    /// couple of quick retries.
    pub async fn get_json(&self, request: RequestBuilder) -> Result<Value, ProviderError> {
        let mut retries = Retries::new(RetryPolicy::STANDARD.quick());
        let (mut renewed, mut tried_renewing) = (None, false);
        loop {
            let attempt = request.try_clone().expect("GET requests can be cloned");
            let retry = match self.get_json_once(attempt, renewed.take()).await {
                Ok(json) => return Ok(json),
                Err(AttemptError::Fatal(error)) => return Err(error),
                Err(AttemptError::KeyRefused(refused)) => {
                    renewed = Some(self.renew(refused, &mut tried_renewing).await?);
                    continue;
                }
                Err(AttemptError::Retryable(retry)) => retry,
            };
            let Some(wait) = retries.next(retry.failure, retry.retry_after) else {
                return Err(ProviderError::Network(retry.message));
            };
            tokio::time::sleep(wait.delay).await;
        }
    }

    async fn get_json_once(
        &self,
        request: RequestBuilder,
        renewed: Option<String>,
    ) -> Result<Value, AttemptError> {
        let authorized = self
            .authorize(request.timeout(Duration::from_secs(30)), renewed)
            .await
            .map_err(AttemptError::Fatal)?;
        let response = client()
            .execute(authorized.request)
            .await
            .map_err(|e| self.send_failed(&e))?;
        let status = response.status();
        let retry_after = retry_after(&response);
        let text = response
            .text()
            .await
            .map_err(|e| AttemptError::Retryable(Retry::transient(net::describe(&e))))?;
        if !status.is_success() {
            let failed = self.status_failed(status.as_u16(), &text, retry_after);
            return Err(refused(status.as_u16(), authorized.command_key, failed));
        }
        serde_json::from_str(&text)
            .map_err(|e| AttemptError::Fatal(ProviderError::Api(format!("Unexpected reply: {e}"))))
    }

    fn error_message(&self, status: u16, body: &str) -> String {
        let json = serde_json::from_str::<Value>(body).unwrap_or_default();
        // Gemini may wrap the error in an array; Ollama sends a bare string.
        let error = if json.is_array() {
            &json[0]["error"]
        } else {
            &json["error"]
        };
        // AWS puts the message at the top level.
        let detail = error["message"]
            .as_str()
            .or(error.as_str())
            .or(json["message"].as_str())
            .or(json["Message"].as_str())
            .map(str::to_owned)
            .unwrap_or_else(|| body.chars().take(300).collect());
        format!("{} API error {status}: {detail}", self.def.name)
    }

    /// Send a streaming request and decode its events, retrying what can
    /// succeed on another try: an unreachable network is waited out, server
    /// errors and broken streams get a few tries. A stream that breaks after
    /// output reached the UI is sent again from the start, after a
    /// `Restarted` that tells the UI to drop what it showed; nothing of it
    /// reached the history, which only takes finished responses.
    pub async fn stream<D: StreamDecoder>(
        &self,
        request: RequestBuilder,
        new_decoder: impl Fn() -> D,
        on_event: &mut (dyn FnMut(StreamEvent) + Send),
        cancel: &CancellationToken,
    ) -> Result<ModelResponse, ProviderError> {
        let mut retries = Retries::new(RetryPolicy::STANDARD);
        let (mut renewed, mut tried_renewing) = (None, false);
        loop {
            let attempt = request
                .try_clone()
                .expect("JSON request bodies can be cloned");
            let sent = self.attempt(attempt, renewed.take(), new_decoder(), on_event, cancel);
            let retry = match sent.await {
                Ok(response) => return Ok(response),
                Err(AttemptError::Fatal(error)) => return Err(error),
                Err(AttemptError::KeyRefused(refused)) => {
                    renewed = Some(self.renew(refused, &mut tried_renewing).await?);
                    continue;
                }
                Err(AttemptError::Retryable(retry)) => retry,
            };
            if retry.emitted {
                on_event(StreamEvent::Restarted {
                    reason: retry.message.clone(),
                });
            }
            let Some(wait) = retries.next(retry.failure, retry.retry_after) else {
                return Err(self.gave_up(&retry, &retries));
            };
            let message = if wait.offline {
                format!("Waiting for the network: {}", retry.message)
            } else {
                let max = retries.policy().max_retries;
                format!(
                    "{}. Retrying ({}/{max})",
                    retry.message,
                    retries.transient()
                )
            };
            on_event(StreamEvent::Retrying {
                message,
                retry_at: now_ms() + wait.delay.as_millis() as u64,
                offline: wait.offline,
            });
            if !net::wait(wait.delay, cancel).await {
                return Err(ProviderError::Cancelled);
            }
        }
    }

    /// The error once retries ran out: what failed, and that it was retried.
    fn gave_up(&self, retry: &Retry, retries: &Retries) -> ProviderError {
        let name = &self.def.name;
        match retry.failure {
            Failure::Offline => {
                let minutes = retries.policy().outage_limit.as_secs().div_ceil(60);
                ProviderError::Network(format!(
                    "couldn't reach {name} for {minutes} min ({}). Check your connection, then retry.",
                    retry.message
                ))
            }
            Failure::Transient => ProviderError::Api(format!(
                "{} (gave up after {} retries)",
                retry.message,
                retries.transient()
            )),
        }
    }

    async fn attempt<D: StreamDecoder>(
        &self,
        request: RequestBuilder,
        renewed: Option<String>,
        mut decoder: D,
        on_event: &mut (dyn FnMut(StreamEvent) + Send),
        cancel: &CancellationToken,
    ) -> Result<ModelResponse, AttemptError> {
        let started = Instant::now();
        let send = async {
            let authorized = self
                .authorize(request, renewed)
                .await
                .map_err(AttemptError::Fatal)?;
            let execute = client().execute(authorized.request);
            match tokio::time::timeout(FIRST_BYTE_TIMEOUT, execute).await {
                Ok(response) => response
                    .map(|r| (r, authorized.command_key))
                    .map_err(|e| self.send_failed(&e)),
                Err(_) => Err(AttemptError::Retryable(Retry::transient(format!(
                    "{} didn't answer within {}s",
                    self.def.name,
                    FIRST_BYTE_TIMEOUT.as_secs()
                )))),
            }
        };
        let (response, command_key) = tokio::select! {
            _ = cancel.cancelled() => return Err(AttemptError::Fatal(ProviderError::Cancelled)),
            result = send => result?,
        };

        let status = response.status();
        if !status.is_success() {
            let retry_after = retry_after(&response);
            let text = error_body(response).await;
            let failed = self.status_failed(status.as_u16(), &text, retry_after);
            return Err(refused(status.as_u16(), command_key, failed));
        }

        let rate_limits =
            limits::read_rate_limits(&self.def.rate_limits, response.headers(), now_ms());
        let mut bytes = response.bytes_stream();
        let mut frames = Deframer::new(D::FRAMING);
        loop {
            let chunk = tokio::select! {
                _ = cancel.cancelled() => return Err(AttemptError::Fatal(ProviderError::Cancelled)),
                next = tokio::time::timeout(IDLE_TIMEOUT, bytes.next()) => match next {
                    Err(_) => return Err(interrupted(&decoder, "The stream stalled".into())),
                    Ok(None) => break,
                    Ok(Some(Err(e))) => {
                        return Err(interrupted(&decoder, format!("The stream broke: {}", net::describe(&e))));
                    }
                    Ok(Some(Ok(chunk))) => chunk,
                },
            };
            for message in frames.push(&chunk) {
                message
                    .and_then(|message| decoder.handle(&message, on_event))
                    .map_err(|error| interrupted(&decoder, error))?;
            }
        }
        for message in frames.finish() {
            message
                .and_then(|message| decoder.handle(&message, on_event))
                .map_err(|error| interrupted(&decoder, error))?;
        }
        let emitted = decoder.emitted();
        let duration_ms = started.elapsed().as_millis() as u64;
        let finished = decoder
            .finish()
            .map(|response| ModelResponse {
                rate_limits,
                duration_ms,
                ..response
            });
        finished.map_err(|error| classify(error, emitted))
    }

    /// A request that got no response: the network, or the connection broke.
    fn send_failed(&self, error: &reqwest::Error) -> AttemptError {
        let message = format!(
            "Connection to {} failed: {}",
            self.def.name,
            net::describe(error)
        );
        let failure = if net::is_offline(error) {
            Failure::Offline
        } else {
            Failure::Transient
        };
        AttemptError::Retryable(Retry {
            failure,
            ..Retry::transient(message)
        })
    }

    /// A response that wasn't a success: retried when the status says the
    /// server may do better later, unless the body says the request is wrong.
    fn status_failed(
        &self,
        status: u16,
        body: &str,
        retry_after: Option<Duration>,
    ) -> AttemptError {
        let message = self.error_message(status, body);
        if !net::is_retryable_status(status) || is_fatal_error(body) {
            return AttemptError::Fatal(ProviderError::Api(message));
        }
        AttemptError::Retryable(Retry {
            retry_after,
            ..Retry::transient(message)
        })
    }
}

/// The server's `Retry-After`, in seconds.
fn retry_after(response: &reqwest::Response) -> Option<Duration> {
    response
        .headers()
        .get("retry-after")
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.trim().parse().ok())
        .map(Duration::from_secs)
}

/// How a streamed response body is cut into messages.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Framing {
    ServerSentEvents,
    /// Binary `application/vnd.amazon.eventstream` frames (Bedrock).
    AwsEventStream,
}

enum Deframer {
    ServerSentEvents(SseDecoder),
    AwsEventStream(EventStreamDecoder),
}

impl Deframer {
    fn new(framing: Framing) -> Self {
        match framing {
            Framing::ServerSentEvents => Self::ServerSentEvents(SseDecoder::default()),
            Framing::AwsEventStream => Self::AwsEventStream(EventStreamDecoder::default()),
        }
    }

    /// The messages `chunk` completes. An `Err` ends the stream.
    fn push(&mut self, chunk: &[u8]) -> Vec<Result<SseMessage, String>> {
        match self {
            Self::ServerSentEvents(sse) => sse.push(chunk).into_iter().map(Ok).collect(),
            Self::AwsEventStream(frames) => frames.push(chunk),
        }
    }

    /// A message the body ended in without its closing blank line.
    fn finish(&mut self) -> Vec<Result<SseMessage, String>> {
        match self {
            Self::ServerSentEvents(sse) => sse.finish().into_iter().map(Ok).collect(),
            Self::AwsEventStream(_) => Vec::new(),
        }
    }
}

/// Rebuilds one response from a provider's stream events.
pub(super) trait StreamDecoder {
    /// How the response body is framed.
    const FRAMING: Framing = Framing::ServerSentEvents;
    /// Read one event. An `Err` is a failure the provider reported mid-stream.
    fn handle(
        &mut self,
        message: &SseMessage,
        on_event: &mut (dyn FnMut(StreamEvent) + Send),
    ) -> Result<(), String>;
    /// Whether any output reached the UI; a retry first tells it to drop that.
    fn emitted(&self) -> bool;
    /// The finished response, or why the stream was incomplete.
    fn finish(self) -> Result<ModelResponse, String>;
}

enum AttemptError {
    Retryable(Retry),
    Fatal(ProviderError),
    /// 401 or 403 for a key a command printed: it may have expired.
    KeyRefused(Refused),
}

/// `failed`, or for a 401 or 403 that refused a key from a command, a refusal
/// to renew the key for. Claude Code's `apiKeyHelper` is run again on both.
fn refused(status: u16, command_key: Option<String>, failed: AttemptError) -> AttemptError {
    match (status, command_key, failed) {
        (401 | 403, Some(key), AttemptError::Fatal(error)) => AttemptError::KeyRefused(Refused {
            key,
            at: Instant::now(),
            error,
        }),
        (_, _, failed) => failed,
    }
}

/// A failed try that another may fix.
struct Retry {
    message: String,
    failure: Failure,
    retry_after: Option<Duration>,
    /// Output reached the UI before it failed.
    emitted: bool,
}

impl Retry {
    fn transient(message: String) -> Self {
        Self {
            message,
            failure: Failure::Transient,
            retry_after: None,
            emitted: false,
        }
    }
}

/// A stream that broke, stalled or reported an error part way.
fn interrupted(decoder: &impl StreamDecoder, message: String) -> AttemptError {
    classify(message, decoder.emitted())
}

/// A failure the stream reported: retried unless it says the request is wrong.
fn classify(message: String, emitted: bool) -> AttemptError {
    if is_fatal_error(&message) {
        return AttemptError::Fatal(ProviderError::Api(message));
    }
    AttemptError::Retryable(Retry {
        emitted,
        ..Retry::transient(message)
    })
}

/// Whether an error body or message names an error type that no retry fixes.
fn is_fatal_error(text: &str) -> bool {
    FATAL_ERROR_TYPES.iter().any(|kind| text.contains(kind))
}

/// One URL path segment or query value, percent-encoded: everything but
/// letters, digits and `-._~`. Bedrock model ids hold `:` and ARNs `/`.
pub(super) fn percent_encode(text: &str) -> String {
    let mut encoded = String::with_capacity(text.len());
    for byte in text.bytes() {
        if byte.is_ascii_alphanumeric() || b"-._~".contains(&byte) {
            encoded.push(byte as char);
        } else {
            encoded.push_str(&format!("%{byte:02X}"));
        }
    }
    encoded
}

/// Feed recorded SSE text through a decoder, as the network would.
#[cfg(test)]
pub(super) fn decode_fixture<D: StreamDecoder>(
    decoder: D,
    sse: &str,
) -> (Result<ModelResponse, String>, Vec<StreamEvent>) {
    decode_frames(decoder, sse.as_bytes())
}

/// Feed a recorded response body through a decoder in its framing, as the
/// network would.
#[cfg(test)]
pub(super) fn decode_frames<D: StreamDecoder>(
    mut decoder: D,
    body: &[u8],
) -> (Result<ModelResponse, String>, Vec<StreamEvent>) {
    let mut events = Vec::new();
    let mut on_event = |e: StreamEvent| events.push(e);
    let mut result = Ok(());
    for message in Deframer::new(D::FRAMING).push(body) {
        result = result.and_then(|()| decoder.handle(&message?, &mut on_event));
    }
    let response = result.and_then(|()| decoder.finish());
    (response, events)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn endpoint() -> Endpoint {
        let def = super::super::definition::parse(
            r#"{"id":"x","name":"X","api":"anthropic-messages","baseUrl":"http://localhost:1"}"#,
        )
        .unwrap();
        Endpoint::new(Arc::new(def), Credential::None, None, Arc::default())
    }

    fn is_retried(error: &AttemptError) -> Option<(Failure, Option<Duration>, bool)> {
        match error {
            AttemptError::Retryable(retry) => {
                Some((retry.failure, retry.retry_after, retry.emitted))
            }
            AttemptError::Fatal(_) | AttemptError::KeyRefused(_) => None,
        }
    }

    #[test]
    fn statuses_are_retried_unless_the_request_itself_is_wrong() {
        let endpoint = endpoint();
        let body =
            |kind: &str| format!(r#"{{"type":"error","error":{{"type":"{kind}","message":"m"}}}}"#);
        for status in [400, 401, 403, 404, 422] {
            let error = endpoint.status_failed(status, &body("api_error"), None);
            assert!(is_retried(&error).is_none(), "{status}");
        }
        let wait = Some(Duration::from_secs(3));
        for status in [408, 409, 429, 500, 503, 529] {
            let error = endpoint.status_failed(status, &body("overloaded_error"), wait);
            assert_eq!(
                is_retried(&error),
                Some((Failure::Transient, wait, false)),
                "{status}"
            );
        }
        // A retryable status whose body says no retry will help.
        let quota = endpoint.status_failed(429, &body("insufficient_quota"), None);
        assert!(is_retried(&quota).is_none());
    }

    #[test]
    fn stream_errors_are_retried_unless_they_name_a_fatal_type() {
        for fatal in [
            "Anthropic API error (invalid_request_error): prompt is too long",
            "Anthropic API error (authentication_error): invalid x-api-key",
            "API error (context_length_exceeded): too many tokens",
            "Gemini API error (INVALID_ARGUMENT): bad schema",
        ] {
            assert!(
                is_retried(&classify(fatal.into(), true)).is_none(),
                "{fatal}"
            );
        }
        for passing in [
            "Anthropic API error (overloaded_error): Overloaded",
            "The stream ended early",
            "The stream broke: connection reset",
            "Gemini API error (UNAVAILABLE): try later",
        ] {
            let retried = is_retried(&classify(passing.into(), true));
            assert_eq!(retried, Some((Failure::Transient, None, true)), "{passing}");
        }
    }

    #[test]
    fn keys_go_over_https_or_to_this_computer_only() {
        let def = super::super::definition::parse(
            r#"{"id":"x","name":"X","api":"anthropic-messages","baseUrl":"http://localhost:1","auth":{"header":"x-api-key"}}"#,
        )
        .unwrap();
        let keyed = Endpoint::new(
            Arc::new(def),
            Credential::Key("sk".into()),
            None,
            Arc::default(),
        );
        assert!(
            keyed
                .request_url(Method::POST, "http://10.0.0.5:8080/v1")
                .is_err()
        );
        assert!(
            keyed
                .request_url(Method::POST, "http://localhost.evil.com/v1")
                .is_err()
        );
        assert!(
            keyed
                .request_url(Method::POST, "http://localhost:8080/v1")
                .is_ok()
        );
        assert!(
            keyed
                .request_url(Method::POST, "https://api.example.com/v1")
                .is_ok()
        );
        // Without a key, a plain-http server on the network is fine.
        assert!(
            endpoint()
                .request_url(Method::POST, "http://10.0.0.5:8080/v1")
                .is_ok()
        );
    }

    #[test]
    fn percent_encodes_ids_for_paths() {
        assert_eq!(
            percent_encode("anthropic.claude-haiku-4-5-20251001-v1:0"),
            "anthropic.claude-haiku-4-5-20251001-v1%3A0"
        );
        assert_eq!(
            percent_encode("arn:aws:bedrock:us-east-1:1:inference-profile/us.x"),
            "arn%3Aaws%3Abedrock%3Aus-east-1%3A1%3Ainference-profile%2Fus.x"
        );
    }
}
