//! Checking an ID token (OIDC Core §3.1.3.7), on the host: the signature
//! against the provider's published keys, the issuer, the audience (and
//! `azp`), expiry and issue time, the session's nonce, and what the token
//! says about the person. `jsonwebtoken` does the signature and the
//! registered claims; the rest is here.

use aws_lc_rs::constant_time::verify_slices_are_equal;
use jsonwebtoken::errors::ErrorKind;
use jsonwebtoken::{Validation, decode, decode_header};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use super::provider::{ALGORITHMS, Provider};
use crate::protocol::now_ms;

/// Seconds of clock skew allowed either way.
const LEEWAY: u64 = 60;

/// What the token must say.
#[derive(Debug, Clone, Copy)]
pub struct Expect<'a> {
    pub issuer: &'a str,
    pub client_id: &'a str,
    /// The session's nonce (`sso::nonce`); `None` for a refreshed token,
    /// which doesn't carry a new one.
    pub nonce: Option<&'a str>,
    pub groups_claim: &'a str,
}

/// Who the provider says this is.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Identity {
    pub issuer: String,
    /// The provider's id for the person: who they are, unlike their email.
    pub subject: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub email: Option<String>,
    #[serde(default)]
    pub email_verified: bool,
    /// Google's `hd`: the Workspace domain the account belongs to.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hosted_domain: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub groups: Vec<String>,
    /// Where the provider keeps their picture (`picture`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub picture: Option<String>,
}

impl Identity {
    /// The email, only if the provider verified it, in lower case.
    pub fn verified_email(&self) -> Option<String> {
        self.email
            .as_ref()
            .filter(|_| self.email_verified)
            .map(|e| e.trim().to_lowercase())
    }

    /// The company domain: `hd` when the token has one, else the domain of
    /// a verified email.
    pub fn domain(&self) -> Option<String> {
        if let Some(hd) = &self.hosted_domain {
            return Some(hd.trim().to_lowercase());
        }
        let email = self.verified_email()?;
        email.rsplit_once('@').map(|(_, domain)| domain.to_owned())
    }

    /// What to call them: their name, else their email.
    pub fn display_name(&self) -> Option<String> {
        self.name
            .as_ref()
            .map(|n| n.trim().to_owned())
            .filter(|n| !n.is_empty())
            .or_else(|| self.email.clone())
    }
}

/// Why a token was refused. Only the host sees which; the client hears
/// "didn't check out".
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum Rejected {
    #[error("the token isn't a JWT")]
    Malformed,
    #[error("the token is signed with an algorithm Muon doesn't take")]
    Algorithm,
    #[error("the provider has no key the token names")]
    UnknownKey,
    #[error("the signature doesn't match")]
    Signature,
    #[error("the token is from another issuer")]
    Issuer,
    #[error("the token is for another client")]
    Audience,
    #[error("the token has expired")]
    Expired,
    #[error("the token isn't valid yet")]
    NotYetValid,
    #[error("the token is for another session")]
    Nonce,
    #[error("the token lacks {0}")]
    Missing(String),
    #[error("couldn't reach the provider: {0}")]
    Provider(String),
}

#[derive(Deserialize)]
struct Claims {
    iss: String,
    sub: String,
    /// One audience or several; `jsonwebtoken` checked it names this client.
    aud: Value,
    #[serde(default)]
    azp: Option<String>,
    #[serde(default)]
    iat: Option<u64>,
    #[serde(default)]
    nonce: Option<String>,
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    email: Option<String>,
    #[serde(default)]
    email_verified: Option<Value>,
    #[serde(default)]
    hd: Option<String>,
    #[serde(flatten)]
    rest: Map<String, Value>,
}

