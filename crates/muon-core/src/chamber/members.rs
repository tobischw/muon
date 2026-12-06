//! Who is on a host (docs/multiplayer/protocol.md §2): members, their
//! devices and roles per project, the invites the host made, and the
//! waiting room. Kept in `<data>/members.json`, owner-only and written
//! atomically. `muon-runner invite` and friends change the file while the
//! host serves, so it's read again whenever it changed, like `clients.json`.
//! It holds nothing secret: public keys, and hashes of invite secrets.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, SystemTime};

use anyhow::{Context, Result, anyhow};
use aws_lc_rs::constant_time::verify_slices_are_equal;
use aws_lc_rs::hkdf;
use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use unicode_normalization::UnicodeNormalization;
use unicode_normalization::char::is_combining_mark;

use super::invites::{self, InviteAuthor, InviteBody, Presented, Terms};
use super::keys::{KeyPair, Purpose, Signature, random_id};
use super::sso::rules::Person;
use super::{
    ChamberError, DeviceId, Directory, ErrorCode, InviteId, Member, MemberId, MemberInfo,
    ProjectId, PublicKey, Role,
};
use crate::protocol::{AdmitMode, InviteSummary, Millis, now_ms};
use crate::store::{OWNER_ONLY, write_atomic};

/// How long someone waits to be admitted before the entry lapses (§2.5).
pub const WAITING_LIFETIME: Duration = Duration::from_secs(15 * 60);
/// Waiting entries per project at once (§10.5).
pub const MAX_WAITING: usize = 10;
/// Failed redemptions of one invite before it's revoked (§10.5).
pub const MAX_FAILURES: u32 = 10;
/// Colors in the UI's person palette; a member's is derived from their id.
const PALETTE: u8 = 8;

/// The six-digit code both ends of a session see (§2.5), as `482 913`:
/// HKDF-SHA256 of the Noise handshake hash, info `chamber-code`, four
/// bytes as a big-endian u32, mod 1 000 000.
pub fn verification_code(handshake_hash: &[u8; 32]) -> String {
    struct Four;
    impl hkdf::KeyType for Four {
        fn len(&self) -> usize {
            4
        }
    }
    let mut out = [0u8; 4];
    hkdf::Salt::new(hkdf::HKDF_SHA256, &[])
        .extract(handshake_hash)
        .expand(&[b"chamber-code"], Four)
        .and_then(|okm| okm.fill(&mut out))
        .expect("four bytes of HKDF-SHA256 always fit");
    let code = u32::from_be_bytes(out) % 1_000_000;
    format!("{:03} {:03}", code / 1000, code % 1000)
}

/// A person on the host, as `members.json` keeps them.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MemberRecord {
    pub id: MemberId,
    pub label: String,
    pub name: String,
    pub color: u8,
    pub devices: Vec<DeviceRecord>,
    /// Their role in each project they're in. The owner's is `Owner`
    /// everywhere and isn't listed.
    #[serde(default)]
    pub projects: BTreeMap<ProjectId, Role>,
    pub joined: Millis,
    /// Let in to the host itself, by a team invite or by asking: they stay
    /// a member without any project, and may list the projects listed for
    /// the team and ask to join them.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub team: bool,
    /// Removed from the host: kept so their past work stays attributed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub removed: Option<Millis>,
    /// Signed in with the company's provider (docs/multiplayer/sso.md).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sso: Option<SsoLink>,
    /// Their picture's hash; the picture is in the host's `avatars/`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub avatar: Option<String>,
}

/// Who a member is at the company's provider, and what the host last heard.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SsoLink {
    pub issuer: String,
    /// The provider's id for them: who they are, unlike their email.
    pub subject: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub email: Option<String>,
    /// What the rules read, as the provider last said.
    #[serde(default)]
    pub person: Person,
    /// When the provider last vouched for them.
    pub checked: Millis,
    /// Projects they joined because a rule let them, with the role it gave
    /// (sso.md §5).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub joined: BTreeMap<ProjectId, Role>,
    /// The host fetched their account's picture once, kept or not.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub picture_tried: bool,
}

/// A device signed in with the company's provider.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Enrolled {
    pub member: Member,
    /// Whether the person is new to the host.
    pub new_member: bool,
}

impl MemberRecord {
    fn member(&self) -> Member {
        Member {
            id: self.id.clone(),
            label: self.label.clone(),
            name: self.name.clone(),
            color: self.color,
            avatar: self.avatar.clone(),
        }
    }

    fn info(&self, role: Role) -> MemberInfo {
        MemberInfo {
            id: self.id.clone(),
            label: self.label.clone(),
            name: self.name.clone(),
            color: self.color,
            role,
            avatar: self.avatar.clone(),
        }
    }

    fn live_devices(&self) -> impl Iterator<Item = &DeviceRecord> {
        self.devices.iter().filter(|d| d.revoked.is_none())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DeviceRecord {
    pub id: DeviceId,
    pub key: PublicKey,
    pub added: Millis,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub revoked: Option<Millis>,
    /// When it last signed in with the company's provider; its sign-in
    /// lasts the host's `sessionHours` from then.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub signed_in: Option<Millis>,
}

/// An invite as the host files it: the exact body it signed, hashes of
/// both secrets, and what has happened to it since.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InviteRecord {
    pub id: InviteId,
    /// The signed body's bytes, base64url, compared byte for byte.
    body: String,
    secret_hash: String,
    /// The code's first half, which names it.
    code_name: String,
    code_hash: String,
    pub created_by: MemberId,
    pub created: Millis,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project: Option<ProjectId>,
    pub role: Role,
    pub label: String,
    pub expires: Millis,
    pub uses: u32,
    /// Redemptions that reached the waiting room; a denied one still counts.
    #[serde(default)]
    pub used: u32,
    #[serde(default)]
    pub redeemed_by: Vec<DeviceId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub member: Option<MemberId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub revoked: Option<Millis>,
    #[serde(default)]
    failures: u32,
}

impl InviteRecord {
    pub fn summary(&self) -> InviteSummary {
        InviteSummary {
            id: self.id.clone(),
            role: self.role,
            label: self.label.clone(),
            expires: self.expires,
            uses: self.uses,
            admit: AdmitMode::Confirm,
            member: self.member.clone(),
        }
    }
}

/// Someone who redeemed an invite, or asked to join, and waits for an
/// admin (§2.5).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WaitingEntry {
    pub device: DeviceId,
    pub key: PublicKey,
    /// The invite they redeemed; `None` when they asked (`requestJoin`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub invite: Option<InviteId>,
    /// The project they'd join; `None` with no `member` for the host itself.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project: Option<ProjectId>,
    /// For a new device of an existing member.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub member: Option<MemberId>,
    /// The invite's label for them.
    pub label: String,
    /// The name they gave.
    pub name: String,
    pub role: Role,
    /// The verification code, as `482 913`.
    pub code: String,
    pub expires: Millis,
    /// Denied: kept until it lapses, so the device hears why (close 4004).
    #[serde(default)]
    pub denied: bool,
}

/// Where a device stands with the host.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DeviceStatus {
    Member(Member),
    Waiting(WaitingEntry),
    Denied,
    /// Unknown, revoked or lapsed: it may only redeem an invite.
    Stranger,
}

/// A new invite: its forms to hand out, and what admins see of it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CreatedInvite {
    pub link: String,
    pub code: String,
    pub invite: InviteSummary,
}

