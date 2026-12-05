//! A card's `iconUrl`, fetched once and kept as a small `data:` URL, so the
//! avatar never loads from the agent's host while the user reads a thread.

use std::time::Duration;

use crate::attachments;
use crate::http_guard;
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;

const ICON_TIMEOUT: Duration = Duration::from_secs(10);
/// As for extension icons: it travels in `participantJoined` events.
pub const MAX_ICON_BYTES: usize = 64 * 1024;

/// The icon at `url`, named by the card read at `card_url`, as a `data:`
/// URL: PNG, JPEG, GIF, WebP or SVG, at most [`MAX_ICON_BYTES`].
pub async fn fetch(card_url: &str, url: &str) -> Result<String, String> {
    if !(url.starts_with("https://") || url.starts_with("http://")) {
        return Err("its icon URL isn't http(s)".into());
    }
    let response = super::client_for(card_url, url)?
        .get(url)
        .timeout(ICON_TIMEOUT)
        .send()
        .await
        .map_err(|e| crate::net::describe(&e))?;
    if !response.status().is_success() {
        return Err(format!("HTTP {}", response.status().as_u16()));
    }
    let declared = response
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or_default()
        .to_ascii_lowercase();
    let bytes = http_guard::read_capped(response, MAX_ICON_BYTES)
        .await
        .map_err(|_| too_large())?;
    let media_type =
        media_type(&bytes, &declared).ok_or("it isn't a PNG, JPEG, GIF, WebP or SVG image")?;
    Ok(format!(
        "data:{media_type};base64,{}",
        STANDARD.encode(&bytes)
    ))
}

fn too_large() -> String {
    format!("the icon is larger than {} KB", MAX_ICON_BYTES / 1024)
}

/// Known by its bytes; SVG, being text, by its declared type and a root tag.
fn media_type(bytes: &[u8], declared: &str) -> Option<&'static str> {
    if let Some(image) = attachments::image_media_type(bytes) {
        return Some(image);
    }
    let text = std::str::from_utf8(bytes).ok()?;
    (declared.starts_with("image/svg+xml") && text.contains("<svg")).then_some("image/svg+xml")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn takes_images_only() {
        assert_eq!(
            media_type(b"\x89PNG\r\n\x1a\nrest", "text/plain"),
            Some("image/png")
        );
        assert_eq!(
            media_type(b"<svg xmlns='x'/>", "image/svg+xml"),
            Some("image/svg+xml")
        );
        assert_eq!(media_type(b"<svg/>", "text/html"), None);
        assert_eq!(media_type(b"<html>", "image/png"), None);
    }
}
