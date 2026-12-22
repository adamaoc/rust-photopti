//! Writes finished files. JPEG uses MozJPEG and WebP uses libwebp, the same
//! encoders Photopti used. AVIF uses rav1e: the AVIF writer built into macOS 26
//! stops improving above quality 80 and fails on some photos at 100.

use std::ptr;

use img_parts::jpeg::{Jpeg, markers};
use img_parts::webp::WebP;
use img_parts::{Bytes, ImageEXIF, ImageICC};
use objc2_core_foundation::{CFMutableData, CFRetained, CFString};
use objc2_core_graphics::{CGBitmapContextCreate, CGBitmapContextCreateImage, CGImage};
use objc2_image_io::{CGImageDestination, CGImageMetadata};
use rgb::FromSlice;
use serde::{Deserialize, Serialize};

use super::decode::{PIXEL_LAYOUT, srgb};
use super::{Bitmap, ImageError};

const EXIF_HEADER: &[u8] = b"Exif\0\0";
const WEBP_MAX_SIDE: u32 = 16_383;
/// 1 is slowest and smallest, 10 is fastest. Faster than 6 makes noisy photos
/// a third larger.
const AVIF_SPEED: u8 = 6;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Format {
    #[default]
    Jpeg,
    Webp,
    Avif,
}

impl Format {
    pub const ALL: [Format; 3] = [Format::Jpeg, Format::Webp, Format::Avif];

    pub fn label(self) -> &'static str {
        match self {
            Format::Jpeg => "JPEG",
            Format::Webp => "WebP",
            Format::Avif => "AVIF",
        }
    }

    pub fn extension(self) -> &'static str {
        match self {
            Format::Jpeg => "jpg",
            Format::Webp => "webp",
            Format::Avif => "avif",
        }
    }

    pub fn has_transparency(self) -> bool {
        self != Format::Jpeg
    }

    /// Our AVIF writer cannot embed a colour profile, so its colours are
    /// converted to sRGB instead. They look the same.
    pub fn holds_color_profile(self) -> bool {
        self != Format::Avif
    }
}

pub fn encode(
    bitmap: &Bitmap,
    format: Format,
    quality: u8,
    metadata: Option<&CGImageMetadata>,
) -> Result<Vec<u8>, ImageError> {
    match format {
        Format::Jpeg => jpeg(bitmap, quality, metadata),
        Format::Webp => webp(bitmap, quality, metadata),
        Format::Avif => avif(bitmap, quality, metadata),
    }
}

fn jpeg(
    bitmap: &Bitmap,
    quality: u8,
    metadata: Option<&CGImageMetadata>,
) -> Result<Vec<u8>, ImageError> {
    let failed = |error: std::io::Error| ImageError::new(format!("Could not write JPEG: {error}"));
    let mut job = mozjpeg::Compress::new(mozjpeg::ColorSpace::JCS_EXT_RGBX);
    job.set_size(bitmap.width as usize, bitmap.height as usize);
    job.set_quality(f32::from(quality));
    job.set_chroma_sampling_pixel_sizes((2, 2), (2, 2));
    job.set_progressive_mode();
    job.set_optimize_scans(true);
    let mut writer = job.start_compress(Vec::new()).map_err(failed)?;
    for segment in metadata.map(metadata_segments).unwrap_or_default() {
        writer.write_marker(mozjpeg::Marker::APP(segment.app), &segment.contents);
    }
    if let Some(profile) = &bitmap.icc_profile {
        writer.write_icc_profile(profile);
    }
    writer.write_scanlines(&bitmap.pixels).map_err(failed)?;
    writer.finish().map_err(failed)
}

fn webp(
    bitmap: &Bitmap,
    quality: u8,
    metadata: Option<&CGImageMetadata>,
) -> Result<Vec<u8>, ImageError> {
    if bitmap.width.max(bitmap.height) > WEBP_MAX_SIDE {
        return Err(ImageError::new(format!(
            "WebP images can be at most {WEBP_MAX_SIDE} pixels on a side"
        )));
    }
    let pixels = unmultiplied(&bitmap.pixels);
    let mut output: *mut u8 = ptr::null_mut();
    // SAFETY: the buffer holds height rows of width * 4 bytes. libwebp returns
    // an allocation of the given length, which is copied and then freed once.
    let encoded = unsafe {
        let length = libwebp_sys::WebPEncodeRGBA(
            pixels.as_ptr(),
            bitmap.width as i32,
            bitmap.height as i32,
            bitmap.width as i32 * 4,
            f32::from(quality),
            &mut output,
        );
        if length == 0 || output.is_null() {
            return Err(ImageError::new("Could not write WebP"));
        }
        let bytes = std::slice::from_raw_parts(output, length).to_vec();
        libwebp_sys::WebPFree(output.cast());
        bytes
    };

    let exif = metadata.and_then(exif_block);
    if exif.is_none() && bitmap.icc_profile.is_none() {
        return Ok(encoded);
    }
    let mut container = WebP::from_bytes(encoded.into())
        .map_err(|error| ImageError::new(format!("Could not add metadata: {error}")))?;
    container.set_icc_profile(bitmap.icc_profile.clone().map(Bytes::from));
    container.set_exif(exif.map(Bytes::from));
    Ok(container.encoder().bytes().to_vec())
}

