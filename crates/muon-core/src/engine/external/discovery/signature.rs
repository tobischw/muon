//! Agent Card signatures (A2A 1.0 §8.4): each is a JWS (RFC 7515) over the
//! card without `signatures`, canonicalized with JCS (RFC 8785), with the
//! payload left out. The key is the `kid` entry of the JWK set at the
//! protected header's `jku`.
//!
//! Muon has no store of trusted keys, so a key served from the agent's own
//! host only shows the card is what that host signed. The status says which
//! key, and a failed check never blocks the agent: it's shown, not enforced.

use std::time::Duration;

use aws_lc_rs::signature::{self as sig, RsaParameters, UnparsedPublicKey};
use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use serde_json::{Map, Value};

use crate::extensions::external_agents::host;
use crate::http_guard;
use crate::protocol::{CardSignature, SignatureState};

const KEYS_TIMEOUT: Duration = Duration::from_secs(10);
/// A JWK set larger than this isn't read.
const MAX_KEYS_BYTES: usize = 64 * 1024;

/// Check the card read at `card_url`'s signatures: verified when any one
/// checks out.
pub async fn check(card: &Value, card_url: &str) -> CardSignature {
    let Some(signatures) = card["signatures"].as_array().filter(|s| !s.is_empty()) else {
        return CardSignature::default();
    };
    let mut payload = card.clone();
    if let Some(card) = payload.as_object_mut() {
        card.remove("signatures");
    }
    let mut outcomes = Vec::new();
    for signature in signatures {
        let outcome = check_one(signature, &payload, card_url).await;
        if outcome.state == SignatureState::Verified {
            return outcome;
        }
        outcomes.push(outcome);
    }
    // A mismatch says more than a key that couldn't be fetched.
    outcomes.sort_by_key(|o| o.state != SignatureState::Invalid);
    outcomes.swap_remove(0)
}

async fn check_one(signature: &Value, payload: &Value, card_url: &str) -> CardSignature {
    let unverified = |detail: String| CardSignature {
        state: SignatureState::Unverified,
        detail: Some(detail),
    };
    let (Some(protected), Some(value)) = (
        signature["protected"].as_str(),
        signature["signature"].as_str(),
    ) else {
        return unverified("its signature is incomplete".into());
    };
    let header: Value = match URL_SAFE_NO_PAD
        .decode(protected.trim_end_matches('='))
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
    {
        Some(header) => header,
        None => return unverified("its signature header can't be read".into()),
    };
    let alg = header["alg"].as_str().unwrap_or_default();
    let Some(verifier) = Verifier::for_alg(alg) else {
        return unverified(format!("Muon can't check {alg} signatures"));
    };
    let Ok(signature) = URL_SAFE_NO_PAD.decode(value.trim_end_matches('=')) else {
        return unverified("its signature isn't base64url".into());
    };
    let Some(jku) = header["jku"].as_str() else {
        return unverified("it names no key URL (jku), and Muon keeps no trusted keys".into());
    };
    let kid = header["kid"].as_str();
    let key = match fetch_key(card_url, jku, kid).await {
        Ok(key) => key,
        Err(e) => return unverified(format!("its key couldn't be fetched: {e}")),
    };
    // Signers may drop default values first (§8.4.1); try as served, then without them.
    let verified = [
        payload.clone(),
        without_defaults(payload, false),
        without_defaults(payload, true),
    ]
    .iter()
    .any(|form| {
        let input = format!("{protected}.{}", URL_SAFE_NO_PAD.encode(canonical(form)));
        verifier.verify(&key, input.as_bytes(), &signature)
    });
    let key_name = format!("{} from {}", kid.unwrap_or("its key"), host(jku));
    match verified {
        true => CardSignature {
            state: SignatureState::Verified,
            detail: Some(format!("Signed with {key_name}")),
        },
        false => CardSignature {
            state: SignatureState::Invalid,
            detail: Some(format!("The signature doesn't match the card ({key_name})")),
        },
    }
}

/// The JWK with `kid` (or the only one) in the set at `jku`.
async fn fetch_key(card_url: &str, jku: &str, kid: Option<&str>) -> Result<Value, String> {
    if !is_key_url(jku) {
        return Err("its key URL isn't https".into());
    }
    let response = super::client_for(card_url, jku)?
        .get(jku)
        .timeout(KEYS_TIMEOUT)
        .send()
        .await
        .map_err(|e| crate::net::describe(&e))?;
    if !response.status().is_success() {
        return Err(format!("HTTP {}", response.status().as_u16()));
    }
    let bytes = http_guard::read_capped(response, MAX_KEYS_BYTES)
        .await
        .map_err(|e| format!("the key set: {e}"))?;
    let set: Value =
        serde_json::from_slice(&bytes).map_err(|_| "the key set isn't JSON".to_owned())?;
    let keys = set["keys"].as_array().ok_or("the key set has no keys")?;
    let found = match kid {
        Some(kid) => keys.iter().find(|k| k["kid"] == kid),
        None if keys.len() == 1 => keys.first(),
        None => None,
    };
    found
        .cloned()
        .ok_or_else(|| format!("no key {} in the set", kid.unwrap_or("")))
}

