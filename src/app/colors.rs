//! Makes colours on screen match the photos.

use objc2::MainThreadMarker;
use objc2_app_kit::{NSApplication, NSColorSpace};

/// Tells macOS the window is drawn in sRGB. Without this it takes the colours
/// to be the screen's own, and every photo looks too vivid. Call on the main
/// thread once the window exists.
pub fn use_srgb() {
    let Some(main_thread) = MainThreadMarker::new() else { return };
    for window in NSApplication::sharedApplication(main_thread).windows() {
        window.setColorSpace(Some(&NSColorSpace::sRGBColorSpace()));
    }
}
