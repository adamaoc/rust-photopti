use fast_image_resize::images::{Image, ImageRef};
use fast_image_resize::{FilterType, PixelType, ResizeAlg, ResizeOptions, Resizer};

use super::{Bitmap, ImageError};
use crate::crop::PixelRegion;

pub fn whole(bitmap: Bitmap, width: u32, height: u32) -> Result<Bitmap, ImageError> {
    if (bitmap.width, bitmap.height) == (width, height) {
        return Ok(bitmap);
    }
    run(&bitmap, width, height, options())
}

/// `region` is in pixels of the full-size image, which may be larger than the
/// decoded bitmap.
pub fn region(
    bitmap: &Bitmap,
    region: PixelRegion,
    (full_width, full_height): (u32, u32),
    width: u32,
    height: u32,
) -> Result<Bitmap, ImageError> {
    let across = f64::from(bitmap.width) / f64::from(full_width);
    let down = f64::from(bitmap.height) / f64::from(full_height);
    let crop = options().crop(
        f64::from(region.left) * across,
        f64::from(region.top) * down,
        f64::from(region.width) * across,
        f64::from(region.height) * down,
    );
    run(bitmap, width, height, crop)
}

fn options() -> ResizeOptions {
    // Colour is already multiplied by alpha, so all four channels are plain data.
    ResizeOptions::new().resize_alg(ResizeAlg::Convolution(FilterType::Lanczos3)).use_alpha(false)
}

fn run(
    bitmap: &Bitmap,
    width: u32,
    height: u32,
    options: ResizeOptions,
) -> Result<Bitmap, ImageError> {
    let failed = |error: &dyn std::fmt::Display| ImageError::new(format!("Resize failed: {error}"));
    let source = ImageRef::new(bitmap.width, bitmap.height, &bitmap.pixels, PixelType::U8x4)
        .map_err(|error| failed(&error))?;
    let mut resized = Image::new(width, height, PixelType::U8x4);
    Resizer::new().resize(&source, &mut resized, &options).map_err(|error| failed(&error))?;
    Ok(Bitmap {
        width,
        height,
        pixels: resized.into_vec(),
        icc_profile: bitmap.icc_profile.clone(),
    })
}
