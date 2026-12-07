//! People's pictures in shared projects (docs/multiplayer/protocol.md §2.2):
//! one small format everywhere, so odd files and huge photos never travel.
//!
//! A picture is a square lossless WebP, at most [`EDGE`] pixels a side and
//! [`MAX_BYTES`] long, named by the SHA-256 of its bytes. Whoever receives one
//! (a host from a member, a client from a host) decodes it and encodes it
//! again, so only its pixels are ever kept: no metadata, no trailing data,
//! nothing that isn't an image. The encoding is the same on both ends, so a
//! picture made here comes back from the host under the same hash.

use std::io::Cursor;
use std::path::PathBuf;

use anyhow::{Context, Result};
use image::codecs::webp::WebPEncoder;
use image::imageops::FilterType;
use image::{DynamicImage, GenericImageView, ImageFormat};
use sha2::{Digest, Sha256};

use crate::image_fit;
use crate::store::{OWNER_ONLY, write_atomic};

/// The longest side of a picture.
pub const EDGE: u32 = 256;
/// The largest picture, after encoding.
pub const MAX_BYTES: usize = 256 * 1024;
/// The largest file a picture is made from: a photo straight off a camera.
pub const MAX_SOURCE_BYTES: usize = 20 * 1024 * 1024;
/// Smaller sides tried, in turn, for a picture that's over [`MAX_BYTES`] at
/// [`EDGE`]: noise doesn't compress.
const SMALLER: [u32; 3] = [192, 128, 96];

/// A picture, encoded, with its hash.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Picture {
    pub bytes: Vec<u8>,
    /// SHA-256 of `bytes`, lowercase hex.
    pub hash: String,
}

impl Picture {
    fn of(bytes: Vec<u8>) -> Self {
        Self {
            hash: hash_of(&bytes),
            bytes,
        }
    }
}

/// Why bytes from someone else aren't taken as a picture.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum Refused {
    #[error("A picture is at most 256 KB.")]
    TooLarge,
    #[error("That isn't a picture.")]
    NotAPicture,
    #[error("A picture is at most 256 by 256 pixels.")]
    TooManyPixels,
}

/// Make a picture from an image file: PNG, JPEG, GIF (its first frame) or
/// WebP, cropped to its centered square and scaled down to [`EDGE`].
pub fn prepare(source: &[u8]) -> Result<Picture> {
    if source.len() > MAX_SOURCE_BYTES {
        anyhow::bail!("That file is over 20 MB. Pick a smaller picture.");
    }
    let unreadable = || "That isn't a picture Muon can read. Use a PNG, JPEG, GIF or WebP.";
    let format = image::guess_format(source).ok().context(unreadable())?;
    if !matches!(
        format,
        ImageFormat::Png | ImageFormat::Jpeg | ImageFormat::Gif | ImageFormat::WebP
    ) {
        anyhow::bail!(unreadable());
    }
    let image = image_fit::reader(source, format)
        .decode()
        .ok()
        .context(unreadable())?;
    let square = centered_square(&image);
    for edge in std::iter::once(EDGE).chain(SMALLER) {
        let bytes = encode(&fit(&square, edge))?;
        if bytes.len() <= MAX_BYTES {
            return Ok(Picture::of(bytes));
        }
    }
    anyhow::bail!("That picture doesn't fit in 256 KB.")
}

/// Take a picture someone else sent: a PNG or WebP within the limits,
/// decoded and encoded again, so whatever else the file held is gone.
pub fn accept(bytes: &[u8]) -> Result<Picture, Refused> {
    if bytes.len() > MAX_BYTES {
        return Err(Refused::TooLarge);
    }
    let format = match content_type(bytes) {
        Some("image/webp") => ImageFormat::WebP,
        Some("image/png") => ImageFormat::Png,
        _ => return Err(Refused::NotAPicture),
    };
    let (width, height) = image_fit::reader(bytes, format)
        .into_dimensions()
        .map_err(|_| Refused::NotAPicture)?;
    if width > EDGE || height > EDGE || width == 0 || height == 0 {
        return Err(Refused::TooManyPixels);
    }
    let image = image_fit::reader(bytes, format)
        .decode()
        .map_err(|_| Refused::NotAPicture)?;
    let again = encode(&centered_square(&image)).map_err(|_| Refused::NotAPicture)?;
    Ok(Picture::of(again))
}

