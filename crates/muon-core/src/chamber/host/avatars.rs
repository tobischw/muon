//! Members' pictures on a host (protocol §2.2, §12.6): one per member, kept
//! by hash in `avatars/` beside the member book. The book and the roster's
//! `avatarChanged` items hold only the hash; the picture travels as a blob,
//! and only to someone who shares a project with its member.
//!
//! A member's picture is checked and encoded again before it's kept
//! ([`avatar::accept`]), so nobody can make the host keep anything but an
//! image, and changing it is rate limited. The owner's comes from the
//! profile of the computer the host runs on.

use std::path::PathBuf;
use std::sync::Mutex;

use anyhow::Result;
use bytes::Bytes;
use serde_json::{Value, json};

use super::{Answer, ChamberHost, SessionLoop};
use crate::avatar::{self, Picture, PictureDir, Refused};
use crate::chamber::audit::AuditEntry;
use crate::chamber::limits::{Limiter, defaults};
use crate::chamber::sso;
use crate::chamber::{BlobPurpose, ChamberError, Directory, ErrorCode, MemberId, Message};
use crate::profile::ProfileDir;
use crate::protocol::ProjectEvent;
use crate::runners::auth::not_found;

/// The host's pictures, and how often each member may change or read them.
pub(super) struct Avatars {
    pictures: PictureDir,
    changes: Mutex<Limiter<MemberId>>,
    reads: Mutex<Limiter<MemberId>>,
}

impl Avatars {
    pub fn new(dir: PathBuf) -> Self {
        Self {
            pictures: PictureDir::new(dir),
            changes: Mutex::new(Limiter::new([defaults::avatar_changes()])),
            reads: Mutex::new(Limiter::new([defaults::avatar_reads()])),
        }
    }
}

/// Over a member's rate: `rate_limited`, saying `why` and when to try again.
fn within(limiter: &Mutex<Limiter<MemberId>>, member: &MemberId, why: &str) -> Result<()> {
    let taken = limiter.lock().expect("limiter lock").take(member);
    taken.map_err(|wait| {
        let mut refusal = ChamberError::new(ErrorCode::RateLimited, why);
        refusal
            .details
            .insert("retryAfterMs".into(), json!(wait.as_millis() as u64));
        refusal.into()
    })
}

fn refused(why: Refused) -> anyhow::Error {
    let code = match why {
        Refused::TooLarge => ErrorCode::TooLarge,
        Refused::NotAPicture | Refused::TooManyPixels => ErrorCode::Invalid,
    };
    ChamberError::new(code, why.to_string()).into()
}

impl ChamberHost {
    /// Take the owner's picture from the profile of this computer, which a
    /// desktop that shares has (`~/.muon/profile/`). Not rate limited: it's
    /// the owner's own computer.
    pub fn owner_avatar_from_profile(&self) {
        let picture = ProfileDir::of(&self.engine.data_dir()).picture();
        let owner = self.owner();
        if owner.avatar == picture.as_ref().map(|p| p.hash.clone()) {
            return;
        }
        if let Err(e) = self.adopt_avatar(&owner.id, picture) {
            tracing::warn!("couldn't show the owner's picture: {e:#}");
        }
    }

    /// Keep `picture` as `member`'s, or none: the file, the member book, and
    /// an `avatarChanged` item in each shared project they're in. Answers
    /// the picture's hash.
    fn adopt_avatar(&self, member: &MemberId, picture: Option<Picture>) -> Result<Option<String>> {
        if let Some(picture) = &picture {
            self.avatars.pictures.put(picture)?;
        }
        let hash = picture.map(|p| p.hash);
        let before = self.members.set_avatar(member, hash.clone())?;
        if before == hash {
            return Ok(hash);
        }
        if let Some(old) = before
            && !self.members.uses_avatar(&old)
        {
            self.avatars.pictures.remove(&old);
        }
        for project in self.shared.ids() {
            if self.directory.role(member, &project).is_some() {
                let changed = ProjectEvent::AvatarChanged {
                    member: member.clone(),
                    avatar: hash.clone(),
                };
                self.record(&project, member, changed);
            }
        }
        self.audit(AuditEntry::new(member, "avatarChanged").details(json!({ "avatar": hash })));
        Ok(hash)
    }

