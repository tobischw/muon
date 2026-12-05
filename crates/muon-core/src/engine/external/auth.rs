//! The credentials Muon sends an external agent (docs/external-agents.md §5):
//! headers, or query parameters for an API key the card puts there.

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;

use crate::extensions::external_agents::{ApiKeyLocation, ExternalAgentSpec, ExternalAuth};
use crate::store::Config;

/// What authenticates one request.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(super) struct Credentials {
    pub headers: Vec<(String, String)>,
    /// Added to the endpoint's URL.
    pub query: Vec<(String, String)>,
}

impl Credentials {
    pub fn is_empty(&self) -> bool {
        self.headers.is_empty() && self.query.is_empty()
    }

    /// `url` with the query credentials added.
    pub fn apply_to(&self, url: &str) -> String {
        if self.query.is_empty() {
            return url.to_owned();
        }
        let pairs: Vec<String> = self
            .query
            .iter()
            .map(|(k, v)| format!("{}={}", encode(k), encode(v)))
            .collect();
        let separator = if url.contains('?') { '&' } else { '?' };
        format!("{url}{separator}{}", pairs.join("&"))
    }
}

/// Percent-encodes everything but RFC 3986's unreserved characters.
fn encode(text: &str) -> String {
    text.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => {
                (b as char).to_string()
            }
            _ => format!("%{b:02X}"),
        })
        .collect()
}

/// A declaration that leaves its secret to the user, saved in Settings.
pub(super) fn takes_saved_secret(auth: &ExternalAuth) -> bool {
    let unset = |v: &Option<String>| v.as_deref().is_none_or(str::is_empty);
    match auth {
        ExternalAuth::Bearer { token } => unset(token),
        ExternalAuth::ApiKey { value, .. } => unset(value),
        ExternalAuth::Basic { credentials } => unset(credentials),
        _ => false,
    }
}

/// What the saved secret is, for the field that takes it.
pub(super) fn secret_label(auth: &ExternalAuth) -> Option<String> {
    if !takes_saved_secret(auth) {
        return None;
    }
    Some(match auth {
        ExternalAuth::ApiKey { location, name, .. } => match location {
            ApiKeyLocation::Header => format!("API key ({name} header)"),
            ApiKeyLocation::Query => format!("API key ({name} query parameter)"),
            ApiKeyLocation::Cookie => format!("API key ({name} cookie)"),
        },
        ExternalAuth::Basic { .. } => "user:password".to_owned(),
        _ => "Bearer token".to_owned(),
    })
}

/// The credentials for requests to `agent`, or what's missing.
pub(super) fn credentials(
    agent: &ExternalAgentSpec,
    config: &Config,
) -> Result<Credentials, String> {
    let saved = |given: &Option<String>| -> Result<String, String> {
        match given.as_deref().filter(|v| !v.is_empty()) {
            Some(value) => Ok(value.to_owned()),
            None => config
                .api_keys
                .get(&agent.token_key())
                .cloned()
                .ok_or_else(|| {
                    let what = secret_label(&agent.auth).unwrap_or_else(|| "token".into());
                    format!(
                        "it needs its {what}; add it in Settings → External agents ({})",
                        agent.name
                    )
                }),
        }
    };
    let header = |name: &str, value: String| Credentials {
        headers: vec![(name.to_owned(), value)],
        query: Vec::new(),
    };
    match &agent.auth {
        ExternalAuth::None => Ok(Credentials::default()),
        ExternalAuth::Bearer { token } => {
            Ok(header("Authorization", format!("Bearer {}", saved(token)?)))
        }
        ExternalAuth::Env { var } => std::env::var(var)
            .ok()
            .filter(|v| !v.is_empty())
            .map(|token| header("Authorization", format!("Bearer {token}")))
            .ok_or_else(|| format!("it needs ${var} to be set")),
        ExternalAuth::Header { name, value } if !value.is_empty() => {
            Ok(header(name, value.clone()))
        }
        ExternalAuth::Header { name, .. } => Err(format!("its {name} header has no value")),
        ExternalAuth::ApiKey {
            location,
            name,
            value,
        } => {
            let key = saved(value)?;
            Ok(match location {
                ApiKeyLocation::Header => header(name, key),
                ApiKeyLocation::Cookie => header("Cookie", format!("{name}={key}")),
                ApiKeyLocation::Query => Credentials {
                    headers: Vec::new(),
                    query: vec![(name.clone(), key)],
                },
            })
        }
        ExternalAuth::Basic { credentials } => {
            let pair = saved(credentials)?;
            if !pair.contains(':') {
                return Err("its Basic credentials should be user:password".into());
            }
            Ok(header(
                "Authorization",
                format!("Basic {}", STANDARD.encode(pair)),
            ))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn agent(auth: ExternalAuth) -> ExternalAgentSpec {
        ExternalAgentSpec {
            id: "river".into(),
            name: "River".into(),
            icon: None,
            color: None,
            description: String::new(),
            url: Some("https://river.example.com/a2a".into()),
            card_url: None,
            auth,
            share: Default::default(),
            timeout: std::time::Duration::from_secs(1),
            extension_id: None,
            files: Default::default(),
            agent_initiated: Default::default(),
            file: None,
        }
    }

    #[test]
    fn sends_each_kind_of_credential_where_it_goes() {
        let mut config = Config::default();
        config
            .api_keys
            .insert("agent:river".into(), "s3cret key".into());
        let key = |location| ExternalAuth::ApiKey {
            location,
            name: "api_key".into(),
            value: None,
        };
        let header = credentials(&agent(key(ApiKeyLocation::Header)), &config).unwrap();
        assert_eq!(
            header.headers,
            vec![("api_key".into(), "s3cret key".into())]
        );
        let cookie = credentials(&agent(key(ApiKeyLocation::Cookie)), &config).unwrap();
        assert_eq!(
            cookie.headers,
            vec![("Cookie".into(), "api_key=s3cret key".into())]
        );
        let query = credentials(&agent(key(ApiKeyLocation::Query)), &config).unwrap();
        assert_eq!(
            query.apply_to("https://r/a2a?x=1"),
            "https://r/a2a?x=1&api_key=s3cret%20key"
        );
        let bearer = credentials(&agent(ExternalAuth::Bearer { token: None }), &config).unwrap();
        assert_eq!(bearer.headers[0].1, "Bearer s3cret key");

        config
            .api_keys
            .insert("agent:river".into(), "ann:pw".into());
        let basic = credentials(&agent(ExternalAuth::Basic { credentials: None }), &config);
        assert_eq!(
            basic.unwrap().headers[0].1,
            format!("Basic {}", STANDARD.encode("ann:pw"))
        );

        let missing = credentials(&agent(key(ApiKeyLocation::Header)), &Config::default());
        assert_eq!(
            missing.unwrap_err(),
            "it needs its API key (api_key header); add it in Settings → External agents (River)"
        );
        assert_eq!(
            secret_label(&ExternalAuth::Basic { credentials: None }).as_deref(),
            Some("user:password")
        );
        assert!(!takes_saved_secret(&ExternalAuth::Bearer {
            token: Some("t".into())
        }));
    }
}
