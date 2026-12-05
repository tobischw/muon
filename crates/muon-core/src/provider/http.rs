//! What every translator shares: authenticated requests to the provider's
//! base URL, retries with backoff, and reading a streamed response.

use std::sync::{Arc, LazyLock};
use std::time::Duration;

use futures::StreamExt;
use reqwest::{Method, RequestBuilder};
use serde_json::Value;
use tokio_util::sync::CancellationToken;

use super::definition::{ModelDef, ProviderDef};
use super::event_stream::EventStreamDecoder;
use super::sse::{SseDecoder, SseMessage};
use super::{ListedModel, ModelResponse, ProviderError, StreamEvent};
use super::{aws, limits};
use crate::protocol::now_ms;

const MAX_RETRIES: u32 = 4;
/// Give up if the stream goes silent this long (the APIs send keep-alives).
const IDLE_TIMEOUT: Duration = Duration::from_secs(300);
/// Replaced in `baseUrl` by the provider's region.
const REGION_PLACEHOLDER: &str = "{region}";

fn client() -> &'static reqwest::Client {
    static HTTP: LazyLock<reqwest::Client> = LazyLock::new(|| {
        reqwest::Client::builder()
            .connect_timeout(Duration::from_secs(30))
            .build()
            .expect("HTTP client configuration is valid")
    });
    &HTTP
}

/// A provider definition bound to its credentials and the models it offers.
pub(super) struct Endpoint {
    pub def: Arc<ProviderDef>,
    key: Option<String>,
    /// For providers on AWS: the region, and SigV4 signing when there's no key.
    aws: Option<Arc<aws::Session>>,
    models: Arc<Vec<ModelDef>>,
}