/// Someone admitted from the waiting room.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Admitted {
    /// With their role in `project`, or their highest role for a new device.
    pub member: MemberInfo,
    pub device: DeviceId,
    pub project: Option<ProjectId>,
    /// `None` for someone who asked to join.
    pub invite: Option<InviteId>,
    /// Whether the person is new to the host.
    pub new_member: bool,
}

/// A member of a project as `listMembers` shows them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Listed {
    pub info: MemberInfo,
    pub devices: Vec<DeviceRecord>,
}

/// The file's contents.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Book {
    #[serde(default)]
    owner: Option<MemberId>,
    #[serde(default)]
    members: Vec<MemberRecord>,
    #[serde(default)]
    invites: Vec<InviteRecord>,
    #[serde(default)]
    waiting: Vec<WaitingEntry>,
}

struct Loaded {
    book: Book,
    stamp: Option<(SystemTime, u64)>,
}

type Clock = Arc<dyn Fn() -> Millis + Send + Sync>;

pub struct Members {
    path: PathBuf,
    loaded: Mutex<Loaded>,
    clock: Clock,
}

fn coded(code: ErrorCode, message: impl Into<String>) -> anyhow::Error {
    ChamberError::new(code, message).into()
}

impl Members {
    pub fn open(path: PathBuf) -> Result<Self> {
        let loaded = load(&path)?;
        Ok(Self {
            path,
            loaded: Mutex::new(loaded),
            clock: Arc::new(now_ms),
        })
    }

    /// Tell time with `clock` instead of the system's (tests).
    pub fn with_clock(mut self, clock: Clock) -> Self {
        self.clock = clock;
        self
    }

    fn now(&self) -> Millis {
        (self.clock)()
    }

