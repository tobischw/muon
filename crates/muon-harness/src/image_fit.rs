//! Keeping images within the pixel sizes model APIs accept.
//!
//! The Messages API takes images up to 8000 px a side, but in a request with
//! more than 20 images every image must be at most 3000 px a side (Vision
//! docs, "Request limits"). The history is re-sent with every request, so an
//! image that was fine early in a thread fails every request once the thread
//! holds more than 20. Claude reads at most 2576 px on the long edge (the
//! high-resolution tier) and downscales anything larger itself, so fitting
//! images to that loses nothing the model would have seen. Other providers
//! resize large images themselves, so one limit serves them all.

use std::collections::HashMap;
use std::io::Cursor;
use std::sync::{Arc, LazyLock, Mutex};

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use image::codecs::gif::GifEncoder;
use image::codecs::jpeg::JpegEncoder;
use image::imageops::FilterType;
use image::{DynamicImage, ImageFormat, ImageReader, Limits};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

/// Images enter the history with neither side longer than this.
const MAX_EDGE: u32 = 2576;
/// The longest side the API takes in a request with more than 20 images.
/// Images already in the history are refitted only past this: new bytes cost
/// the prompt cache and the preserved thinking after them, which is only
/// worth it for an image the API would reject anyway.
const MAX_SENDABLE_EDGE: u32 = 3000;
/// Longest side decoded. A full-page screenshot is at most 12,000 CSS px
/// tall at scale 2.
const MAX_DECODED_EDGE: u32 = 32_768;
/// Most memory a decode may take: a 24,000 × 2,560 RGBA screenshot is 246 MB.
const MAX_DECODED_BYTES: u64 = 384 * 1024 * 1024;
const JPEG_QUALITY: u8 = 90;
/// The `gif` crate's suggested trade-off; its default (1) takes seconds per image.
const GIF_SPEED: i32 = 10;
/// Enough base64 to hold the header of any image whose JPEG metadata is
/// modest; the dimensions are read from this before decoding everything.
const HEADER_CHARS: usize = 64 * 1024;
/// Refitted history images kept, by content hash. A thread rarely has more
/// than a handful over the limit; the cache only spares re-encoding them
/// every step.
const CACHED: usize = 32;

/// `bytes` downscaled so neither side is longer than `MAX_EDGE`, in the
/// same format. `None` when it already fits or isn't a PNG, JPEG, GIF or
/// WebP image that can be decoded.
pub fn fit(bytes: &[u8]) -> Option<Vec<u8>> {
    fit_over(bytes, MAX_EDGE)
}

/// [`fit`] for the inline images among new content blocks (tool results),
/// off the async runtime, since decoding and resizing take a while.
pub async fn fit_new_blocks(mut blocks: Vec<Value>) -> Vec<Value> {
    blocking(move || {
        fit_blocks(&mut blocks, &|data| {
            let fitted = fit(&STANDARD.decode(data).ok()?)?;
            Some(STANDARD.encode(fitted).into())
        });
        blocks
    })
    .await
}

/// The history as it can be sent: images over the API's limit (threads from
/// before images were fitted on the way in) downscaled to `MAX_EDGE`. The
/// same image always becomes the same bytes, so the prompt cache holds.
pub async fn sendable_history(mut messages: Vec<Value>) -> Vec<Value> {
    blocking(move || {
        for message in &mut messages {
            if let Some(Value::Array(blocks)) = message.get_mut("content") {
                fit_blocks(blocks, &refit_cached);
            }
        }
        messages
    })
    .await
}

/// Runs `work` on the blocking pool. A panic in it panics here too. If the
/// runtime is shutting down, the work is cancelled and never returns, so
/// neither does this: the caller is about to be dropped with the runtime.
/// (Asking a cancelled task for its panic would itself panic, and release
/// builds abort on panic, so that would crash Muon as it quits.)
async fn blocking<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> T {
    match tokio::task::spawn_blocking(work).await {
        Ok(value) => value,
        Err(e) if e.is_panic() => std::panic::resume_unwind(e.into_panic()),
        Err(_) => std::future::pending().await,
    }
}

/// Replace the base64 data of every inline image in `blocks`, also inside
/// tool results, by what `refit` makes of it (`None` keeps it).
fn fit_blocks(blocks: &mut [Value], refit: &dyn Fn(&str) -> Option<Arc<str>>) {
    for block in blocks {
        match block["type"].as_str() {
            Some("image") if block["source"]["type"] == "base64" => {
                let Some(data) = block["source"]["data"].as_str() else {
                    continue;
                };
                if let Some(fitted) = refit(data) {
                    block["source"]["data"] = json!(&*fitted);
                }
            }
            Some("tool_result") => {
                if let Some(Value::Array(content)) = block.get_mut("content") {
                    fit_blocks(content, refit);
                }
            }
            _ => {}
        }
    }
}

