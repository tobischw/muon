//! A card's `securitySchemes` and requirements, mapped onto the auth Muon
//! can send (docs/external-agents.md §10): API keys in a header, query or
//! cookie, and HTTP Bearer or Basic. OAuth 2, OpenID Connect and mTLS need
//! sign-in flows Muon doesn't have yet; those are explained, not attempted.

use super::card::{Card, KeyIn, Scheme};
use crate::extensions::external_agents::{ApiKeyLocation, ExternalAuth};
use crate::protocol::CardAuth;

/// What a card asks for, and the auth Muon would declare for it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AuthPlan {
    /// The auth to save with a new agent. Its secret is left out, so the
    /// user saves it in Settings (`config.json`), never in the agent's file.
    pub auth: ExternalAuth,
    pub info: CardAuth,
    /// Why Muon can't sign in, when it can't.
    pub unsupported: Option<String>,
}

pub fn plan(card: &Card) -> AuthPlan {
    // No requirement listed but schemes declared: any one of them will do.
    let alternatives: Vec<Vec<&str>> = if card.requirements.is_empty() {
        card.schemes
            .iter()
            .map(|(name, _)| vec![name.as_str()])
            .collect()
    } else {
        card.requirements
            .iter()
            .map(|all| all.iter().map(|(name, _)| name.as_str()).collect())
            .collect()
    };
    let none = AuthPlan {
        auth: ExternalAuth::None,
        info: CardAuth {
            needs: None,
            supported: true,
        },
        unsupported: None,
    };
    // An empty entry means signing in is optional.
    if alternatives.is_empty() || alternatives.iter().any(Vec::is_empty) {
        return none;
    }
    let scheme = |name: &str| card.schemes.iter().find(|(n, _)| n == name).map(|(_, s)| s);
    for alternative in &alternatives {
        if let [name] = alternative.as_slice()
            && let Some(scheme) = scheme(name)
            && let Some(auth) = auth_for(scheme)
        {
            return AuthPlan {
                auth,
                info: CardAuth {
                    needs: Some(describe(scheme)),
                    supported: true,
                },
                unsupported: None,
            };
        }
    }
    let first: Vec<String> = alternatives[0]
        .iter()
        .filter_map(|name| scheme(name))
        .map(describe)
        .collect();
    let needs = match first.is_empty() {
        true => "credentials Muon can't tell from its card".to_owned(),
        false => first.join(" and "),
    };
    let reason = alternatives[0]
        .iter()
        .filter_map(|name| scheme(name))
        .find_map(unsupported_reason)
        .unwrap_or("Muon sends one credential per agent");
    AuthPlan {
        auth: ExternalAuth::None,
        info: CardAuth {
            needs: Some(needs.clone()),
            supported: false,
        },
        unsupported: Some(format!(
            "{} asks for {needs}. {reason}; ask its owner for an API key or token instead.",
            card.name
        )),
    }
}

fn auth_for(scheme: &Scheme) -> Option<ExternalAuth> {
    match scheme {
        Scheme::ApiKey { location, name } => Some(ExternalAuth::ApiKey {
            location: match location {
                KeyIn::Header => ApiKeyLocation::Header,
                KeyIn::Query => ApiKeyLocation::Query,
                KeyIn::Cookie => ApiKeyLocation::Cookie,
            },
            name: name.clone(),
            value: None,
        }),
        Scheme::Http { scheme, .. } if scheme.eq_ignore_ascii_case("bearer") => {
            Some(ExternalAuth::Bearer { token: None })
        }
        Scheme::Http { scheme, .. } if scheme.eq_ignore_ascii_case("basic") => {
            Some(ExternalAuth::Basic { credentials: None })
        }
        _ => None,
    }
}

fn unsupported_reason(scheme: &Scheme) -> Option<&'static str> {
    match scheme {
        Scheme::OAuth2 { .. } => Some("Muon doesn't support OAuth 2 sign-in yet"),
        Scheme::OpenIdConnect => Some("Muon doesn't support OpenID Connect sign-in yet"),
        Scheme::MutualTls => Some("Muon doesn't support client certificates (mTLS) yet"),
        Scheme::Http { .. } => Some("Muon sends only Bearer and Basic HTTP auth"),
        Scheme::ApiKey { .. } => None,
    }
}

/// "an API key in the X-Api-Key header", "a bearer token (JWT)", …
pub fn describe(scheme: &Scheme) -> String {
    match scheme {
        Scheme::ApiKey { location, name } => match location {
            KeyIn::Header => format!("an API key in the {name} header"),
            KeyIn::Query => format!("an API key in the {name} query parameter"),
            KeyIn::Cookie => format!("an API key in the {name} cookie"),
        },
        Scheme::Http {
            scheme,
            bearer_format,
        } => match scheme.to_ascii_lowercase().as_str() {
            "bearer" => match bearer_format {
                Some(format) => format!("a bearer token ({format})"),
                None => "a bearer token".to_owned(),
            },
            "basic" => "a user name and password (HTTP Basic)".to_owned(),
            other => format!("HTTP {other} auth"),
        },
        Scheme::OAuth2 { flows } if flows.is_empty() => "OAuth 2 sign-in".to_owned(),
        Scheme::OAuth2 { flows } => format!("OAuth 2 sign-in ({})", flows.join(", ")),
        Scheme::OpenIdConnect => "OpenID Connect sign-in".to_owned(),
        Scheme::MutualTls => "a client certificate (mTLS)".to_owned(),
    }
}