    /// The book, read again first if the file changed.
    fn current(&self) -> MutexGuard<'_, Loaded> {
        let mut loaded = self.loaded.lock().expect("members lock");
        if stamp(&self.path) != loaded.stamp {
            match load(&self.path) {
                Ok(fresh) => *loaded = fresh,
                Err(e) => tracing::error!("{e:#}"),
            }
        }
        let now = self.now();
        loaded.book.waiting.retain(|w| w.expires > now);
        loaded
    }

    fn save(&self, loaded: &mut Loaded) -> Result<()> {
        write_atomic(
            &self.path,
            &serde_json::to_vec_pretty(&loaded.book)?,
            OWNER_ONLY,
        )?;
        loaded.stamp = stamp(&self.path);
        Ok(())
    }

    /// The host's operator, made on first use with `name`.
    pub fn ensure_owner(&self, name: &str) -> Result<Member> {
        let mut loaded = self.current();
        if let Some(owner) = owner_record(&loaded.book) {
            return Ok(owner.member());
        }
        let id = random_id('m')?;
        let record = MemberRecord {
            color: color_of(&id),
            id: id.clone(),
            label: name.trim().to_owned(),
            name: name.trim().to_owned(),
            devices: Vec::new(),
            projects: BTreeMap::new(),
            joined: self.now(),
            team: false,
            removed: None,
            sso: None,
            avatar: None,
        };
        let member = record.member();
        loaded.book.members.push(record);
        loaded.book.owner = Some(id);
        self.save(&mut loaded)?;
        Ok(member)
    }

    pub fn owner(&self) -> Option<Member> {
        owner_record(&self.current().book).map(MemberRecord::member)
    }

    /// Make an invite from `by`, who must be able to grant its terms, and
    /// file it. `host_key` signs it.
    pub fn create_invite(
        &self,
        host_key: &KeyPair,
        host_name: &str,
        addrs: Vec<String>,
        by: &MemberId,
        terms: Terms,
    ) -> Result<CreatedInvite> {
        let mut loaded = self.current();
        let book = &loaded.book;
        let creator =
            live_record(book, by).ok_or_else(|| coded(ErrorCode::NotFound, "No such member"))?;
        if !may_grant(
            book,
            by,
            terms.project.as_ref().map(|p| &p.id),
            terms.role,
            terms.member.as_ref(),
        ) {
            return Err(coded(
                ErrorCode::Forbidden,
                "Your role can't invite someone with this role.",
            ));
        }
        if terms.member.is_none() {
            check_label_free(book, &terms.label, None)?;
        }
        let author = InviteAuthor {
            id: creator.id.clone(),
            name: creator.label.clone(),
        };
        let (invite, code) =
            invites::create(host_key, host_name, addrs, author, terms, self.now())?;
        let body = &invite.body;
        let record = InviteRecord {
            id: body.id.clone(),
            body: URL_SAFE_NO_PAD.encode(&invite.body_bytes),
            secret_hash: invites::secret_hash(&invite.secret),
            code_name: code.name_text(),
            code_hash: invites::secret_hash(&code.secret),
            created_by: by.clone(),
            created: self.now(),
            project: body.project.as_ref().map(|p| p.id.clone()),
            role: body.role,
            label: body.label.clone(),
            expires: body.expires,
            uses: body.uses,
            used: 0,
            redeemed_by: Vec::new(),
            member: body.member.clone(),
            revoked: None,
            failures: 0,
        };
        let created = CreatedInvite {
            link: invite.link(),
            code: code.to_string(),
            invite: record.summary(),
        };
        loaded.book.invites.push(record);
        self.save(&mut loaded)?;
        Ok(created)
    }

    /// Invites for `project` (for a device invite, `None`), newest first.
    pub fn invites(&self, project: Option<&str>) -> Vec<InviteRecord> {
        let loaded = self.current();
        let mut invites: Vec<InviteRecord> = loaded
            .book
            .invites
            .iter()
            .filter(|i| i.project.as_deref() == project)
            .cloned()
            .collect();
        invites.reverse();
        invites
    }

    pub fn invite(&self, id: &str) -> Option<InviteRecord> {
        self.current()
            .book
            .invites
            .iter()
            .find(|i| i.id == id)
            .cloned()
    }

    /// Revoke an invite; waiting entries from it are dropped (§2.7).
    pub fn revoke_invite(&self, id: &str) -> Result<InviteRecord> {
        let mut loaded = self.current();
        let now = self.now();
        let invite = loaded
            .book
            .invites
            .iter_mut()
            .find(|i| i.id == id)
            .ok_or_else(|| coded(ErrorCode::NotFound, "No such invite"))?;
        invite.revoked.get_or_insert(now);
        let invite = invite.clone();
        loaded
            .book
            .waiting
            .retain(|w| w.invite.as_deref() != Some(id));
        self.save(&mut loaded)?;
        Ok(invite)
    }

    /// Redeem an invite (§2.4) for the device that proved `key` in the
    /// session with `handshake_hash`. On success the device waits for an
    /// admin; the answer carries its verification code. Errors are
    /// [`ChamberError`]s with the codes of §2.4, checked in its order.
    pub fn redeem(
        &self,
        key: &PublicKey,
        presented: &str,
        name: &str,
        handshake_hash: &[u8; 32],
    ) -> Result<WaitingEntry> {
        let invalid = || coded(ErrorCode::InviteInvalid, "This invite isn't valid.");
        let name = name.trim();
        let count = name.chars().count();
        if count == 0 || count > invites::MAX_LABEL {
            return Err(coded(ErrorCode::Invalid, "A name has 1 to 64 characters."));
        }
        let mut loaded = self.current();
        let now = self.now();
        let Some(index) = find_presented(&mut loaded.book, presented) else {
            // A record was found but the secret didn't match: count it.
            self.save(&mut loaded)?;
            return Err(invalid());
        };
        let book = &loaded.book;
        let invite = &book.invites[index];
        let device = key.device_id();
        let already = member_of_device(book, &device).is_some_and(|member| match &invite.project {
            Some(project) => role_in(book, member, project).is_some(),
            None => true,
        });
        if already {
            return Err(coded(
                ErrorCode::AlreadyMember,
                "This device is already a member.",
            ));
        }
        if invite.expires <= now {
            return Err(coded(ErrorCode::InviteExpired, "This invite has expired."));
        }
        if invite.revoked.is_some() {
            return Err(coded(ErrorCode::InviteRevoked, "This invite was revoked."));
        }
        let again = book
            .waiting
            .iter()
            .position(|w| w.device == device && w.invite.as_ref() == Some(&invite.id) && !w.denied);
        if again.is_none() && invite.used >= invite.uses {
            return Err(coded(
                ErrorCode::InviteUsedUp,
                "This invite was already used.",
            ));
        }
        if !may_grant(
            book,
            &invite.created_by,
            invite.project.as_ref(),
            invite.role,
            invite.member.as_ref(),
        ) {
            return Err(coded(
                ErrorCode::InviteRevoked,
                "The person who made this invite can't grant it any more.",
            ));
        }
        // A label names one person. An invite for several names the group,
        // so each of them goes by their own name, with the label beside it.
        let label = match invite.uses {
            1 => invite.label.clone(),
            _ => format!("{name} ({})", invite.label),
        };
        let member = member_of_device(book, &device);
        if member.is_none() && invite.member.is_none() {
            check_label_free(book, name, None)
                .and_then(|()| check_label_free(book, &label, None))?;
        }
        if again.is_none() {
            let waiting = book
                .waiting
                .iter()
                .filter(|w| w.project == invite.project && !w.denied)
                .count();
            if waiting >= MAX_WAITING {
                let mut refused = ChamberError::new(
                    ErrorCode::RateLimited,
                    "Too many people are waiting to join. Try again in a few minutes.",
                );
                refused.details.insert(
                    "retryAfterMs".into(),
                    (WAITING_LIFETIME.as_millis() as u64).into(),
                );
                return Err(refused.into());
            }
        }

        let entry = WaitingEntry {
            device: device.clone(),
            key: *key,
            invite: Some(invite.id.clone()),
            project: invite.project.clone(),
            member: invite.member.clone(),
            label,
            name: name.to_owned(),
            role: invite.role,
            code: verification_code(handshake_hash),
            expires: now + WAITING_LIFETIME.as_millis() as Millis,
            denied: false,
        };
        let book = &mut loaded.book;
        match again {
            // The same device again (a new session): a new code, no new use.
            Some(at) => book.waiting[at] = entry.clone(),
            None => {
                let invite = &mut book.invites[index];
                invite.used += 1;
                invite.redeemed_by.push(device);
                book.waiting.push(entry.clone());
            }
        }
        self.save(&mut loaded)?;
        Ok(entry)
    }

    /// Ask to join (`requestJoin`, protocol §12.6) for the device that
    /// proved `key`: a member of the host asks for `project`, a stranger
    /// for the host itself (`None`). Whether the project is listed for the
    /// team is the host's to check first. Like a redemption, the device
    /// then waits for an admin, with its verification code; a request
    /// again from the same device replaces its entry with a new code.
    pub fn request(
        &self,
        key: &PublicKey,
        project: Option<&str>,
        name: &str,
        handshake_hash: &[u8; 32],
    ) -> Result<WaitingEntry> {
        let name = name.trim();
        let count = name.chars().count();
        if count == 0 || count > invites::MAX_LABEL {
            return Err(coded(ErrorCode::Invalid, "A name has 1 to 64 characters."));
        }
        let mut loaded = self.current();
        let now = self.now();
        let book = &loaded.book;
        let device = key.device_id();
        let member = member_of_device(book, &device);
        let label = match (project, member) {
            (Some(project), Some(member)) if role_in(book, member, project).is_some() => {
                return Err(coded(
                    ErrorCode::AlreadyMember,
                    "This device is already a member.",
                ));
            }
            (Some(_), Some(member)) => member.label.clone(),
            (None, Some(_)) => {
                return Err(coded(
                    ErrorCode::AlreadyMember,
                    "This device is already a member.",
                ));
            }
            // Only members of the host see projects to ask for (§4.2).
            (Some(_), None) => return Err(coded(ErrorCode::NotFound, "No such project.")),
            (None, None) => {
                check_label_free(book, name, None)?;
                name.to_owned()
            }
        };
        let project = project.map(str::to_owned);
        let again = book
            .waiting
            .iter()
            .position(|w| w.device == device && w.invite.is_none() && w.project == project);
        let waiting = book
            .waiting
            .iter()
            .filter(|w| w.project == project && !w.denied)
            .count();
        if again.is_none() && waiting >= MAX_WAITING {
            let mut refused = ChamberError::new(
                ErrorCode::RateLimited,
                "Too many people are waiting to join. Try again in a few minutes.",
            );
            refused.details.insert(
                "retryAfterMs".into(),
                (WAITING_LIFETIME.as_millis() as u64).into(),
            );
            return Err(refused.into());
        }
        let entry = WaitingEntry {
            device,
            key: *key,
            invite: None,
            project,
            member: None,
            label,
            name: name.to_owned(),
            // The least role (§4.1); an admin raises it once they're in.
            role: Role::Viewer,
            code: verification_code(handshake_hash),
            expires: now + WAITING_LIFETIME.as_millis() as Millis,
            denied: false,
        };
        match again {
            Some(at) => loaded.book.waiting[at] = entry.clone(),
            None => loaded.book.waiting.push(entry.clone()),
        }
        self.save(&mut loaded)?;
        Ok(entry)
    }

    /// Whether `member` was let in to the host itself (see [`MemberRecord::team`]).
    pub fn on_team(&self, member: &MemberId) -> bool {
        live_record(&self.current().book, member).is_some_and(|m| m.team)
    }

    /// Who waits to join `project`; with `None`, everyone.
    pub fn waiting(&self, project: Option<&str>) -> Vec<WaitingEntry> {
        self.current()
            .book
            .waiting
            .iter()
            .filter(|w| !w.denied && project.is_none_or(|p| w.project.as_deref() == Some(p)))
            .cloned()
            .collect()
    }

    /// Where `device` stands, for its session (§2.5). A member who
    /// redeemed an invite to another project is still a member; that
    /// entry is in [`Self::waiting`].
    pub fn status(&self, device: &DeviceId) -> DeviceStatus {
        let loaded = self.current();
        if let Some(member) = member_of_device(&loaded.book, device) {
            return DeviceStatus::Member(member.member());
        }
        match loaded.book.waiting.iter().find(|w| &w.device == device) {
            Some(w) if w.denied => DeviceStatus::Denied,
            Some(w) => DeviceStatus::Waiting(w.clone()),
            None => DeviceStatus::Stranger,
        }
    }

    /// Let a waiting device in (§2.5). The invite's creator must still be
    /// able to grant it.
    pub fn admit(&self, device: &DeviceId) -> Result<Admitted> {
        let mut loaded = self.current();
        let now = self.now();
        let at = loaded
            .book
            .waiting
            .iter()
            .position(|w| &w.device == device && !w.denied)
            .ok_or_else(|| coded(ErrorCode::NotFound, "Nobody with that device is waiting."))?;
        let entry = loaded.book.waiting[at].clone();
        let book = &loaded.book;
        // Someone who asked has no invite; who may admit them is the host's to check.
        if let Some(id) = &entry.invite {
            let invite = book
                .invites
                .iter()
                .find(|i| &i.id == id)
                .ok_or_else(|| coded(ErrorCode::NotFound, "The invite is gone."))?;
            if invite.revoked.is_some()
                || !may_grant(
                    book,
                    &invite.created_by,
                    invite.project.as_ref(),
                    invite.role,
                    invite.member.as_ref(),
                )
            {
                return Err(coded(ErrorCode::InviteRevoked, "This invite was revoked."));
            }
        }
        let existing = member_of_device(book, device).map(|m| m.id.clone());
        let target = entry.member.clone().or(existing);
        let new_member = target.is_none();
        let to_host = entry.project.is_none() && entry.member.is_none();
        let member_id = match target {
            Some(id) => id,
            None => {
                check_label_free(book, &entry.label, None)?;
                let id = random_id('m')?;
                loaded.book.members.push(MemberRecord {
                    color: color_of(&id),
                    id: id.clone(),
                    label: entry.label.clone(),
                    name: entry.name.clone(),
                    devices: Vec::new(),
                    projects: BTreeMap::new(),
                    joined: now,
                    team: to_host,
                    removed: None,
                    sso: None,
                    avatar: None,
                });
                id
            }
        };
        let book = &mut loaded.book;
        let is_owner = book.owner.as_ref() == Some(&member_id);
        let record = book
            .members
            .iter_mut()
            .find(|m| m.id == member_id && m.removed.is_none())
            .ok_or_else(|| coded(ErrorCode::NotFound, "That member was removed."))?;
        if !record.devices.iter().any(|d| &d.id == device) {
            record.devices.push(DeviceRecord {
                id: device.clone(),
                key: entry.key,
                added: now,
                revoked: None,
                signed_in: None,
            });
        }
        if let Some(project) = &entry.project {
            record.projects.insert(project.clone(), entry.role);
        }
        record.team |= to_host;
        let role = match &entry.project {
            _ if is_owner => Role::Owner,
            Some(project) => record.projects[project],
            None => record
                .projects
                .values()
                .max()
                .copied()
                .unwrap_or(Role::Viewer),
        };
        let admitted = Admitted {
            member: record.info(role),
            device: device.clone(),
            project: entry.project.clone(),
            invite: entry.invite.clone(),
            new_member,
        };
        book.waiting.remove(at);
        self.save(&mut loaded)?;
        Ok(admitted)
    }

    /// Turn a waiting device away. Its use of the invite isn't returned.
    pub fn deny(&self, device: &DeviceId) -> Result<WaitingEntry> {
        let mut loaded = self.current();
        let entry = loaded
            .book
            .waiting
            .iter_mut()
            .find(|w| &w.device == device && !w.denied)
            .ok_or_else(|| coded(ErrorCode::NotFound, "Nobody with that device is waiting."))?;
        entry.denied = true;
        let entry = entry.clone();
        self.save(&mut loaded)?;
        Ok(entry)
    }

    /// Change someone's role in a project. Nobody becomes or changes the owner.
    pub fn set_role(&self, project: &str, member: &MemberId, role: Role) -> Result<()> {
        if role == Role::Owner {
            return Err(coded(ErrorCode::Forbidden, "Nobody can be made an owner."));
        }
        let mut loaded = self.current();
        if loaded.book.owner.as_ref() == Some(member) {
            return Err(coded(
                ErrorCode::Forbidden,
                "The owner's role can't change.",
            ));
        }
        let record = live_record_mut(&mut loaded.book, member)?;
        let slot = record
            .projects
            .get_mut(project)
            .ok_or_else(|| coded(ErrorCode::NotFound, "They aren't in this project."))?;
        *slot = role;
        self.save(&mut loaded)
    }

    /// Take someone out of a project: removed by an admin, or leaving.
    pub fn remove_from_project(&self, project: &str, member: &MemberId) -> Result<()> {
        let mut loaded = self.current();
        if loaded.book.owner.as_ref() == Some(member) {
            return Err(coded(ErrorCode::Forbidden, "The owner can't be removed."));
        }
        let record = live_record_mut(&mut loaded.book, member)?;
        if record.projects.remove(project).is_none() {
            return Err(coded(ErrorCode::NotFound, "They aren't in this project."));
        }
        self.save(&mut loaded)
    }

    /// Take someone off the host: every project, every device. Their record
    /// stays so their past work stays attributed.
    pub fn remove_from_host(&self, member: &MemberId) -> Result<MemberRecord> {
        let mut loaded = self.current();
        if loaded.book.owner.as_ref() == Some(member) {
            return Err(coded(ErrorCode::Forbidden, "The owner can't be removed."));
        }
        let now = self.now();
        let record = live_record_mut(&mut loaded.book, member)?;
        record.removed = Some(now);
        record.projects.clear();
        record.team = false;
        for device in record.devices.iter_mut() {
            device.revoked.get_or_insert(now);
        }
        let record = record.clone();
        self.save(&mut loaded)?;
        Ok(record)
    }

    /// Revoke one device; it's refused from now on (§2.7). Answers whose it was.
    pub fn revoke_device(&self, device: &DeviceId) -> Result<MemberId> {
        let mut loaded = self.current();
        let now = self.now();
        for record in loaded.book.members.iter_mut() {
            if let Some(found) = record
                .devices
                .iter_mut()
                .find(|d| &d.id == device && d.revoked.is_none())
            {
                found.revoked = Some(now);
                let member = record.id.clone();
                self.save(&mut loaded)?;
                return Ok(member);
            }
        }
        Err(coded(ErrorCode::NotFound, "No such device."))
    }

    /// Replace a device's key with `new_key`, which signed the old key's
    /// bytes (purpose `device-rotation`, §2.7). Answers the new device id.
    pub fn rotate_device_key(
        &self,
        device: &DeviceId,
        new_key: &PublicKey,
        signature: &Signature,
    ) -> Result<DeviceId> {
        let mut loaded = self.current();
        let found = loaded
            .book
            .members
            .iter_mut()
            .filter(|m| m.removed.is_none())
            .flat_map(|m| m.devices.iter_mut())
            .find(|d| &d.id == device && d.revoked.is_none())
            .ok_or_else(|| coded(ErrorCode::NotFound, "No such device."))?;
        new_key
            .verify(Purpose::DeviceRotation, &found.key.0, signature)
            .map_err(|_| coded(ErrorCode::Invalid, "The new key didn't sign the old one."))?;
        found.key = *new_key;
        found.id = new_key.device_id();
        let id = found.id.clone();
        self.save(&mut loaded)?;
        Ok(id)
    }

    /// Everyone in `project`, the owner first.
    pub fn list(&self, project: &str) -> Vec<Listed> {
        let loaded = self.current();
        let book = &loaded.book;
        book.members
            .iter()
            .filter(|m| m.removed.is_none())
            .filter_map(|m| {
                let role = role_in(book, m, project)?;
                Some(Listed {
                    info: m.info(role),
                    devices: m.devices.clone(),
                })
            })
            .collect()
    }

    /// A member's record, removed or not, for names in old transcripts.
    pub fn record(&self, member: &MemberId) -> Option<MemberRecord> {
        self.current()
            .book
            .members
            .iter()
            .find(|m| &m.id == member)
            .cloned()
    }

    /// The live keys of a member's devices.
    pub fn devices_of(&self, member: &MemberId) -> Vec<DeviceRecord> {
        let loaded = self.current();
        live_record(&loaded.book, member)
            .map(|m| m.live_devices().cloned().collect())
            .unwrap_or_default()
    }

    /// Enroll the device that proved `key` for the person the company's
    /// provider vouched for as `link` (sso.md §5): another device of their
    /// member if they have one, else a new member of the host itself,
    /// called `name`, or their email when someone already goes by it. A
    /// device that's someone else's, or that was revoked, isn't enrolled.
    pub fn enroll(&self, key: &PublicKey, link: SsoLink, name: &str) -> Result<Enrolled> {
        let mut loaded = self.current();
        let now = self.now();
        let device = key.device_id();
        let book = &loaded.book;
        let theirs = book
            .members
            .iter()
            .find(|m| {
                m.removed.is_none()
                    && m.sso
                        .as_ref()
                        .is_some_and(|s| s.issuer == link.issuer && s.subject == link.subject)
            })
            .map(|m| m.id.clone());
        if let Some(other) = member_of_device(book, &device)
            && Some(&other.id) != theirs.as_ref()
        {
            let mut refused = ChamberError::new(
                ErrorCode::AlreadyMember,
                format!("This device is already {}'s here.", other.label),
            );
            refused
                .details
                .insert("label".into(), other.label.clone().into());
            return Err(refused.into());
        }
        let revoked = book
            .members
            .iter()
            .filter(|m| m.removed.is_none())
            .any(|m| {
                m.devices
                    .iter()
                    .any(|d| d.id == device && d.revoked.is_some())
            });
        if revoked {
            return Err(coded(ErrorCode::Forbidden, "This device was revoked here."));
        }
        let new_member = theirs.is_none();
        let member_id = match theirs {
            Some(id) => id,
            None => {
                let label = [Some(name.trim()), link.email.as_deref()]
                    .into_iter()
                    .flatten()
                    .find(|l| !l.is_empty() && check_label_free(book, l, None).is_ok())
                    .ok_or_else(|| {
                        coded(
                            ErrorCode::Conflict,
                            format!("Someone here already goes by {}.", name.trim()),
                        )
                    })?
                    .to_owned();
                let id = random_id('m')?;
                loaded.book.members.push(MemberRecord {
                    color: color_of(&id),
                    id: id.clone(),
                    name: label.clone(),
                    label,
                    devices: Vec::new(),
                    projects: BTreeMap::new(),
                    joined: now,
                    team: true,
                    removed: None,
                    sso: None,
                    avatar: None,
                });
                id
            }
        };
        let record = live_record_mut(&mut loaded.book, &member_id)?;
        let (joined, picture_tried) = record
            .sso
            .take()
            .map(|s| (s.joined, s.picture_tried))
            .unwrap_or_default();
        record.sso = Some(SsoLink {
            joined,
            picture_tried,
            ..link
        });
        record.team = true;
        match record.devices.iter_mut().find(|d| d.id == device) {
            Some(known) => known.signed_in = Some(now),
            None => record.devices.push(DeviceRecord {
                id: device,
                key: *key,
                added: now,
                revoked: None,
                signed_in: Some(now),
            }),
        }
        let member = record.member();
        self.save(&mut loaded)?;
        Ok(Enrolled { member, new_member })
    }

    /// Set `member`'s picture to `hash`, or none. Answers the one it replaced.
    pub fn set_avatar(&self, member: &MemberId, hash: Option<String>) -> Result<Option<String>> {
        let mut loaded = self.current();
        let record = live_record_mut(&mut loaded.book, member)?;
        let before = std::mem::replace(&mut record.avatar, hash);
        self.save(&mut loaded)?;
        Ok(before)
    }

    /// Whether anyone here, removed or not, goes by the picture `hash`.
    pub fn uses_avatar(&self, hash: &str) -> bool {
        self.current()
            .book
            .members
            .iter()
            .any(|m| m.avatar.as_deref() == Some(hash))
    }

    /// The members still here whose picture is `hash`.
    pub fn with_avatar(&self, hash: &str) -> Vec<MemberId> {
        self.current()
            .book
            .members
            .iter()
            .filter(|m| m.removed.is_none() && m.avatar.as_deref() == Some(hash))
            .map(|m| m.id.clone())
            .collect()
    }

    /// A member's link to the company's provider, if they signed in with it.
    pub fn sso_link(&self, member: &MemberId) -> Option<SsoLink> {
        live_record(&self.current().book, member).and_then(|m| m.sso.clone())
    }

    /// Change a member's link, as a check with the provider found them.
    pub fn update_sso(&self, member: &MemberId, change: impl FnOnce(&mut SsoLink)) -> Result<()> {
        let mut loaded = self.current();
        let record = live_record_mut(&mut loaded.book, member)?;
        let link = record
            .sso
            .as_mut()
            .ok_or_else(|| coded(ErrorCode::NotFound, "They didn't sign in with SSO."))?;
        change(link);
        self.save(&mut loaded)
    }

    /// When `device` last signed in with the company's provider, if it ever
    /// did and its member still goes by that sign-in.
    pub fn signed_in(&self, device: &DeviceId) -> Option<Millis> {
        let loaded = self.current();
        let member = member_of_device(&loaded.book, device)?;
        member.sso.as_ref()?;
        member
            .live_devices()
            .find(|d| &d.id == device)
            .and_then(|d| d.signed_in)
    }

    /// Add `member` to `project` at `role` because a rule lets them in
    /// (sso.md §5), and remember it was the rule's doing.
    pub fn join_by_rule(&self, member: &MemberId, project: &str, role: Role) -> Result<MemberInfo> {
        if role == Role::Owner {
            return Err(coded(ErrorCode::Forbidden, "Nobody can be made an owner."));
        }
        let mut loaded = self.current();
        let record = live_record_mut(&mut loaded.book, member)?;
        if record.projects.contains_key(project) {
            return Err(coded(ErrorCode::AlreadyMember, "Already in this project."));
        }
        let link = record
            .sso
            .as_mut()
            .ok_or_else(|| coded(ErrorCode::NotFound, "They didn't sign in with SSO."))?;
        link.joined.insert(project.to_owned(), role);
        record.projects.insert(project.to_owned(), role);
        let info = record.info(role);
        self.save(&mut loaded)?;
        Ok(info)
    }

    /// A member's roles in the projects they're in.
    pub fn roles_of(&self, member: &MemberId) -> BTreeMap<ProjectId, Role> {
        live_record(&self.current().book, member)
            .map(|m| m.projects.clone())
            .unwrap_or_default()
    }

    /// Forget `device`, which signed out: unlike a revoked one, it may sign
    /// in again.
    pub fn forget_device(&self, device: &DeviceId) -> Result<MemberId> {
        let mut loaded = self.current();
        for record in loaded
            .book
            .members
            .iter_mut()
            .filter(|m| m.removed.is_none())
        {
            let before = record.devices.len();
            record
                .devices
                .retain(|d| &d.id != device || d.revoked.is_some());
            if record.devices.len() != before {
                let member = record.id.clone();
                self.save(&mut loaded)?;
                return Ok(member);
            }
        }
        Err(coded(ErrorCode::NotFound, "No such device."))
    }

    /// The members who signed in with the company's provider.
    pub fn sso_members(&self) -> Vec<MemberId> {
        self.current()
            .book
            .members
            .iter()
            .filter(|m| m.removed.is_none() && m.sso.is_some())
            .map(|m| m.id.clone())
            .collect()
    }
}

