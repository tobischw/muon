//! The transport to a runner over HTTP: JSON calls, and its stream as
//! server-sent events (docs/remote-runners.md §5).

use std::time::Duration;

use anyhow::{Context, Result, anyhow, bail};
use async_trait::async_trait;
use futures::StreamExt;
use reqwest::{RequestBuilder, Response, StatusCode};
use serde_json::{Value, json};

use super::transport::{LinkError, Subscription, Transport};
use super::wire::{Command, Frame, Hello};
use crate::protocol::{AgentId, ProjectId};

/// How long a call may take; bundles and streams have no limit.
const CALL_TIMEOUT: Duration = Duration::from_secs(120);

pub struct Http {
    base: String,
    token: String,
    client: reqwest::Client,
}

impl Http {
    pub fn new(url: &str, token: &str) -> Result<Self> {
        let base = url.trim().trim_end_matches('/').to_owned();
        let parsed = reqwest::Url::parse(&base).with_context(|| format!("{base} isn't a URL"))?;
        if !matches!(parsed.scheme(), "http" | "https") {
            bail!("A runner's URL starts with http:// or https://");
        }
        let client = reqwest::Client::builder()
            .connect_timeout(Duration::from_secs(10))
            .build()?;
        Ok(Self {
            base,
            token: token.to_owned(),
            client,
        })
    }

    fn request(&self, method: reqwest::Method, path: &str) -> RequestBuilder {
        self.client
            .request(method, format!("{}{path}", self.base))
            .bearer_auth(&self.token)
    }

    /// Send `request`; a refused token, an unreachable runner and the
    /// runner's own errors each come back as what they are.
    async fn send(&self, request: RequestBuilder) -> Result<Response> {
        let response = request
            .send()
            .await
            .map_err(|e| LinkError::Unreachable(format!("{}: {e}", self.base)))?;
        match response.status() {
            StatusCode::UNAUTHORIZED => Err(LinkError::Refused.into()),
            StatusCode::CONFLICT => Err(LinkError::MissingPrerequisites.into()),
            status if status.is_success() => Ok(response),
            status => {
                let body: Value = response.json().await.unwrap_or(Value::Null);
                match body["error"].as_str() {
                    Some(error) => Err(anyhow!("{error}")),
                    None => Err(anyhow!("The runner answered {status}")),
                }
            }
        }
    }
}

#[async_trait]
impl Transport for Http {
    async fn hello(&self) -> Result<Hello> {
        let request = self
            .request(reqwest::Method::GET, "/v1/hello")
            .timeout(CALL_TIMEOUT);
        Ok(self.send(request).await?.json().await?)
    }

    async fn call(&self, command: Command) -> Result<Value> {
        let request = self
            .request(reqwest::Method::POST, "/v1/call")
            .timeout(CALL_TIMEOUT)
            .json(&command);
        Ok(self.send(request).await?.json().await?)
    }

    async fn subscribe(&self, after: u64) -> Result<Subscription> {
        let request = self.request(reqwest::Method::GET, &format!("/v1/stream?after={after}"));
        let bytes = self.send(request).await?.bytes_stream();
        // Bytes, not text, until an event is whole: a chunk can end mid-character.
        let frames = futures::stream::unfold(
            (bytes, Vec::<u8>::new()),
            |(mut bytes, mut buffer)| async move {
                loop {
                    if let Some(end) = buffer.windows(2).position(|w| w == b"\n\n") {
                        let event: Vec<u8> = buffer.drain(..end + 2).collect();
                        match parse_event(&String::from_utf8_lossy(&event)) {
                            Some(frame) => return Some((frame, (bytes, buffer))),
                            None => continue,
                        }
                    }
                    match bytes.next().await? {
                        Ok(chunk) => buffer.extend_from_slice(&chunk),
                        Err(e) => {
                            let lost = LinkError::Unreachable(format!("The stream broke: {e}"));
                            return Some((Err(lost.into()), (bytes, buffer)));
                        }
                    }
                }
            },
        );
        Ok(frames.boxed())
    }

    fn shares_disk(&self) -> bool {
        false
    }

    async fn push_bundle(
        &self,
        project: &ProjectId,
        name: &str,
        bundle: Vec<u8>,
    ) -> Result<String> {
        let mut url = reqwest::Url::parse(&format!("{}/v1/projects/{project}/bundle", self.base))?;
        url.query_pairs_mut().append_pair("name", name);
        let request = self.client.post(url).bearer_auth(&self.token).body(bundle);
        let answer: Value = self.send(request).await?.json().await?;
        answer["head"]
            .as_str()
            .map(str::to_owned)
            .ok_or_else(|| anyhow!("The runner didn't say which commit it got"))
    }

    async fn pull_bundle(&self, thread: &AgentId, have: Vec<String>) -> Result<Option<Vec<u8>>> {
        let request = self
            .request(
                reqwest::Method::POST,
                &format!("/v1/threads/{thread}/bundle"),
            )
            .json(&json!({ "have": have }));
        let response = self.send(request).await?;
        if response.status() == StatusCode::NO_CONTENT {
            return Ok(None);
        }
        Ok(Some(response.bytes().await?.to_vec()))
    }
}

/// One server-sent event's frame; `None` for comments (pings).
fn parse_event(event: &str) -> Option<Result<Frame>> {
    let data: Vec<&str> = event
        .lines()
        .filter_map(|line| line.strip_prefix("data:"))
        .map(str::trim_start)
        .collect();
    if data.is_empty() {
        return None;
    }
    Some(serde_json::from_str(&data.join("\n")).map_err(Into::into))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn events_are_read_and_pings_skipped() {
        assert!(parse_event(": ping\n\n").is_none());
        let frame = parse_event("data: {\"type\":\"engine\",\"event\":{\"type\":\"extensionsChanged\",\"generation\":2}}\n\n")
            .unwrap()
            .unwrap();
        assert!(matches!(frame, Frame::Engine { .. }));
    }
}
