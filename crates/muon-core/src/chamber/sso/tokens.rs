//! The provider's token endpoint, as the host calls it: redeeming the code a
//! client brings back from the browser, and refreshing a person's tokens to
//! check they're still there (sso.md §6).

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use serde::Deserialize;

use super::MAX_BODY;
use super::provider::Provider;
use crate::http_guard;

/// The host's app registration at the provider.
#[derive(Debug, Clone, Copy)]
pub struct Client<'a> {
    pub id: &'a str,
    /// For a confidential client; a public client with PKCE has none.
    pub secret: Option<&'a str>,
}

/// What the token endpoint answered.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Tokens {
    #[serde(default)]
    pub id_token: Option<String>,
    #[serde(default)]
    pub refresh_token: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum TokenError {
    /// The provider said no, with its error code: `invalid_grant` means the
    /// code or refresh token is no good, or the person is gone.
    #[error("the provider refused: {error}")]
    Refused { error: String },
    /// Nothing usable came back: the provider is down, or answered oddly.
    #[error("{0}")]
    Unreachable(String),
}

impl TokenError {
    /// Whether the provider no longer vouches for the grant.
    pub fn is_invalid_grant(&self) -> bool {
        matches!(self, Self::Refused { error } if error == "invalid_grant")
    }
}

/// Redeem an authorization code with its PKCE verifier (RFC 6749 §4.1.3,
/// RFC 7636 §4.5).
pub async fn redeem(
    provider: &Provider,
    client: Client<'_>,
    code: &str,
    verifier: &str,
    redirect_uri: &str,
) -> Result<Tokens, TokenError> {
    let form = [
        ("grant_type", "authorization_code"),
        ("code", code),
        ("code_verifier", verifier),
        ("redirect_uri", redirect_uri),
    ];
    post(provider, client, &form).await
}

/// Refresh with `refresh_token` (RFC 6749 §6).
pub async fn refresh(
    provider: &Provider,
    client: Client<'_>,
    refresh_token: &str,
) -> Result<Tokens, TokenError> {
    let form = [
        ("grant_type", "refresh_token"),
        ("refresh_token", refresh_token),
    ];
    post(provider, client, &form).await
}

#[derive(Deserialize)]
struct ErrorBody {
    error: String,
}

async fn post(
    provider: &Provider,
    client: Client<'_>,
    form: &[(&str, &str)],
) -> Result<Tokens, TokenError> {
    let discovery = provider
        .discovery()
        .await
        .map_err(|e| TokenError::Unreachable(format!("{e:#}")))?;
    let mut form: Vec<(&str, &str)> = form.to_vec();
    let mut request = provider.http().post(&discovery.token_endpoint);
    match client.secret {
        // RFC 6749 §2.3.1: Basic is the default every provider takes,
        // unless it says it only takes the secret in the body.
        Some(secret) if basic_allowed(&discovery.token_endpoint_auth_methods_supported) => {
            let pair = format!(
                "{}:{}",
                form_body(&[("", client.id)]).trim_start_matches('='),
                form_body(&[("", secret)]).trim_start_matches('=')
            );
            request = request.header("authorization", format!("Basic {}", STANDARD.encode(pair)));
        }
        Some(secret) => {
            form.push(("client_id", client.id));
            form.push(("client_secret", secret));
        }
        None => form.push(("client_id", client.id)),
    }
    let response = request
        .header("accept", "application/json")
        .header("content-type", "application/x-www-form-urlencoded")
        .body(form_body(&form))
        .send()
        .await
        .map_err(|e| TokenError::Unreachable(crate::net::describe(&e)))?;
    let status = response.status();
    let body = http_guard::read_capped(response, MAX_BODY)
        .await
        .map_err(TokenError::Unreachable)?;
    if status.is_success() {
        return serde_json::from_slice(&body)
            .map_err(|_| TokenError::Unreachable("the token endpoint's answer isn't one".into()));
    }
    match serde_json::from_slice::<ErrorBody>(&body) {
        Ok(refused) if status.is_client_error() => Err(TokenError::Refused {
            error: refused.error,
        }),
        _ => Err(TokenError::Unreachable(format!(
            "the token endpoint answered {status}"
        ))),
    }
}

fn basic_allowed(methods: &[String]) -> bool {
    methods.is_empty() || methods.iter().any(|m| m == "client_secret_basic")
}

/// `pairs` as `application/x-www-form-urlencoded`: the request body, and
/// how Basic credentials are encoded before base64 (RFC 6749 §2.3.1).
fn form_body(pairs: &[(&str, &str)]) -> String {
    let mut url = reqwest::Url::parse("x:").expect("a URL");
    url.query_pairs_mut().extend_pairs(pairs);
    url.query().unwrap_or_default().to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::chamber::sso::fake_issuer::{FakeIssuer, Person};

    #[test]
    fn basic_credentials_are_form_encoded() {
        assert_eq!(form_body(&[("", "a b:c/d")]), "=a+b%3Ac%2Fd");
        assert_eq!(
            form_body(&[("grant_type", "refresh_token"), ("x", "&")]),
            "grant_type=refresh_token&x=%26"
        );
        assert!(basic_allowed(&[]));
        assert!(!basic_allowed(&["client_secret_post".into()]));
    }

    #[tokio::test]
    async fn a_code_is_redeemed_once_and_a_refresh_stops_when_the_person_does() {
        let issuer = FakeIssuer::start("muon").await;
        issuer.add(Person::new("00u1ana", "Ana", "ana@acme.com"));
        let provider = Provider::new(&issuer.issuer);
        let client = Client {
            id: "muon",
            secret: None,
        };
        let (code, verifier, redirect) = issuer.code_for("00u1ana", "n0nce");

        let tokens = redeem(&provider, client, &code, &verifier, &redirect)
            .await
            .unwrap();
        assert!(tokens.id_token.is_some());
        let refresh_token = tokens.refresh_token.unwrap();
        // A code works once, and only with its verifier.
        let again = redeem(&provider, client, &code, &verifier, &redirect).await;
        assert!(again.unwrap_err().is_invalid_grant());
        let (code, _, redirect) = issuer.code_for("00u1ana", "n0nce");
        let wrong = redeem(&provider, client, &code, "not-the-verifier", &redirect).await;
        assert!(wrong.unwrap_err().is_invalid_grant());

        assert!(refresh(&provider, client, &refresh_token).await.is_ok());
        issuer.stop_vouching("00u1ana");
        let refused = refresh(&provider, client, &refresh_token)
            .await
            .unwrap_err();
        assert!(refused.is_invalid_grant(), "{refused}");
    }

    #[tokio::test]
    async fn a_confidential_client_sends_its_secret() {
        let issuer = FakeIssuer::start("muon").await;
        issuer.require_secret("s3cret");
        issuer.add(Person::new("00u1ana", "Ana", "ana@acme.com"));
        let provider = Provider::new(&issuer.issuer);
        let (code, verifier, redirect) = issuer.code_for("00u1ana", "n0nce");
        let public = Client {
            id: "muon",
            secret: None,
        };
        let refused = redeem(&provider, public, &code, &verifier, &redirect).await;
        assert_eq!(
            refused.unwrap_err(),
            TokenError::Refused {
                error: "invalid_client".into()
            }
        );
        let (code, verifier, redirect) = issuer.code_for("00u1ana", "n0nce");
        let confidential = Client {
            id: "muon",
            secret: Some("s3cret"),
        };
        assert!(
            redeem(&provider, confidential, &code, &verifier, &redirect)
                .await
                .is_ok()
        );
    }
}
