//! Image thumbnails (spec 5.9, 8.4, decision 0031).
//!
//! Uploaded images are untrusted input, decoded here with hard limits on dimensions and memory.
//! The format is read from the content, never from the declared type. PNG, JPEG, GIF (its
//! first frame) and WebP are decoded by pure Rust code; other formats get no thumbnail. A
//! thumbnail fits in [`THUMBNAIL_EDGE`] pixels on its longer side, and is PNG if the image has
//! transparency, JPEG otherwise.

use std::io::Cursor;

use image::codecs::jpeg::JpegEncoder;
use image::{DynamicImage, ImageFormat, ImageReader, Limits};

/// The longer side of a thumbnail, in pixels.
pub const THUMBNAIL_EDGE: u32 = 512;

/// The largest image side decoded.
const MAX_EDGE: u32 = 16_384;

/// The most memory a decode may allocate.
const MAX_ALLOC: u64 = 512 * 1024 * 1024;

/// The JPEG quality of a thumbnail.
const JPEG_QUALITY: u8 = 82;

/// A thumbnail, and the size of the image it shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Thumbnail {
    /// The encoded thumbnail.
    pub bytes: Vec<u8>,
    /// Its media type: `image/png` or `image/jpeg`.
    pub media_type: &'static str,
    /// The original image's width, in pixels.
    pub width: u32,
    /// The original image's height, in pixels.
    pub height: u32,
}

/// Why no thumbnail was made. Neither is a failure of the service.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum NoThumbnail {
    /// Not an image this service decodes.
    #[error("not an image format thumbnails are made for")]
    Unsupported,
    /// An image that does not decode within the limits.
    #[error("the image does not decode: {0}")]
    Undecodable(String),
}

/// Makes a thumbnail of `content`, if it is an image this service decodes.
///
/// # Errors
/// [`NoThumbnail`] if it is not, or it does not decode within the limits.
pub fn thumbnail(content: &[u8]) -> Result<Thumbnail, NoThumbnail> {
    let mut reader = ImageReader::new(Cursor::new(content))
        .with_guessed_format()
        .map_err(|e| NoThumbnail::Undecodable(e.to_string()))?;
    match reader.format() {
        Some(ImageFormat::Png | ImageFormat::Jpeg | ImageFormat::Gif | ImageFormat::WebP) => {}
        _ => return Err(NoThumbnail::Unsupported),
    }
    let mut limits = Limits::default();
    limits.max_image_width = Some(MAX_EDGE);
    limits.max_image_height = Some(MAX_EDGE);
    limits.max_alloc = Some(MAX_ALLOC);
    reader.limits(limits);
    let image = reader
        .decode()
        .map_err(|e| NoThumbnail::Undecodable(e.to_string()))?;
    let (width, height) = (image.width(), image.height());
    if width == 0 || height == 0 {
        return Err(NoThumbnail::Undecodable("an image with no pixels".into()));
    }
    let small = if width.max(height) > THUMBNAIL_EDGE {
        image.thumbnail(THUMBNAIL_EDGE, THUMBNAIL_EDGE)
    } else {
        image
    };
    let (bytes, media_type) = encode(&small)?;
    Ok(Thumbnail {
        bytes,
        media_type,
        width,
        height,
    })
}

fn encode(image: &DynamicImage) -> Result<(Vec<u8>, &'static str), NoThumbnail> {
    let mut out = Vec::new();
    if image.color().has_alpha() {
        image
            .to_rgba8()
            .write_to(&mut Cursor::new(&mut out), ImageFormat::Png)
            .map_err(|e| NoThumbnail::Undecodable(e.to_string()))?;
        Ok((out, "image/png"))
    } else {
        JpegEncoder::new_with_quality(&mut out, JPEG_QUALITY)
            .encode_image(&image.to_rgb8())
            .map_err(|e| NoThumbnail::Undecodable(e.to_string()))?;
        Ok((out, "image/jpeg"))
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "tests")]

    use image::{Rgb, RgbImage, Rgba, RgbaImage};

    use super::*;

    fn png(image: &DynamicImage) -> Vec<u8> {
        let mut out = Vec::new();
        image
            .write_to(&mut Cursor::new(&mut out), ImageFormat::Png)
            .unwrap();
        out
    }

    #[test]
    fn a_large_photo_becomes_a_small_jpeg_and_keeps_its_size() {
        let photo = DynamicImage::ImageRgb8(RgbImage::from_pixel(2000, 1000, Rgb([10, 120, 200])));
        let thumb = thumbnail(&png(&photo)).unwrap();
        assert_eq!((thumb.width, thumb.height), (2000, 1000));
        assert_eq!(thumb.media_type, "image/jpeg");
        let decoded = image::load_from_memory(&thumb.bytes).unwrap();
        assert_eq!((decoded.width(), decoded.height()), (512, 256));
    }

    #[test]
    fn transparency_keeps_a_png_and_small_images_keep_their_size() {
        let icon = DynamicImage::ImageRgba8(RgbaImage::from_pixel(40, 30, Rgba([0, 0, 0, 0])));
        let thumb = thumbnail(&png(&icon)).unwrap();
        assert_eq!(thumb.media_type, "image/png");
        let decoded = image::load_from_memory(&thumb.bytes).unwrap();
        assert_eq!((decoded.width(), decoded.height()), (40, 30));
    }

    #[test]
    fn other_content_gets_no_thumbnail() {
        assert_eq!(thumbnail(b"%PDF-1.7 hello"), Err(NoThumbnail::Unsupported));
        assert!(thumbnail(b"").is_err());
        // A PNG signature with nothing after it.
        assert!(matches!(
            thumbnail(b"\x89PNG\r\n\x1a\n"),
            Err(NoThumbnail::Undecodable(_))
        ));
    }

    #[test]
    fn an_image_beyond_the_limits_is_refused() {
        // A PNG header claiming 100,000 by 1 pixels.
        let mut header = Vec::new();
        header.extend_from_slice(b"\x89PNG\r\n\x1a\n");
        let mut ihdr = Vec::new();
        ihdr.extend_from_slice(&100_000u32.to_be_bytes());
        ihdr.extend_from_slice(&1u32.to_be_bytes());
        ihdr.extend_from_slice(&[8, 2, 0, 0, 0]);
        header.extend_from_slice(&13u32.to_be_bytes());
        header.extend_from_slice(b"IHDR");
        header.extend_from_slice(&ihdr);
        let crc = crc32(b"IHDR", &ihdr);
        header.extend_from_slice(&crc.to_be_bytes());
        assert!(matches!(
            thumbnail(&header),
            Err(NoThumbnail::Undecodable(_))
        ));
    }

    fn crc32(kind: &[u8], data: &[u8]) -> u32 {
        let mut crc = 0xffff_ffffu32;
        for &byte in kind.iter().chain(data) {
            crc ^= u32::from(byte);
            for _ in 0..8 {
                crc = if crc & 1 == 1 {
                    (crc >> 1) ^ 0xedb8_8320
                } else {
                    crc >> 1
                };
            }
        }
        !crc
    }
}