/// https, or plain http to this computer (for local development), with the
/// host parsed: `http://localhost.example.com` isn't local.
fn is_key_url(url: &str) -> bool {
    match reqwest::Url::parse(url) {
        Ok(url) if url.scheme() == "https" => true,
        Ok(url) => url.scheme() == "http" && http_guard::is_loopback_url(&url),
        Err(_) => false,
    }
}

enum Verifier {
    Ecdsa(&'static sig::EcdsaVerificationAlgorithm, usize),
    Rsa(&'static RsaParameters),
    Ed25519,
}

impl Verifier {
    fn for_alg(alg: &str) -> Option<Self> {
        Some(match alg {
            "ES256" => Self::Ecdsa(&sig::ECDSA_P256_SHA256_FIXED, 32),
            "ES384" => Self::Ecdsa(&sig::ECDSA_P384_SHA384_FIXED, 48),
            "ES512" => Self::Ecdsa(&sig::ECDSA_P521_SHA512_FIXED, 66),
            "RS256" => Self::Rsa(&sig::RSA_PKCS1_2048_8192_SHA256),
            "RS384" => Self::Rsa(&sig::RSA_PKCS1_2048_8192_SHA384),
            "RS512" => Self::Rsa(&sig::RSA_PKCS1_2048_8192_SHA512),
            "PS256" => Self::Rsa(&sig::RSA_PSS_2048_8192_SHA256),
            "PS384" => Self::Rsa(&sig::RSA_PSS_2048_8192_SHA384),
            "PS512" => Self::Rsa(&sig::RSA_PSS_2048_8192_SHA512),
            "EdDSA" | "Ed25519" => Self::Ed25519,
            _ => return None,
        })
    }

    fn verify(&self, jwk: &Value, message: &[u8], signature: &[u8]) -> bool {
        let part = |name: &str| {
            jwk[name]
                .as_str()
                .and_then(|v| URL_SAFE_NO_PAD.decode(v).ok())
        };
        match self {
            Self::Ecdsa(alg, size) => {
                let (Some(x), Some(y)) = (part("x"), part("y")) else {
                    return false;
                };
                if x.len() != *size || y.len() != *size {
                    return false;
                }
                let point = [&[4u8][..], &x, &y].concat();
                UnparsedPublicKey::new(*alg, point)
                    .verify(message, signature)
                    .is_ok()
            }
            Self::Rsa(params) => {
                let (Some(n), Some(e)) = (part("n"), part("e")) else {
                    return false;
                };
                let key = sig::RsaPublicKeyComponents {
                    n: strip_zeros(&n),
                    e: strip_zeros(&e),
                };
                key.verify(params, message, signature).is_ok()
            }
            Self::Ed25519 => part("x").is_some_and(|x| {
                UnparsedPublicKey::new(&sig::ED25519, x)
                    .verify(message, signature)
                    .is_ok()
            }),
        }
    }
}

fn strip_zeros(bytes: &[u8]) -> &[u8] {
    let start = bytes.iter().position(|b| *b != 0).unwrap_or(bytes.len());
    &bytes[start..]
}

/// The card with empty strings, lists and objects removed, and with
/// `strip_false`, false too: what a protobuf-based signer leaves out.
fn without_defaults(value: &Value, strip_false: bool) -> Value {
    match value {
        Value::Object(map) => {
            let kept: Map<String, Value> = map
                .iter()
                .map(|(k, v)| (k.clone(), without_defaults(v, strip_false)))
                .filter(|(_, v)| !is_default(v, strip_false))
                .collect();
            Value::Object(kept)
        }
        Value::Array(items) => Value::Array(
            items
                .iter()
                .map(|v| without_defaults(v, strip_false))
                .collect(),
        ),
        other => other.clone(),
    }
}

fn is_default(value: &Value, strip_false: bool) -> bool {
    match value {
        Value::Null => true,
        Value::String(s) => s.is_empty(),
        Value::Array(a) => a.is_empty(),
        Value::Object(o) => o.is_empty(),
        Value::Bool(b) => strip_false && !b,
        Value::Number(_) => false,
    }
}

/// JCS (RFC 8785): keys sorted by UTF-16 code units, no whitespace, and
/// strings escaped as ECMAScript's `JSON.stringify` does (serde_json agrees).
pub fn canonical(value: &Value) -> String {
    let mut out = String::new();
    write_canonical(value, &mut out);
    out
}

fn write_canonical(value: &Value, out: &mut String) {
    match value {
        Value::Object(map) => {
            let mut keys: Vec<&String> = map.keys().collect();
            keys.sort_by(|a, b| a.encode_utf16().cmp(b.encode_utf16()));
            out.push('{');
            for (i, key) in keys.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                out.push_str(&Value::String((*key).clone()).to_string());
                out.push(':');
                write_canonical(&map[*key], out);
            }
            out.push('}');
        }
        Value::Array(items) => {
            out.push('[');
            for (i, item) in items.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                write_canonical(item, out);
            }
            out.push(']');
        }
        // Whole floats print as integers in ECMAScript (1.0 → 1).
        Value::Number(n) => match n.as_f64() {
            Some(f) if n.is_f64() && f.fract() == 0.0 && f.abs() < 1e21 => {
                out.push_str(&format!("{f:.0}"))
            }
            _ => out.push_str(&n.to_string()),
        },
        other => out.push_str(&other.to_string()),
    }
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use aws_lc_rs::rand::SystemRandom;
    use aws_lc_rs::signature::{EcdsaKeyPair, Ed25519KeyPair, KeyPair};
    use serde_json::json;

