//! People's pictures on the desktop's side (docs/multiplayer/protocol.md
//! §2.2): yours goes to each shared host you're in when you connect, if the
//! one it has is another, and again whenever you change it. Other people's
//! come from their host by hash, only for hashes its project items name,
//! checked like anything else a host sends, and kept in
//! `~/.muon/avatar-cache/`, so each is fetched once.

use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context, Result, bail};
use bytes::Bytes;

use super::hub::{Hub, HubInner};
use super::link::Link;
use crate::avatar::{self, PictureDir};
use crate::profile::ProfileDir;
use crate::protocol::{Profile, ProjectEnvelope, ProjectEvent, RunnerState};

/// How long fetching one picture may take.
const FETCH_TIMEOUT: Duration = Duration::from_secs(15);
/// Pictures kept from other people; the oldest go first.
const CACHED: usize = 512;

/// The pictures fetched from shared hosts.
pub(super) struct Pictures {
    cache: PictureDir,
    /// One fetch at a time, so a picture several avatars ask for at once is
    /// fetched once.
    fetching: tokio::sync::Mutex<()>,
}

impl Pictures {
    pub fn new(root: &Path) -> Self {
        Self {
            cache: PictureDir::new(root.join("avatar-cache")),
            fetching: tokio::sync::Mutex::new(()),
        }
    }
}

impl Hub {
    fn profile_dir(&self) -> ProfileDir {
        ProfileDir::of(&self.inner.local.data_dir())
    }

    /// Your profile: the picture people see in shared projects.
    pub fn profile(&self) -> Profile {
        self.profile_dir().profile()
    }

    /// Make `source`, an image file, your picture, and send it to the shared
    /// hosts you're connected to.
    pub async fn set_profile_picture(&self, source: Vec<u8>) -> Result<Profile> {
        let dir = self.profile_dir();
        tokio::task::spawn_blocking(move || dir.set_picture(&source)).await??;
        self.inner.send_picture_everywhere();
        Ok(self.profile())
    }

    /// Remove your picture, here and on the shared hosts you're connected to.
    pub async fn remove_profile_picture(&self) -> Result<Profile> {
        self.profile_dir().remove_picture()?;
        self.inner.send_picture_everywhere();
        Ok(self.profile())
    }

    /// The picture named `hash` on `runner`: yours, one this Mac's host keeps
    /// for its members, or one a shared host's project items name, fetched
    /// once and kept.
    pub async fn member_avatar(&self, runner: &str, hash: &str) -> Result<Vec<u8>> {
        if !avatar::is_hash(hash) {
            bail!("Not a picture's hash");
        }
        if let Some(own) = self.profile_dir().picture()
            && own.hash == hash
        {
            return Ok(own.bytes);
        }
        let link = self.inner.link(runner)?;
        if link.is_local() {
            let hosted = self.inner.local.data_dir().join("chamber").join("avatars");
            return PictureDir::new(hosted).get(hash).context("No such picture");
        }
        let pictures = &self.inner.pictures;
        if let Some(kept) = pictures.cache.get(hash) {
            return Ok(kept);
        }
        let Some(shared) = &link.shared else {
            bail!("No such picture");
        };
        if !names_avatar(&link, hash) {
            bail!("{} doesn't name that picture", link.name);
        }
        if link.state() != RunnerState::Connected {
            bail!("{} isn't connected", link.name);
        }
        let _one = pictures.fetching.lock().await;
        if let Some(kept) = pictures.cache.get(hash) {
            return Ok(kept);
        }
        let sent = tokio::time::timeout(FETCH_TIMEOUT, shared.transport.avatar(hash))
            .await
            .context("The picture took too long")??;
        if avatar::hash_of(&sent) != hash {
            bail!("{} sent another picture than the one it named", link.name);
        }
        let picture = avatar::accept(&sent)?;
        pictures.cache.put_as(hash, &picture.bytes)?;
        pictures.cache.prune(CACHED);
        Ok(picture.bytes)
    }
}

impl HubInner {
    /// Send your picture, as it is now, to every shared host you're
    /// connected to.
    fn send_picture_everywhere(self: &Arc<Self>) {
        let links: Vec<Arc<Link>> = self
            .links
            .read()
            .expect("links lock")
            .values()
            .filter(|l| l.is_shared() && l.state() == RunnerState::Connected)
            .cloned()
            .collect();
        for link in links {
            send_picture(self, link);
        }
    }
}

/// Connected to `link`, a shared host: send your picture if the one it has
/// for you is another, or tell it you removed yours. Without a picture of
/// your own, one it took from your company account stays.
pub(super) fn send_picture_if_changed(hub: &Arc<HubInner>, link: &Arc<Link>) {
    let theirs = link.you().and_then(|you| you.avatar);
    let profile = ProfileDir::of(&hub.local.data_dir());
    let changed = match (profile.picture(), theirs) {
        (Some(ours), theirs) => theirs.as_ref() != Some(&ours.hash),
        (None, Some(_)) => profile.removed(),
        (None, None) => false,
    };
    if link.is_shared() && changed {
        send_picture(hub, link.clone());
    }
}

/// Send your picture to `link` in the background, and keep the hash the
/// host answers as yours there.
fn send_picture(hub: &Arc<HubInner>, link: Arc<Link>) {
    let picture = ProfileDir::of(&hub.local.data_dir()).picture();
    let hub = Arc::downgrade(hub);
    tokio::spawn(async move {
        let Some(shared) = &link.shared else { return };
        let bytes = picture.map(|p| Bytes::from(p.bytes));
        match shared.transport.set_avatar(bytes).await {
            Ok(hash) => {
                if let Some(you) = link.people.lock().expect("people lock").you.as_mut() {
                    you.avatar = hash;
                }
                if let Some(hub) = hub.upgrade() {
                    hub.announce(&link);
                }
            }
            Err(e) => tracing::debug!("{} didn't take your picture: {e:#}", link.name),
        }
    });
}

/// Whether `link`'s project items name `hash` as someone's picture.
fn names_avatar(link: &Link, hash: &str) -> bool {
    let people = link.people.lock().expect("people lock");
    let named = |avatar: &Option<String>| avatar.as_deref() == Some(hash);
    people.you.as_ref().is_some_and(|you| named(&you.avatar))
        || people
            .directory
            .projects
            .values()
            .flat_map(|p| p.members.values())
            .any(|m| named(&m.avatar))
}

/// A shared host's project item, with any picture that isn't a hash
/// dropped: it becomes a file name and a URL here.
pub(super) fn checked_avatars(item: &mut ProjectEnvelope) {
    let avatar = match &mut item.event {
        ProjectEvent::MemberJoined { member, .. } => &mut member.avatar,
        ProjectEvent::AvatarChanged { avatar, .. } => avatar,
        _ => return,
    };
    if avatar.as_deref().is_some_and(|hash| !avatar::is_hash(hash)) {
        *avatar = None;
    }
}
