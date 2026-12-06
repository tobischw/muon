//! The Noise handshake inside a Chamber connection
//! (docs/multiplayer/protocol.md §3.2, §12.3): `Noise_XX_25519_ChaChaPoly_SHA256`
//! with prologue `chamber/0.1`. Each side makes a fresh X25519 static key
//! for the session and proves which Ed25519 identity owns it: its payload
//! carries the identity key and a signature over the session's static key
//! (purpose `noise-static`). The client checks the host's identity before
//! it sends message 3, so a wrong host never learns who the client is.
//!
//! `snow` runs the state machine; the primitives under it are aws-lc-rs,
//! like the rest of Muon's crypto.

use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context as _, Result, anyhow, bail};
use aws_lc_rs::aead::{Aad, CHACHA20_POLY1305, LessSafeKey, Nonce, UnboundKey};
use aws_lc_rs::agreement::{self, UnparsedPublicKey, X25519};
use aws_lc_rs::digest;
use serde::{Deserialize, Serialize};
use snow::params::{CipherChoice, DHChoice, HashChoice};
use snow::resolvers::CryptoResolver;
use snow::types::{Cipher, Dh, Hash, Random};
use snow::{HandshakeState, TransportState};

use super::PublicKey;
use super::frame::MAX_NOISE;
use super::keys::{KeyPair, Purpose, Rotation, Signature, reaches};
use super::session::{Pipe, SessionClosed, close};

pub const PROTOCOL_NAME: &str = "Noise_XX_25519_ChaChaPoly_SHA256";
const PROLOGUE: &[u8] = b"chamber/0.1";
/// The protocol versions this side speaks, newest first (§3.3).
pub const VERSIONS: &[&str] = &["0.1"];
/// How long the whole handshake may take.
const HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(10);

/// Who this end is, for its handshake payload.
#[derive(Debug, Clone)]
pub struct LocalIdentity {
    pub key: Arc<KeyPair>,
    /// The host's name; a client sends none.
    pub name: Option<String>,
    /// The host's key rotations, oldest first (§2.6).
    pub rotations: Vec<Rotation>,
    pub caps: Vec<String>,
    /// Informational, e.g. `muon-runner 0.9.0`.
    pub software: String,
}

impl LocalIdentity {
    pub fn host(key: Arc<KeyPair>, name: &str, software: &str) -> Self {
        Self {
            key,
            name: Some(name.to_owned()),
            rotations: Vec::new(),
            caps: default_caps(),
            software: software.to_owned(),
        }
    }

    pub fn device(key: Arc<KeyPair>, software: &str) -> Self {
        Self {
            key,
            name: None,
            rotations: Vec::new(),
            caps: default_caps(),
            software: software.to_owned(),
        }
    }
}

/// What Muon supports in M1 (§3.3).
fn default_caps() -> Vec<String> {
    ["blobs", "turns.remote"].map(String::from).to_vec()
}

/// A handshake payload (§12.3).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HandshakePayload {
    pub identity: PublicKey,
    pub sig: Signature,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub rotations: Vec<Rotation>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    pub versions: Vec<String>,
    #[serde(default)]
    pub caps: Vec<String>,
    #[serde(default)]
    pub software: String,
}

/// Which host key a client accepts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Expect {
    /// This key, or one a signed rotation chain reaches from it (§2.6).
    Pinned(PublicKey),
    /// Whatever the host presents, when joining by code (§2.6).
    FirstUse,
}

/// A finished handshake.
#[derive(Debug)]
pub struct Handshake {
    pub(super) transport: TransportState,
    pub peer: HandshakePayload,
    pub hash: [u8; 32],
    /// The newest version both speak.
    pub version: String,
    /// The capabilities both have.
    pub caps: Vec<String>,
}

/// The client's side: messages 1 and 3.
pub async fn initiate(pipe: &mut Pipe, me: &LocalIdentity, expect: Expect) -> Result<Handshake> {
    tokio::time::timeout(HANDSHAKE_TIMEOUT, initiate_inner(pipe, me, expect))
        .await
        .map_err(|_| {
            anyhow!(SessionClosed::new(
                close::ABNORMAL,
                "The handshake timed out"
            ))
        })?
}