/// Refitted images by the SHA-256 of their base64; `None` for those that couldn't be.
type RefitCache = Mutex<HashMap<[u8; 32], Option<Arc<str>>>>;

/// A history image's data refitted, if it's over [`MAX_SENDABLE_EDGE`].
fn refit_cached(data: &str) -> Option<Arc<str>> {
    static REFITTED: LazyLock<RefitCache> = LazyLock::new(Mutex::default);
    // Most images fit, and their header says so without hashing or decoding them all.
    let (width, height) = base64_dimensions(data)?;
    if width.max(height) <= MAX_SENDABLE_EDGE {
        return None;
    }
    let key: [u8; 32] = Sha256::digest(data.as_bytes()).into();
    if let Some(known) = REFITTED.lock().expect("refit cache").get(&key) {
        return known.clone();
    }
    let refitted = STANDARD
        .decode(data)
        .ok()
        .and_then(|bytes| fit_over(&bytes, MAX_SENDABLE_EDGE))
        .map(|bytes| Arc::from(STANDARD.encode(bytes)));
    let mut cache = REFITTED.lock().expect("refit cache");
    if cache.len() >= CACHED {
        cache.clear();
    }
    cache.insert(key, refitted.clone());
    refitted
}

/// An image's size from the start of its base64, or all of it when the
/// header lies further in.
fn base64_dimensions(data: &str) -> Option<(u32, u32)> {
    // Whole 4-character groups decode on their own.
    let head = &data.as_bytes()[..data.len().min(HEADER_CHARS)];
    STANDARD
        .decode(head)
        .ok()
        .and_then(|bytes| dimensions(&bytes))
        .or_else(|| dimensions(&STANDARD.decode(data).ok()?))
}

fn dimensions(bytes: &[u8]) -> Option<(u32, u32)> {
    let format = image::guess_format(bytes).ok()?;
    reader(bytes, format).into_dimensions().ok()
}

/// A decoder with explicit limits. Images come from files an agent can
/// write and from pages it screenshots, so a small file declaring a huge
/// size must fail cleanly rather than exhaust memory. Release builds abort
/// on panic, so a decoder panic would still take the app down: the decoders
/// (`png`, `zune-jpeg`, `gif`, `image-webp`) are fuzzed and return errors
/// for malformed input, which is the protection relied on here.
pub fn reader(bytes: &[u8], format: ImageFormat) -> ImageReader<Cursor<&[u8]>> {
    let mut limits = Limits::default();
    limits.max_image_width = Some(MAX_DECODED_EDGE);
    limits.max_image_height = Some(MAX_DECODED_EDGE);
    limits.max_alloc = Some(MAX_DECODED_BYTES);
    let mut reader = ImageReader::with_format(Cursor::new(bytes), format);
    reader.limits(limits);
    reader
}

/// `bytes` downscaled to [`MAX_EDGE`] if a side is longer than `limit`.
fn fit_over(bytes: &[u8], limit: u32) -> Option<Vec<u8>> {
    let format = image::guess_format(bytes).ok()?;
    let (width, height) = dimensions(bytes)?;
    if width.max(height) <= limit {
        return None;
    }
    let (width, height) = scaled(width, height);
    let image = reader(bytes, format).decode().ok()?;
    encode(
        &image.resize_exact(width, height, FilterType::Triangle),
        format,
    )
}

/// The size with the long side at [`MAX_EDGE`] and the aspect ratio kept.
fn scaled(width: u32, height: u32) -> (u32, u32) {
    let long = u64::from(width.max(height));
    let side = |n: u32| ((u64::from(n) * u64::from(MAX_EDGE) + long / 2) / long).max(1) as u32;
    (side(width), side(height))
}

/// The image in `format`, encoded the same way every time.
fn encode(image: &DynamicImage, format: ImageFormat) -> Option<Vec<u8>> {
    let mut out = Cursor::new(Vec::new());
    match format {
        ImageFormat::Png => image.write_to(&mut out, format).ok()?,
        ImageFormat::Jpeg => DynamicImage::from(image.to_rgb8())
            .write_with_encoder(JpegEncoder::new_with_quality(&mut out, JPEG_QUALITY))
            .ok()?,
        // A GIF keeps its first frame, the only one the model reads.
        ImageFormat::Gif => DynamicImage::from(image.to_rgba8())
            .write_with_encoder(GifEncoder::new_with_speed(&mut out, GIF_SPEED))
            .ok()?,
        ImageFormat::WebP => DynamicImage::from(image.to_rgba8())
            .write_to(&mut out, format)
            .ok()?,
        _ => return None,
    }
    Some(out.into_inner())
}

/// Images for tests, here and in the crates that enable the `testing` feature.
#[cfg(any(test, feature = "testing"))]
pub mod testing {
    use std::io::Cursor;

