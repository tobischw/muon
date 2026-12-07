//! Reaching a host through a relay (docs/multiplayer/protocol.md §3.7,
//! §12.9): the addresses invites carry for it, and the host's side of the
//! relay protocol ([`host`]). A client needs nothing of its own: it
//! connects to the relay's `/c/<host id>` like to any host, and checks the
//! host's key inside the session. The relay itself is `muon-relay`.

pub mod host;

use anyhow::{Context, Result, bail};
use reqwest::Url;
use serde_json::Value;

use super::HostId;

/// Where clients reach `host` through `relay` (`wss://relay.example.org`):
/// `wss://relay.example.org/c/<host id>`.
pub fn client_address(relay: &str, host: &HostId) -> String {
    format!("{}/c/{host}", relay.trim_end_matches('/'))
}

/// `relay`, parsed: a `wss://` address, or `ws://` on loopback or
/// Tailscale (checked when it's dialed).
pub fn parse(relay: &str) -> Result<Url> {
    let url = Url::parse(relay.trim())
        .with_context(|| format!("{relay} isn't a relay address like wss://relay.example.org"))?;
    if !matches!(url.scheme(), "ws" | "wss") {
        bail!("{relay} isn't a relay address: it starts with wss://");
    }
    Ok(url)
}

/// The relays a `multiplayer.relays` value lists that are relay
/// addresses; any other entry is skipped with a warning.
pub fn usable(listed: Option<&Value>) -> Vec<String> {
    let listed = listed
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or_default();
    listed
        .iter()
        .filter_map(Value::as_str)
        .filter(|relay| match parse(relay) {
            Ok(_) => true,
            Err(e) => {
                tracing::warn!("{e:#}");
                false
            }
        })
        .map(str::to_owned)
        .collect()
}

/// One of the relay's endpoints, `/h` or `/a/<connection>`, under its address.
fn endpoint(relay: &Url, path: &str) -> Result<Url> {
    let base = relay.as_str().trim_end_matches('/');
    Url::parse(&format!("{base}/{path}")).context("not a relay address")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses_go_under_the_relays_own() {
        let host: HostId = "h_7q2mx4kdhw3ra5ntj6bzyfe2lu".into();
        assert_eq!(
            client_address("wss://relay.example.org/", &host),
            "wss://relay.example.org/c/h_7q2mx4kdhw3ra5ntj6bzyfe2lu"
        );
        let relay = parse("wss://relay.example.org").unwrap();
        assert_eq!(
            endpoint(&relay, "h").unwrap().as_str(),
            "wss://relay.example.org/h"
        );
        assert!(parse("https://relay.example.org").is_err());
        assert!(parse("relay.example.org").is_err());
    }

    #[test]
    fn only_relay_addresses_are_used() {
        let listed = serde_json::json!(["wss://relay.example.org", "relay.example.org", 7]);
        assert_eq!(usable(Some(&listed)), ["wss://relay.example.org"]);
    }
}
