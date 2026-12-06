//! The person's picture from their company account (sso.md §5): the ID
//! token's `picture` claim, which Google and Microsoft Entra fill in,
//! fetched once by the host when the `multiplayer.sso` setting has
//! `pictures` on and the person has no picture of their own.
//!
//! The address comes from the provider, and some providers let people edit
//! it, so it's treated like any address someone else chose: `https` only,
//! to public addresses only (redirects included), with a timeout and a size
//! cap, and what comes back is made into a picture like any other
//! ([`avatar::prepare`]), or nothing is kept.

use std::time::Duration;

use anyhow::{Context, Result, bail};
use reqwest::Url;
use reqwest::redirect;

use crate::avatar::{self, Picture};
use crate::http_guard;

/// How long fetching the picture may take, all redirects included.
const TIMEOUT: Duration = Duration::from_secs(5);
/// The largest file fetched: a provider's photo is far smaller.
const MAX_BYTES: usize = 5 * 1024 * 1024;
const MAX_REDIRECTS: usize = 3;

/// Fetch the picture at `address` and make it one.
pub async fn fetch(address: &str) -> Result<Picture> {
    let url = picture_url(address)?;
    let http = http_guard::public_builder()
        .redirect(redirect::Policy::custom(|attempt| {
            let allowed = attempt.previous().len() <= MAX_REDIRECTS
                && picture_url(attempt.url().as_str()).is_ok();
            if allowed {
                attempt.follow()
            } else {
                attempt.stop()
            }
        }))
        .timeout(TIMEOUT)
        .build()
        .context("The picture client doesn't build")?;
    let response = http
        .get(url.clone())
        .header("accept", "image/*")
        .send()
        .await
        .with_context(|| format!("{} didn't answer", http_guard::loggable(url.as_str())))?;
    let status = response.status();
    if !status.is_success() {
        bail!("{} answered {status}", http_guard::loggable(url.as_str()));
    }
    let is_image = response
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| v.trim_start().starts_with("image/"));
    if !is_image {
        bail!("{} isn't an image", http_guard::loggable(url.as_str()));
    }
    let bytes = http_guard::read_capped(response, MAX_BYTES)
        .await
        .map_err(anyhow::Error::msg)?;
    tokio::task::spawn_blocking(move || avatar::prepare(&bytes)).await?
}

/// `address` if a picture may be fetched from it: `https://` to a host
/// that isn't a private or local address. Names are checked again when
/// they resolve (`http_guard::public_builder`). Tests serve pictures from
/// this computer over plain http.
fn picture_url(address: &str) -> Result<Url> {
    let url = Url::parse(address).context("The picture's address isn't a URL")?;
    if cfg!(test) && url.scheme() == "http" && http_guard::is_loopback_url(&url) {
        return Ok(url);
    }
    if url.scheme() != "https" {
        bail!("The picture's address isn't https");
    }
    http_guard::check_public_url(address)
        .map_err(|why| anyhow::anyhow!("The picture's address: {why}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_public_https_addresses_are_fetched() {
        for good in [
            "https://lh3.googleusercontent.com/a/ACg8ocK=s96-c",
            "https://graph.example.com/photo.jpg",
        ] {
            assert!(picture_url(good).is_ok(), "{good}");
        }
        for bad in [
            "http://lh3.googleusercontent.com/a/x",
            "file:///etc/passwd",
            "https://10.0.0.7/photo.png",
            "https://169.254.169.254/latest/meta-data",
            "https://[::1]/photo.png",
            "https://localhost/photo.png",
            "https://printer.localhost/photo.png",
            "not a url",
        ] {
            assert!(picture_url(bad).is_err(), "{bad}");
        }
    }
}
