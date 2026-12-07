//! How a host proves to the relay that it holds a host key
//! (docs/multiplayer/protocol.md §3.7, §12.9): an Ed25519 signature over
//! the relay's origin and a value the relay chose, with purpose
//! `relay-register`. The same check covers registering (over a fresh
//! challenge) and accepting a connection (over its id).

use anyhow::{Context, Result, anyhow};
use aws_lc_rs::signature::{ED25519, UnparsedPublicKey};
use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use serde::Deserialize;
use sha2::{Digest, Sha256};

/// The domain separation every Chamber signature carries (§2.1).
const SIGNED_AS: &[u8] = b"chamber-sig:relay-register:";
const BASE32: &[u8; 32] = b"abcdefghijklmnopqrstuvwxyz234567";

/// What a host sends: its key and its signature, both base64url.
#[derive(Debug, Deserialize)]
pub struct Proof {
    key: String,
    sig: String,
}

impl Proof {
    /// The host id the proof is for, once the signature over
    /// `origin || signed` checks out.
    pub fn verify(&self, origin: &str, signed: &[u8]) -> Result<String> {
        let key = decode::<32>(&self.key).context("The key isn't an Ed25519 key")?;
        let sig = decode::<64>(&self.sig).context("The signature isn't an Ed25519 signature")?;
        let mut message = SIGNED_AS.to_vec();
        message.extend_from_slice(origin.as_bytes());
        message.extend_from_slice(signed);
        UnparsedPublicKey::new(&ED25519, key)
            .verify(&message, &sig)
            .map_err(|_| anyhow!("The signature doesn't match"))?;
        Ok(host_id(&key))
    }
}

fn decode<const N: usize>(text: &str) -> Result<[u8; N]> {
    let bytes = URL_SAFE_NO_PAD.decode(text)?;
    <[u8; N]>::try_from(bytes).map_err(|_| anyhow!("expected {N} bytes"))
}

/// `h_` and the first 26 base32 characters of the key's SHA-256 (§2.1).
pub fn host_id(key: &[u8; 32]) -> String {
    format!("h_{}", &base32(&Sha256::digest(key))[..26])
}

/// A fresh challenge for a registering host, base64url.
pub fn challenge() -> Result<(Vec<u8>, String)> {
    let mut bytes = vec![0u8; 32];
    aws_lc_rs::rand::fill(&mut bytes).map_err(|_| anyhow!("no randomness available"))?;
    let text = URL_SAFE_NO_PAD.encode(&bytes);
    Ok((bytes, text))
}

/// A connection's id: `c_` and 16 random base32 characters, so a host's
/// signature for one can't be used for another.
pub fn connection_id() -> Result<String> {
    let mut bytes = [0u8; 10];
    aws_lc_rs::rand::fill(&mut bytes).map_err(|_| anyhow!("no randomness available"))?;
    Ok(format!("c_{}", base32(&bytes)))
}

/// Whether `id` has the shape of a Chamber id with `prefix`
/// (`^[a-z]_[a-z2-7]{16,26}$`, §2.1), before it's used as a key.
pub fn is_id(id: &str, prefix: u8) -> bool {
    let bytes = id.as_bytes();
    (18..=28).contains(&bytes.len())
        && bytes[0] == prefix
        && bytes[1] == b'_'
        && bytes[2..]
            .iter()
            .all(|b| b.is_ascii_lowercase() || (b'2'..=b'7').contains(b))
}

/// RFC 4648 base32, lower case, without padding.
fn base32(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len().div_ceil(5) * 8);
    let (mut buffer, mut bits) = (0u32, 0u32);
    for &byte in bytes {
        buffer = (buffer << 8) | u32::from(byte);
        bits += 8;
        while bits >= 5 {
            bits -= 5;
            out.push(BASE32[((buffer >> bits) & 31) as usize] as char);
        }
    }
    if bits > 0 {
        out.push(BASE32[((buffer << (5 - bits)) & 31) as usize] as char);
    }
    out
}

#[cfg(test)]
pub(crate) mod tests {
    use aws_lc_rs::signature::{Ed25519KeyPair, KeyPair as _};

    use super::*;

    /// A host's proof over `origin || signed`, as `muon-chamber` makes it.
    pub(crate) fn prove(pair: &Ed25519KeyPair, origin: &str, signed: &[u8]) -> Proof {
        let mut message = SIGNED_AS.to_vec();
        message.extend_from_slice(origin.as_bytes());
        message.extend_from_slice(signed);
        Proof {
            key: URL_SAFE_NO_PAD.encode(pair.public_key().as_ref()),
            sig: URL_SAFE_NO_PAD.encode(pair.sign(&message).as_ref()),
        }
    }

    fn pair() -> Ed25519KeyPair {
        let mut seed = [0u8; 32];
        aws_lc_rs::rand::fill(&mut seed).unwrap();
        Ed25519KeyPair::from_seed_unchecked(&seed).unwrap()
    }

    #[test]
    fn a_valid_signature_names_the_host() {
        let host = pair();
        let key: [u8; 32] = host.public_key().as_ref().try_into().unwrap();
        let proof = prove(&host, "wss://relay.example.org", b"challenge");
        let id = proof
            .verify("wss://relay.example.org", b"challenge")
            .unwrap();
        assert_eq!(id, host_id(&key));
        assert!(is_id(&id, b'h'), "{id}");
    }

    #[test]
    fn another_origin_value_or_purpose_fails() {
        let host = pair();
        let proof = prove(&host, "wss://relay.example.org", b"challenge");
        assert!(
            proof
                .verify("wss://other.example.org", b"challenge")
                .is_err()
        );
        assert!(proof.verify("wss://relay.example.org", b"another").is_err());

        // A signature made for another purpose (an invite) doesn't pass.
        let mut invite = b"chamber-sig:invite:".to_vec();
        invite.extend_from_slice(b"wss://relay.example.orgchallenge");
        let forged = Proof {
            key: proof.key.clone(),
            sig: URL_SAFE_NO_PAD.encode(host.sign(&invite).as_ref()),
        };
        assert!(
            forged
                .verify("wss://relay.example.org", b"challenge")
                .is_err()
        );
    }

    #[test]
    fn a_signature_by_another_key_fails() {
        let (host, impostor) = (pair(), pair());
        let mut proof = prove(&impostor, "wss://relay.example.org", b"challenge");
        proof.key = URL_SAFE_NO_PAD.encode(host.public_key().as_ref());
        assert!(
            proof
                .verify("wss://relay.example.org", b"challenge")
                .is_err()
        );
    }

    #[test]
    fn ids_are_checked_before_use() {
        assert!(is_id(&connection_id().unwrap(), b'c'));
        for bad in [
            "c_short",
            "h_aaaaaaaaaaaaaaaa",
            "c_AAAAAAAAAAAAAAAA",
            "c_../../etc/passwd1",
        ] {
            assert!(!is_id(bad, b'c'), "{bad}");
        }
    }
}
