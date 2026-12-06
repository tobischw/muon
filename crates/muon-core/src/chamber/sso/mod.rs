//! Company sign-in (docs/multiplayer/sso.md, protocol §2.10): a host lets
//! people in through the company's OpenID Connect provider instead of
//! invites, the waiting room and the verification code.
//!
//! - [`config`]: what a host accepts, from the `multiplayer.sso` setting.
//! - [`provider`]: the issuer's discovery document and signing keys.
//! - [`verify`]: checking an ID token.
//! - [`tokens`]: the token endpoint, for codes and refreshes.
//! - [`rules`]: who may sign in, what they may open, and what changes when
//!   the host checks them again.
//! - [`browser`]: the client's side, PKCE in the system browser with a
//!   loopback redirect.
//! - [`picture`]: the person's picture from their account, when the host
//!   takes it.
//!
//! The host is the relying party: it redeems the code the client brings and
//! decides who someone is. The client never does.

pub mod browser;
pub mod check;
pub mod config;
#[cfg(test)]
pub(crate) mod fake_issuer;
pub mod picture;
pub mod provider;
pub mod rules;
pub mod tokens;
pub mod verify;

use std::time::Duration;

use anyhow::{Context, Result, bail};
use aws_lc_rs::hkdf;
use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use reqwest::Url;
use serde::de::DeserializeOwned;

use crate::http_guard;

/// How long one request to a provider may take.
const PROVIDER_TIMEOUT: Duration = Duration::from_secs(15);

/// The largest discovery document, key set or token response read.
const MAX_BODY: usize = 256 * 1024;

/// The nonce an ID token for this session must carry (sso.md §3.3): both
/// ends derive it from the Noise handshake hash, so a token is good for
/// exactly one session and nobody can relay it to another.
pub fn nonce(handshake_hash: &[u8; 32]) -> String {
    struct ThirtyTwo;
    impl hkdf::KeyType for ThirtyTwo {
        fn len(&self) -> usize {
            32
        }
    }
    let mut out = [0u8; 32];
    hkdf::Salt::new(hkdf::HKDF_SHA256, &[])
        .extract(handshake_hash)
        .expand(&[b"chamber-sso-nonce"], ThirtyTwo)
        .and_then(|okm| okm.fill(&mut out))
        .expect("32 bytes of HKDF-SHA256 always fit");
    URL_SAFE_NO_PAD.encode(out)
}

/// The HTTP client for a provider: redirects stay on their origin, and
/// nothing waits forever.
fn http() -> reqwest::Client {
    http_guard::builder()
        .timeout(PROVIDER_TIMEOUT)
        .build()
        .expect("the provider client builds")
}

/// `text` as a provider URL: `https://`, or `http://` to this computer
/// (a provider in tests).
pub fn secure_url(text: &str) -> Result<Url> {
    let url = Url::parse(text).with_context(|| format!("{text} isn't a URL"))?;
    match url.scheme() {
        "https" => Ok(url),
        "http" if http_guard::is_loopback_url(&url) => Ok(url),
        _ => bail!("{text} must be an https:// address"),
    }
}

/// GET `url` as JSON, refusing anything over [`MAX_BODY`].
async fn get_json<T: DeserializeOwned>(http: &reqwest::Client, url: &Url) -> Result<T> {
    let response = http
        .get(url.clone())
        .header("accept", "application/json")
        .send()
        .await
        .with_context(|| format!("{} didn't answer", http_guard::loggable(url.as_str())))?;
    let status = response.status();
    if !status.is_success() {
        bail!("{} answered {status}", http_guard::loggable(url.as_str()));
    }
    let body = http_guard::read_capped(response, MAX_BODY)
        .await
        .map_err(anyhow::Error::msg)?;
    serde_json::from_slice(&body).with_context(|| {
        format!(
            "{} isn't what it should be",
            http_guard::loggable(url.as_str())
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_nonce_is_the_sessions_and_nobody_elses() {
        let one = nonce(&[1; 32]);
        assert_eq!(one, nonce(&[1; 32]));
        assert_ne!(one, nonce(&[2; 32]));
        // 32 bytes, base64url without padding.
        assert_eq!(one.len(), 43);
        assert!(!one.contains('=') && !one.contains('+') && !one.contains('/'));
    }

    #[test]
    fn providers_are_reached_over_tls_except_on_this_computer() {
        assert!(secure_url("https://acme.okta.com").is_ok());
        assert!(secure_url("http://127.0.0.1:8080").is_ok());
        assert!(secure_url("http://acme.okta.com").is_err());
        assert!(secure_url("http://localhost.evil.com").is_err());
        assert!(secure_url("ftp://acme.okta.com").is_err());
    }
}