    /// Company sign-in with `pictures` on (sso.md §5): the picture at
    /// `address`, from `member`'s account, as theirs while they have none of
    /// their own. Fetched once per person, kept or not.
    pub(super) async fn adopt_account_picture(&self, member: &MemberId, address: &str) {
        let has_one = |host: &Self| {
            host.members
                .record(member)
                .is_some_and(|r| r.avatar.is_some())
        };
        let tried = self
            .members
            .sso_link(member)
            .is_none_or(|link| link.picture_tried);
        if tried || has_one(self) {
            return;
        }
        if let Err(e) = self
            .members
            .update_sso(member, |link| link.picture_tried = true)
        {
            tracing::warn!("couldn't note the account picture was fetched: {e:#}");
            return;
        }
        let fetched = sso::picture::fetch(address).await;
        let kept = fetched.and_then(|picture| match has_one(self) {
            // They set their own meanwhile: theirs stays.
            true => Ok(None),
            false => self.adopt_avatar(member, Some(picture)),
        });
        if let Err(e) = kept {
            let why = format!("{e:#}");
            self.audit(AuditEntry::new(member, "ssoPictureRefused").details(json!({ "why": why })));
        }
    }

    /// `setAvatar` from `member`: `bytes`, the blob they sent, is their
    /// picture now; without it they have none.
    fn set_avatar_of(&self, member: &MemberId, bytes: Option<&[u8]>) -> Result<Value> {
        let often = "Your picture changed too often. Try again later.";
        within(&self.avatars.changes, member, often)?;
        let picture = bytes
            .map(|bytes| avatar::accept(bytes).map_err(refused))
            .transpose()?;
        let hash = self.adopt_avatar(member, picture)?;
        Ok(json!({ "avatar": hash }))
    }

    /// `readAvatar`: the picture named `hash`, for `member` if it's theirs or
    /// belongs to someone in one of their projects. Anything else, like a
    /// picture that isn't here, is `not_found`.
    fn avatar_for(&self, member: &MemberId, hash: &str) -> Result<Vec<u8>> {
        within(&self.avatars.reads, member, "Too many pictures at once.")?;
        if !avatar::is_hash(hash) {
            return Err(ChamberError::new(ErrorCode::Invalid, "Not a picture's hash.").into());
        }
        let visible = self
            .members
            .with_avatar(hash)
            .iter()
            .any(|theirs| theirs == member || self.share_a_project(member, theirs));
        if !visible {
            return Err(not_found().into());
        }
        self.avatars
            .pictures
            .get(hash)
            .ok_or_else(|| not_found().into())
    }

    fn share_a_project(&self, one: &MemberId, other: &MemberId) -> bool {
        self.shared.ids().iter().any(|project| {
            self.directory.role(one, project).is_some()
                && self.directory.role(other, project).is_some()
        })
    }
}

impl SessionLoop {
    /// A blob arrived. A member's picture waits for the `setAvatar` that
    /// names it, replacing any before it; other blobs aren't used yet.
    pub(super) fn blob_arrived(&mut self, id: u32, purpose: BlobPurpose, bytes: Bytes) {
        if purpose == BlobPurpose::Avatar && self.member().is_some() {
            self.picture = Some((id, bytes));
        }
    }

    /// `setAvatar { blob? }`: the picture just sent as `blob`, or none.
    pub(super) fn set_avatar(&mut self, member: &MemberId, message: &Message) -> Result<Value> {
        let bytes = match message.get("blob") {
            None | Some(Value::Null) => None,
            Some(blob) => {
                let named = blob.as_u64();
                match self.picture.take() {
                    Some((sent, bytes)) if Some(u64::from(sent)) == named => Some(bytes),
                    _ => {
                        let first = "Send the picture before setAvatar names it.";
                        return Err(ChamberError::new(ErrorCode::NotFound, first).into());
                    }
                }
            }
        };
        self.host.set_avatar_of(member, bytes.as_deref())
    }

    /// `readAvatar { hash }`: the picture as a blob, then `{ blob }`.
    pub(super) async fn read_avatar(
        &mut self,
        id: Option<u64>,
        member: &MemberId,
        message: &Message,
    ) -> Result<()> {
        let hash = message
            .get("hash")
            .and_then(Value::as_str)
            .unwrap_or_default();
        let bytes = match self.host.avatar_for(member, hash) {
            Ok(bytes) => bytes,
            Err(e) => return self.reply(id, Err(e)).await,
        };
        let blob = self.next_blob;
        self.next_blob += 1;
        self.session
            .send_blob(blob, BlobPurpose::Avatar, &bytes)
            .await?;
        self.reply(id, Ok(Answer::from(json!({ "blob": blob }))))
            .await
    }
}
