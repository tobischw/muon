//! Invites (docs/multiplayer/protocol.md §2.3, §12.2): what one says, its
//! signed link form, its short code form, and parsing both. The host's own
//! record of each invite, and redeeming one against it, are in `members`.

use std::fmt;
use std::time::Duration;

use anyhow::{Context, Result, anyhow, bail};
use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use super::keys::{KeyPair, Purpose, Signature, check_id, random_id};
use super::{InviteId, MemberId, ProjectId, PublicKey, Role};
use crate::protocol::{AdmitMode, Millis};

/// The link's scheme and version: `muon://join#c1.<body>.<sig>.<secret>`.
pub const LINK_PREFIX: &str = "muon://join#c1.";
pub const DEFAULT_EXPIRY: Duration = Duration::from_secs(24 * 3600);
pub const MAX_EXPIRY: Duration = Duration::from_secs(30 * 24 * 3600);
pub const MAX_USES: u32 = 100;
/// The longest label or name, in characters.
pub const MAX_LABEL: usize = 64;

/// What an invite says (§2.3). Signed as the exact bytes it was serialized
/// to, so nobody has to canonicalize JSON.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InviteBody {
    pub v: u32,
    pub id: InviteId,
    pub host: InviteHost,
    /// The project it joins. Absent when it adds a device to an existing
    /// member (`member`), whose roles stay as they are, and for a team
    /// invite, which makes a member of the host itself: they may then list
    /// the projects listed for the team and ask to join them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project: Option<InviteProject>,
    pub role: Role,
    /// What the inviter calls the person; shown first (§2.2).
    pub label: String,
    pub by: InviteAuthor,
    pub expires: Millis,
    /// How many people may redeem it.
    pub uses: u32,
    /// Always `confirm` in 0.1; anything else doesn't parse.
    pub admit: AdmitMode,
    /// Adds a device to this member instead of a person to a project (§2.7).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub member: Option<MemberId>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InviteHost {
    pub key: PublicKey,
    pub name: String,
    /// `wss://…/chamber` addresses to try, in order.
    pub addrs: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InviteProject {
    pub id: ProjectId,
    pub name: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InviteAuthor {
    pub id: MemberId,
    pub name: String,
}

/// An invite's terms as its creator chose them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Terms {
    pub project: Option<InviteProject>,
    pub role: Role,
    pub label: String,
    /// Default 24 hours; at most 30 days.
    pub expires_in: Option<Duration>,
    /// Default 1; at most 100.
    pub uses: Option<u32>,
    pub member: Option<MemberId>,
}

/// An invite in its link form: the body's bytes, the host's signature over
/// them, and the secret that proves someone was given the link.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SignedInvite {
    pub body: InviteBody,
    pub body_bytes: Vec<u8>,
    pub signature: Signature,
    pub secret: [u8; 16],
}

impl SignedInvite {
    /// `muon://join#c1.…`: everything after `#`, so the fragment never
    /// reaches a server if the link is opened as a web page.
    pub fn link(&self) -> String {
        format!(
            "{LINK_PREFIX}{}.{}.{}",
            URL_SAFE_NO_PAD.encode(&self.body_bytes),
            URL_SAFE_NO_PAD.encode(self.signature.0),
            URL_SAFE_NO_PAD.encode(self.secret)
        )
    }
}

/// An invite in its code form, `7KQ4-XM2P-9DRT-Q3VB`: 40 bits that name
/// the invite on its host, then a 40-bit secret.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct InviteCode {
    pub name: [u8; 5],
    pub secret: [u8; 5],
}

impl InviteCode {
    /// The first half, as the host files it.
    pub fn name_text(&self) -> String {
        crockford(&self.name)
    }
}

impl fmt::Display for InviteCode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let (name, secret) = (crockford(&self.name), crockford(&self.secret));
        write!(
            f,
            "{}-{}-{}-{}",
            &name[..4],
            &name[4..],
            &secret[..4],
            &secret[4..]
        )
    }
}

/// Never shows the secret half.
impl fmt::Debug for InviteCode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "InviteCode({}-…)", self.name_text())
    }
}

/// What someone pasted or typed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Presented {
    Link(Box<SignedInvite>),
    Code(InviteCode),
}