impl Directory for Members {
    fn member_of(&self, device: &DeviceId) -> Option<Member> {
        member_of_device(&self.current().book, device).map(MemberRecord::member)
    }

    /// The owner is `Owner` in every project.
    fn role(&self, member: &MemberId, project: &str) -> Option<Role> {
        let loaded = self.current();
        let record = live_record(&loaded.book, member)?;
        role_in(&loaded.book, record, project)
    }

    /// The projects they were added to. The owner sees every project on
    /// the host; for them this lists only explicit ones.
    fn projects_of(&self, member: &MemberId) -> Vec<ProjectId> {
        let loaded = self.current();
        live_record(&loaded.book, member)
            .map(|m| m.projects.keys().cloned().collect())
            .unwrap_or_default()
    }
}

fn owner_record(book: &Book) -> Option<&MemberRecord> {
    let owner = book.owner.as_ref()?;
    book.members.iter().find(|m| &m.id == owner)
}

fn live_record<'a>(book: &'a Book, member: &MemberId) -> Option<&'a MemberRecord> {
    book.members
        .iter()
        .find(|m| &m.id == member && m.removed.is_none())
}

fn live_record_mut<'a>(book: &'a mut Book, member: &MemberId) -> Result<&'a mut MemberRecord> {
    book.members
        .iter_mut()
        .find(|m| &m.id == member && m.removed.is_none())
        .ok_or_else(|| coded(ErrorCode::NotFound, "No such member."))
}