/// The SHA-256 of `bytes`, lowercase hex: a picture's name.
pub fn hash_of(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// Whether `text` is a picture's hash. Checked before one is used as a
/// file name or sent anywhere.
pub fn is_hash(text: &str) -> bool {
    text.len() == 64 && text.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

/// A picture's media type, by its bytes: only the two a picture is sent as.
pub fn content_type(bytes: &[u8]) -> Option<&'static str> {
    match crate::attachments::image_media_type(bytes)? {
        kind @ ("image/webp" | "image/png") => Some(kind),
        _ => None,
    }
}

/// The largest centered square of `image`.
fn centered_square(image: &DynamicImage) -> DynamicImage {
    let (width, height) = image.dimensions();
    let side = width.min(height);
    if width == height {
        return image.clone();
    }
    image.crop_imm((width - side) / 2, (height - side) / 2, side, side)
}

/// A square image no larger than `edge` a side.
fn fit(square: &DynamicImage, edge: u32) -> DynamicImage {
    let side = square.width();
    if side <= edge {
        square.clone()
    } else if side > edge * 2 {
        // Averages whole blocks of pixels: fast, and smooth this far down.
        square.thumbnail_exact(edge, edge)
    } else {
        square.resize_exact(edge, edge, FilterType::CatmullRom)
    }
}

/// Lossless WebP, with alpha only when some pixel isn't opaque. Decoding the
/// result and encoding it again gives the same bytes.
fn encode(image: &DynamicImage) -> Result<Vec<u8>> {
    let rgba = image.to_rgba8();
    let opaque = rgba.pixels().all(|p| p[3] == u8::MAX);
    let image = if opaque {
        DynamicImage::ImageRgb8(image.to_rgb8())
    } else {
        DynamicImage::ImageRgba8(rgba)
    };
    let mut out = Cursor::new(Vec::new());
    image
        .write_with_encoder(WebPEncoder::new_lossless(&mut out))
        .context("Couldn't encode the picture")?;
    Ok(out.into_inner())
}

/// Pictures kept by hash in one folder, as `<hash>.webp`: a host's members',
/// or the ones a client fetched. Only checked pictures are put here, and a
/// name that isn't a hash is never a path.
#[derive(Debug, Clone)]
pub struct PictureDir {
    dir: PathBuf,
}

impl PictureDir {
    pub fn new(dir: PathBuf) -> Self {
        Self { dir }
    }

    fn path(&self, hash: &str) -> Option<PathBuf> {
        is_hash(hash).then(|| self.dir.join(format!("{hash}.webp")))
    }

    /// The picture named `hash`, if it's here and still a picture.
    pub fn get(&self, hash: &str) -> Option<Vec<u8>> {
        let bytes = std::fs::read(self.path(hash)?).ok()?;
        (bytes.len() <= MAX_BYTES && content_type(&bytes).is_some()).then_some(bytes)
    }

    pub fn put(&self, picture: &Picture) -> Result<()> {
        let path = self.path(&picture.hash).context("Not a picture's hash")?;
        std::fs::create_dir_all(&self.dir)?;
        write_atomic(&path, &picture.bytes, OWNER_ONLY)
    }

    /// Keep `bytes` under `hash`, which a host named them by.
    pub fn put_as(&self, hash: &str, bytes: &[u8]) -> Result<()> {
        let path = self.path(hash).context("Not a picture's hash")?;
        std::fs::create_dir_all(&self.dir)?;
        write_atomic(&path, bytes, OWNER_ONLY)
    }

    pub fn remove(&self, hash: &str) {
        if let Some(path) = self.path(hash) {
            let _ = std::fs::remove_file(path);
        }
    }

    /// Keep the `keep` most recently written pictures; remove the rest.
    pub fn prune(&self, keep: usize) {
        let Ok(entries) = std::fs::read_dir(&self.dir) else {
            return;
        };
        let mut kept: Vec<(std::time::SystemTime, PathBuf)> = entries
            .flatten()
            .filter_map(|e| Some((e.metadata().ok()?.modified().ok()?, e.path())))
            .collect();
        if kept.len() <= keep {
            return;
        }
        kept.sort();
        for (_, path) in &kept[..kept.len() - keep] {
            let _ = std::fs::remove_file(path);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::image_fit::testing::sample;

    #[test]
    fn a_photo_becomes_a_small_square_webp() {
        let picture = prepare(&sample(1600, 1000, ImageFormat::Jpeg)).unwrap();
        assert_eq!(content_type(&picture.bytes), Some("image/webp"));
        assert!(picture.bytes.len() <= MAX_BYTES);
        let decoded = image::load_from_memory(&picture.bytes).unwrap();
        assert_eq!(decoded.dimensions(), (EDGE, EDGE));
        assert_eq!(picture.hash, hash_of(&picture.bytes));
        assert!(is_hash(&picture.hash));
        // A small one keeps its size, cropped square.
        let small = prepare(&sample(120, 80, ImageFormat::Png)).unwrap();
        let decoded = image::load_from_memory(&small.bytes).unwrap();
        assert_eq!(decoded.dimensions(), (80, 80));
    }

    #[test]
    fn noise_is_made_smaller_until_it_fits() {
        let mut state = 0x9e37_79b9_7f4a_7c15u64;
        let noise = image::RgbaImage::from_fn(EDGE, EDGE, |_, _| {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            image::Rgba((state as u32).to_le_bytes())
        });
        let mut png = Cursor::new(Vec::new());
        DynamicImage::ImageRgba8(noise)
            .write_to(&mut png, ImageFormat::Png)
            .unwrap();
        let picture = prepare(&png.into_inner()).unwrap();
        assert!(picture.bytes.len() <= MAX_BYTES);
        let side = image::load_from_memory(&picture.bytes).unwrap().width();
        assert!(side < EDGE, "{side}");
    }

    #[test]
    fn what_isnt_a_picture_is_refused() {
        assert!(prepare(b"just some text").is_err());
        assert!(prepare(b"%PDF-1.7 not a picture").is_err());
        assert!(prepare(&vec![0u8; MAX_SOURCE_BYTES + 1]).is_err());
        assert_eq!(accept(b"just some text"), Err(Refused::NotAPicture));
        // A JPEG is something to make a picture from, not one to send.
        let jpeg = sample(64, 64, ImageFormat::Jpeg);
        assert_eq!(accept(&jpeg), Err(Refused::NotAPicture));
        // The right magic, then garbage.
        let mut fake = b"RIFF\0\0\0\0WEBPVP8L".to_vec();
        fake.extend([0xffu8; 64]);
        assert_eq!(accept(&fake), Err(Refused::NotAPicture));
    }

    #[test]
    fn a_picture_comes_back_under_the_same_hash_and_extras_are_dropped() {
        for source in [
            sample(400, 300, ImageFormat::Png),
            sample(40, 40, ImageFormat::Gif),
        ] {
            let made = prepare(&source).unwrap();
            assert_eq!(accept(&made.bytes).unwrap(), made);
        }
        // A PNG with a text chunk after its image: the pixels stay, the rest goes.
        let mut png = sample(64, 64, ImageFormat::Png);
        let end = png.len() - 12;
        let body = b"tEXtComment\0secret!!!";
        let mut crc = flate2::Crc::new();
        crc.update(body);
        let mut chunk = ((body.len() - 4) as u32).to_be_bytes().to_vec();
        chunk.extend(body);
        chunk.extend(crc.sum().to_be_bytes());
        png.splice(end..end, chunk);
        assert!(png.windows(6).any(|w| w == b"secret"));
        let taken = accept(&png).unwrap();
        assert_eq!(content_type(&taken.bytes), Some("image/webp"));
        assert!(!taken.bytes.windows(6).any(|w| w == b"secret"));
    }

    #[test]
    fn oversized_pictures_are_refused() {
        assert_eq!(accept(&vec![0u8; MAX_BYTES + 1]), Err(Refused::TooLarge));
        let big = sample(300, 300, ImageFormat::Png);
        assert_eq!(accept(&big), Err(Refused::TooManyPixels));
    }

    #[test]
    fn only_hashes_name_files() {
        let dir = tempfile::tempdir().unwrap();
        let pictures = PictureDir::new(dir.path().join("p"));
        let picture = prepare(&sample(64, 64, ImageFormat::Png)).unwrap();
        pictures.put(&picture).unwrap();
        assert_eq!(pictures.get(&picture.hash), Some(picture.bytes.clone()));
        for bad in ["../../etc/passwd", "ABC", &picture.hash.to_uppercase()] {
            assert_eq!(pictures.get(bad), None, "{bad}");
            assert!(pictures.put_as(bad, b"x").is_err(), "{bad}");
        }
        // A file that's no longer a picture isn't served.
        std::fs::write(pictures.path(&picture.hash).unwrap(), b"other").unwrap();
        assert_eq!(pictures.get(&picture.hash), None);

        let other = prepare(&sample(32, 32, ImageFormat::Png)).unwrap();
        pictures.put(&other).unwrap();
        pictures.prune(1);
        assert_eq!(std::fs::read_dir(dir.path().join("p")).unwrap().count(), 1);
    }
}
