//! Reads, resizes and writes single images. macOS decodes every input format,
//! which keeps the app small and gives HEIC support for free.

mod complete;
mod decode;
mod encode;
mod metadata;
mod resize;

use std::fmt;
use std::path::Path;

pub use encode::Format;

use crate::crop::CropBox;
use decode::{Canvas, Source};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImageError(String);

impl ImageError {
    pub fn new(message: impl Into<String>) -> Self {
        ImageError(message.into())
    }
}

impl fmt::Display for ImageError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for ImageError {}

/// Upright 8-bit RGBA pixels, with colour already multiplied by alpha.
pub struct Bitmap {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
    /// Set when the pixels are in the photo's own colour space, not sRGB.
    icc_profile: Option<Vec<u8>>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ImageInfo {
    /// Size as shown, after any camera rotation is applied.
    pub width: u32,
    pub height: u32,
    pub bytes: u64,
    pub format: String,
}

/// How to write a result, whatever its size.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Output {
    pub format: Format,
    pub quality: u8,
    /// Fills transparent areas when the format has no transparency.
    pub background: [u8; 3],
    pub keep_metadata: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Resize {
    Width {
        pixels: u32,
        enlarge: bool,
    },
    /// Percentages above 100 enlarge.
    Percent(f64),
}

impl Resize {
    fn target_width(self, source: u32) -> u32 {
        match self {
            Resize::Width { pixels, enlarge: false } => pixels.min(source),
            Resize::Width { pixels, enlarge: true } => pixels,
            Resize::Percent(percent) => {
                (f64::from(source) * percent / 100.0).round().max(1.0) as u32
            }
        }
    }
}

pub fn read_info(path: &Path) -> Result<ImageInfo, ImageError> {
    let bytes = std::fs::metadata(path).map_err(|error| ImageError(error.to_string()))?.len();
    let source = Source::open(path)?;
    let (width, height) = source.size();
    Ok(ImageInfo { width, height, bytes, format: source.format_name() })
}

/// A quick preview for the screen, at most `max_side` pixels on its long side.
pub fn read_preview(path: &Path, max_side: u32) -> Result<Bitmap, ImageError> {
    Source::open(path)?.preview(max_side)
}

/// Roughly how much memory [`convert`] needs. Zero when the file cannot be read.
pub fn memory_needed(path: &Path, resize: Resize) -> u64 {
    Source::open(path).map_or(0, |source| {
        let width = source.size().0;
        source.decoding_bytes(f64::from(resize.target_width(width)) / f64::from(width))
    })
}

/// Resizes a photo and returns the finished file's bytes.
pub fn convert(path: &Path, resize: Resize, output: &Output) -> Result<Vec<u8>, ImageError> {
    let source = Source::open(path)?;
    let (width, height) = source.size();
    let target_width = resize.target_width(width);
    let scale = f64::from(target_width) / f64::from(width);
    let target_height = (f64::from(height) * scale).round().max(1.0) as u32;
    let bitmap = source.decode(scale, canvas(output))?;
    let resized = resize::whole(bitmap, target_width, target_height)?;
    finish(&source, &resized, output)
}

/// Cuts out `area` and scales it to exactly `width` by `height`.
pub fn convert_cover(
    path: &Path,
    area: CropBox,
    (width, height): (u32, u32),
    output: &Output,
) -> Result<Vec<u8>, ImageError> {
    let source = Source::open(path)?;
    let (full_width, full_height) = source.size();
    let region = area.to_pixels(full_width, full_height);
    let scale = (f64::from(width) / f64::from(region.width))
        .max(f64::from(height) / f64::from(region.height));
    let bitmap = source.decode(scale, canvas(output))?;
    let cropped = resize::region(&bitmap, region, (full_width, full_height), width, height)?;
    finish(&source, &cropped, output)
}

fn canvas(output: &Output) -> Canvas {
    Canvas {
        background: (!output.format.has_transparency()).then_some(output.background),
        keep_color_space: output.keep_metadata && output.format.holds_color_profile(),
    }
}

fn finish(source: &Source, bitmap: &Bitmap, output: &Output) -> Result<Vec<u8>, ImageError> {
    let metadata = output
        .keep_metadata
        .then(|| metadata::for_output(source, bitmap.width, bitmap.height))
        .flatten();
    encode::encode(bitmap, output.format, output.quality, metadata.as_deref())
}
