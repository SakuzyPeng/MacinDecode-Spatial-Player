//! Cover thumbnails: decode the embedded or sidecar cover once, shrink it and
//! make it square, and keep the result as JPEG files under `covers/`.
//!
//! Ported from Shannon Player's `core/src/cover.rs` (same author, relicensed
//! for this project; see `docs/LIBRARY_PLAN.md`).
//!
//! ## Why square
//!
//! Every place a cover is drawn is square, but many covers are not (1300×910,
//! 710×1000, wide illustrations). Cropping cuts the subject and letterboxing
//! breaks the grid, so the original is kept whole in the centre and the same
//! image, enlarged and blurred, fills the rest. Doing that once here means the
//! interface draws one plain texture instead of compositing per frame.
//!
//! ## Scaling
//!
//! - **Shrink only.** An original smaller than a size is stored as it is;
//!   enlarging adds no information, only bytes and decode time.
//! - **Lanczos3, one size feeding the next** (original → 512 → 256 → 64). The
//!   kernel's cost grows with the ratio, so chaining steps of 2–4× is far
//!   cheaper than shrinking the original to every size, and the error of a 2×
//!   step is negligible. Nearest and Triangle alias fine print; Gaussian blurs.
//!
//! Thumbnails are keyed by the SHA-256 of the cover's bytes, so an album's
//! tracks share one set and a rescan skips decoding covers it already has.

use std::fs;
use std::io::{Cursor, Write};
use std::path::{Path, PathBuf};

use image::imageops::FilterType;
use image::{DynamicImage, Rgb, RgbImage};
use sha2::{Digest, Sha256};

/// Square edge lengths in physical pixels: list rows (about 32 logical px at
/// 2×), the play bar and source card (up to 128), album tiles and pages.
pub const SIZES: [u32; 3] = [64, 256, 512];

/// The most bytes of a cover that are decoded, as `TrackArtwork::decode`.
pub const MAX_COVER_BYTES: usize = 24 * 1024 * 1024;

/// An aspect ratio within this fraction of 1 is drawn as square without the
/// blurred backdrop: 1000×987 does not need it.
const SQUARE_TOLERANCE: f32 = 0.02;

/// Blur strength relative to the work size. A fixed radius would wash the
/// smallest size out to one colour.
const BLUR_SIGMA_RATIO: f32 = 0.02;

/// The backdrop is blurred at this size and then enlarged. Blur removes the
/// detail anyway, so the small version looks the same and costs little.
const BLUR_WORK_SIZE: u32 = 96;

/// The size the median colour is sampled at.
const MEDIAN_SAMPLE: u32 = 64;

/// The key a cover is stored under: the SHA-256 of its bytes, in hex.
pub fn key(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .fold(String::with_capacity(64), |mut text, byte| {
            use std::fmt::Write as _;
            let _ = write!(text, "{byte:02x}");
            text
        })
}

pub fn path(dir: &Path, key: &str, size: u32) -> PathBuf {
    dir.join(format!("{key}-{size}.jpg"))
}

/// Whether every size is on disk; a rescan skips decoding when it is. A
/// deleted `covers/` directory therefore rebuilds itself on the next probe.
pub fn exists(dir: &Path, key: &str) -> bool {
    SIZES.iter().all(|&size| path(dir, key, size).is_file())
}

/// Decodes `bytes` and writes every size. Each file appears whole or not at
/// all, so a reader never sees half a JPEG.
///
/// An error is for the caller to record: a cover that cannot be read must not
/// fail the probe, and the interface falls back to its placeholder.
pub fn write(dir: &Path, key: &str, bytes: &[u8]) -> Result<(), String> {
    fs::create_dir_all(dir).map_err(|e| format!("Cannot create the covers folder: {e}"))?;
    let decoded = decode(bytes)?;
    // JPEG has no alpha; composite onto white first or transparency turns black.
    let mut current = flatten(&decoded);
    for &size in SIZES.iter().rev() {
        current = shrink_to_fit(current, size);
        let square = squarify(&current);
        let mut encoded = Vec::new();
        DynamicImage::ImageRgb8(square)
            .write_to(&mut Cursor::new(&mut encoded), image::ImageFormat::Jpeg)
            .map_err(|e| format!("Cannot encode the cover: {e}"))?;
        let target = path(dir, key, size);
        let mut staged = tempfile::Builder::new()
            .prefix(".cover-")
            .tempfile_in(dir)
            .map_err(|e| format!("Cannot write the cover: {e}"))?;
        staged
            .write_all(&encoded)
            .map_err(|e| format!("Cannot write the cover: {e}"))?;
        staged
            .persist(&target)
            .map_err(|e| format!("Cannot write {}: {e}", target.display()))?;
    }
    Ok(())
}