impl Endpoint {
    pub fn new(
        def: Arc<ProviderDef>,
        key: Option<String>,
        aws: Option<Arc<aws::Session>>,
        models: Arc<Vec<ModelDef>>,
    ) -> Self {
        Self {
            def,
            key,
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
    pub fn request_url(&self, method: Method, url: &str) -> Result<RequestBuilder, ProviderError> {
        let mut builder = client().request(method, url);
        if let Some(auth) = &self.def.auth {
            match (&self.key, &self.aws) {
                (Some(key), _) => {
                    builder = builder.header(&auth.header, format!("{}{key}", auth.prefix));
                }
                // Signed when sent, once the body is final.
                (None, Some(_)) => {}
                (None, None) => return Err(ProviderError::MissingApiKey(self.def.name.clone())),
            }
        }
        for (name, value) in &self.def.headers {
            builder = builder.header(name, value);
        }
        Ok(builder)
    }

    /// The request as it goes out: built, and signed if it goes to AWS
    /// without a key. Signing per attempt keeps retries within the time a
    /// signature is valid, and uses refreshed credentials.
    async fn authorize(&self, request: RequestBuilder) -> Result<reqwest::Request, ProviderError> {
        let mut request = request
            .build()
            .map_err(|e| ProviderError::Api(format!("Invalid request: {e}")))?;
        if let (Some(_), None, Some(aws)) = (&self.def.auth, &self.key, &self.aws) {
            aws.sign(&mut request).await?;
        }
        Ok(request)
    }

    /// GET a JSON document, for model lists. Not retried: lists refresh in
    /// the background and the cached one stays in use meanwhile.
    pub async fn get_json(&self, request: RequestBuilder) -> Result<Value, ProviderError> {
        let request = self
            .authorize(request.timeout(Duration::from_secs(30)))
            .await?;
        let response = client()
            .execute(request)
            .await
            .map_err(|e| ProviderError::Network(e.to_string()))?;
        let status = response.status();
        let text = response
            .text()
            .await
            .map_err(|e| ProviderError::Network(e.to_string()))?;
        if !status.is_success() {
            return Err(ProviderError::Api(
                self.error_message(status.as_u16(), &text),
            ));
        }
        serde_json::from_str(&text)
            .map_err(|e| ProviderError::Api(format!("Unexpected reply: {e}")))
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

    /// Send a streaming request and decode its events, retrying failures that
    /// happen before any output reached the UI.
    pub async fn stream<D: StreamDecoder>(
        &self,
        request: RequestBuilder,
        new_decoder: impl Fn() -> D,
        on_event: &mut (dyn FnMut(StreamEvent) + Send),
        cancel: &CancellationToken,
    ) -> Result<ModelResponse, ProviderError> {
        let mut retries = 0;
        loop {
            let attempt = request
                .try_clone()
                .expect("JSON request bodies can be cloned");
            match self.attempt(attempt, new_decoder(), on_event, cancel).await {
                Ok(response) => return Ok(response),
                Err(AttemptError::Fatal(error)) => return Err(error),
                Err(AttemptError::Retryable { message, .. }) if retries == MAX_RETRIES => {
                    return Err(ProviderError::Api(message));
                }
                Err(AttemptError::Retryable {
                    message,
                    retry_after,
                }) => {
                    retries += 1;
                    let delay = retry_after.unwrap_or(Duration::from_secs(1 << retries));
                    on_event(StreamEvent::Retrying(format!(
                        "{message}. Retrying in {}s ({retries}/{MAX_RETRIES})",
                        delay.as_secs()
                    )));
                    tokio::select! {
                        _ = cancel.cancelled() => return Err(ProviderError::Cancelled),
                        _ = tokio::time::sleep(delay) => {}
                    }
                }
            }
        }
    }

    async fn attempt<D: StreamDecoder>(
        &self,
        request: RequestBuilder,
        mut decoder: D,
        on_event: &mut (dyn FnMut(StreamEvent) + Send),
        cancel: &CancellationToken,
    ) -> Result<ModelResponse, AttemptError> {
        let send = async {
            let request = self.authorize(request).await.map_err(AttemptError::Fatal)?;
            client()
                .execute(request)
                .await
                .map_err(|e| AttemptError::Retryable {
                    message: format!("Connection to {} failed: {e}", self.def.name),
                    retry_after: None,
                })
        };
        let response = tokio::select! {
            _ = cancel.cancelled() => return Err(AttemptError::Fatal(ProviderError::Cancelled)),
            result = send => result?,
        };

        let status = response.status();
        if !status.is_success() {
            let retry_after = response
                .headers()
                .get("retry-after")
                .and_then(|v| v.to_str().ok())
                .and_then(|v| v.parse().ok())
                .map(Duration::from_secs);
            let text = response.text().await.unwrap_or_default();
            let message = self.error_message(status.as_u16(), &text);
            let retryable = matches!(status.as_u16(), 408 | 409 | 429 | 500..=599);
            return Err(if retryable {
                AttemptError::Retryable {
                    message,
                    retry_after,
                }
            } else {
                AttemptError::Fatal(ProviderError::Api(message))
            });
        }

        let rate_limits =
            limits::read_rate_limits(&self.def.rate_limits, response.headers(), now_ms());
        let mut bytes = response.bytes_stream();
        let mut frames = Deframer::new(D::FRAMING);
        loop {
            let chunk = tokio::select! {
                _ = cancel.cancelled() => return Err(AttemptError::Fatal(ProviderError::Cancelled)),
                next = tokio::time::timeout(IDLE_TIMEOUT, bytes.next()) => match next {
                    Err(_) => return Err(interrupted(&decoder, "The stream stalled")),
                    Ok(None) => break,
                    Ok(Some(Err(e))) => return Err(interrupted(&decoder, &format!("Stream broke: {e}"))),
                    Ok(Some(Ok(chunk))) => chunk,
                },
            };
            for message in frames.push(&chunk) {
                message
                    .and_then(|message| decoder.handle(&message, on_event))
                    .map_err(|error| interrupted(&decoder, &error))?;
            }
        }
        let emitted = decoder.emitted();
        let finished = decoder.finish().map(|response| ModelResponse {
            rate_limits,
            ..response
        });
        finished.map_err(|error| {
            if emitted {
                AttemptError::Fatal(ProviderError::Network(error))
            } else {
                AttemptError::Retryable {
                    message: error,
                    retry_after: None,
                }
            }
        })
    }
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
    /// Whether any output reached the UI; such attempts can't be retried cleanly.
    fn emitted(&self) -> bool;
    /// The finished response, or why the stream was incomplete.
    fn finish(self) -> Result<ModelResponse, String>;
}

enum AttemptError {
    Retryable {
        message: String,
        retry_after: Option<Duration>,
    },
    Fatal(ProviderError),
}

fn interrupted(decoder: &impl StreamDecoder, message: &str) -> AttemptError {
    if decoder.emitted() {
        AttemptError::Fatal(ProviderError::Network(message.to_owned()))
    } else {
        AttemptError::Retryable {
            message: message.to_owned(),
            retry_after: None,
        }
    }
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