/// Check `token` from `provider` and say who it's for.
pub async fn verify(
    provider: &Provider,
    token: &str,
    expect: &Expect<'_>,
) -> Result<Identity, Rejected> {
    let header = decode_header(token).map_err(|_| Rejected::Malformed)?;
    if !ALGORITHMS.contains(&header.alg) {
        return Err(Rejected::Algorithm);
    }
    let key = match provider.key(header.kid.as_deref(), header.alg).await {
        Ok(key) => key,
        Err(e) if e.to_string().contains("no such signing key") => {
            return Err(Rejected::UnknownKey);
        }
        Err(e) => return Err(Rejected::Provider(format!("{e:#}"))),
    };
    let mut validation = Validation::new(header.alg);
    validation.leeway = LEEWAY;
    validation.validate_nbf = true;
    validation.set_issuer(&[expect.issuer]);
    validation.set_audience(&[expect.client_id]);
    validation.set_required_spec_claims(&["exp", "iss", "aud", "sub"]);
    let claims = decode::<Claims>(token, &key, &validation)
        .map_err(|e| rejected(e.kind()))?
        .claims;
    // Several audiences: the token must say it was issued to this client.
    let audiences = claims.aud.as_array().map_or(1, Vec::len);
    if (audiences > 1 || claims.azp.is_some()) && claims.azp.as_deref() != Some(expect.client_id) {
        return Err(Rejected::Audience);
    }
    let now = now_ms() / 1000;
    if claims.iat.is_some_and(|iat| iat > now + LEEWAY) {
        return Err(Rejected::NotYetValid);
    }
    if let Some(expected) = expect.nonce {
        let nonce = claims.nonce.as_deref().unwrap_or_default();
        if verify_slices_are_equal(nonce.as_bytes(), expected.as_bytes()).is_err() {
            return Err(Rejected::Nonce);
        }
    }
    if claims.sub.trim().is_empty() {
        return Err(Rejected::Missing("a subject".into()));
    }
    Ok(Identity {
        issuer: claims.iss,
        subject: claims.sub,
        name: claims.name,
        email: claims.email,
        email_verified: matches!(claims.email_verified, Some(Value::Bool(true)))
            || matches!(&claims.email_verified, Some(Value::String(s)) if s == "true"),
        hosted_domain: claims.hd,
        groups: groups(claims.rest.get(expect.groups_claim)),
        picture: claims
            .rest
            .get("picture")
            .and_then(Value::as_str)
            .map(str::to_owned),
    })
}

/// A groups claim: a list of names or ids, or a single one.
fn groups(claim: Option<&Value>) -> Vec<String> {
    match claim {
        Some(Value::Array(all)) => all
            .iter()
            .filter_map(Value::as_str)
            .map(str::to_owned)
            .collect(),
        Some(Value::String(one)) => vec![one.clone()],
        _ => Vec::new(),
    }
}