async fn initiate_inner(pipe: &mut Pipe, me: &LocalIdentity, expect: Expect) -> Result<Handshake> {
    let (mut state, static_public) = start(true)?;
    let mut buffer = vec![0u8; MAX_NOISE];
    let n = state.write_message(&[], &mut buffer)?;
    pipe.send_binary(buffer[..n].to_vec()).await?;

    let message = pipe.recv_binary().await?;
    let mut payload = vec![0u8; MAX_NOISE];
    let n = state
        .read_message(&message, &mut payload)
        .map_err(|_| refuse(close::AUTH_FAILED, "The host's handshake didn't verify"))?;
    let host = verified_payload(&state, &payload[..n])?;
    if let Expect::Pinned(pinned) = expect
        && reaches(&pinned, &host.identity, &host.rotations).is_err()
    {
        // Message 3 is never sent, so this host never learns who we are.
        pipe.close(close::NORMAL, "").await;
        bail!(SessionClosed::new(
            close::HOST_KEY_MISMATCH,
            "This isn't the computer you joined."
        ));
    }
    let Some(version) = newest_common(&host.versions) else {
        pipe.close(close::NORMAL, "").await;
        bail!(SessionClosed::new(
            close::VERSION,
            "The host speaks a protocol version this Muon doesn't. Update Muon."
        ));
    };

    let mine = serde_json::to_vec(&payload_of(me, &static_public, false))?;
    let n = state.write_message(&mine, &mut buffer)?;
    pipe.send_binary(buffer[..n].to_vec()).await?;
    finish(state, host, version, &me.caps)
}

/// The host's side: message 2, then the client's identity in message 3.
pub async fn respond(pipe: &mut Pipe, me: &LocalIdentity) -> Result<Handshake> {
    tokio::time::timeout(HANDSHAKE_TIMEOUT, respond_inner(pipe, me))
        .await
        .map_err(|_| {
            anyhow!(SessionClosed::new(
                close::ABNORMAL,
                "The handshake timed out"
            ))
        })?
}

async fn respond_inner(pipe: &mut Pipe, me: &LocalIdentity) -> Result<Handshake> {
    let (mut state, static_public) = start(false)?;
    let mut buffer = vec![0u8; MAX_NOISE];
    let mut payload = vec![0u8; MAX_NOISE];
    let message = pipe.recv_binary().await?;
    state
        .read_message(&message, &mut payload)
        .map_err(|_| refuse(close::PROTOCOL_ERROR, "Not a Chamber handshake"))?;

    let mine = serde_json::to_vec(&payload_of(me, &static_public, true))?;
    let n = state.write_message(&mine, &mut buffer)?;
    pipe.send_binary(buffer[..n].to_vec()).await?;

    let message = pipe.recv_binary().await?;
    let read = state.read_message(&message, &mut payload);
    let device = match read {
        Ok(n) => verified_payload(&state, &payload[..n]),
        Err(_) => Err(refuse(
            close::AUTH_FAILED,
            "The client's handshake didn't verify",
        )),
    };
    let device = match device {
        Ok(device) => device,
        Err(e) => {
            pipe.close(close::AUTH_FAILED, "Authentication failed")
                .await;
            return Err(e);
        }
    };
    let Some(version) = newest_common(&device.versions) else {
        pipe.close(close::VERSION, "No common protocol version")
            .await;
        bail!(SessionClosed::new(
            close::VERSION,
            "No common protocol version"
        ));
    };
    finish(state, device, version, &me.caps)
}

fn start(initiator: bool) -> Result<(HandshakeState, [u8; 32])> {
    let params = PROTOCOL_NAME.parse().expect("a valid Noise protocol name");
    let builder = snow::Builder::with_resolver(params, Box::new(AwsLc));
    let keys = builder.generate_keypair()?;
    let static_public: [u8; 32] = keys.public.as_slice().try_into()?;
    let builder = snow::Builder::with_resolver(
        PROTOCOL_NAME.parse().expect("a valid Noise protocol name"),
        Box::new(AwsLc),
    )
    .local_private_key(&keys.private)?
    .prologue(PROLOGUE)?;
    let state = if initiator {
        builder.build_initiator()?
    } else {
        builder.build_responder()?
    };
    Ok((state, static_public))
}