fn member_of_device<'a>(book: &'a Book, device: &DeviceId) -> Option<&'a MemberRecord> {
    book.members
        .iter()
        .filter(|m| m.removed.is_none())
        .find(|m| m.live_devices().any(|d| &d.id == device))
}

fn role_in(book: &Book, record: &MemberRecord, project: &str) -> Option<Role> {
    if book.owner.as_ref() == Some(&record.id) {
        return Some(Role::Owner);
    }
    record.projects.get(project).copied()
}

/// Whether `creator` may grant `role` in `project` right now (§4.1): the
/// owner anything but owner, an admin up to approver. A device invite
/// (`member`) is the member's own, or the owner's.
fn may_grant(
    book: &Book,
    creator: &MemberId,
    project: Option<&ProjectId>,
    role: Role,
    member: Option<&MemberId>,
) -> bool {
    let Some(record) = live_record(book, creator) else {
        return false;
    };
    let is_owner = book.owner.as_ref() == Some(creator);
    match (project, member) {
        (_, Some(member)) => (member == creator || is_owner) && live_record(book, member).is_some(),
        (Some(project), None) => match role_in(book, record, project) {
            Some(Role::Owner) => role < Role::Owner,
            Some(Role::Admin) => role <= Role::Approver,
            _ => false,
        },
        // A team invite makes a member of the host: only its owner does that.
        (None, None) => is_owner,
    }
}