/// Make an invite, signed by the host's key. The caller files it (see
/// `Members::create_invite`), which checks who may grant what.
pub fn create(
    host: &KeyPair,
    host_name: &str,
    addrs: Vec<String>,
    by: InviteAuthor,
    terms: Terms,
    now: Millis,
) -> Result<(SignedInvite, InviteCode)> {
    let expires_in = terms.expires_in.unwrap_or(DEFAULT_EXPIRY);
    if expires_in.is_zero() || expires_in > MAX_EXPIRY {
        bail!("An invite expires within 30 days");
    }
    let body = InviteBody {
        v: 1,
        id: random_id('i')?,
        host: InviteHost {
            key: *host.public(),
            name: host_name.to_owned(),
            addrs,
        },
        project: terms.project,
        role: terms.role,
        label: terms.label.trim().to_owned(),
        by,
        expires: now + expires_in.as_millis() as Millis,
        uses: terms.uses.unwrap_or(1),
        admit: AdmitMode::Confirm,
        member: terms.member,
    };
    check_terms(&body)?;
    let body_bytes = serde_json::to_vec(&body)?;
    let signature = host.sign(Purpose::Invite, &body_bytes);
    let mut secret = [0u8; 16];
    let mut code = InviteCode {
        name: [0; 5],
        secret: [0; 5],
    };
    for bytes in [&mut secret[..], &mut code.name[..], &mut code.secret[..]] {
        aws_lc_rs::rand::fill(bytes).map_err(|_| anyhow!("no randomness available"))?;
    }
    let invite = SignedInvite {
        body,
        body_bytes,
        signature,
        secret,
    };
    Ok((invite, code))
}

/// What the terms of any invite must be, on either end.
fn check_terms(body: &InviteBody) -> Result<()> {
    if body.v != 1 {
        bail!("This invite is from a newer version of Muon");
    }
    check_id(&body.id, 'i')?;
    check_id(&body.by.id, 'm')?;
    match (&body.project, &body.member) {
        (Some(project), None) => {
            if !is_muon_id(&project.id) {
                bail!("{:?} isn't a valid project id", project.id);
            }
            if body.role == Role::Owner {
                bail!("Nobody can be invited as an owner");
            }
        }
        (None, Some(member)) => check_id(member, 'm')?,
        (None, None) => {}
        (Some(_), Some(_)) => bail!("An invite names a project or a member, not both"),
    }
    let label = body.label.chars().count();
    if label == 0 || label > MAX_LABEL {
        bail!("An invite's label has 1 to {MAX_LABEL} characters");
    }
    if body.uses == 0 || body.uses > MAX_USES {
        bail!("An invite has 1 to {MAX_USES} uses");
    }
    Ok(())
}

/// Thread, agent, project and request ids keep Muon's shape (§2.1).
pub fn is_muon_id(id: &str) -> bool {
    (1..=64).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
}

/// Parse a link or a code. A link's signature is checked against the key
/// it names, so edited terms are refused before anything is sent; whether
/// that key is the host's is for the caller (the host compares the body
/// with its record, a client pins the key).
pub fn parse(text: &str) -> Result<Presented> {
    let text = text.trim();
    match text.strip_prefix(LINK_PREFIX) {
        Some(rest) => parse_link(rest).map(|invite| Presented::Link(Box::new(invite))),
        None => parse_code(text).map(Presented::Code),
    }
}

/// The longest URL [`join_link`] looks at; a real link is well under 2 KiB.
const MAX_OPENED_URL: usize = 8 * 1024;

/// The invite in a URL the system opened Muon with, as a link the join
/// sheet can show: only `muon://join#c1.…`, with no path, query or port,
/// whose terms check out. Anything else is `None`, to be ignored. Opening
/// a link never joins anything; the person still clicks Join.
pub fn join_link(url: &str) -> Option<String> {
    if url.len() > MAX_OPENED_URL {
        return None;
    }
    let url = reqwest::Url::parse(url).ok()?;
    let plain = url.scheme() == "muon"
        && url.host_str() == Some("join")
        && url.path().is_empty()
        && url.query().is_none()
        && url.port().is_none()
        && url.username().is_empty()
        && url.password().is_none();
    let link = format!("muon://join#{}", url.fragment().filter(|_| plain)?);
    matches!(parse(&link), Ok(Presented::Link(_))).then_some(link)
}