fn payload_of(me: &LocalIdentity, static_public: &[u8; 32], host: bool) -> HandshakePayload {
    HandshakePayload {
        identity: *me.key.public(),
        sig: me.key.sign(Purpose::NoiseStatic, static_public),
        rotations: if host {
            me.rotations.clone()
        } else {
            Vec::new()
        },
        name: if host { me.name.clone() } else { None },
        versions: VERSIONS.iter().map(|v| (*v).to_owned()).collect(),
        caps: me.caps.clone(),
        software: me.software.clone(),
    }
}

/// The other side's payload, once its identity's signature over the
/// session's static key checks out.
fn verified_payload(state: &HandshakeState, bytes: &[u8]) -> Result<HandshakePayload> {
    let payload: HandshakePayload = serde_json::from_slice(bytes)
        .map_err(|_| refuse(close::AUTH_FAILED, "A handshake payload isn't valid"))?;
    let remote_static = state
        .get_remote_static()
        .context("the handshake has no static key")?;
    payload
        .identity
        .verify(Purpose::NoiseStatic, remote_static, &payload.sig)
        .map_err(|_| {
            refuse(
                close::AUTH_FAILED,
                "The other side's identity didn't sign this session",
            )
        })?;
    Ok(payload)
}

fn finish(
    state: HandshakeState,
    peer: HandshakePayload,
    version: String,
    caps: &[String],
) -> Result<Handshake> {
    let hash: [u8; 32] = state.get_handshake_hash().try_into()?;
    let caps = caps
        .iter()
        .filter(|cap| peer.caps.contains(cap))
        .cloned()
        .collect();
    Ok(Handshake {
        transport: state.into_transport_mode()?,
        peer,
        hash,
        version,
        caps,
    })
}

fn newest_common(theirs: &[String]) -> Option<String> {
    VERSIONS
        .iter()
        .find(|ours| theirs.iter().any(|v| v == *ours))
        .map(|v| (*v).to_owned())
}

fn refuse(code: u16, reason: &str) -> anyhow::Error {
    SessionClosed::new(code, reason).into()
}

/// Noise's primitives on aws-lc-rs: X25519, ChaCha20-Poly1305 and SHA-256.
struct AwsLc;

impl CryptoResolver for AwsLc {
    fn resolve_rng(&self) -> Option<Box<dyn Random>> {
        Some(Box::new(SystemRandom))
    }

    fn resolve_dh(&self, choice: &DHChoice) -> Option<Box<dyn Dh>> {
        matches!(choice, DHChoice::Curve25519).then(|| Box::new(X25519Key::default()) as _)
    }

    fn resolve_hash(&self, choice: &HashChoice) -> Option<Box<dyn Hash>> {
        matches!(choice, HashChoice::SHA256).then(|| Box::new(Sha256::new()) as _)
    }

    fn resolve_cipher(&self, choice: &CipherChoice) -> Option<Box<dyn Cipher>> {
        matches!(choice, CipherChoice::ChaChaPoly).then(|| Box::new(ChaChaPoly::default()) as _)
    }
}

struct SystemRandom;

impl Random for SystemRandom {
    fn try_fill_bytes(&mut self, dest: &mut [u8]) -> Result<(), snow::Error> {
        aws_lc_rs::rand::fill(dest).map_err(|_| snow::Error::Rng)
    }
}

#[derive(Default)]
struct X25519Key {
    private: [u8; 32],
    public: [u8; 32],
}