/// A note when the auth an agent is declared with can't be what its card
/// asks for (no credentials at all, while the card requires some).
pub fn mismatch(declared: &ExternalAuth, plan: &AuthPlan, name: &str) -> Option<String> {
    let needs = plan.info.needs.as_deref()?;
    matches!(declared, ExternalAuth::None)
        .then(|| format!("Its card asks for {needs}, but {name} is set up to send none."))
}

#[cfg(test)]
mod tests {
    use super::super::card::parse;
    use super::*;
    use serde_json::{Value, json};

    fn card_with(schemes: Value, requirements: Value) -> Card {
        let card = json!({
            "name": "River", "description": "d", "version": "1",
            "supportedInterfaces": [{ "url": "https://r/a2a", "protocolBinding": "JSONRPC", "protocolVersion": "1.0" }],
            "capabilities": {}, "defaultInputModes": [], "defaultOutputModes": [], "skills": [],
            "securitySchemes": schemes, "securityRequirements": requirements
        });
        parse(&card).0.unwrap()
    }

    fn plan_for(scheme: Value) -> AuthPlan {
        plan(&card_with(
            json!({ "s": scheme }),
            json!([{ "schemes": { "s": { "list": [] } } }]),
        ))
    }

    #[test]
    fn maps_each_scheme_muon_can_send() {
        let key = |location: &str| {
            plan_for(json!({ "apiKeySecurityScheme": { "location": location, "name": "X-Key" } }))
        };
        let header = key("header");
        assert_eq!(
            header.auth,
            ExternalAuth::ApiKey {
                location: ApiKeyLocation::Header,
                name: "X-Key".into(),
                value: None
            }
        );
        assert_eq!(
            header.info.needs.as_deref(),
            Some("an API key in the X-Key header")
        );
        assert!(matches!(
            key("query").auth,
            ExternalAuth::ApiKey {
                location: ApiKeyLocation::Query,
                ..
            }
        ));
        assert!(matches!(
            key("cookie").auth,
            ExternalAuth::ApiKey {
                location: ApiKeyLocation::Cookie,
                ..
            }
        ));

        let bearer = plan_for(
            json!({ "httpAuthSecurityScheme": { "scheme": "Bearer", "bearerFormat": "JWT" } }),
        );
        assert_eq!(bearer.auth, ExternalAuth::Bearer { token: None });
        assert_eq!(bearer.info.needs.as_deref(), Some("a bearer token (JWT)"));
        let basic = plan_for(json!({ "httpAuthSecurityScheme": { "scheme": "basic" } }));
        assert_eq!(basic.auth, ExternalAuth::Basic { credentials: None });
        // 0.3's OpenAPI shape maps the same way.
        let legacy = plan_for(json!({ "type": "apiKey", "in": "query", "name": "key" }));
        assert!(matches!(
            legacy.auth,
            ExternalAuth::ApiKey {
                location: ApiKeyLocation::Query,
                ..
            }
        ));
    }

    #[test]
    fn explains_sign_in_flows_muon_lacks() {
        let oauth = plan_for(
            json!({ "oauth2SecurityScheme": { "flows": { "clientCredentials": { "tokenUrl": "https://t" } } } }),
        );
        assert_eq!(oauth.auth, ExternalAuth::None);
        assert!(!oauth.info.supported);
        assert_eq!(
            oauth.unsupported.as_deref(),
            Some(
                "River asks for OAuth 2 sign-in (clientCredentials). Muon doesn't support OAuth 2 sign-in yet; ask its owner for an API key or token instead."
            )
        );
        let oidc =
            plan_for(json!({ "openIdConnectSecurityScheme": { "openIdConnectUrl": "https://o" } }));
        assert!(oidc.unsupported.unwrap().contains("OpenID Connect"));
        let mtls = plan_for(json!({ "mtlsSecurityScheme": {} }));
        assert!(mtls.unsupported.unwrap().contains("mTLS"));
    }

    #[test]
    fn takes_the_first_alternative_it_can_send() {
        let card = card_with(
            json!({
                "oidc": { "openIdConnectSecurityScheme": { "openIdConnectUrl": "https://o" } },
                "key": { "apiKeySecurityScheme": { "location": "header", "name": "X-Key" } }
            }),
            json!([{ "schemes": { "oidc": { "list": ["openid"] } } }, { "schemes": { "key": { "list": [] } } }]),
        );
        let plan = plan(&card);
        assert!(matches!(plan.auth, ExternalAuth::ApiKey { .. }));
        assert_eq!(
            mismatch(&ExternalAuth::None, &plan, "River").as_deref(),
            Some(
                "Its card asks for an API key in the X-Key header, but River is set up to send none."
            )
        );
        // Optional sign-in, or none declared.
        let optional = card_with(
            json!({ "key": { "apiKeySecurityScheme": { "location": "header", "name": "K" } } }),
            json!([{ "schemes": {} }, { "schemes": { "key": {} } }]),
        );
        assert_eq!(super::plan(&optional).info.needs, None);
        assert_eq!(
            super::plan(&card_with(json!({}), json!([]))).auth,
            ExternalAuth::None
        );
    }
}