fn decode(bytes: &[u8]) -> Result<DynamicImage, String> {
    if bytes.len() > MAX_COVER_BYTES {
        return Err("The cover is larger than 24 MiB".into());
    }
    let mut reader = image::ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .map_err(|e| e.to_string())?;
    let mut limits = image::Limits::default();
    limits.max_alloc = Some(128 * 1024 * 1024);
    limits.max_image_width = Some(8192);
    limits.max_image_height = Some(8192);
    reader.limits(limits);
    reader
        .decode()
        .map_err(|e| format!("Cannot decode the cover: {e}"))
}

/// Composites any transparency onto white.
fn flatten(image: &DynamicImage) -> RgbImage {
    if !image.color().has_alpha() {
        return image.to_rgb8();
    }
    let rgba = image.to_rgba8();
    RgbImage::from_fn(rgba.width(), rgba.height(), |x, y| {
        let pixel = rgba.get_pixel(x, y);
        let alpha = u16::from(pixel[3]);
        let mix = |channel: u8| {
            let blended = (u16::from(channel) * alpha + 255 * (255 - alpha) + 127) / 255;
            u8::try_from(blended).unwrap_or(u8::MAX)
        };
        Rgb([mix(pixel[0]), mix(pixel[1]), mix(pixel[2])])
    })
}

/// Fits the long edge within `size`, keeping the aspect ratio. Smaller
/// images come back unchanged: never enlarged.
fn shrink_to_fit(image: RgbImage, size: u32) -> RgbImage {
    if image.width().max(image.height()) <= size {
        return image;
    }
    DynamicImage::ImageRgb8(image)
        .resize(size, size, FilterType::Lanczos3)
        .to_rgb8()
}

/// The original whole in the centre, the blurred enlargement around it. The
/// canvas is the long edge, not the size asked for, so a small original is
/// not enlarged through the back door.
fn squarify(image: &RgbImage) -> RgbImage {
    let (width, height) = (image.width(), image.height());
    let side = width.max(height);
    #[allow(
        clippy::cast_precision_loss,
        reason = "cover edges are at most 8192 px, exact in f32"
    )]
    let ratio = width as f32 / height as f32;
    if (ratio - 1.0).abs() <= SQUARE_TOLERANCE {
        return DynamicImage::ImageRgb8(image.clone())
            .resize_exact(side, side, FilterType::Lanczos3)
            .to_rgb8();
    }
    // A median-colour ground keeps the backdrop's edges from showing.
    let mut canvas = RgbImage::from_pixel(side, side, median_color(image));
    // Fill to a square before blurring, so the kernel never pulls in the
    // empty space outside the picture.
    let small = DynamicImage::ImageRgb8(image.clone())
        .resize_to_fill(BLUR_WORK_SIZE, BLUR_WORK_SIZE, FilterType::Triangle)
        .to_rgb8();
    #[allow(
        clippy::cast_precision_loss,
        reason = "BLUR_WORK_SIZE is a small constant"
    )]
    let sigma = BLUR_WORK_SIZE as f32 * BLUR_SIGMA_RATIO * 4.0;
    let backdrop = DynamicImage::ImageRgb8(image::imageops::blur(&small, sigma))
        .resize_exact(side, side, FilterType::Triangle)
        .to_rgb8();
    image::imageops::overlay(&mut canvas, &backdrop, 0, 0);
    let (dx, dy) = ((side - width) / 2, (side - height) / 2);
    image::imageops::overlay(&mut canvas, image, i64::from(dx), i64::from(dy));
    canvas
}