/// Find the invite `presented` names and check it's genuine (§2.4 a–c):
/// the signature, a record whose body matches byte for byte, and the
/// secret's hash, compared in constant time. All checks run whatever the
/// earlier ones said, so timing doesn't tell which failed. A record found
/// with the wrong secret counts a failure, and is revoked at the tenth.
fn find_presented(book: &mut Book, presented: &str) -> Option<usize> {
    let (index, genuine, secret_ok) = match invites::parse(presented) {
        Ok(Presented::Link(invite)) => {
            let presented_hash = invites::secret_hash(&invite.secret);
            let body = URL_SAFE_NO_PAD.encode(&invite.body_bytes);
            let index = book.invites.iter().position(|i| i.id == invite.body.id);
            let record = index.map(|i| &book.invites[i]);
            let same_body = record.is_some_and(|r| equal(&r.body, &body));
            let secret_ok = equal(
                record.map_or(&presented_hash, |r| &r.secret_hash),
                &presented_hash,
            ) & record.is_some();
            (index, same_body, secret_ok)
        }
        Ok(Presented::Code(code)) => {
            let presented_hash = invites::secret_hash(&code.secret);
            let index = book
                .invites
                .iter()
                .position(|i| equal(&i.code_name, &code.name_text()));
            let record = index.map(|i| &book.invites[i]);
            let secret_ok = equal(
                record.map_or(&invites::secret_hash(b"none"), |r| &r.code_hash),
                &presented_hash,
            ) & record.is_some();
            (index, true, secret_ok)
        }
        Err(_) => (None, false, false),
    };
    let index = index?;
    if genuine & secret_ok {
        return Some(index);
    }
    if genuine {
        let invite = &mut book.invites[index];
        invite.failures += 1;
        if invite.failures >= MAX_FAILURES {
            invite.revoked.get_or_insert(now_ms());
        }
    }
    None
}

/// Constant-time equality of two hashes or bodies.
fn equal(a: &str, b: &str) -> bool {
    verify_slices_are_equal(a.as_bytes(), b.as_bytes()).is_ok()
}

