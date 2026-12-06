//! Identity keys (docs/multiplayer/protocol.md §2.1): Ed25519 device and
//! host keys, the ids and fingerprints derived from them, domain-separated
//! signatures, and host key rotations.

use std::fmt;

use anyhow::{Context, Result, anyhow, bail};
use aws_lc_rs::signature::{ED25519, Ed25519KeyPair, KeyPair as _, UnparsedPublicKey};
use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use sha2::{Digest, Sha256};

use super::{DeviceId, HostId, PublicKey};
use crate::protocol::Millis;
use crate::store::Store;

/// What a signature is for. Each signs `chamber-sig:<purpose>:` followed
/// by the bytes, so a signature made for one can't pass as another (§2.1).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Purpose {
    /// A session's Noise static key, in the handshake payload (§3.2).
    NoiseStatic,
    /// An invite's body (§2.3).
    Invite,
    /// A relay's challenge (§3.7).
    RelayRegister,
    /// A host key rotation statement (§2.6).
    HostRotation,
    /// A device's new key, over its old one (§2.7).
    DeviceRotation,
}

impl Purpose {
    fn name(self) -> &'static str {
        match self {
            Self::NoiseStatic => "noise-static",
            Self::Invite => "invite",
            Self::RelayRegister => "relay-register",
            Self::HostRotation => "host-rotation",
            Self::DeviceRotation => "device-rotation",
        }
    }

    fn signed(self, bytes: &[u8]) -> Vec<u8> {
        let mut message = format!("chamber-sig:{}:", self.name()).into_bytes();
        message.extend_from_slice(bytes);
        message
    }
}

/// An Ed25519 signature; base64url without padding in JSON (§12.1).
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Signature(pub [u8; 64]);

impl fmt::Debug for Signature {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Signature({})", URL_SAFE_NO_PAD.encode(self.0))
    }
}

impl Serialize for Signature {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&URL_SAFE_NO_PAD.encode(self.0))
    }
}

impl<'de> Deserialize<'de> for Signature {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = String::deserialize(deserializer)?;
        let bytes = URL_SAFE_NO_PAD
            .decode(text)
            .map_err(serde::de::Error::custom)?;
        let signature = <[u8; 64]>::try_from(bytes)
            .map_err(|_| serde::de::Error::custom("an Ed25519 signature is 64 bytes"))?;
        Ok(Self(signature))
    }
}

/// An Ed25519 keypair: a device's or a host's identity. The private half
/// lives only in `config.json` (see [`KeyPair::load_or_create`]).
pub struct KeyPair {
    seed: [u8; 32],
    pair: Ed25519KeyPair,
    public: PublicKey,
}

/// Names the seed's key, never the seed.
impl fmt::Debug for KeyPair {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "KeyPair({})", self.public.fingerprint())
    }
}

/// Which of this install's identities: the key it shares projects as, or
/// the one it joins them with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyRole {
    Host,
    Device,
}

impl KeyRole {
    fn name(self) -> &'static str {
        match self {
            Self::Host => "host",
            Self::Device => "device",
        }
    }
}

impl KeyPair {
    pub fn generate() -> Result<Self> {
        let mut seed = [0u8; 32];
        aws_lc_rs::rand::fill(&mut seed).map_err(|_| anyhow!("no randomness available"))?;
        Self::from_seed(seed)
    }

    pub fn from_seed(seed: [u8; 32]) -> Result<Self> {
        let pair = Ed25519KeyPair::from_seed_unchecked(&seed)
            .map_err(|e| anyhow!("not an Ed25519 seed: {e}"))?;
        let public = PublicKey(
            pair.public_key()
                .as_ref()
                .try_into()
                .context("an Ed25519 public key is 32 bytes")?,
        );
        Ok(Self { seed, pair, public })
    }

    /// This install's `role` key from `config.json`, made and saved on first use.
    pub fn load_or_create(store: &Store, role: KeyRole) -> Result<Self> {
        if let Some(saved) = store.config().chamber_keys.get(role.name()) {
            return Self::from_secret(saved);
        }
        store.update_config(|config| {
            // Another caller may have made it meanwhile; the first one wins.
            if let Some(saved) = config.chamber_keys.get(role.name()) {
                return Self::from_secret(saved);
            }
            let fresh = Self::generate()?;
            config
                .chamber_keys
                .insert(role.name().into(), fresh.to_secret());
            Ok(fresh)
        })?
    }

    /// The seed, base64url, for `config.json`.
    pub fn to_secret(&self) -> String {
        URL_SAFE_NO_PAD.encode(self.seed)
    }

    pub fn from_secret(text: &str) -> Result<Self> {
        let bytes = URL_SAFE_NO_PAD
            .decode(text.trim())
            .context("a saved key isn't base64url")?;
        let seed = <[u8; 32]>::try_from(bytes).map_err(|_| anyhow!("a saved key is 32 bytes"))?;
        Self::from_seed(seed)
    }