impl Dh for X25519Key {
    fn name(&self) -> &'static str {
        "25519"
    }

    fn pub_len(&self) -> usize {
        32
    }

    fn priv_len(&self) -> usize {
        32
    }

    fn set(&mut self, private: &[u8]) {
        self.private.copy_from_slice(&private[..32]);
        let key = agreement::PrivateKey::from_private_key(&X25519, &self.private)
            .expect("any 32 bytes are an X25519 private key");
        let public = key.compute_public_key().expect("an X25519 public key");
        self.public.copy_from_slice(public.as_ref());
    }

    fn generate(&mut self, rng: &mut dyn Random) -> Result<(), snow::Error> {
        let mut private = [0u8; 32];
        rng.try_fill_bytes(&mut private)?;
        self.set(&private);
        Ok(())
    }

    fn pubkey(&self) -> &[u8] {
        &self.public
    }

    fn privkey(&self) -> &[u8] {
        &self.private
    }

    fn dh(&self, public: &[u8], out: &mut [u8]) -> Result<(), snow::Error> {
        let key = agreement::PrivateKey::from_private_key(&X25519, &self.private)
            .map_err(|_| snow::Error::Dh)?;
        agreement::agree(
            &key,
            UnparsedPublicKey::new(&X25519, public.get(..32).ok_or(snow::Error::Dh)?),
            snow::Error::Dh,
            |shared| {
                out[..shared.len()].copy_from_slice(shared);
                Ok(())
            },
        )
    }
}

#[derive(Default)]
struct ChaChaPoly {
    key: Option<LessSafeKey>,
}

impl ChaChaPoly {
    /// Noise's nonce: four zero bytes, then the counter little-endian.
    fn nonce(counter: u64) -> Nonce {
        let mut bytes = [0u8; 12];
        bytes[4..].copy_from_slice(&counter.to_le_bytes());
        Nonce::assume_unique_for_key(bytes)
    }

    fn key(&self) -> &LessSafeKey {
        self.key
            .as_ref()
            .expect("a Noise cipher is keyed before use")
    }
}

impl Cipher for ChaChaPoly {
    fn name(&self) -> &'static str {
        "ChaChaPoly"
    }

    fn set(&mut self, key: &[u8; 32]) {
        let key = UnboundKey::new(&CHACHA20_POLY1305, key).expect("a 32-byte key");
        self.key = Some(LessSafeKey::new(key));
    }

    fn encrypt(&self, nonce: u64, authtext: &[u8], plaintext: &[u8], out: &mut [u8]) -> usize {
        let length = plaintext.len();
        out[..length].copy_from_slice(plaintext);
        let tag = self
            .key()
            .seal_in_place_separate_tag(Self::nonce(nonce), Aad::from(authtext), &mut out[..length])
            .expect("sealing fits");
        out[length..length + 16].copy_from_slice(tag.as_ref());
        length + 16
    }

    fn decrypt(
        &self,
        nonce: u64,
        authtext: &[u8],
        ciphertext: &[u8],
        out: &mut [u8],
    ) -> Result<usize, snow::Error> {
        let mut in_out = ciphertext.to_vec();
        let plaintext = self
            .key()
            .open_in_place(Self::nonce(nonce), Aad::from(authtext), &mut in_out)
            .map_err(|_| snow::Error::Decrypt)?;
        out[..plaintext.len()].copy_from_slice(plaintext);
        Ok(plaintext.len())
    }
}

struct Sha256 {
    context: digest::Context,
}

impl Sha256 {
    fn new() -> Self {
        Self {
            context: digest::Context::new(&digest::SHA256),
        }
    }
}