/// A label or name as compared for uniqueness: without case, accents or
/// extra spaces (§2.2).
fn folded(text: &str) -> String {
    let plain: String = text
        .nfkd()
        .filter(|c| !is_combining_mark(*c))
        .flat_map(char::to_lowercase)
        .collect();
    plain.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Refuse a label or name another member already goes by.
fn check_label_free(book: &Book, label: &str, except: Option<&MemberId>) -> Result<()> {
    let wanted = folded(label);
    let taken = book
        .members
        .iter()
        .filter(|m| m.removed.is_none() && Some(&m.id) != except)
        .any(|m| folded(&m.label) == wanted || folded(&m.name) == wanted);
    if taken {
        return Err(coded(
            ErrorCode::Conflict,
            format!("Someone here already goes by {}.", label.trim()),
        ));
    }
    Ok(())
}

fn color_of(id: &str) -> u8 {
    Sha256::digest(id.as_bytes())[0] % PALETTE
}

fn load(path: &Path) -> Result<Loaded> {
    let book = match std::fs::read(path) {
        Ok(bytes) => serde_json::from_slice(&bytes)
            .with_context(|| format!("{} isn't valid", path.display()))?,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Book::default(),
        Err(e) => return Err(anyhow!(e).context(format!("cannot read {}", path.display()))),
    };
    Ok(Loaded {
        book,
        stamp: stamp(path),
    })
}

/// When the file last changed, and its size: what tells a reread is due.
fn stamp(path: &Path) -> Option<(SystemTime, u64)> {
    let meta = std::fs::metadata(path).ok()?;
    Some((meta.modified().ok()?, meta.len()))
}

/// The signed body of a filed invite, for tests and the host's checks.
pub fn filed_body(record: &InviteRecord) -> Result<InviteBody> {
    let bytes = URL_SAFE_NO_PAD.decode(&record.body)?;
    Ok(serde_json::from_slice(&bytes)?)
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicU64, Ordering};

    use super::*;
    use crate::chamber::invites::InviteProject;

    struct Fixture {
        _dir: tempfile::TempDir,
        members: Members,
        host: KeyPair,
        owner: Member,
        clock: Arc<AtomicU64>,
    }

    fn fixture() -> Fixture {
        let dir = tempfile::tempdir().unwrap();
        let clock = Arc::new(AtomicU64::new(now_ms()));
        let ticks = clock.clone();
        let members = Members::open(dir.path().join("members.json"))
            .unwrap()
            .with_clock(Arc::new(move || ticks.load(Ordering::SeqCst)));
        let owner = members.ensure_owner("Tobi").unwrap();
        Fixture {
            _dir: dir,
            members,
            host: KeyPair::generate().unwrap(),
            owner,
            clock,
        }
    }

    fn terms(role: Role, label: &str) -> Terms {
        Terms {
            project: Some(InviteProject {
                id: "p_shop".into(),
                name: "shop-app".into(),
            }),
            role,
            label: label.into(),
            expires_in: None,
            uses: None,
            member: None,
        }
    }

    impl Fixture {
        fn invite(&self, by: &MemberId, terms: Terms) -> Result<CreatedInvite> {
            self.members
                .create_invite(&self.host, "Tobi's Mac", vec![], by, terms)
        }

        /// Redeem and admit: a new member with `role`.
        fn join(&self, role: Role, label: &str) -> (Member, KeyPair) {
            let invite = self.invite(&self.owner.id, terms(role, label)).unwrap();
            let device = KeyPair::generate().unwrap();
            self.members
                .redeem(device.public(), &invite.link, label, &[7; 32])
                .unwrap();
            let admitted = self.members.admit(&device.public().device_id()).unwrap();
            let member = self.members.member_of(&admitted.device).unwrap();
            (member, device)
        }

        fn advance(&self, by: Duration) {
            self.clock
                .fetch_add(by.as_millis() as u64, Ordering::SeqCst);
        }
    }

    fn code_of(error: anyhow::Error) -> ErrorCode {
        error
            .downcast_ref::<ChamberError>()
            .unwrap_or_else(|| panic!("not a ChamberError: {error:#}"))
            .code
    }

    #[test]
    fn verification_codes_are_six_digits_from_the_hash() {
        let code = verification_code(&[1; 32]);
        assert_eq!(code.len(), 7);
        assert_eq!(&code[3..4], " ");
        assert_eq!(code, verification_code(&[1; 32]));
        assert_ne!(code, verification_code(&[2; 32]));
    }

    #[test]
    fn redeeming_waits_then_admitting_makes_a_member() {
        let f = fixture();
        let invite = f
            .invite(&f.owner.id, terms(Role::Collaborator, "Mom"))
            .unwrap();
        let device = KeyPair::generate().unwrap();
        let id = device.public().device_id();
        assert_eq!(f.members.status(&id), DeviceStatus::Stranger);

        let waiting = f
            .members
            .redeem(device.public(), &invite.link, "Gisela", &[9; 32])
            .unwrap();
        assert_eq!(waiting.code, verification_code(&[9; 32]));
        assert!(matches!(f.members.status(&id), DeviceStatus::Waiting(_)));
        assert!(f.members.member_of(&id).is_none());
        assert_eq!(f.members.waiting(Some("p_shop")).len(), 1);

        let admitted = f.members.admit(&id).unwrap();
        assert!(admitted.new_member);
        assert_eq!(admitted.member.label, "Mom");
        assert_eq!(admitted.member.name, "Gisela");
        let member = f.members.member_of(&id).unwrap();
        assert_eq!(
            f.members.role(&member.id, "p_shop"),
            Some(Role::Collaborator)
        );
        assert_eq!(f.members.role(&member.id, "p_other"), None);
        assert_eq!(f.members.projects_of(&member.id), vec!["p_shop"]);
        assert_eq!(f.members.role(&f.owner.id, "p_any"), Some(Role::Owner));

        // A second redemption of a single-use invite fails.
        let stranger = KeyPair::generate().unwrap();
        let again = f
            .members
            .redeem(stranger.public(), &invite.link, "Eve", &[1; 32])
            .unwrap_err();
        assert_eq!(code_of(again), ErrorCode::InviteUsedUp);
        // And the member's own device again is already a member.
        let again = f
            .members
            .redeem(device.public(), &invite.link, "Gisela", &[1; 32])
            .unwrap_err();
        assert_eq!(code_of(again), ErrorCode::AlreadyMember);
    }

    #[test]
    fn codes_redeem_like_links() {
        let f = fixture();
        let invite = f.invite(&f.owner.id, terms(Role::Viewer, "Sam")).unwrap();
        let device = KeyPair::generate().unwrap();
        f.members
            .redeem(device.public(), &invite.code, "Sam", &[3; 32])
            .unwrap();
        f.members.admit(&device.public().device_id()).unwrap();
    }

    #[test]
    fn wrong_secrets_and_forgeries_are_all_invalid() {
        let f = fixture();
        let invite = f.invite(&f.owner.id, terms(Role::Viewer, "Sam")).unwrap();
        let device = KeyPair::generate().unwrap();
        let redeem = |text: &str| {
            code_of(
                f.members
                    .redeem(device.public(), text, "Sam", &[3; 32])
                    .unwrap_err(),
            )
        };
        // The secret's last character changed.
        let mut wrong = invite.link.clone();
        let last = wrong.pop().unwrap();
        wrong.push(if last == 'A' { 'B' } else { 'A' });
        assert_eq!(redeem(&wrong), ErrorCode::InviteInvalid);
        let mut wrong_code = invite.code.clone();
        let last = wrong_code.pop().unwrap();
        wrong_code.push(if last == '0' { '1' } else { '0' });
        assert_eq!(redeem(&wrong_code), ErrorCode::InviteInvalid);
        assert_eq!(redeem("AAAA-AAAA-AAAA-AAAA"), ErrorCode::InviteInvalid);
        assert_eq!(redeem("not an invite"), ErrorCode::InviteInvalid);

        // Another host's validly signed invite with the same id: not our record.
        let impostor = KeyPair::generate().unwrap();
        let filed = filed_body(&f.members.invite(&invite.invite.id).unwrap()).unwrap();
        let mut body = filed.clone();
        body.host.key = *impostor.public();
        body.role = Role::Approver;
        let bytes = serde_json::to_vec(&body).unwrap();
        let forged = invites::SignedInvite {
            signature: impostor.sign(Purpose::Invite, &bytes),
            body,
            body_bytes: bytes,
            secret: [0; 16],
        };
        assert_eq!(redeem(&forged.link()), ErrorCode::InviteInvalid);
    }

    #[test]
    fn ten_failures_revoke_the_invite() {
        let f = fixture();
        let invite = f.invite(&f.owner.id, terms(Role::Viewer, "Sam")).unwrap();
        let mut wrong = invite.code.clone();
        let last = wrong.pop().unwrap();
        wrong.push(if last == '0' { '1' } else { '0' });
        let device = KeyPair::generate().unwrap();
        for _ in 0..MAX_FAILURES {
            let _ = f.members.redeem(device.public(), &wrong, "Sam", &[0; 32]);
        }
        let refused = f
            .members
            .redeem(device.public(), &invite.code, "Sam", &[0; 32])
            .unwrap_err();
        assert_eq!(code_of(refused), ErrorCode::InviteRevoked);
    }

    #[test]
    fn expired_and_revoked_invites_fail() {
        let f = fixture();
        let device = KeyPair::generate().unwrap();
        let expiring = f.invite(&f.owner.id, terms(Role::Viewer, "Sam")).unwrap();
        let revoked = f.invite(&f.owner.id, terms(Role::Viewer, "Ana")).unwrap();
        f.members.revoke_invite(&revoked.invite.id).unwrap();
        let refused = f
            .members
            .redeem(device.public(), &revoked.link, "Ana", &[0; 32])
            .unwrap_err();
        assert_eq!(code_of(refused), ErrorCode::InviteRevoked);
        f.advance(invites::DEFAULT_EXPIRY);
        let refused = f
            .members
            .redeem(device.public(), &expiring.link, "Sam", &[0; 32])
            .unwrap_err();
        assert_eq!(code_of(refused), ErrorCode::InviteExpired);
    }

    #[test]
    fn demoting_or_removing_the_creator_kills_the_invite() {
        let f = fixture();
        let (admin, _) = f.join(Role::Admin, "Ana");
        // Admins grant up to approver.
        assert_eq!(
            code_of(f.invite(&admin.id, terms(Role::Admin, "Bo")).unwrap_err()),
            ErrorCode::Forbidden
        );
        let first = f.invite(&admin.id, terms(Role::Approver, "Bo")).unwrap();
        let second = f
            .invite(&admin.id, terms(Role::Collaborator, "Cy"))
            .unwrap();
        let device = KeyPair::generate().unwrap();

        f.members
            .set_role("p_shop", &admin.id, Role::Approver)
            .unwrap();
        let refused = f
            .members
            .redeem(device.public(), &first.link, "Bo", &[0; 32])
            .unwrap_err();
        assert_eq!(code_of(refused), ErrorCode::InviteRevoked);

        f.members
            .set_role("p_shop", &admin.id, Role::Admin)
            .unwrap();
        f.members
            .redeem(device.public(), &second.link, "Cy", &[0; 32])
            .unwrap();
        f.members.remove_from_project("p_shop", &admin.id).unwrap();
        let refused = f.members.admit(&device.public().device_id()).unwrap_err();
        assert_eq!(code_of(refused), ErrorCode::InviteRevoked);
    }

    #[test]
    fn labels_that_differ_only_in_case_or_accents_are_refused() {
        let f = fixture();
        f.join(Role::Viewer, "José");
        for lookalike in ["jose", "JOSÉ", "Jose\u{301}", " josé ", "tobi"] {
            let refused = f
                .invite(&f.owner.id, terms(Role::Viewer, lookalike))
                .unwrap_err();
            assert_eq!(code_of(refused), ErrorCode::Conflict, "{lookalike}");
        }
        f.invite(&f.owner.id, terms(Role::Viewer, "Josefine"))
            .unwrap();
        // The name a joiner gives is held to the same rule.
        let invite = f.invite(&f.owner.id, terms(Role::Viewer, "Sam")).unwrap();
        let device = KeyPair::generate().unwrap();
        let refused = f
            .members
            .redeem(device.public(), &invite.link, "Tóbi", &[0; 32])
            .unwrap_err();
        assert_eq!(code_of(refused), ErrorCode::Conflict);
    }

    #[test]
    fn people_on_one_invite_for_several_go_by_their_own_names() {
        let f = fixture();
        let invite = f
            .invite(
                &f.owner.id,
                Terms {
                    uses: Some(2),
                    ..terms(Role::Viewer, "Design")
                },
            )
            .unwrap();
        let mut labels = Vec::new();
        for name in ["Ana", "Bo"] {
            let device = KeyPair::generate().unwrap();
            f.members
                .redeem(device.public(), &invite.link, name, &[0; 32])
                .unwrap();
            labels.push(
                f.members
                    .admit(&device.public().device_id())
                    .unwrap()
                    .member
                    .label,
            );
        }
        assert_eq!(labels, ["Ana (Design)", "Bo (Design)"]);
    }

    #[test]
    fn the_waiting_room_expires_and_denied_devices_hear_why() {
        let f = fixture();
        let invite = f
            .invite(
                &f.owner.id,
                Terms {
                    uses: Some(2),
                    ..terms(Role::Viewer, "Sam")
                },
            )
            .unwrap();
        let (a, b) = (KeyPair::generate().unwrap(), KeyPair::generate().unwrap());
        f.members
            .redeem(a.public(), &invite.link, "Sam", &[0; 32])
            .unwrap();
        f.advance(WAITING_LIFETIME);
        assert_eq!(
            f.members.status(&a.public().device_id()),
            DeviceStatus::Stranger
        );
        assert!(f.members.admit(&a.public().device_id()).is_err());

        f.members
            .redeem(b.public(), &invite.link, "Sam", &[0; 32])
            .unwrap();
        f.members.deny(&b.public().device_id()).unwrap();
        assert_eq!(
            f.members.status(&b.public().device_id()),
            DeviceStatus::Denied
        );
        // Both uses are spent, the denied one included.
        let c = KeyPair::generate().unwrap();
        let refused = f
            .members
            .redeem(c.public(), &invite.link, "Sam", &[0; 32])
            .unwrap_err();
        assert_eq!(code_of(refused), ErrorCode::InviteUsedUp);
    }

    #[test]
    fn a_device_invite_adds_a_device_to_its_member() {
        let f = fixture();
        let invite = f
            .invite(
                &f.owner.id,
                Terms {
                    project: None,
                    member: Some(f.owner.id.clone()),
                    role: Role::Owner,
                    ..terms(Role::Owner, "Laptop")
                },
            )
            .unwrap();
        let laptop = KeyPair::generate().unwrap();
        f.members
            .redeem(laptop.public(), &invite.link, "Tobi", &[0; 32])
            .unwrap();
        let admitted = f.members.admit(&laptop.public().device_id()).unwrap();
        assert!(!admitted.new_member);
        assert_eq!(admitted.member.role, Role::Owner);
        assert_eq!(
            f.members.member_of(&laptop.public().device_id()).unwrap(),
            f.owner
        );

        // Revoked, it's a stranger again.
        f.members
            .revoke_device(&laptop.public().device_id())
            .unwrap();
        assert!(f.members.member_of(&laptop.public().device_id()).is_none());
    }

    #[test]
    fn the_owner_cant_be_changed_and_removal_revokes_devices() {
        let f = fixture();
        let (ana, device) = f.join(Role::Collaborator, "Ana");
        assert!(
            f.members
                .set_role("p_shop", &f.owner.id, Role::Viewer)
                .is_err()
        );
        assert!(f.members.set_role("p_shop", &ana.id, Role::Owner).is_err());
        assert!(f.members.remove_from_host(&f.owner.id).is_err());
        f.members.remove_from_host(&ana.id).unwrap();
        assert!(f.members.member_of(&device.public().device_id()).is_none());
        assert!(f.members.record(&ana.id).unwrap().removed.is_some());
        assert!(f.members.list("p_shop").iter().all(|m| m.info.id != ana.id));
    }

    #[test]
    fn device_keys_rotate_with_a_signature_over_the_old_key() {
        let f = fixture();
        let (ana, old) = f.join(Role::Viewer, "Ana");
        let new = KeyPair::generate().unwrap();
        let old_id = old.public().device_id();
        let forged = old.sign(Purpose::DeviceRotation, &old.public().0);
        assert!(
            f.members
                .rotate_device_key(&old_id, new.public(), &forged)
                .is_err()
        );
        let signature = new.sign(Purpose::DeviceRotation, &old.public().0);
        let new_id = f
            .members
            .rotate_device_key(&old_id, new.public(), &signature)
            .unwrap();
        assert_eq!(f.members.member_of(&new_id).unwrap().id, ana.id);
        assert!(f.members.member_of(&old_id).is_none());
    }

    #[test]
    fn the_file_is_owner_only_survives_a_reopen_and_holds_no_secrets() {
        let f = fixture();
        let invite = f.invite(&f.owner.id, terms(Role::Viewer, "Sam")).unwrap();
        let (ana, device) = f.join(Role::Collaborator, "Ana");
        let path = f.members.path.clone();
        let text = std::fs::read_to_string(&path).unwrap();
        let secret = invite.link.rsplit('.').next().unwrap();
        assert!(!text.contains(secret));
        assert!(!text.contains(&invite.code[10..]));
        assert!(!text.contains(&f.host.to_secret()));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&path).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o600);
        }
        let reopened = Members::open(path).unwrap();
        assert_eq!(
            reopened.member_of(&device.public().device_id()).unwrap(),
            ana
        );
        assert_eq!(reopened.owner().unwrap(), f.owner);
        assert_eq!(reopened.invites(Some("p_shop")).len(), 2);
    }

    #[test]
    fn changes_from_another_process_are_seen() {
        let f = fixture();
        let other = Members::open(f.members.path.clone()).unwrap();
        let (ana, _) = f.join(Role::Viewer, "Ana");
        assert_eq!(other.role(&ana.id, "p_shop"), Some(Role::Viewer));
    }
}
