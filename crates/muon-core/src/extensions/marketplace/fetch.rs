//! Hardened HTTP for marketplace traffic, after bb's `marketplace-http.ts`:
//! https only (plain http only to loopback, for local sources), no
//! credentials in URLs, redirects only to https, a size cap per request, 15 s
//! to the first byte and a 30 s stall timeout while reading the body.

use std::time::Duration;

use anyhow::{Result, anyhow, bail};
use futures::StreamExt;
use reqwest::header::{ACCEPT, CONTENT_LENGTH, ETAG, IF_NONE_MATCH, RETRY_AFTER};
use reqwest::{StatusCode, Url, redirect};

const FIRST_BYTE_TIMEOUT: Duration = Duration::from_secs(15);
const STALL_TIMEOUT: Duration = Duration::from_secs(30);
const MAX_REDIRECTS: usize = 5;

/// Refuse URLs a source may not use.
pub fn check_url(url: &Url) -> Result<()> {
    if !url.username().is_empty() || url.password().is_some() {
        bail!("Marketplace URLs can't contain credentials");
    }
    match url.scheme() {
        "https" => Ok(()),
        "http" if is_loopback(url) => Ok(()),
        "http" => bail!(
            "{} uses plain http; marketplaces must use https (http is allowed only for localhost)",
            url.host_str().unwrap_or_default()
        ),
        scheme => bail!("Marketplace URLs must use https, not {scheme}"),
    }
}

fn is_loopback(url: &Url) -> bool {
    let Some(host) = url.host_str() else {
        return false;
    };
    let ip = host.trim_start_matches('[').trim_end_matches(']');
    host == "localhost"
        || ip
            .parse::<std::net::IpAddr>()
            .is_ok_and(|ip| ip.is_loopback())
}

/// A response that wasn't a success, kept typed so callers can tell a
/// missing extension (404) or a rate limit (429) from other trouble.
#[derive(Debug)]
pub struct HttpStatus {
    pub url: Url,
    pub status: u16,
    /// From `Retry-After`, in seconds.
    pub retry_after: Option<Duration>,
}

impl std::fmt::Display for HttpStatus {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{} answered HTTP {}", self.url, self.status)
    }
}

impl std::error::Error for HttpStatus {}

/// The status a fetch failed with, if it got that far.
pub fn http_status(error: &anyhow::Error) -> Option<&HttpStatus> {
    error.downcast_ref::<HttpStatus>()
}

/// What a GET returned.
#[derive(Debug)]
pub enum Fetched {
    /// The cached copy (sent as `If-None-Match`) is still current.
    NotModified,
    Body {
        bytes: Vec<u8>,
        etag: Option<String>,
        /// From `Cache-Control: max-age`.
        max_age: Option<Duration>,
    },
}

#[derive(Clone)]
pub struct Fetcher {
    client: reqwest::Client,
}

impl Default for Fetcher {
    fn default() -> Self {
        let policy = redirect::Policy::custom(|attempt| {
            if attempt.previous().len() >= MAX_REDIRECTS {
                attempt.error("too many redirects")
            } else if attempt.url().scheme() != "https" {
                attempt.error("redirects must go to https")
            } else {
                attempt.follow()
            }
        });
        let client = reqwest::Client::builder()
            .redirect(policy)
            .connect_timeout(FIRST_BYTE_TIMEOUT)
            .user_agent(concat!("muon/", env!("CARGO_PKG_VERSION")))
            .build()
            .expect("the HTTP client builds");
        Self { client }
    }
}

impl Fetcher {
    /// GET `url`, at most `max_bytes`, reporting `(received, total)` as the
    /// body arrives (`total` is 0 when the server doesn't say).
    pub async fn get(
        &self,
        url: &Url,
        etag: Option<&str>,
        max_bytes: u64,
        progress: impl FnMut(u64, u64),
    ) -> Result<Fetched> {
        self.request(url, etag, max_bytes, None, progress).await
    }

    /// GET a JSON document of the server API, asking for JSON so a host
    /// that negotiates content doesn't send its HTML page.
    pub async fn get_json(&self, url: &Url, etag: Option<&str>, max_bytes: u64) -> Result<Fetched> {
        self.request(url, etag, max_bytes, Some("application/json"), |_, _| {})
            .await
    }

