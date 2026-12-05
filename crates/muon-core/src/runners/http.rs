//! The transport to a runner over HTTP: JSON calls, and its stream as
//! server-sent events (docs/remote-runners.md §5).

use std::net::IpAddr;
use std::time::Duration;

use anyhow::{Context, Result, anyhow, bail};
use async_trait::async_trait;
use futures::StreamExt;
use reqwest::{RequestBuilder, Response, StatusCode, Url};
use serde_json::{Value, json};

use super::transport::{LinkError, Subscription, Transport};
use super::wire::{Command, Frame, Hello};
use crate::protocol::{AgentId, ProjectId};

/// How long a call may take; bundles and streams have no limit.
const CALL_TIMEOUT: Duration = Duration::from_secs(120);
/// The most read from a runner at once, so a broken or hostile one can't
/// fill the desktop's memory: a call's answer, an error or other short
/// answer, one stream event, and a bundle (as large as the runner takes).
const MAX_ANSWER: usize = 128 << 20;
const MAX_SHORT: usize = 64 << 10;
const MAX_EVENT: usize = 32 << 20;
const MAX_BUNDLE: usize = 1 << 30;
/// Idle connections are dropped before the runner closes them (it waits 10 s
/// for a request), so a call never goes out on one that is closing.
const IDLE_CONNECTION: Duration = Duration::from_secs(5);

pub struct Http {
    base: String,
    token: String,
    client: reqwest::Client,
}

impl Http {
    pub fn new(url: &str, token: &str) -> Result<Self> {
        let base = url.trim().trim_end_matches('/').to_owned();
        let parsed = Url::parse(&base).with_context(|| format!("{base} isn't a URL"))?;
        if !matches!(parsed.scheme(), "http" | "https") {
            bail!("A runner's URL starts with http:// or https://");
        }
        let client = reqwest::Client::builder()
            .connect_timeout(Duration::from_secs(10))
            .pool_idle_timeout(IDLE_CONNECTION)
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
                let body = read_capped(response, MAX_SHORT).await.unwrap_or_default();
                let body: Value = serde_json::from_slice(&body).unwrap_or(Value::Null);
                match body["error"].as_str() {
                    Some(error) => Err(anyhow!("{error}")),
                    None => Err(anyhow!("The runner answered {status}")),
                }
            }
        }
    }
}

impl Http {
    /// Plain http carries the token and the code in the clear, so it's only
    /// used where the network keeps them private: this machine (an SSH
    /// tunnel) or a Tailscale address, whose traffic WireGuard encrypts.
    /// Anything else needs https. Checked on every connect, so a runner
    /// added before this rule is held to it too.
    async fn check_plain_http(&self) -> Result<()> {
        let url = Url::parse(&self.base)?;
        if url.scheme() != "http" {
            return Ok(());
        }
        let Some(host) = url.host_str() else {
            bail!("{} has no host", self.base);
        };
        let host = host.trim_start_matches('[').trim_end_matches(']');
        let addresses: Vec<IpAddr> = match host.parse() {
            Ok(ip) => vec![ip],
            Err(_) if host == "localhost" => return Ok(()),
            Err(_) => {
                let port = url.port_or_known_default().unwrap_or(80);
                tokio::net::lookup_host((host, port))
                    .await
                    .map_err(|e| LinkError::Unreachable(format!("{host}: {e}")))?
                    .map(|address| address.ip())
                    .collect()
            }
        };
        if addresses.is_empty() || !addresses.iter().all(|ip| is_private_link(*ip)) {
            bail!(
                "{} is plain http:// on a network that can read it. Use https://, an SSH tunnel or Tailscale.",
                self.base
            );
        }
        Ok(())
    }
}

