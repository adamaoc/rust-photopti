//! Decoding through ImageIO, the macOS system image reader.

use std::ffi::c_void;
use std::path::{Path, PathBuf};

use objc2_core_foundation::{
    CFBoolean, CFDictionary, CFNumber, CFRetained, CFString, CFType, CFURL, CGAffineTransform,
    CGPoint, CGRect, CGSize,
};
use objc2_core_graphics::{
    CGBitmapContextCreate, CGBitmapInfo, CGColorSpace, CGColorSpaceModel, CGContext, CGImage,
    CGImageAlphaInfo, CGImageByteOrderInfo, CGInterpolationQuality, kCGColorSpaceSRGB,
};
use objc2_image_io::{
    CGImageMetadata, CGImageSource, CGImageSourceStatus, kCGImagePropertyOrientation,
    kCGImagePropertyPixelHeight, kCGImagePropertyPixelWidth,
    kCGImageSourceCreateThumbnailFromImageAlways, kCGImageSourceCreateThumbnailWithTransform,
    kCGImageSourceShouldCache, kCGImageSourceSubsampleFactor, kCGImageSourceThumbnailMaxPixelSize,
};

use super::{Bitmap, ImageError, complete};

pub const PIXEL_LAYOUT: u32 =
    CGImageAlphaInfo::PremultipliedLast.0 | CGImageByteOrderInfo::Order32Big.0;

/// What the photo is drawn onto while decoding.
#[derive(Clone, Copy)]
pub struct Canvas {
    pub background: Option<[u8; 3]>,
    /// Keep the photo's own colours. Otherwise they are converted to sRGB, so
    /// they still look right once the colour profile is stripped.
    pub keep_color_space: bool,
}

/// An opened image file. Nothing is decoded until it is asked for.
pub struct Source {
    path: PathBuf,
    source: CFRetained<CGImageSource>,
    index: usize,
    raw_width: u32,
    raw_height: u32,
    orientation: u8,
}

impl Source {
    pub fn open(path: &Path) -> Result<Self, ImageError> {
        // Gives the system's own message for missing or locked files.
        std::fs::File::open(path).map_err(|error| ImageError::new(error.to_string()))?;
        let url =
            CFURL::from_file_path(path).ok_or_else(|| ImageError::new("Invalid file path"))?;
        // SAFETY: plain ImageIO calls on valid objects with no option dictionary.
        let (source, index, properties) = unsafe {
            let source = CGImageSource::with_url(&url, None).ok_or_else(unreadable)?;
            let index = source.primary_image_index();
            let properties = source.properties_at_index(index, None).ok_or_else(unreadable)?;
            (source, index, properties)
        };
        // SAFETY: the keys are ImageIO constants whose values are numbers.
        let (width, height, orientation) = unsafe {
            (
                number(&properties, kCGImagePropertyPixelWidth),
                number(&properties, kCGImagePropertyPixelHeight),
                number(&properties, kCGImagePropertyOrientation),
            )
        };
        match (width, height) {
            (Some(width @ 1..), Some(height @ 1..)) => Ok(Source {
                path: path.to_path_buf(),
                source,
                index,
                raw_width: width as u32,
                raw_height: height as u32,
                orientation: orientation.filter(|value| (1..=8).contains(value)).unwrap_or(1) as u8,
            }),
            _ => Err(ImageError::new("Could not read image dimensions")),
        }
    }

    /// Width and height as shown, after camera rotation.
    pub fn size(&self) -> (u32, u32) {
        upright((self.raw_width, self.raw_height), self.orientation)
    }