    use image::{DynamicImage, ImageFormat};

    /// A `width` × `height` image in `format`, with some detail so encoders have work to do.
    pub fn sample(width: u32, height: u32, format: ImageFormat) -> Vec<u8> {
        let image = image::RgbImage::from_fn(width, height, |x, y| {
            image::Rgb([(x % 256) as u8, (y % 256) as u8, ((x + y) % 7 * 30) as u8])
        });
        let mut out = Cursor::new(Vec::new());
        let image = match format {
            ImageFormat::Gif => DynamicImage::from(DynamicImage::from(image).to_rgba8()),
            _ => DynamicImage::from(image),
        };
        image.write_to(&mut out, format).unwrap();
        out.into_inner()
    }
}

#[cfg(test)]
mod tests {
    use super::testing::sample;
    use super::*;

    fn size_of(bytes: &[u8]) -> (u32, u32) {
        dimensions(bytes).unwrap()
    }

    #[test]
    fn a_long_screenshot_keeps_its_shape_and_format() {
        for format in [ImageFormat::Png, ImageFormat::Jpeg, ImageFormat::WebP] {
            let fitted = fit(&sample(1280, 3124, format)).unwrap();
            assert_eq!(image::guess_format(&fitted).unwrap(), format);
            assert_eq!(size_of(&fitted), (1055, 2576), "{format:?}");
        }
        // GIF's palette quantizing is slow in debug builds; a thin one is enough.
        let wide = fit(&sample(6000, 40, ImageFormat::Gif)).unwrap();
        assert_eq!(image::guess_format(&wide).unwrap(), ImageFormat::Gif);
        assert_eq!(size_of(&wide), (2576, 17));
    }

    #[test]
    fn images_that_fit_or_arent_images_are_left_alone() {
        assert_eq!(fit(&sample(2576, 1000, ImageFormat::Png)), None);
        assert_eq!(fit(b"not an image"), None);
        assert_eq!(scaled(10_000, 1), (2576, 1));
    }

    /// A 1 × 1 PNG whose header claims `width` × `height`.
    fn png_claiming(width: u32, height: u32) -> Vec<u8> {
        let mut png = sample(1, 1, ImageFormat::Png);
        png[16..20].copy_from_slice(&width.to_be_bytes());
        png[20..24].copy_from_slice(&height.to_be_bytes());
        let mut crc = flate2::Crc::new();
        crc.update(&png[12..29]);
        png[29..33].copy_from_slice(&crc.sum().to_be_bytes());
        png
    }

    #[test]
    fn images_declaring_huge_sizes_are_refused_before_decoding() {
        let refused = |png: &[u8]| {
            let decoded = reader(png, ImageFormat::Png).decode();
            matches!(decoded, Err(image::ImageError::Limits(_)))
        };
        assert!(refused(&png_claiming(100_000, 10)), "too long a side");
        // Within the side limit, but 3.6 GB of RGBA.
        assert!(refused(&png_claiming(30_000, 30_000)), "too much memory");
        assert_eq!(fit(&png_claiming(30_000, 30_000)), None);
    }

    #[tokio::test]
    async fn history_images_are_refitted_only_past_the_api_limit() {
        let over = STANDARD.encode(sample(1280, 3124, ImageFormat::Png));
        let between = STANDARD.encode(sample(2800, 600, ImageFormat::Png));
        let image = |data: &str| json!({"type": "image", "source": {"type": "base64", "media_type": "image/png", "data": data}});
        let messages = vec![
            json!({"role": "user", "content": [image(&between)]}),
            json!({"role": "user", "content": [
                {"type": "tool_result", "tool_use_id": "t1", "content": [{"type": "text", "text": "shot"}, image(&over)]},
            ]}),
        ];
        let first = sendable_history(messages.clone()).await;
        assert_eq!(first[0], messages[0], "accepted before, so kept");
        let refitted = first[1]["content"][0]["content"][1]["source"]["data"]
            .as_str()
            .unwrap();
        assert_eq!(size_of(&STANDARD.decode(refitted).unwrap()), (1055, 2576));
        let again = sendable_history(messages).await;
        assert_eq!(again, first, "the same bytes every time");
    }

    #[tokio::test]
    async fn new_tool_results_are_fitted_to_the_native_size() {
        let data = STANDARD.encode(sample(2800, 600, ImageFormat::Jpeg));
        let blocks = vec![
            json!({"type": "tool_result", "tool_use_id": "t1", "content": [
                {"type": "image", "source": {"type": "base64", "media_type": "image/jpeg", "data": data}},
            ]}),
        ];
        let fitted = fit_new_blocks(blocks).await;
        let data = fitted[0]["content"][0]["source"]["data"].as_str().unwrap();
        assert_eq!(size_of(&STANDARD.decode(data).unwrap()), (2576, 552));
    }
}
