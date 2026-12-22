//! Carries EXIF details (camera, date, copyright, location) to the result.

use objc2_core_foundation::{CFRetained, CFString, CFType};
use objc2_image_io::{CGImageMetadata, CGMutableImageMetadata};

use super::decode::Source;

/// The photo's metadata, corrected for a result that is upright and resized.
pub fn for_output(source: &Source, width: u32, height: u32) -> Option<CFRetained<CGImageMetadata>> {
    let original = source.metadata()?;
    // SAFETY: copies a valid metadata object.
    let copy = unsafe { CGMutableImageMetadata::new_copy(&original) }?;
    let changes = [
        ("tiff:Orientation", "1".to_string()),
        ("exif:PixelXDimension", width.to_string()),
        ("exif:PixelYDimension", height.to_string()),
    ];
    for (path, value) in changes {
        let value = CFString::from_str(&value);
        let value: &CFType = &value;
        // SAFETY: paths use prefixes ImageIO registers itself; values are strings.
        unsafe { copy.set_value_with_path(None, &CFString::from_str(path), value) };
    }
    // SAFETY: a mutable metadata object is also a readable one.
    Some(unsafe { CFRetained::cast_unchecked(copy) })
}
