//! Whether a screenshot came out as one flat color: a page that hadn't drawn
//! anything yet, or never would.

use std::io::Cursor;

use image::{ImageFormat, ImageReader};

/// How far a channel may stray from the background and still count as
/// background. Generous enough that a fade-in caught in its first frames,
/// still nearly invisible, counts as nothing drawn.
const TOLERANCE: u8 = 16;
/// Pixels that must differ, per pixel looked at, before the image counts as
/// drawn: one in 100,000, so a single short word on a large page is enough.
const DRAWN_PER_PIXEL: u64 = 100_000;
/// Most pixels looked at; larger images are sampled on a grid.
const MAX_SAMPLES: u64 = 1 << 21;
/// Images larger than this aren't checked: decoding them would take
/// hundreds of megabytes, and a page that tall has drawn something.
const MAX_PIXELS: u64 = 40_000_000;

/// The color a PNG is flat with, or `None` if anything is drawn on it (or it
/// can't be read).
pub(super) fn flat_color(png: &[u8]) -> Option<[u8; 3]> {
    let reader = || ImageReader::with_format(Cursor::new(png), ImageFormat::Png);
    let (width, height) = reader().into_dimensions().ok()?;
    let pixels = u64::from(width) * u64::from(height);
    if pixels == 0 || pixels > MAX_PIXELS {
        return None;
    }
    let image = reader().decode().ok()?.into_rgb8();
    // The square root spreads the sampling over both axes.
    let stride = (pixels.div_ceil(MAX_SAMPLES) as f64).sqrt().ceil() as usize;
    let background = image.get_pixel(0, 0).0;
    let (mut seen, mut drawn) = (0u64, 0u64);
    for y in (0..height).step_by(stride) {
        for x in (0..width).step_by(stride) {
            seen += 1;
            let pixel = image.get_pixel(x, y).0;
            if pixel
                .iter()
                .zip(background)
                .any(|(a, b)| a.abs_diff(b) > TOLERANCE)
            {
                drawn += 1;
            }
        }
    }
    (drawn <= seen / DRAWN_PER_PIXEL).then_some(background)
}

/// A color as `#rrggbb`.
pub(super) fn hex([r, g, b]: [u8; 3]) -> String {
    format!("#{r:02x}{g:02x}{b:02x}")
}

#[cfg(test)]
mod tests {
    use image::{Rgb, RgbImage};

    use super::*;

    fn png(image: &RgbImage) -> Vec<u8> {
        let mut bytes = Vec::new();
        image
            .write_to(&mut Cursor::new(&mut bytes), ImageFormat::Png)
            .unwrap();
        bytes
    }

    #[test]
    fn flat_images_are_blank_and_drawn_ones_are_not() {
        let white = RgbImage::from_pixel(1280, 800, Rgb([255, 255, 255]));
        assert_eq!(flat_color(&png(&white)), Some([255, 255, 255]));
        assert_eq!(hex([255, 255, 255]), "#ffffff");

        let dark = RgbImage::from_pixel(400, 300, Rgb([18, 18, 18]));
        assert_eq!(flat_color(&png(&dark)), Some([18, 18, 18]));

        // A fade-in caught at its start: content at a few percent opacity.
        let mut faint = white.clone();
        for x in 100..600 {
            for y in 100..160 {
                faint.put_pixel(x, y, Rgb([243, 244, 245]));
            }
        }
        assert!(flat_color(&png(&faint)).is_some());

        // A short word of dark text: about 40 pixels' worth on a big page.
        let mut word = white.clone();
        for x in 20..28 {
            for y in 20..25 {
                word.put_pixel(x, y, Rgb([30, 30, 30]));
            }
        }
        assert_eq!(flat_color(&png(&word)), None);

        // Content that fills the frame from the corner.
        let mut header = white;
        for x in 0..1280 {
            for y in 0..60 {
                header.put_pixel(x, y, Rgb([17, 34, 51]));
            }
        }
        assert_eq!(flat_color(&png(&header)), None);
    }

    #[test]
    fn unreadable_or_huge_images_are_not_called_blank() {
        assert_eq!(flat_color(b"not a png"), None);
        // Large enough to be sampled on a grid, and still seen as flat.
        let tall = RgbImage::from_pixel(1000, 6000, Rgb([255, 255, 255]));
        assert_eq!(flat_color(&png(&tall)), Some([255, 255, 255]));
    }
}