    pub fn public(&self) -> &PublicKey {
        &self.public
    }

    pub fn sign(&self, purpose: Purpose, bytes: &[u8]) -> Signature {
        let signature = self.pair.sign(&purpose.signed(bytes));
        Signature(
            signature
                .as_ref()
                .try_into()
                .expect("an Ed25519 signature is 64 bytes"),
        )
    }
}

impl PublicKey {
    /// Whether `signature` is this key's, over `bytes`, for `purpose`.
    pub fn verify(&self, purpose: Purpose, bytes: &[u8], signature: &Signature) -> Result<()> {
        UnparsedPublicKey::new(&ED25519, self.0)
            .verify(&purpose.signed(bytes), &signature.0)
            .map_err(|_| anyhow!("The signature doesn't match"))
    }

    /// `h_` and the first 26 base32 characters of the key's SHA-256.
    pub fn host_id(&self) -> HostId {
        self.id('h')
    }

    /// `d_` and the first 26 base32 characters of the key's SHA-256.
    pub fn device_id(&self) -> DeviceId {
        self.id('d')
    }

    fn id(&self, prefix: char) -> String {
        let digest = base32(&Sha256::digest(self.0));
        format!("{prefix}_{}", &digest[..26])
    }

    /// What people compare: base32 of the first 20 bytes of the key's
    /// SHA-256, upper case, in eight groups of four.
    pub fn fingerprint(&self) -> String {
        let digest = base32(&Sha256::digest(self.0)[..20]).to_uppercase();
        let groups: Vec<&str> = (0..8).map(|i| &digest[i * 4..i * 4 + 4]).collect();
        groups.join(" ")
    }
}

/// A random id the host assigns: `m_` for a member, `i_` for an invite,
/// then 16 base32 characters (80 bits).
pub fn random_id(prefix: char) -> Result<String> {
    let mut bytes = [0u8; 10];
    aws_lc_rs::rand::fill(&mut bytes).map_err(|_| anyhow!("no randomness available"))?;
    Ok(format!("{prefix}_{}", base32(&bytes)))
}

/// Whether `id` has the shape every Chamber id from the network must have,
/// `^[a-z]_[a-z2-7]{16,26}$` (§2.1), checked before it's used as a key, a
/// file name or part of a path.
pub fn is_chamber_id(id: &str) -> bool {
    let bytes = id.as_bytes();
    (18..=28).contains(&bytes.len())
        && bytes[0].is_ascii_lowercase()
        && bytes[1] == b'_'
        && bytes[2..]
            .iter()
            .all(|b| b.is_ascii_lowercase() || (b'2'..=b'7').contains(b))
}

/// [`is_chamber_id`] with `prefix`, as an error naming what was wrong.
pub fn check_id(id: &str, prefix: char) -> Result<()> {
    if !is_chamber_id(id) || !id.starts_with(prefix) {
        bail!("{id:?} isn't a valid {prefix}_ id");
    }
    Ok(())
}

const BASE32: &[u8; 32] = b"abcdefghijklmnopqrstuvwxyz234567";

/// RFC 4648 base32, lower case, without padding.
pub(crate) fn base32(bytes: &[u8]) -> String {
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

/// A host's move to a new key, signed by the old key and by the new one
/// (§2.6). Both sign `old ‖ new ‖ at` (32 + 32 bytes, then `at` as a
/// big-endian u64), with purpose `host-rotation`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Rotation {
    pub old: PublicKey,
    pub new: PublicKey,
    pub at: Millis,
    pub old_sig: Signature,
    pub new_sig: Signature,
}

impl Rotation {
    pub fn new(old: &KeyPair, new: &KeyPair, at: Millis) -> Self {
        let statement = statement(old.public(), new.public(), at);
        Self {
            old: *old.public(),
            new: *new.public(),
            at,
            old_sig: old.sign(Purpose::HostRotation, &statement),
            new_sig: new.sign(Purpose::HostRotation, &statement),
        }
    }

    fn verify(&self) -> Result<()> {
        let statement = statement(&self.old, &self.new, self.at);
        self.old
            .verify(Purpose::HostRotation, &statement, &self.old_sig)
            .and_then(|()| {
                self.new
                    .verify(Purpose::HostRotation, &statement, &self.new_sig)
            })
            .context("A host key rotation isn't signed by both keys")
    }
}

fn statement(old: &PublicKey, new: &PublicKey, at: Millis) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(72);
    bytes.extend_from_slice(&old.0);
    bytes.extend_from_slice(&new.0);
    bytes.extend_from_slice(&at.to_be_bytes());
    bytes
}

