//! Your own picture for shared projects (Settings → Multiplayer), in
//! `~/.muon/profile/picture.webp`: a file, never a setting. Your name is the
//! `multiplayer.name` setting. Hosts are sent the picture as it's kept here
//! (`runners::avatars`).

use std::path::{Path, PathBuf};

use anyhow::{Result, bail};
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;

use crate::avatar::{self, Picture};
use crate::protocol::Profile;
use crate::store::{OWNER_ONLY, write_atomic};

/// The profile kept under a store's root.
pub struct ProfileDir {
    dir: PathBuf,
}

impl ProfileDir {
    /// The profile of the store at `root` (usually `~/.muon`).
    pub fn of(root: &Path) -> Self {
        Self {
            dir: root.join("profile"),
        }
    }

    fn picture_path(&self) -> PathBuf {
        self.dir.join("picture.webp")
    }

    /// Left when you remove your picture, so hosts that didn't hear it then
    /// are told when you next connect, and a picture a host took from your
    /// company account is never removed on your behalf otherwise.
    fn removed_path(&self) -> PathBuf {
        self.dir.join("removed")
    }

    /// The picture, if one is set. Only [`Self::set_picture`] writes it, so
    /// its type and size are all that's checked.
    pub fn picture(&self) -> Option<Picture> {
        let bytes = std::fs::read(self.picture_path()).ok()?;
        if bytes.len() > avatar::MAX_BYTES || avatar::content_type(&bytes).is_none() {
            return None;
        }
        Some(Picture {
            hash: avatar::hash_of(&bytes),
            bytes,
        })
    }

    /// What the UI shows.
    pub fn profile(&self) -> Profile {
        Profile {
            picture: self.picture().map(|p| p.hash),
        }
    }

    /// Make `source`, an image file, the picture: cropped, scaled down and
    /// re-encoded first ([`avatar::prepare`]).
    pub fn set_picture(&self, source: &[u8]) -> Result<Picture> {
        let picture = avatar::prepare(source)?;
        std::fs::create_dir_all(&self.dir)?;
        write_atomic(&self.picture_path(), &picture.bytes, OWNER_ONLY)?;
        remove_if_there(&self.removed_path())?;
        Ok(picture)
    }

    pub fn remove_picture(&self) -> Result<()> {
        remove_if_there(&self.picture_path())?;
        std::fs::create_dir_all(&self.dir)?;
        write_atomic(&self.removed_path(), b"", OWNER_ONLY)
    }

    /// Whether you removed your picture, and set none since.
    pub fn removed(&self) -> bool {
        self.removed_path().exists()
    }
}

fn remove_if_there(path: &Path) -> Result<()> {
    match std::fs::remove_file(path) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.into()),
        _ => Ok(()),
    }
}

/// An image file as the UI sends it, base64, refused before decoding when
/// it's over [`avatar::MAX_SOURCE_BYTES`].
pub fn from_upload(data: &str) -> Result<Vec<u8>> {
    if data.len() > avatar::MAX_SOURCE_BYTES.div_ceil(3) * 4 {
        bail!("That file is over 20 MB. Pick a smaller picture.");
    }
    STANDARD
        .decode(data)
        .map_err(|_| anyhow::anyhow!("That isn't a picture."))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::image_fit::testing::sample;
    use image::{GenericImageView, ImageFormat};

    #[test]
    fn a_picture_is_kept_small_in_the_profile_folder() {
        let root = tempfile::tempdir().unwrap();
        let profile = ProfileDir::of(root.path());
        assert_eq!(profile.profile(), Profile::default());

        let set = profile
            .set_picture(&sample(3000, 2000, ImageFormat::Jpeg))
            .unwrap();
        let kept = std::fs::read(root.path().join("profile/picture.webp")).unwrap();
        assert_eq!(kept, set.bytes);
        assert!(kept.len() <= avatar::MAX_BYTES);
        let decoded = image::load_from_memory(&kept).unwrap();
        assert_eq!(decoded.dimensions(), (avatar::EDGE, avatar::EDGE));
        assert_eq!(profile.profile().picture, Some(set.hash));

        // Not a picture: refused, and the one there stays.
        assert!(profile.set_picture(b"<svg onload=alert(1)>").is_err());
        assert_eq!(profile.picture().unwrap().bytes, kept);

        assert!(!profile.removed());
        profile.remove_picture().unwrap();
        profile.remove_picture().unwrap();
        assert_eq!(profile.profile(), Profile::default());
        assert!(profile.removed());
        profile
            .set_picture(&sample(10, 10, ImageFormat::Png))
            .unwrap();
        assert!(!profile.removed());
    }
}