fn avif(
    bitmap: &Bitmap,
    quality: u8,
    metadata: Option<&CGImageMetadata>,
) -> Result<Vec<u8>, ImageError> {
    let pixels = unmultiplied(&bitmap.pixels);
    let image = ravif::Img::new(pixels.as_rgba(), bitmap.width as usize, bitmap.height as usize);
    let mut encoder = ravif::Encoder::new()
        .with_quality(avif_quality(quality))
        .with_alpha_quality(avif_quality(quality))
        .with_bit_depth(ravif::BitDepth::Eight)
        .with_speed(AVIF_SPEED);
    if let Some(exif) = metadata.and_then(exif_block) {
        encoder = encoder.with_exif(exif);
    }
    encoder
        .encode_rgba(image)
        .map(|encoded| encoded.avif_file)
        .map_err(|error| ImageError::new(format!("Could not write AVIF: {error}")))
}

/// The encoder's scale is harsher than the one Photopti used. This makes a
/// quality setting give about the same file size in both apps.
fn avif_quality(quality: u8) -> f32 {
    let quality = f32::from(quality);
    quality + (100.0 - quality) * 0.3
}

fn exif_block(metadata: &CGImageMetadata) -> Option<Vec<u8>> {
    metadata_segments(metadata)
        .into_iter()
        .find_map(|segment| segment.contents.strip_prefix(EXIF_HEADER).map(<[u8]>::to_vec))
}

/// WebP and AVIF store plain colour, so undo the multiplication by alpha.
fn unmultiplied(pixels: &[u8]) -> Vec<u8> {
    let mut plain = pixels.to_vec();
    for pixel in plain.as_chunks_mut::<4>().0 {
        let alpha = u32::from(pixel[3]);
        if alpha == 0 || alpha == 255 {
            continue;
        }
        for channel in &mut pixel[..3] {
            *channel = ((u32::from(*channel) * 255 + alpha / 2) / alpha).min(255) as u8;
        }
    }
    plain
}

struct Segment {
    app: u8,
    contents: Vec<u8>,
}

/// Lets macOS write the metadata into a one-pixel JPEG, then lifts the EXIF,
/// XMP and IPTC blocks out of it. That works for every input format.
fn metadata_segments(metadata: &CGImageMetadata) -> Vec<Segment> {
    let carrier = single_pixel()
        .and_then(|image| carrier_jpeg(&image, metadata))
        .and_then(|bytes| Jpeg::from_bytes(bytes.into()).ok());
    let Some(carrier) = carrier else { return Vec::new() };
    carrier
        .segments()
        .iter()
        .filter(|segment| matches!(segment.marker(), markers::APP1 | markers::APP13))
        .map(|segment| Segment {
            app: segment.marker() - markers::APP0,
            contents: segment.contents().to_vec(),
        })
        .collect()
}

fn single_pixel() -> Option<CFRetained<CGImage>> {
    let mut pixel = [255u8; 4];
    let space = srgb().ok()?;
    // SAFETY: a one-pixel, four-byte buffer that outlives the context. The
    // image returned is an independent copy.
    let context = unsafe {
        CGBitmapContextCreate(pixel.as_mut_ptr().cast(), 1, 1, 8, 4, Some(&space), PIXEL_LAYOUT)
    }?;
    CGBitmapContextCreateImage(Some(&context))
}

fn carrier_jpeg(image: &CGImage, metadata: &CGImageMetadata) -> Option<Vec<u8>> {
    let data = CFMutableData::new(None, 0)?;
    // SAFETY: valid objects, and no options are passed.
    unsafe {
        let kind = CFString::from_static_str("public.jpeg");
        let destination = CGImageDestination::with_data(&data, &kind, 1, None)?;
        destination.add_image_and_metadata(image, Some(metadata), None);
        destination.finalize().then(|| data.to_vec())
    }
}