fn parse_link(rest: &str) -> Result<SignedInvite> {
    let parts: Vec<&str> = rest.split('.').collect();
    let [body, signature, secret] = parts[..] else {
        bail!("This invite link is incomplete");
    };
    let decode = |part: &str| {
        URL_SAFE_NO_PAD
            .decode(part)
            .context("This invite link is damaged")
    };
    let body_bytes = decode(body)?;
    let signature = Signature(
        decode(signature)?
            .try_into()
            .map_err(|_| anyhow!("This invite link is damaged"))?,
    );
    let secret = decode(secret)?
        .try_into()
        .map_err(|_| anyhow!("This invite link is damaged"))?;
    let body: InviteBody =
        serde_json::from_slice(&body_bytes).context("This invite link isn't one Muon can read")?;
    check_terms(&body)?;
    body.host
        .key
        .verify(Purpose::Invite, &body_bytes, &signature)
        .context("This invite link was changed after it was made")?;
    Ok(SignedInvite {
        body,
        body_bytes,
        signature,
        secret,
    })
}

fn parse_code(text: &str) -> Result<InviteCode> {
    let digits: Vec<u8> = text
        .chars()
        .filter(|c| !matches!(c, '-' | ' '))
        .map(crockford_value)
        .collect::<Option<_>>()
        .context("An invite code has only letters and digits")?;
    if digits.len() != 16 {
        bail!("An invite code has 16 characters");
    }
    Ok(InviteCode {
        name: from_crockford(&digits[..8]),
        secret: from_crockford(&digits[8..]),
    })
}