fn rejected(kind: &ErrorKind) -> Rejected {
    match kind {
        ErrorKind::InvalidSignature => Rejected::Signature,
        ErrorKind::InvalidIssuer => Rejected::Issuer,
        ErrorKind::InvalidAudience => Rejected::Audience,
        ErrorKind::ExpiredSignature => Rejected::Expired,
        ErrorKind::ImmatureSignature => Rejected::NotYetValid,
        ErrorKind::InvalidAlgorithm | ErrorKind::MissingAlgorithm => Rejected::Algorithm,
        ErrorKind::MissingRequiredClaim(claim) => Rejected::Missing(claim.clone()),
        _ => Rejected::Malformed,
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use serde_json::json;

    use super::*;
    use crate::chamber::sso::fake_issuer::{FakeIssuer, Person};

    const CLIENT: &str = "muon-client";

    fn expect<'a>(issuer: &'a FakeIssuer, nonce: Option<&'a str>) -> Expect<'a> {
        Expect {
            issuer: &issuer.issuer,
            client_id: CLIENT,
            nonce,
            groups_claim: "groups",
        }
    }

    async fn setup() -> (FakeIssuer, Provider) {
        let issuer = FakeIssuer::start(CLIENT).await;
        issuer.add(Person::new("00u1ana", "Ana Lopes", "ana@acme.com").in_groups(&["eng"]));
        let provider = Provider::new(&issuer.issuer).refetching_after(Duration::ZERO);
        (issuer, provider)
    }

    #[tokio::test]
    async fn a_good_token_says_who_it_is() {
        let (issuer, provider) = setup().await;
        let token = issuer.id_token("00u1ana", Some("n0nce"), json!({}));
        let who = verify(&provider, &token, &expect(&issuer, Some("n0nce")))
            .await
            .unwrap();
        assert_eq!(who.subject, "00u1ana");
        assert_eq!(who.display_name().as_deref(), Some("Ana Lopes"));
        assert_eq!(who.domain().as_deref(), Some("acme.com"));
        assert_eq!(who.groups, ["eng"]);
        // A refreshed token has no nonce to check, and says what's true now.
        issuer.set_groups("00u1ana", &["eng", "eng-leads"]);
        issuer.hosted_domain("00u1ana", "acme.dev");
        let refreshed = issuer.id_token("00u1ana", None, json!({}));
        let who = verify(&provider, &refreshed, &expect(&issuer, None))
            .await
            .unwrap();
        assert_eq!(who.groups, ["eng", "eng-leads"]);
        assert_eq!(who.domain().as_deref(), Some("acme.dev"));
    }

    /// Why a token for Ana with `change` made to its claims is refused,
    /// when the session's nonce is `nonce`.
    async fn refused(
        issuer: &FakeIssuer,
        provider: &Provider,
        change: Value,
        nonce: &str,
    ) -> Rejected {
        let token = issuer.id_token("00u1ana", Some("n0nce"), change);
        verify(provider, &token, &expect(issuer, Some(nonce)))
            .await
            .unwrap_err()
    }

    #[tokio::test]
    async fn each_wrong_claim_is_refused() {
        let (issuer, provider) = setup().await;
        let (i, p) = (&issuer, &provider);
        assert_eq!(
            refused(i, p, json!({ "aud": "someone-else" }), "n0nce").await,
            Rejected::Audience
        );
        let other = json!({ "iss": "https://evil.example" });
        assert_eq!(refused(i, p, other, "n0nce").await, Rejected::Issuer);
        let past = now_ms() / 1000 - 3600;
        assert_eq!(
            refused(i, p, json!({ "exp": past }), "n0nce").await,
            Rejected::Expired
        );
        let future = now_ms() / 1000 + 3600;
        assert_eq!(
            refused(i, p, json!({ "iat": future }), "n0nce").await,
            Rejected::NotYetValid
        );
        assert_eq!(refused(i, p, json!({}), "another").await, Rejected::Nonce);
        assert_eq!(
            refused(i, p, json!({ "nonce": null }), "n0nce").await,
            Rejected::Nonce
        );
        // Several audiences need `azp` to be this client.
        let many = json!({ "aud": [CLIENT, "other"] });
        assert_eq!(refused(i, p, many, "n0nce").await, Rejected::Audience);
        let many = json!({ "aud": [CLIENT, "other"], "azp": CLIENT });
        let token = issuer.id_token("00u1ana", Some("n0nce"), many);
        assert!(
            verify(&provider, &token, &expect(&issuer, Some("n0nce")))
                .await
                .is_ok()
        );
    }

    #[tokio::test]
    async fn signatures_and_algorithms_are_checked() {
        let (issuer, provider) = setup().await;
        let expect = expect(&issuer, Some("n0nce"));
        let token = issuer.id_token("00u1ana", Some("n0nce"), json!({}));
        // A changed payload under the same signature.
        let (head, rest) = token.split_once('.').unwrap();
        let (_, signature) = rest.split_once('.').unwrap();
        let other = issuer.id_token("00u1ana", Some("n0nce"), json!({ "name": "Mallory" }));
        let payload = other.split('.').nth(1).unwrap();
        let forged = format!("{head}.{payload}.{signature}");
        assert_eq!(
            verify(&provider, &forged, &expect).await.unwrap_err(),
            Rejected::Signature
        );
        // `none` isn't even an algorithm to `jsonwebtoken`; HMAC with the
        // public key and a key the provider never had are refused too.
        assert_eq!(
            verify(&provider, &issuer.unsigned("00u1ana"), &expect)
                .await
                .unwrap_err(),
            Rejected::Malformed
        );
        assert_eq!(
            verify(&provider, &issuer.hmac_signed("00u1ana"), &expect)
                .await
                .unwrap_err(),
            Rejected::Algorithm
        );
        assert_eq!(
            verify(&provider, &issuer.signed_by_stranger("00u1ana"), &expect)
                .await
                .unwrap_err(),
            Rejected::UnknownKey
        );
        assert_eq!(
            verify(&provider, "not.a.jwt", &expect).await.unwrap_err(),
            Rejected::Malformed
        );
    }

    #[tokio::test]
    async fn tokens_from_a_rotated_key_and_an_ec_key_are_taken() {
        let (issuer, provider) = setup().await;
        let expect = expect(&issuer, Some("n0nce"));
        let before = issuer.id_token("00u1ana", Some("n0nce"), json!({}));
        assert!(verify(&provider, &before, &expect).await.is_ok());
        issuer.rotate(true);
        let after = issuer.id_token("00u1ana", Some("n0nce"), json!({}));
        assert!(verify(&provider, &after, &expect).await.is_ok());
        // The old key retired, its tokens stop checking out once the keys
        // are fetched again.
        issuer.retire_old_keys();
        let fresh = Provider::new(&issuer.issuer);
        assert_eq!(
            verify(&fresh, &before, &expect).await.unwrap_err(),
            Rejected::UnknownKey
        );
        issuer.rotate_to_ec();
        let ec = issuer.id_token("00u1ana", Some("n0nce"), json!({}));
        assert!(verify(&provider, &ec, &expect).await.is_ok());
    }

    #[test]
    fn domains_come_from_hd_or_a_verified_email() {
        let mut who = Identity {
            issuer: "https://accounts.google.com".into(),
            subject: "1".into(),
            name: None,
            email: Some("Ana@Acme.com".into()),
            email_verified: false,
            hosted_domain: None,
            groups: vec![],
            picture: None,
        };
        assert_eq!(who.domain(), None);
        who.email_verified = true;
        assert_eq!(who.domain().as_deref(), Some("acme.com"));
        who.hosted_domain = Some("acme.dev".into());
        assert_eq!(who.domain().as_deref(), Some("acme.dev"));
        assert_eq!(who.display_name().as_deref(), Some("Ana@Acme.com"));
    }
}