/// Whether traffic to `ip` over plain http stays private: loopback, or
/// Tailscale's ranges (100.64.0.0/10 and fd7a:115c:a1e0::/48).
fn is_private_link(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(ip) => {
            let [a, b, ..] = ip.octets();
            ip.is_loopback() || (a == 100 && b & 0xc0 == 64)
        }
        IpAddr::V6(ip) => {
            let tailscale = ip.segments()[..3] == [0xfd7a, 0x115c, 0xa1e0];
            ip.is_loopback()
                || tailscale
                || ip
                    .to_ipv4_mapped()
                    .is_some_and(|v4| is_private_link(v4.into()))
        }
    }
}

#[async_trait]
impl Transport for Http {
    async fn hello(&self) -> Result<Hello> {
        self.check_plain_http().await?;
        let request = self
            .request(reqwest::Method::GET, "/v1/hello")
            .timeout(CALL_TIMEOUT);
        let body = read_capped(self.send(request).await?, MAX_ANSWER).await?;
        Ok(serde_json::from_slice(&body)?)
    }

    async fn call(&self, command: Command) -> Result<Value> {
        let request = self
            .request(reqwest::Method::POST, "/v1/call")
            .timeout(CALL_TIMEOUT)
            .json(&command);
        let body = read_capped(self.send(request).await?, MAX_ANSWER).await?;
        Ok(serde_json::from_slice(&body)?)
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
                    if buffer.len() > MAX_EVENT {
                        let lost = anyhow!("The runner sent an event over {MAX_EVENT} bytes");
                        return Some((Err(lost), (bytes, Vec::new())));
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
        let mut url = Url::parse(&format!("{}/v1/projects/{project}/bundle", self.base))?;
        url.query_pairs_mut().append_pair("name", name);
        let request = self.client.post(url).bearer_auth(&self.token).body(bundle);
        let answer = read_capped(self.send(request).await?, MAX_SHORT).await?;
        let answer: Value = serde_json::from_slice(&answer)?;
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
        Ok(Some(read_capped(response, MAX_BUNDLE).await?))
    }
}

/// A response's body, refused once it grows past `limit` bytes.
async fn read_capped(response: Response, limit: usize) -> Result<Vec<u8>> {
    let too_large = || anyhow!("The runner's answer is over {limit} bytes");
    if response
        .content_length()
        .is_some_and(|length| length > limit as u64)
    {
        return Err(too_large());
    }
    let mut body = Vec::new();
    let mut chunks = response.bytes_stream();
    while let Some(chunk) = chunks.next().await {
        let chunk = chunk?;
        if body.len() + chunk.len() > limit {
            return Err(too_large());
        }
        body.extend_from_slice(&chunk);
    }
    Ok(body)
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
    fn plain_http_is_only_for_loopback_and_tailscale() {
        let private = |ip: &str| is_private_link(ip.parse().unwrap());
        for ip in [
            "127.0.0.1",
            "::1",
            "100.101.102.103",
            "fd7a:115c:a1e0::1",
            "::ffff:127.0.0.1",
        ] {
            assert!(private(ip), "{ip}");
        }
        for ip in [
            "192.168.1.20",
            "10.0.0.2",
            "100.128.0.1",
            "8.8.8.8",
            "fe80::1",
            "::ffff:10.0.0.2",
        ] {
            assert!(!private(ip), "{ip}");
        }
    }

    #[tokio::test]
    async fn a_plain_http_runner_on_the_network_is_refused_before_connecting() {
        let lan = Http::new("http://192.168.1.20:7390", "token").unwrap();
        let refused = lan.hello().await.unwrap_err().to_string();
        assert!(refused.contains("https://"), "{refused}");
        let tunnel = Http::new("http://localhost:7390", "token").unwrap();
        tunnel.check_plain_http().await.unwrap();
        let tls = Http::new("https://runner.example.com", "token").unwrap();
        tls.check_plain_http().await.unwrap();
    }

    #[test]
    fn events_are_read_and_pings_skipped() {
        assert!(parse_event(": ping\n\n").is_none());
        let frame = parse_event("data: {\"type\":\"engine\",\"event\":{\"type\":\"extensionsChanged\",\"generation\":2}}\n\n")
            .unwrap()
            .unwrap();
        assert!(matches!(frame, Frame::Engine { .. }));
    }
}
