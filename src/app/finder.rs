//! Photos and folders sent by Finder's "Open With" menu or dropped on the Dock icon.
//!
//! macOS hands these to the app's delegate, an object the window library owns.
//! The library has no event for them, so one method is added to that object.

use std::path::PathBuf;
use std::sync::{Mutex, OnceLock, PoisonError};

use eframe::egui::Context;
use objc2::ffi::class_addMethod;
use objc2::runtime::{AnyClass, AnyObject, Imp, Sel};
use objc2::{MainThreadMarker, sel};
use objc2_app_kit::NSApplication;
use objc2_foundation::{NSArray, NSURL};

/// Files can arrive before there is a window, so they wait here to be collected.
static ARRIVED: Mutex<Vec<PathBuf>> = Mutex::new(Vec::new());
static WINDOW: OnceLock<Context> = OnceLock::new();

/// Starts listening. Call on the main thread, after the event loop is made and
/// before it runs. Earlier there is no delegate, and later the files that
/// launched the app have already been missed.
pub fn listen() {
    let Some(main_thread) = MainThreadMarker::new() else { return };
    let app = NSApplication::sharedApplication(main_thread);
    let Some(delegate) = app.delegate() else { return };
    let object: &AnyObject = delegate.as_ref();
    let class: *const AnyClass = object.class();
    let method: extern "C-unwind" fn(&AnyObject, Sel, &NSApplication, &NSArray<NSURL>) = open_urls;
    // SAFETY: the function takes the receiver, the selector and two objects, and
    // returns nothing, which is what "v@:@@" and `application:openURLs:` say.
    // Adding a method to a registered class is allowed, and does nothing if the
    // class already has one.
    unsafe {
        let method = std::mem::transmute::<
            extern "C-unwind" fn(&AnyObject, Sel, &NSApplication, &NSArray<NSURL>),
            Imp,
        >(method);
        class_addMethod(class.cast_mut(), sel!(application:openURLs:), method, c"v@:@@".as_ptr());
    }
    // AppKit notes what a delegate can do when it is set, so set it again.
    app.setDelegate(Some(&delegate));
}

/// Lets new arrivals wake the window.
pub fn connect(context: &Context) {
    // Only fails when already connected, and there is only ever one window.
    let _ = WINDOW.set(context.clone());
}

pub fn take() -> Vec<PathBuf> {
    std::mem::take(&mut *ARRIVED.lock().unwrap_or_else(PoisonError::into_inner))
}

extern "C-unwind" fn open_urls(
    _delegate: &AnyObject,
    _selector: Sel,
    _app: &NSApplication,
    urls: &NSArray<NSURL>,
) {
    let paths = urls.iter().filter_map(|url| url.to_file_path());
    ARRIVED.lock().unwrap_or_else(PoisonError::into_inner).extend(paths);
    if let Some(window) = WINDOW.get() {
        window.request_repaint();
    }
}