impl Hash for Sha256 {
    fn name(&self) -> &'static str {
        "SHA256"
    }

    fn block_len(&self) -> usize {
        64
    }

    fn hash_len(&self) -> usize {
        32
    }

    fn reset(&mut self) {
        self.context = digest::Context::new(&digest::SHA256);
    }

    fn input(&mut self, data: &[u8]) {
        self.context.update(data);
    }

    fn result(&mut self, out: &mut [u8]) {
        let context = std::mem::replace(&mut self.context, digest::Context::new(&digest::SHA256));
        out[..32].copy_from_slice(context.finish().as_ref());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn identities() -> (LocalIdentity, LocalIdentity) {
        let host =
            LocalIdentity::host(Arc::new(KeyPair::generate().unwrap()), "Tobi's Mac", "test");
        let device = LocalIdentity::device(Arc::new(KeyPair::generate().unwrap()), "test");
        (host, device)
    }

    #[tokio::test]
    async fn both_ends_learn_each_other_and_agree_on_the_hash() {
        let (host, device) = identities();
        let (mut a, mut b) = Pipe::pair();
        let expect = Expect::Pinned(*host.key.public());
        let (client, server) =
            tokio::join!(initiate(&mut a, &device, expect), respond(&mut b, &host));
        let (client, server) = (client.unwrap(), server.unwrap());
        assert_eq!(client.peer.identity, *host.key.public());
        assert_eq!(client.peer.name.as_deref(), Some("Tobi's Mac"));
        assert_eq!(server.peer.identity, *device.key.public());
        assert_eq!(client.hash, server.hash);
        assert_eq!(client.version, "0.1");
        assert_eq!(client.caps, server.caps);
    }

    #[tokio::test]
    async fn a_client_expecting_another_host_aborts_before_message_3() {
        let (host, device) = identities();
        let other = KeyPair::generate().unwrap();
        let (mut a, mut b) = Pipe::pair();
        let server = tokio::spawn(async move {
            let result = respond(&mut b, &host).await;
            (result.is_ok(), b)
        });
        let refused = initiate(&mut a, &device, Expect::Pinned(*other.public()))
            .await
            .unwrap_err();
        let closed = refused.downcast_ref::<SessionClosed>().unwrap();
        assert_eq!(closed.code, close::HOST_KEY_MISMATCH);
        let (accepted, _) = server.await.unwrap();
        assert!(!accepted, "the host never got message 3");
    }

    #[tokio::test]
    async fn a_rotated_host_key_is_accepted_through_its_chain() {
        let (mut host, device) = identities();
        let old = KeyPair::generate().unwrap();
        host.rotations = vec![Rotation::new(&old, &host.key, 1)];
        let (mut a, mut b) = Pipe::pair();
        let expect = Expect::Pinned(*old.public());
        let (client, server) =
            tokio::join!(initiate(&mut a, &device, expect), respond(&mut b, &host));
        assert_eq!(client.unwrap().peer.identity, *host.key.public());
        server.unwrap();
    }

    #[tokio::test]
    async fn a_replayed_handshake_fails() {
        let (host, device) = identities();
        let (mut a, mut b) = Pipe::pair();
        let (tap_a, mut tap_b) = Pipe::pair();
        // Record what the client sends while a real handshake runs.
        let recorder = tokio::spawn(async move {
            let mut sent = Vec::new();
            for _ in 0..2 {
                let message = b.recv_binary().await.unwrap();
                sent.push(message.clone());
                tap_b.send_binary(message).await.unwrap();
                if sent.len() == 1 {
                    let reply = tap_b.recv_binary().await.unwrap();
                    b.send_binary(reply).await.unwrap();
                }
            }
            sent
        });
        let mut tap_a = tap_a;
        let host_for_real = host.clone();
        let real = tokio::spawn(async move { respond(&mut tap_a, &host_for_real).await.is_ok() });
        initiate(&mut a, &device, Expect::FirstUse).await.unwrap();
        assert!(real.await.unwrap());
        let sent = recorder.await.unwrap();

        // Replay messages 1 and 3 to a fresh host session.
        let (mut attacker, mut victim) = Pipe::pair();
        let host_session = tokio::spawn(async move { respond(&mut victim, &host).await.is_ok() });
        attacker.send_binary(sent[0].clone()).await.unwrap();
        attacker.recv_binary().await.unwrap();
        attacker.send_binary(sent[1].clone()).await.unwrap();
        assert!(!host_session.await.unwrap());
    }

    #[test]
    fn the_cipher_uses_noise_nonces() {
        let mut cipher = ChaChaPoly::default();
        cipher.set(&[7; 32]);
        let mut sealed = [0u8; 21];
        assert_eq!(cipher.encrypt(1, b"ad", b"hello", &mut sealed), 21);
        let mut opened = [0u8; 21];
        assert_eq!(cipher.decrypt(1, b"ad", &sealed, &mut opened).unwrap(), 5);
        assert_eq!(&opened[..5], b"hello");
        assert!(cipher.decrypt(2, b"ad", &sealed, &mut opened).is_err());
        assert!(cipher.decrypt(1, b"da", &sealed, &mut opened).is_err());
    }
}
