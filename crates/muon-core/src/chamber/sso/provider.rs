//! An OpenID Connect provider as a host or a client sees it: its discovery
//! document, and the keys it signs ID tokens with.
//!
//! The discovery document is trusted only if its `issuer` is exactly the
//! configured one (OIDC Discovery §4.3), so a document can't point a host at
//! someone else's keys or token endpoint. Keys are cached, and fetched again
//! when a token names one the cache doesn't have (the provider rotated), but
//! at most once a minute, so tokens with made-up key ids can't make the host
//! hammer the provider.

use std::sync::Arc;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail};
use jsonwebtoken::jwk::{AlgorithmParameters, EllipticCurve, JwkSet, KeyAlgorithm, PublicKeyUse};
use jsonwebtoken::{Algorithm, DecodingKey};
use reqwest::Url;
use serde::Deserialize;
use tokio::sync::Mutex;

use super::{get_json, http, secure_url};

/// How long a discovery document is used before it's fetched again.
const DISCOVERY_FOR: Duration = Duration::from_secs(3600);
/// How long keys are used before they're fetched again anyway.
const KEYS_FOR: Duration = Duration::from_secs(3600);
/// The soonest the keys are fetched again for a key id they don't have.
const REFETCH_AFTER: Duration = Duration::from_secs(60);

/// The algorithms ID tokens may be signed with. Never `none`, never HMAC.
pub const ALGORITHMS: [Algorithm; 2] = [Algorithm::RS256, Algorithm::ES256];

/// The parts of a discovery document Muon uses.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Discovery {
    pub issuer: String,
    pub authorization_endpoint: String,
    pub token_endpoint: String,
    pub jwks_uri: String,
    #[serde(default)]
    pub scopes_supported: Vec<String>,
    #[serde(default)]
    pub response_types_supported: Vec<String>,
    #[serde(default)]
    pub grant_types_supported: Vec<String>,
    #[serde(default)]
    pub code_challenge_methods_supported: Vec<String>,
    #[serde(default)]
    pub id_token_signing_alg_values_supported: Vec<String>,
    #[serde(default)]
    pub token_endpoint_auth_methods_supported: Vec<String>,
}

impl Discovery {
    /// Whether the provider says it issues refresh tokens: by the
    /// `refresh_token` grant, or `offline_access` among its scopes.
    pub fn offers_refresh(&self) -> bool {
        self.grant_types_supported
            .iter()
            .any(|g| g == "refresh_token")
            || self.offers_offline_access()
    }

    pub fn offers_offline_access(&self) -> bool {
        self.scopes_supported.iter().any(|s| s == "offline_access")
    }

    /// Whether it does the authorization code flow with S256 PKCE. A
    /// provider that doesn't list PKCE methods may still do it, so only a
    /// list without S256 counts against it.
    pub fn does_pkce(&self) -> bool {
        let code = self.response_types_supported.is_empty()
            || self.response_types_supported.iter().any(|t| t == "code");
        let s256 = self.code_challenge_methods_supported.is_empty()
            || self
                .code_challenge_methods_supported
                .iter()
                .any(|m| m == "S256");
        code && s256
    }

    fn check(&self, issuer: &str) -> Result<()> {
        if self.issuer != issuer {
            bail!("the provider calls itself {}, not {issuer}", self.issuer);
        }
        for endpoint in [
            &self.authorization_endpoint,
            &self.token_endpoint,
            &self.jwks_uri,
        ] {
            secure_url(endpoint)?;
        }
        Ok(())
    }
}

/// A key the provider signs with.
struct Key {
    id: Option<String>,
    algorithm: Algorithm,
    key: DecodingKey,
}

#[derive(Default)]
struct Keys {
    keys: Vec<Key>,
    fetched: Option<Instant>,
}

/// One provider, by its issuer.
pub struct Provider {
    issuer: String,
    http: reqwest::Client,
    discovery: Mutex<Option<(Instant, Arc<Discovery>)>>,
    keys: Mutex<Keys>,
    refetch_after: Duration,
}

impl Provider {
    pub fn new(issuer: &str) -> Self {
        Self {
            issuer: issuer.to_owned(),
            http: http(),
            discovery: Mutex::new(None),
            keys: Mutex::new(Keys::default()),
            refetch_after: REFETCH_AFTER,
        }
    }

    /// Fetch keys again for an unknown key id after `after` (tests).
    #[cfg(test)]
    pub fn refetching_after(mut self, after: Duration) -> Self {
        self.refetch_after = after;
        self
    }

    pub fn issuer(&self) -> &str {
        &self.issuer
    }

    pub(super) fn http(&self) -> &reqwest::Client {
        &self.http
    }

    /// The discovery document, fetched and checked if it's not cached.
    pub async fn discovery(&self) -> Result<Arc<Discovery>> {
        let mut cached = self.discovery.lock().await;
        if let Some((at, discovery)) = &*cached
            && at.elapsed() < DISCOVERY_FOR
        {
            return Ok(discovery.clone());
        }
        let url = discovery_url(&self.issuer)?;
        let discovery: Discovery = get_json(&self.http, &url)
            .await
            .context("Couldn't read the provider's discovery document")?;
        discovery.check(&self.issuer)?;
        let discovery = Arc::new(discovery);
        *cached = Some((Instant::now(), discovery.clone()));
        Ok(discovery)
    }