    /// A signing key and its JWK, for test agents.
    pub enum TestKey {
        Ed(Ed25519KeyPair),
        Es(EcdsaKeyPair),
    }

    impl TestKey {
        pub fn ed25519() -> Self {
            Self::Ed(Ed25519KeyPair::generate().unwrap())
        }

        pub fn es256() -> Self {
            Self::Es(EcdsaKeyPair::generate(&sig::ECDSA_P256_SHA256_FIXED_SIGNING).unwrap())
        }

        pub fn jwk(&self, kid: &str) -> Value {
            match self {
                Self::Ed(key) => json!({ "kty": "OKP", "crv": "Ed25519", "kid": kid,
                    "x": URL_SAFE_NO_PAD.encode(key.public_key().as_ref()) }),
                Self::Es(key) => {
                    let point = key.public_key().as_ref();
                    json!({ "kty": "EC", "crv": "P-256", "kid": kid,
                        "x": URL_SAFE_NO_PAD.encode(&point[1..33]), "y": URL_SAFE_NO_PAD.encode(&point[33..]) })
                }
            }
        }

        /// `card` with a signature added.
        pub fn sign(&self, card: &Value, kid: &str, jku: &str) -> Value {
            let alg = match self {
                Self::Ed(_) => "EdDSA",
                Self::Es(_) => "ES256",
            };
            let header = json!({ "alg": alg, "typ": "JOSE", "kid": kid, "jku": jku });
            let protected = URL_SAFE_NO_PAD.encode(header.to_string());
            let input = format!("{protected}.{}", URL_SAFE_NO_PAD.encode(canonical(card)));
            let signature = match self {
                Self::Ed(key) => key.sign(input.as_bytes()).as_ref().to_vec(),
                Self::Es(key) => key
                    .sign(&SystemRandom::new(), input.as_bytes())
                    .unwrap()
                    .as_ref()
                    .to_vec(),
            };
            let mut signed = card.clone();
            signed["signatures"] =
                json!([{ "protected": protected, "signature": URL_SAFE_NO_PAD.encode(signature) }]);
            signed
        }
    }

    #[test]
    fn key_urls_are_https_or_this_computer_by_parsed_host() {
        assert!(is_key_url("https://keys.example.com/jwks.json"));
        assert!(is_key_url("http://localhost:8080/jwks.json"));
        assert!(is_key_url("http://127.0.0.1/jwks.json"));
        assert!(!is_key_url("http://localhost.evil.com/jwks.json"));
        assert!(!is_key_url("http://127.0.0.1.evil.com/jwks.json"));
        assert!(!is_key_url("http://keys.example.com/jwks.json"));
        assert!(!is_key_url("file:///jwks.json"));
    }

    #[test]
    fn canonicalizes_per_jcs() {
        let value = json!({ "b": [1.0, "é\n", true], "a": { "z": null, "\u{e9}": 1 }, "A": -0.5 });
        assert_eq!(
            canonical(&value),
            r#"{"A":-0.5,"a":{"z":null,"é":1},"b":[1,"é\n",true]}"#
        );
    }

    #[test]
    fn strips_default_values_for_protobuf_signers() {
        let value = json!({ "a": "", "b": [], "c": { "d": false, "e": {} }, "f": 0 });
        assert_eq!(
            without_defaults(&value, false),
            json!({ "c": { "d": false }, "f": 0 })
        );
        assert_eq!(without_defaults(&value, true), json!({ "f": 0 }));
    }

    #[test]
    fn verifies_with_each_algorithm_and_spots_tampering() {
        for key in [TestKey::ed25519(), TestKey::es256()] {
            let card = json!({ "name": "River", "version": "1" });
            let signed = key.sign(&card, "k1", "https://keys.example.com/jwks.json");
            let protected = signed["signatures"][0]["protected"].as_str().unwrap();
            let signature = URL_SAFE_NO_PAD
                .decode(signed["signatures"][0]["signature"].as_str().unwrap())
                .unwrap();
            let header: Value =
                serde_json::from_slice(&URL_SAFE_NO_PAD.decode(protected).unwrap()).unwrap();
            let verifier = Verifier::for_alg(header["alg"].as_str().unwrap()).unwrap();
            let input =
                |card: &Value| format!("{protected}.{}", URL_SAFE_NO_PAD.encode(canonical(card)));
            assert!(verifier.verify(&key.jwk("k1"), input(&card).as_bytes(), &signature));
            let tampered = json!({ "name": "Rivers", "version": "1" });
            assert!(!verifier.verify(&key.jwk("k1"), input(&tampered).as_bytes(), &signature));
        }
    }
}