    fn type_id(&self) -> String {
        // SAFETY: a simple getter on a valid source.
        unsafe { self.source.r#type() }.map(|id| id.to_string()).unwrap_or_default()
    }

    /// "public.jpeg" becomes "JPEG".
    pub fn format_name(&self) -> String {
        let id = self.type_id();
        id.rsplit('.').next().filter(|name| !name.is_empty()).unwrap_or("Unknown").to_uppercase()
    }

    pub fn metadata(&self) -> Option<CFRetained<CGImageMetadata>> {
        // SAFETY: a simple getter on a valid source and index.
        unsafe { self.source.metadata_at_index(self.index, None) }
    }

    /// Decodes upright pixels. `scale` is the size the caller will end up with;
    /// large JPEGs are decoded at reduced size when that loses nothing.
    pub fn decode(&self, scale: f64, canvas: Canvas) -> Result<Bitmap, ImageError> {
        let bytes =
            std::fs::read(&self.path).map_err(|error| ImageError::new(error.to_string()))?;
        if !complete::is_complete(&bytes) {
            return Err(damaged());
        }
        drop(bytes);
        let no_cache: (&CFString, &CFType) =
            // SAFETY: reading an ImageIO constant.
            (unsafe { kCGImageSourceShouldCache }, CFBoolean::new(false));
        let mut options = vec![no_cache];
        let subsample = self.subsample_factor(scale).map(CFNumber::new_i32);
        if let Some(factor) = &subsample {
            // SAFETY: reading an ImageIO constant.
            options.push((unsafe { kCGImageSourceSubsampleFactor }, factor));
        }
        let options = dictionary(&options);
        // SAFETY: the options hold the value types ImageIO documents.
        let image = unsafe { self.source.image_at_index(self.index, Some(&options)) }
            .ok_or_else(unreadable)?;
        let bitmap = draw(&image, self.orientation, canvas)?;
        // SAFETY: a simple getter.
        let status = unsafe { self.source.status_at_index(self.index) };
        if status != CGImageSourceStatus::StatusComplete {
            return Err(damaged());
        }
        Ok(bitmap)
    }

    /// Roughly how many bytes [`Self::decode`] needs at its peak, for macOS's
    /// reader and our copy together. Measured per pixel: about 10 bytes for
    /// JPEG, 17 for a 24-megapixel HEIC and 13 for a 48-megapixel one.
    pub fn decoding_bytes(&self, scale: f64) -> u64 {
        let pixels = u64::from(self.raw_width) * u64::from(self.raw_height);
        let factor = self.subsample_factor(scale).unwrap_or(1) as u64;
        let per_pixel = match self.type_id().as_str() {
            "public.jpeg" => 10,
            _ if pixels > 40_000_000 => 13,
            _ => 17,
        };
        pixels / (factor * factor) * per_pixel
    }

    fn subsample_factor(&self, scale: f64) -> Option<i32> {
        if self.type_id() != "public.jpeg" {
            return None;
        }
        // Keep a good margin over the needed pixels, so the final resize does
        // the work that decides sharpness.
        [8, 4, 2].into_iter().find(|factor| scale * 1.5 * f64::from(*factor) <= 1.0)
    }

    pub fn preview(&self, max_side: u32) -> Result<Bitmap, ImageError> {
        let size = CFNumber::new_i32(max_side as i32);
        let yes: &CFType = CFBoolean::new(true);
        // SAFETY: the constants are ImageIO's and the values have the documented types.
        let image = unsafe {
            let options = dictionary(&[
                (kCGImageSourceCreateThumbnailFromImageAlways, yes),
                (kCGImageSourceCreateThumbnailWithTransform, yes),
                (kCGImageSourceThumbnailMaxPixelSize, &size),
                (kCGImageSourceShouldCache, CFBoolean::new(false)),
            ]);
            self.source.thumbnail_at_index(self.index, Some(&options))
        }
        .ok_or_else(unreadable)?;
        draw(&image, 1, Canvas { background: None, keep_color_space: false })
    }
}

fn damaged() -> ImageError {
    ImageError::new("The image file is damaged or incomplete")
}

fn unreadable() -> ImageError {
    ImageError::new("This file is not an image that can be read")
}

fn dictionary(entries: &[(&CFString, &CFType)]) -> CFRetained<CFDictionary> {
    let (keys, values): (Vec<_>, Vec<_>) = entries.iter().copied().unzip();
    let typed = CFDictionary::<CFString, CFType>::from_slices(&keys, &values);
    // SAFETY: only forgets the key and value types; the object is unchanged.
    unsafe { CFRetained::cast_unchecked(typed) }
}

/// # Safety
/// `properties` must be keyed by strings, as ImageIO property dictionaries are.
unsafe fn number(properties: &CFDictionary, key: &CFString) -> Option<i64> {
    // SAFETY: promised by the caller; the value's type is checked below.
    let typed = unsafe { properties.cast_unchecked::<CFString, CFType>() };
    typed.get(key)?.downcast_ref::<CFNumber>()?.as_i64()
}

fn upright((width, height): (u32, u32), orientation: u8) -> (u32, u32) {
    if orientation >= 5 { (height, width) } else { (width, height) }
}

fn draw(image: &CGImage, orientation: u8, canvas: Canvas) -> Result<Bitmap, ImageError> {
    let raw = (CGImage::width(Some(image)) as u32, CGImage::height(Some(image)) as u32);
    let (width, height) = upright(raw, orientation);
    let mut pixels = vec![0u8; width as usize * height as usize * 4];

    let own_space = canvas
        .keep_color_space
        .then(|| CGImage::color_space(Some(image)))
        .flatten()
        .filter(|space| {
            CGColorSpace::model(Some(space)) == CGColorSpaceModel::RGB && space.supports_output()
        });
    let icc_profile = own_space
        .as_ref()
        .and_then(|space| CGColorSpace::icc_data(Some(space)))
        .map(|d| d.to_vec());
    let space = match own_space {
        Some(space) if icc_profile.is_some() => space,
        _ => srgb()?,
    };

    // SAFETY: the buffer is width * height * 4 bytes, matches the layout given,
    // and outlives the context, which is dropped at the end of this function.
    let context = unsafe {
        CGBitmapContextCreate(
            pixels.as_mut_ptr().cast::<c_void>(),
            width as usize,
            height as usize,
            8,
            width as usize * 4,
            Some(&space),
            CGBitmapInfo(PIXEL_LAYOUT).0,
        )
    }
    .ok_or_else(|| ImageError::new("Not enough memory to open this image"))?;
    let context = Some(&*context);

    if let Some([red, green, blue]) = canvas.background {
        let part = |value: u8| f64::from(value) / 255.0;
        CGContext::set_rgb_fill_color(context, part(red), part(green), part(blue), 1.0);
        CGContext::fill_rect(context, rect(width, height));
    }
    // Pixels map one to one, so interpolation could only blur them.
    CGContext::set_interpolation_quality(context, CGInterpolationQuality::None);
    CGContext::concat_ctm(context, upright_transform(raw, orientation));
    CGContext::draw_image(context, rect(raw.0, raw.1), Some(image));
    CGContext::flush(context);

    Ok(Bitmap { width, height, pixels, icc_profile })
}

pub fn srgb() -> Result<CFRetained<CGColorSpace>, ImageError> {
    // SAFETY: reading a CoreGraphics constant.
    CGColorSpace::with_name(Some(unsafe { kCGColorSpaceSRGB }))
        .ok_or_else(|| ImageError::new("The sRGB colour space is unavailable"))
}

fn rect(width: u32, height: u32) -> CGRect {
    CGRect {
        origin: CGPoint { x: 0.0, y: 0.0 },
        size: CGSize { width: f64::from(width), height: f64::from(height) },
    }
}

/// Turns stored pixels upright for each EXIF orientation. CoreGraphics counts
/// y from the bottom, so these differ from the usual top-down tables.
fn upright_transform((raw_width, raw_height): (u32, u32), orientation: u8) -> CGAffineTransform {
    let (w, h) = (f64::from(raw_width), f64::from(raw_height));
    let (a, b, c, d, tx, ty) = match orientation {
        2 => (-1.0, 0.0, 0.0, 1.0, w, 0.0),
        3 => (-1.0, 0.0, 0.0, -1.0, w, h),
        4 => (1.0, 0.0, 0.0, -1.0, 0.0, h),
        5 => (0.0, -1.0, -1.0, 0.0, h, w),
        6 => (0.0, -1.0, 1.0, 0.0, 0.0, w),
        7 => (0.0, 1.0, 1.0, 0.0, 0.0, 0.0),
        8 => (0.0, 1.0, -1.0, 0.0, h, 0.0),
        _ => (1.0, 0.0, 0.0, 1.0, 0.0, 0.0),
    };
    CGAffineTransform { a, b, c, d, tx, ty }
}