    /// The key a token's header names (`kid`), for `algorithm`. Without a
    /// `kid`, the provider's only key for that algorithm.
    pub async fn key(&self, id: Option<&str>, algorithm: Algorithm) -> Result<DecodingKey> {
        let mut keys = self.keys.lock().await;
        let stale = keys.fetched.is_none_or(|at| at.elapsed() >= KEYS_FOR);
        if stale {
            self.fetch_keys(&mut keys).await?;
        }
        if let Some(key) = find(&keys.keys, id, algorithm) {
            return Ok(key);
        }
        let may_refetch = keys
            .fetched
            .is_none_or(|at| at.elapsed() >= self.refetch_after);
        if !stale && may_refetch {
            self.fetch_keys(&mut keys).await?;
            if let Some(key) = find(&keys.keys, id, algorithm) {
                return Ok(key);
            }
        }
        bail!("the provider has no such signing key")
    }

    /// How many signing keys the provider publishes that Muon can use.
    pub async fn usable_keys(&self) -> Result<usize> {
        let mut keys = self.keys.lock().await;
        self.fetch_keys(&mut keys).await?;
        Ok(keys.keys.len())
    }

    async fn fetch_keys(&self, keys: &mut Keys) -> Result<()> {
        let discovery = self.discovery().await?;
        let url = Url::parse(&discovery.jwks_uri)?;
        let set: JwkSet = get_json(&self.http, &url)
            .await
            .context("Couldn't read the provider's signing keys")?;
        keys.keys = usable(&set);
        keys.fetched = Some(Instant::now());
        Ok(())
    }
}

/// `<issuer>/.well-known/openid-configuration`.
fn discovery_url(issuer: &str) -> Result<Url> {
    secure_url(&format!(
        "{}/.well-known/openid-configuration",
        issuer.trim_end_matches('/')
    ))
}

/// The keys of `set` that sign with RS256 or ES256 (P-256).
fn usable(set: &JwkSet) -> Vec<Key> {
    set.keys
        .iter()
        .filter(|jwk| {
            !matches!(
                jwk.common.public_key_use,
                Some(PublicKeyUse::Encryption | PublicKeyUse::Other(_))
            )
        })
        .filter_map(|jwk| {
            let algorithm = match &jwk.algorithm {
                AlgorithmParameters::RSA(_) => Algorithm::RS256,
                AlgorithmParameters::EllipticCurve(ec) if ec.curve == EllipticCurve::P256 => {
                    Algorithm::ES256
                }
                _ => return None,
            };
            let declared = match jwk.common.key_algorithm {
                None => Some(algorithm),
                Some(KeyAlgorithm::RS256) => Some(Algorithm::RS256),
                Some(KeyAlgorithm::ES256) => Some(Algorithm::ES256),
                Some(_) => None,
            };
            if declared != Some(algorithm) {
                return None;
            }
            let key = DecodingKey::from_jwk(jwk).ok()?;
            Some(Key {
                id: jwk.common.key_id.clone(),
                algorithm,
                key,
            })
        })
        .collect()
}

fn find(keys: &[Key], id: Option<&str>, algorithm: Algorithm) -> Option<DecodingKey> {
    let mut matching = keys.iter().filter(|k| k.algorithm == algorithm);
    match id {
        Some(id) => matching
            .find(|k| k.id.as_deref() == Some(id))
            .map(|k| k.key.clone()),
        None => {
            let first = matching.next()?;
            matching.next().is_none().then(|| first.key.clone())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::chamber::sso::fake_issuer::FakeIssuer;

    #[tokio::test]
    async fn discovery_must_name_the_configured_issuer() {
        let issuer = FakeIssuer::start("muon").await;
        let provider = Provider::new(&issuer.issuer);
        let discovery = provider.discovery().await.unwrap();
        assert_eq!(discovery.issuer, issuer.issuer);
        assert!(discovery.does_pkce() && discovery.offers_refresh());

        // The same server, configured under another name, isn't trusted.
        let lookalike = format!("{}/", issuer.issuer);
        let error = Provider::new(&lookalike).discovery().await.unwrap_err();
        assert!(error.to_string().contains("calls itself"), "{error}");
    }

    #[tokio::test]
    async fn keys_are_found_by_id_and_fetched_again_once_rotated() {
        let issuer = FakeIssuer::start("muon").await;
        let provider = Provider::new(&issuer.issuer).refetching_after(Duration::ZERO);
        let first = issuer.current_kid();
        assert!(provider.key(Some(&first), Algorithm::RS256).await.is_ok());
        // An RSA key isn't an ES256 key.
        assert!(provider.key(Some(&first), Algorithm::ES256).await.is_err());
        let second = issuer.rotate(false);
        assert!(provider.key(Some(&second), Algorithm::RS256).await.is_ok());
        // The retired key is gone after the refetch.
        assert!(provider.key(Some(&first), Algorithm::RS256).await.is_err());
    }

    #[tokio::test]
    async fn an_unknown_key_id_refetches_at_most_once_a_minute() {
        let issuer = FakeIssuer::start("muon").await;
        let provider = Provider::new(&issuer.issuer);
        let first = issuer.current_kid();
        assert!(provider.key(Some(&first), Algorithm::RS256).await.is_ok());
        let fetches = issuer.jwks_fetches();
        for _ in 0..5 {
            assert!(
                provider
                    .key(Some("made-up"), Algorithm::RS256)
                    .await
                    .is_err()
            );
        }
        assert_eq!(issuer.jwks_fetches(), fetches);
    }
}
