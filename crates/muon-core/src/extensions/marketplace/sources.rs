//! The list of sources: the `extensions.marketplaces` setting (§17), a list
//! of `{id, name, url, enabled}`. Without the setting, the list is the
//! defaults `preferences` declares.

use anyhow::{Result, anyhow, bail};
use reqwest::Url;
use serde_json::{Map, Value};

use super::fetch::check_url;
use crate::preferences;
use crate::protocol::MarketplaceSource;

pub const SETTING: &str = "extensions.marketplaces";

/// Where the default source pointed before the local marketplace server:
/// the static mock. Lists saved then are moved over by [`read`].
const OLD_DEFAULT_URL: &str = "http://127.0.0.1:7337/v1";

pub fn default_sources() -> Vec<MarketplaceSource> {
    preferences::default_marketplaces()
}

/// The sources in settings.json. A missing or unreadable setting gives the
/// default list; entries that don't fit are skipped.
pub fn read(settings_text: &str) -> Vec<MarketplaceSource> {
    let Ok(file) = preferences::parse_object(settings_text) else {
        return default_sources();
    };
    let Some(Value::Array(items)) = file.get(SETTING) else {
        return default_sources();
    };
    let mut sources: Vec<MarketplaceSource> = Vec::new();
    for item in items {
        match serde_json::from_value::<MarketplaceSource>(item.clone()) {
            Ok(source) if !sources.iter().any(|s| s.id == source.id) => sources.push(source),
            Ok(source) => tracing::warn!("{SETTING}: \"{}\" is listed twice", source.id),
            Err(e) => tracing::warn!("{SETTING}: skipping {item}: {e}"),
        }
    }
    migrate(&mut sources);
    sources
}

/// A list saved while the default source was the mock gets the local
/// marketplace as its default instead, under the same id, so extensions
/// installed from "muon" keep updating from the default source. The mock
/// stays as the second, disabled source. Saving the list makes it stick.
fn migrate(sources: &mut Vec<MarketplaceSource>) {
    let defaults = default_sources();
    let (new_default, mock) = (&defaults[0], &defaults[1]);
    let Some(old) = sources
        .iter_mut()
        .find(|s| s.id == new_default.id && s.url == OLD_DEFAULT_URL)
    else {
        return;
    };
    old.name = new_default.name.clone();
    old.url = new_default.url.clone();
    if !sources.iter().any(|s| s.id == mock.id || s.url == mock.url) {
        sources.push(mock.clone());
    }
}

/// settings.json's text with the list replaced, other entries kept in order.
pub fn write(settings_text: &str, sources: &[MarketplaceSource]) -> Result<String> {
    let mut file: Map<String, Value> =
        preferences::parse_object(settings_text).map_err(|e| anyhow!(e))?;
    file.insert(SETTING.to_owned(), serde_json::to_value(sources)?);
    let mut text = serde_json::to_string_pretty(&Value::Object(file))?;
    text.push('\n');
    Ok(text)
}

/// A source URL as stored: no trailing `/` or `/index.json`, passing the
/// fetch rules.
pub fn normalize_url(input: &str) -> Result<String> {
    let trimmed = input.trim();
    let trimmed = trimmed.strip_suffix("/index.json").unwrap_or(trimmed);
    let trimmed = trimmed.trim_end_matches('/');
    let url = Url::parse(trimmed).map_err(|e| anyhow!("\"{input}\" isn't a URL: {e}"))?;
    check_url(&url)?;
    if url.query().is_some() || url.fragment().is_some() {
        bail!("A marketplace URL can't have a query or fragment");
    }
    Ok(url.as_str().trim_end_matches('/').to_owned())
}

/// An id for a new source from its index's `name`, unique among `existing`.
pub fn unique_id(name: &str, existing: &[MarketplaceSource]) -> String {
    let taken = |id: &str| existing.iter().any(|s| s.id == id);
    if !taken(name) {
        return name.to_owned();
    }
    (2..)
        .map(|n| format!("{name}-{n}"))
        .find(|id| !taken(id))
        .expect("an unused id")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_setting_means_the_default_source() {
        assert_eq!(read(""), default_sources());
        assert_eq!(read(r#"{ "agent.defaultMode": "ask" }"#), default_sources());
    }

    #[test]
    fn round_trips_and_keeps_other_settings() {
        let mut sources = default_sources();
        sources.push(MarketplaceSource {
            id: "acme".into(),
            name: "Acme".into(),
            url: "https://market.acme.dev/v1".into(),
            enabled: false,
        });
        let text = write("{\n  \"agent.defaultMode\": \"ask\"\n}", &sources).unwrap();
        assert!(text.starts_with("{\n  \"agent.defaultMode\""));
        assert_eq!(read(&text), sources);
        assert!(
            read(&write("{}", &[]).unwrap()).is_empty(),
            "an empty list stays empty"
        );
    }

    #[test]
    fn normalizes_urls() {
        assert_eq!(
            normalize_url(" https://m.example.com/v1/index.json ").unwrap(),
            "https://m.example.com/v1"
        );
        assert_eq!(
            normalize_url("http://localhost:7337/v1/").unwrap(),
            "http://localhost:7337/v1"
        );
        assert!(normalize_url("http://m.example.com/v1").is_err());
        assert!(normalize_url("https://m.example.com/v1?x=1").is_err());
        assert!(normalize_url("not a url").is_err());
    }

    #[test]
    fn the_old_mock_default_moves_to_the_local_marketplace() {
        let saved = r#"{ "extensions.marketplaces": [
            { "id": "muon", "name": "Muon Marketplace", "url": "http://127.0.0.1:7337/v1", "enabled": true },
            { "id": "acme", "name": "Acme", "url": "https://market.acme.dev/v1", "enabled": false }
        ] }"#;
        let sources = read(saved);
        let ids: Vec<(&str, &str, bool)> = sources
            .iter()
            .map(|s| (s.id.as_str(), s.url.as_str(), s.enabled))
            .collect();
        assert_eq!(
            ids,
            [
                ("muon", "http://127.0.0.1:7338/v1", true),
                ("acme", "https://market.acme.dev/v1", false),
                ("muon-mock", "http://127.0.0.1:7337/v1", false),
            ]
        );
        assert_eq!(sources[0].name, "Muon Marketplace (local)");
        assert_eq!(
            read(&write(saved, &sources).unwrap()),
            sources,
            "stable once saved"
        );

        let chosen = r#"{ "extensions.marketplaces": [
            { "id": "mock", "name": "Mock", "url": "http://127.0.0.1:7337/v1", "enabled": true }
        ] }"#;
        assert_eq!(read(chosen)[0].id, "mock", "a source the user added stays");
        assert_eq!(read(chosen).len(), 1);
    }

    #[test]
    fn ids_stay_unique() {
        let existing = default_sources();
        assert_eq!(unique_id("acme", &existing), "acme");
        assert_eq!(unique_id("muon", &existing), "muon-2");
    }
}