/// Each channel's median at 64×64. A mean is pulled by large highlights or
/// shadows; the median is not.
fn median_color(image: &RgbImage) -> Rgb<u8> {
    let small = DynamicImage::ImageRgb8(image.clone())
        .resize_exact(MEDIAN_SAMPLE, MEDIAN_SAMPLE, FilterType::Triangle)
        .to_rgb8();
    let mut channels: [Vec<u8>; 3] = Default::default();
    for pixel in small.pixels() {
        for (channel, value) in channels.iter_mut().zip(pixel.0) {
            channel.push(value);
        }
    }
    Rgb(channels.map(|mut values| {
        values.sort_unstable();
        values[values.len() / 2]
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn image(width: u32, height: u32) -> RgbImage {
        RgbImage::from_fn(width, height, |x, _| {
            Rgb([u8::try_from(x % 256).unwrap(), 120, 200])
        })
    }

    fn png(width: u32, height: u32) -> Vec<u8> {
        let mut bytes = Vec::new();
        DynamicImage::ImageRgb8(image(width, height))
            .write_to(&mut Cursor::new(&mut bytes), image::ImageFormat::Png)
            .unwrap();
        bytes
    }

    #[test]
    fn shrinking_never_enlarges_and_keeps_the_aspect_ratio() {
        let small = shrink_to_fit(image(300, 200), 512);
        assert_eq!((small.width(), small.height()), (300, 200));
        let wide = shrink_to_fit(image(2000, 1000), 512);
        assert_eq!((wide.width(), wide.height()), (512, 256));
    }

    #[test]
    fn a_wide_cover_is_padded_without_cropping() {
        let source = image(400, 200);
        let square = squarify(&source);
        assert_eq!((square.width(), square.height()), (400, 400));
        let dy = (400 - 200) / 2;
        assert_eq!(square.get_pixel(10, dy + 10), source.get_pixel(10, 10));
    }

    #[test]
    fn a_nearly_square_cover_skips_the_backdrop() {
        let square = squarify(&image(1000, 987));
        assert_eq!((square.width(), square.height()), (1000, 1000));
    }

    #[test]
    fn every_size_is_written_square_and_rebuilt_after_deletion() {
        let dir = tempfile::tempdir().unwrap();
        let covers = dir.path().join("covers");
        let bytes = png(1300, 910);
        let key = key(&bytes);
        assert_eq!(key.len(), 64);
        assert!(!exists(&covers, &key));
        write(&covers, &key, &bytes).unwrap();
        assert!(exists(&covers, &key));
        for size in SIZES {
            let thumbnail = image::open(path(&covers, &key, size)).unwrap();
            assert_eq!(thumbnail.width(), thumbnail.height());
            assert!(thumbnail.width() <= size);
        }
        fs::remove_dir_all(&covers).unwrap();
        assert!(!exists(&covers, &key));
        write(&covers, &key, &bytes).unwrap();
        assert!(exists(&covers, &key));
        let leftovers = fs::read_dir(&covers)
            .unwrap()
            .filter(|e| {
                e.as_ref()
                    .unwrap()
                    .file_name()
                    .to_string_lossy()
                    .starts_with('.')
            })
            .count();
        assert_eq!(leftovers, 0, "no staged files are left behind");
    }

    #[test]
    fn transparent_pixels_become_white_not_black() {
        let rgba = DynamicImage::ImageRgba8(image::RgbaImage::from_pixel(
            4,
            4,
            image::Rgba([0, 0, 0, 0]),
        ));
        assert_eq!(*flatten(&rgba).get_pixel(0, 0), Rgb([255, 255, 255]));
    }

    #[test]
    fn unreadable_bytes_are_an_error_not_a_panic() {
        let dir = tempfile::tempdir().unwrap();
        assert!(write(dir.path(), "k", b"not an image").is_err());
        assert!(!exists(dir.path(), "k"));
    }
}