/// SHA-256, hex: what the host keeps of a secret.
pub fn secret_hash(secret: &[u8]) -> String {
    Sha256::digest(secret)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

const CROCKFORD: &[u8; 32] = b"0123456789ABCDEFGHJKMNPQRSTVWXYZ";

/// Five bytes as eight Crockford base32 characters.
fn crockford(bytes: &[u8; 5]) -> String {
    let mut value = bytes.iter().fold(0u64, |v, b| (v << 8) | u64::from(*b));
    let mut out = [0u8; 8];
    for slot in out.iter_mut().rev() {
        *slot = CROCKFORD[(value & 31) as usize];
        value >>= 5;
    }
    String::from_utf8(out.to_vec()).expect("ASCII")
}

fn from_crockford(digits: &[u8]) -> [u8; 5] {
    let value = digits.iter().fold(0u64, |v, d| (v << 5) | u64::from(*d));
    let bytes = value.to_be_bytes();
    bytes[3..].try_into().expect("five bytes")
}

/// Case-insensitive, with `I`, `L` and `O` read as `1`, `1` and `0`.
fn crockford_value(c: char) -> Option<u8> {
    let c = match c.to_ascii_uppercase() {
        'I' | 'L' => '1',
        'O' => '0',
        c => c,
    };
    CROCKFORD
        .iter()
        .position(|d| *d as char == c)
        .map(|i| i as u8)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::now_ms;

    fn terms() -> Terms {
        Terms {
            project: Some(InviteProject {
                id: "p_shop".into(),
                name: "shop-app".into(),
            }),
            role: Role::Collaborator,
            label: "Mom".into(),
            expires_in: None,
            uses: None,
            member: None,
        }
    }

    fn author() -> InviteAuthor {
        InviteAuthor {
            id: "m_tobixq2w7hpe4nva".into(),
            name: "Tobi".into(),
        }
    }

    fn make() -> (SignedInvite, InviteCode, KeyPair) {
        let host = KeyPair::generate().unwrap();
        let addrs = vec!["ws://127.0.0.1:7390/chamber".into()];
        let (invite, code) =
            create(&host, "Tobi's Mac", addrs, author(), terms(), now_ms()).unwrap();
        (invite, code, host)
    }

    #[test]
    fn a_link_parses_back_to_what_was_signed() {
        let (invite, _, host) = make();
        let Presented::Link(parsed) = parse(&invite.link()).unwrap() else {
            panic!("not a link");
        };
        assert_eq!(*parsed, invite);
        assert_eq!(parsed.body.host.key, *host.public());
        assert_eq!(parsed.body.uses, 1);
        assert_eq!(parsed.body.role, Role::Collaborator);
    }

    #[test]
    fn edited_terms_fail() {
        let (invite, _, _) = make();
        for (from, to) in [
            ("\"collaborator\"", "\"admin\""),
            ("\"p_shop\"", "\"p_shoq\""),
            ("\"expires\":1", "\"expires\":2"),
        ] {
            let mut edited = invite.clone();
            let text = String::from_utf8(edited.body_bytes.clone()).unwrap();
            assert!(text.contains(from), "{text}");
            edited.body_bytes = text.replacen(from, to, 1).into_bytes();
            let refused = parse(&edited.link()).unwrap_err().to_string();
            assert!(refused.contains("changed"), "{from}: {refused}");
        }
    }

    #[test]
    fn a_link_signed_by_another_key_fails() {
        let (invite, _, _) = make();
        let impostor = KeyPair::generate().unwrap();
        let mut forged = invite.clone();
        forged.signature = impostor.sign(Purpose::Invite, &invite.body_bytes);
        assert!(parse(&forged.link()).is_err());
        // Signed for another purpose.
        let (_, _, host) = make();
        let mut body = invite.body.clone();
        body.host.key = *host.public();
        forged.body_bytes = serde_json::to_vec(&body).unwrap();
        forged.signature = host.sign(Purpose::NoiseStatic, &forged.body_bytes);
        assert!(parse(&forged.link()).is_err());
    }

    #[test]
    fn an_admit_other_than_confirm_is_refused() {
        let (invite, _, host) = make();
        let text = String::from_utf8(invite.body_bytes.clone()).unwrap();
        let body = text.replace("\"confirm\"", "\"auto\"").into_bytes();
        let forged = SignedInvite {
            signature: host.sign(Purpose::Invite, &body),
            body_bytes: body,
            ..invite.clone()
        };
        assert!(parse(&forged.link()).is_err());
    }

    #[test]
    fn terms_have_limits() {
        let host = KeyPair::generate().unwrap();
        let make = |terms: Terms| create(&host, "Mac", vec![], author(), terms, now_ms());
        assert!(
            make(Terms {
                role: Role::Owner,
                ..terms()
            })
            .is_err()
        );
        assert!(
            make(Terms {
                uses: Some(101),
                ..terms()
            })
            .is_err()
        );
        assert!(
            make(Terms {
                expires_in: Some(MAX_EXPIRY + Duration::from_secs(1)),
                ..terms()
            })
            .is_err()
        );
        assert!(
            make(Terms {
                label: " ".into(),
                ..terms()
            })
            .is_err()
        );
        let device = Terms {
            project: None,
            member: Some("m_tobixq2w7hpe4nva".into()),
            role: Role::Owner,
            ..terms()
        };
        make(device).unwrap();
        let team = Terms {
            project: None,
            role: Role::Viewer,
            ..terms()
        };
        make(team).unwrap();
        let both = Terms {
            member: Some("m_tobixq2w7hpe4nva".into()),
            ..terms()
        };
        assert!(make(both).is_err());
    }

    #[test]
    fn only_muon_join_links_are_taken_from_opened_urls() {
        let (invite, code, _) = make();
        let link = invite.link();
        assert_eq!(join_link(&link), Some(link.clone()));
        let fragment = link.trim_start_matches("muon://join#");
        for refused in [
            format!("muon://join/#{fragment}"),
            format!("muon://join/x#{fragment}"),
            format!("muon://join?x=1#{fragment}"),
            format!("muon://join:80#{fragment}"),
            format!("muon://evil@join#{fragment}"),
            format!("muon://settings#{fragment}"),
            format!("https://join#{fragment}"),
            format!("muon://join#{}", &fragment[..fragment.len() - 4]),
            format!("muon://join#{code}"),
            "muon://join".to_owned(),
            "muon://join#".to_owned(),
            "not a url".to_owned(),
            format!("muon://join#c1.{}", "a".repeat(MAX_OPENED_URL)),
        ] {
            assert_eq!(join_link(&refused), None, "{refused}");
        }
    }

    #[test]
    fn codes_round_trip_and_forgive_lookalikes() {
        let (_, code, _) = make();
        let text = code.to_string();
        assert_eq!(text.len(), 19);
        assert_eq!(parse(&text).unwrap(), Presented::Code(code));
        let sloppy = text.to_lowercase().replace('-', " ");
        assert_eq!(parse(&sloppy).unwrap(), Presented::Code(code));
        let known = InviteCode {
            name: [0xff; 5],
            secret: [0; 5],
        };
        assert_eq!(known.to_string(), "ZZZZ-ZZZZ-0000-0000");
        assert_eq!(
            parse("ZZZZ-ZZZZ-OOOO-oooo").unwrap(),
            Presented::Code(known)
        );
        assert!(parse("ZZZZ-ZZZZ-0000").is_err());
        assert!(parse("ZZZZ-ZZZZ-0000-000U").is_err());
        assert!(!format!("{code:?}").contains(&text[10..]));
    }
}