    async fn request(
        &self,
        url: &Url,
        etag: Option<&str>,
        max_bytes: u64,
        accept: Option<&str>,
        mut progress: impl FnMut(u64, u64),
    ) -> Result<Fetched> {
        check_url(url)?;
        let mut request = self.client.get(url.clone());
        if let Some(etag) = etag {
            request = request.header(IF_NONE_MATCH, etag);
        }
        if let Some(accept) = accept {
            request = request.header(ACCEPT, accept);
        }
        let response = tokio::time::timeout(FIRST_BYTE_TIMEOUT, request.send())
            .await
            .map_err(|_| {
                anyhow!(
                    "{url} didn't answer within {}s",
                    FIRST_BYTE_TIMEOUT.as_secs()
                )
            })?
            .map_err(|e| anyhow!("Couldn't reach {url}: {}", error_chain(&e)))?;
        let status = response.status();
        if status == StatusCode::NOT_MODIFIED && etag.is_some() {
            return Ok(Fetched::NotModified);
        }
        if !status.is_success() {
            let retry_after = response
                .headers()
                .get(RETRY_AFTER)
                .and_then(|v| v.to_str().ok()?.trim().parse::<u64>().ok())
                .map(Duration::from_secs);
            return Err(HttpStatus {
                url: url.clone(),
                status: status.as_u16(),
                retry_after,
            }
            .into());
        }
        let headers = response.headers();
        let total = headers
            .get(CONTENT_LENGTH)
            .and_then(|v| v.to_str().ok()?.parse::<u64>().ok())
            .unwrap_or(0);
        if total > max_bytes {
            bail!("{url} is {total} bytes; the limit is {max_bytes}");
        }
        let etag = headers
            .get(ETAG)
            .and_then(|v| v.to_str().ok())
            .map(str::to_owned);
        let max_age = headers
            .get(reqwest::header::CACHE_CONTROL)
            .and_then(|v| v.to_str().ok())
            .and_then(max_age);

        let mut bytes = Vec::with_capacity(total as usize);
        let mut stream = response.bytes_stream();
        progress(0, total);
        loop {
            let chunk = tokio::time::timeout(STALL_TIMEOUT, stream.next())
                .await
                .map_err(|_| anyhow!("{url} stalled for {}s", STALL_TIMEOUT.as_secs()))?;
            let Some(chunk) = chunk else { break };
            let chunk = chunk.map_err(|e| anyhow!("Reading {url} failed: {}", error_chain(&e)))?;
            if (bytes.len() + chunk.len()) as u64 > max_bytes {
                bail!("{url} is larger than {max_bytes} bytes");
            }
            bytes.extend_from_slice(&chunk);
            progress(bytes.len() as u64, total);
        }
        Ok(Fetched::Body {
            bytes,
            etag,
            max_age,
        })
    }

    /// GET a whole body; `NotModified` can't happen without an ETag.
    pub async fn get_bytes(&self, url: &Url, max_bytes: u64) -> Result<Vec<u8>> {
        match self.get(url, None, max_bytes, |_, _| {}).await? {
            Fetched::Body { bytes, .. } => Ok(bytes),
            Fetched::NotModified => unreachable!("no ETag was sent"),
        }
    }
}

fn max_age(cache_control: &str) -> Option<Duration> {
    cache_control.split(',').find_map(|directive| {
        let seconds = directive.trim().strip_prefix("max-age=")?;
        Some(Duration::from_secs(seconds.trim().parse().ok()?))
    })
}

/// reqwest hides the useful part ("connection refused") in its sources.
fn error_chain(error: &reqwest::Error) -> String {
    let mut text = error.to_string();
    let mut source = std::error::Error::source(error);
    while let Some(cause) = source {
        text = format!("{text}: {cause}");
        source = cause.source();
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    fn url(text: &str) -> Url {
        Url::parse(text).unwrap()
    }

    #[test]
    fn only_https_or_loopback_http_without_credentials() {
        assert!(check_url(&url("https://market.example.com/v1")).is_ok());
        assert!(check_url(&url("http://127.0.0.1:7337/v1")).is_ok());
        assert!(check_url(&url("http://localhost:7337/v1")).is_ok());
        assert!(check_url(&url("http://[::1]:7337/v1")).is_ok());
        assert!(check_url(&url("http://market.example.com/v1")).is_err());
        assert!(check_url(&url("http://10.0.0.1/v1")).is_err());
        assert!(check_url(&url("https://me:secret@market.example.com/v1")).is_err());
        assert!(check_url(&url("ftp://market.example.com/v1")).is_err());
        assert!(check_url(&url("file:///etc/passwd")).is_err());
    }

    #[test]
    fn reads_max_age() {
        assert_eq!(
            max_age("public, max-age=300"),
            Some(Duration::from_secs(300))
        );
        assert_eq!(max_age("no-cache"), None);
    }
}
