//! What a provider says about the room that is left: rate limits from the
//! headers of each reply, and the key's credit from a balance endpoint.
//! The provider file names the headers and the endpoint (see docs/providers.md).

use aws_smithy_types::date_time::{DateTime, Format};
use reqwest::Method;
use reqwest::header::HeaderMap;
use serde_json::Value;

use super::ProviderError;
use super::definition::{BalanceEndpoint, RateLimitHeaders};
use super::http::Endpoint;
use crate::protocol::{Balance, Millis, RateLimit};

/// The rate limits `headers` reports. A limit whose headers are all
/// missing is left out.
pub(super) fn read_rate_limits(
    limits: &[RateLimitHeaders],
    headers: &HeaderMap,
    now: Millis,
) -> Vec<RateLimit> {
    let value = |limit: &RateLimitHeaders, field: &str| {
        let text = headers.get(limit.header(field))?.to_str().ok()?;
        Some(text.trim().to_owned())
    };
    limits
        .iter()
        .map(|limit| RateLimit {
            name: limit.name.clone(),
            limit: value(limit, "limit").and_then(|v| parse_count(&v)),
            remaining: value(limit, "remaining").and_then(|v| parse_count(&v)),
            resets_at: value(limit, "reset").and_then(|v| parse_reset(&v, now)),
        })
        .filter(|l| l.limit.is_some() || l.remaining.is_some() || l.resets_at.is_some())
        .collect()
}

fn parse_count(text: &str) -> Option<u64> {
    text.parse::<u64>().ok().or_else(|| {
        text.parse::<f64>()
            .ok()
            .filter(|n| *n >= 0.0)
            .map(|n| n as u64)
    })
}

/// When a limit resets, from a time (`2026-01-31T12:00:00Z`, Anthropic), a
/// duration (`6m0s`, `20ms`, OpenAI) or a number of seconds.
fn parse_reset(text: &str, now: Millis) -> Option<Millis> {
    if let Ok(seconds) = text.parse::<f64>() {
        return Some(now + seconds_to_ms(seconds)?);
    }
    if let Some(ms) = parse_duration_ms(text) {
        return Some(now + ms);
    }
    let at = DateTime::from_str(text, Format::DateTime).ok()?;
    at.to_millis().ok().and_then(|ms| u64::try_from(ms).ok())
}

fn seconds_to_ms(seconds: f64) -> Option<u64> {
    (seconds.is_finite() && seconds >= 0.0).then(|| (seconds * 1000.0).round() as u64)
}

/// Go-style durations such as `1h2m3.5s` or `20ms`.
fn parse_duration_ms(text: &str) -> Option<Millis> {
    let mut rest = text;
    let mut total = 0.0;
    while !rest.is_empty() {
        let number_end = rest
            .find(|c: char| !(c.is_ascii_digit() || c == '.'))
            .filter(|end| *end > 0)?;
        let number: f64 = rest[..number_end].parse().ok()?;
        rest = &rest[number_end..];
        let (unit_ms, unit_len) = match () {
            _ if rest.starts_with("ms") => (1.0, 2),
            _ if rest.starts_with('h') => (3_600_000.0, 1),
            _ if rest.starts_with('m') => (60_000.0, 1),
            _ if rest.starts_with('s') => (1000.0, 1),
            _ => return None,
        };
        total += number * unit_ms;
        rest = &rest[unit_len..];
    }
    seconds_to_ms(total / 1000.0)
}

/// The key's credit, if the provider file names a balance endpoint.
pub(super) async fn balance(endpoint: &Endpoint) -> Result<Option<Balance>, ProviderError> {
    let Some(source) = &endpoint.def.balance else {
        return Ok(None);
    };
    let request = endpoint.request(Method::GET, &source.path).await?;
    let reply = endpoint.get_json(request).await?;
    Ok(Some(read_balance(source, &reply)))
}

fn read_balance(source: &BalanceEndpoint, reply: &Value) -> Balance {
    let number = |pointer: &Option<String>| reply.pointer(pointer.as_deref()?)?.as_f64();
    Balance {
        remaining: number(&source.remaining),
        limit: number(&source.limit),
        used: number(&source.used),
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::provider::definition::builtin;

    const NOW: Millis = 1_000_000;

    fn headers(pairs: &[(&str, &str)]) -> HeaderMap {
        let mut map = HeaderMap::new();
        for (name, value) in pairs {
            map.insert(
                reqwest::header::HeaderName::from_bytes(name.as_bytes()).unwrap(),
                value.parse().unwrap(),
            );
        }
        map
    }

    #[test]
    fn reads_anthropic_headers_with_a_reset_time() {
        let def = builtin("anthropic");
        let reply = headers(&[
            ("anthropic-ratelimit-input-tokens-limit", "400000"),
            ("anthropic-ratelimit-input-tokens-remaining", "380000"),
            (
                "anthropic-ratelimit-input-tokens-reset",
                "1970-01-01T00:16:50Z",
            ),
            ("anthropic-ratelimit-requests-remaining", "49"),
        ]);
        let limits = read_rate_limits(&def.rate_limits, &reply, NOW);
        assert_eq!(
            limits,
            [
                RateLimit {
                    name: "Requests".into(),
                    limit: None,
                    remaining: Some(49),
                    resets_at: None,
                },
                RateLimit {
                    name: "Input tokens".into(),
                    limit: Some(400_000),
                    remaining: Some(380_000),
                    resets_at: Some(1_010_000),
                },
            ]
        );
    }

    #[test]
    fn reads_openai_headers_with_a_reset_duration() {
        let def = builtin("openai");
        let reply = headers(&[
            ("x-ratelimit-limit-tokens", "30000000"),
            ("x-ratelimit-remaining-tokens", "29999000"),
            ("x-ratelimit-reset-tokens", "6m0.5s"),
        ]);
        let limits = read_rate_limits(&def.rate_limits, &reply, NOW);
        assert_eq!(limits.len(), 1);
        assert_eq!(limits[0].name, "Tokens");
        assert_eq!(limits[0].remaining, Some(29_999_000));
        assert_eq!(limits[0].resets_at, Some(NOW + 360_500));
    }

    #[test]
    fn parses_reset_formats() {
        assert_eq!(parse_reset("20ms", NOW), Some(NOW + 20));
        assert_eq!(parse_reset("1h2m3s", NOW), Some(NOW + 3_723_000));
        assert_eq!(parse_reset("12", NOW), Some(NOW + 12_000));
        assert_eq!(parse_reset("soon", NOW), None);
        assert_eq!(parse_reset("5x", NOW), None);
        assert_eq!(parse_reset("-3", NOW), None);
    }

    #[test]
    fn reads_openrouter_credit() {
        let def = builtin("openrouter");
        let source = def.balance.unwrap();
        let reply = json!({ "data": { "usage": 5.5, "limit": 20, "limit_remaining": 14.5 } });
        assert_eq!(
            read_balance(&source, &reply),
            Balance {
                remaining: Some(14.5),
                limit: Some(20.0),
                used: Some(5.5),
            }
        );
        // A key without a spending limit reports only what it used.
        let unlimited = json!({ "data": { "usage": 5.5, "limit": null, "limit_remaining": null } });
        assert_eq!(
            read_balance(&source, &unlimited),
            Balance {
                used: Some(5.5),
                ..Balance::default()
            }
        );
    }
}