/// Whether a host presenting `presented` is the one pinned as `pinned`:
/// the same key, or one `chain` reaches from it with every link signed by
/// both its keys (§2.6).
pub fn reaches(pinned: &PublicKey, presented: &PublicKey, chain: &[Rotation]) -> Result<()> {
    let mut current = *pinned;
    for rotation in chain {
        if current == *presented {
            break;
        }
        if rotation.old != current {
            continue;
        }
        rotation.verify()?;
        current = rotation.new;
    }
    if current != *presented {
        bail!("The host's key isn't the one pinned, and no signed rotation leads to it");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const PURPOSES: [Purpose; 5] = [
        Purpose::NoiseStatic,
        Purpose::Invite,
        Purpose::RelayRegister,
        Purpose::HostRotation,
        Purpose::DeviceRotation,
    ];

    #[test]
    fn a_signature_verifies_only_for_its_purpose_key_and_bytes() {
        let key = KeyPair::generate().unwrap();
        let other = KeyPair::generate().unwrap();
        for purpose in PURPOSES {
            let signature = key.sign(purpose, b"bytes");
            key.public().verify(purpose, b"bytes", &signature).unwrap();
            assert!(key.public().verify(purpose, b"bytez", &signature).is_err());
            assert!(
                other
                    .public()
                    .verify(purpose, b"bytes", &signature)
                    .is_err()
            );
            for wrong in PURPOSES.into_iter().filter(|p| *p != purpose) {
                assert!(
                    key.public().verify(wrong, b"bytes", &signature).is_err(),
                    "{purpose:?} passed as {wrong:?}"
                );
            }
        }
    }

    #[test]
    fn ids_always_match_their_pattern() {
        for _ in 0..200 {
            let key = KeyPair::generate().unwrap();
            let (host, device) = (key.public().host_id(), key.public().device_id());
            check_id(&host, 'h').unwrap();
            check_id(&device, 'd').unwrap();
            assert_eq!(host.len(), 28);
            check_id(&random_id('m').unwrap(), 'm').unwrap();
            check_id(&random_id('i').unwrap(), 'i').unwrap();
        }
        for bad in [
            "m_short",
            "m_../../etc/passwd/xxxxxxx",
            "M_aaaaaaaaaaaaaaaa",
            "m_aaaaaaaaaaaaaaa1",
            "m_aaaaaaaaaaaaaaaaaaaaaaaaaaa",
            "maaaaaaaaaaaaaaaaaa",
            "/m_aaaaaaaaaaaaaaaa",
        ] {
            assert!(!is_chamber_id(bad), "{bad}");
        }
        assert!(check_id("m_aaaaaaaaaaaaaaaa", 'i').is_err());
    }

    #[test]
    fn fingerprints_are_eight_groups_of_four() {
        let key = KeyPair::generate().unwrap();
        let fingerprint = key.public().fingerprint();
        let groups: Vec<&str> = fingerprint.split(' ').collect();
        assert_eq!(groups.len(), 8);
        assert!(groups.iter().all(|g| g.len() == 4));
        assert_eq!(fingerprint, fingerprint.to_uppercase());
    }

    #[test]
    fn base32_matches_rfc_4648() {
        assert_eq!(base32(b""), "");
        assert_eq!(base32(b"f"), "my");
        assert_eq!(base32(b"foobar"), "mzxw6ytboi");
    }

    #[test]
    fn keys_survive_their_secret_form() {
        let key = KeyPair::generate().unwrap();
        let again = KeyPair::from_secret(&key.to_secret()).unwrap();
        assert_eq!(key.public(), again.public());
        assert!(!format!("{key:?}").contains(&key.to_secret()));
    }

    #[test]
    fn keys_are_made_once_and_kept_in_config() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(dir.path().to_path_buf()).unwrap();
        let host = KeyPair::load_or_create(&store, KeyRole::Host).unwrap();
        let device = KeyPair::load_or_create(&store, KeyRole::Device).unwrap();
        assert_ne!(host.public(), device.public());
        let again = KeyPair::load_or_create(&store, KeyRole::Host).unwrap();
        assert_eq!(host.public(), again.public());
    }

    #[test]
    fn rotations_must_be_signed_by_both_keys() {
        let (a, b, c) = (
            KeyPair::generate().unwrap(),
            KeyPair::generate().unwrap(),
            KeyPair::generate().unwrap(),
        );
        let chain = vec![Rotation::new(&a, &b, 1), Rotation::new(&b, &c, 2)];
        reaches(a.public(), c.public(), &chain).unwrap();
        reaches(b.public(), c.public(), &chain).unwrap();
        reaches(c.public(), c.public(), &[]).unwrap();
        assert!(reaches(a.public(), c.public(), &chain[1..]).is_err());

        // A rotation the old key didn't sign.
        let mut forged = Rotation::new(&c, &b, 3);
        forged.old = *a.public();
        assert!(reaches(a.public(), b.public(), &[forged]).is_err());
    }
}
