//! macOS: receives "open this document" from Finder (double-clicking an
//! `.artmap` file, or dropping one on the Dock icon).
//!
//! AppKit hands those to the application delegate's
//! `application:openURLs:`. The delegate belongs to winit, which does not
//! implement that method, so the method is added to winit's delegate class
//! when the app is about to finish launching: after the delegate is set, and
//! before AppKit delivers the file the app was opened with.

use std::ffi::c_char;
use std::path::PathBuf;
use std::ptr::NonNull;

use block2::RcBlock;
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, Sel};
use objc2::{ffi, sel};
use objc2_app_kit::{NSApplication, NSApplicationWillFinishLaunchingNotification};
use objc2_foundation::{MainThreadMarker, NSArray, NSNotification, NSNotificationCenter, NSURL};

/// Call once, before the event loop starts.
pub fn install() {
    let block = RcBlock::new(|_: NonNull<NSNotification>| add_open_urls());
    unsafe {
        let observer = NSNotificationCenter::defaultCenter()
            .addObserverForName_object_queue_usingBlock(
                Some(NSApplicationWillFinishLaunchingNotification),
                None,
                None,
                &block,
            );
        // Observes for the life of the app.
        std::mem::forget(observer);
    }
}

fn add_open_urls() {
    let Some(mtm) = MainThreadMarker::new() else {
        return;
    };
    let app = NSApplication::sharedApplication(mtm);
    let Some(delegate) = (unsafe { app.delegate() }) else {
        return;
    };
    // SAFETY: every Objective-C object is an `AnyObject`.
    let object: &AnyObject = unsafe { &*(Retained::as_ptr(&delegate) as *const AnyObject) };
    let class = object.class();
    type OpenUrls = extern "C" fn(&AnyObject, Sel, &AnyObject, &NSArray<NSURL>);
    let imp: OpenUrls = open_urls;
    // "v@:@@": returns void; self, _cmd, application, urls.
    let types: &[u8] = b"v@:@@\0";
    unsafe {
        ffi::class_addMethod(
            class as *const _ as *mut ffi::objc_class,
            sel!(application:openURLs:).as_ptr(),
            Some(std::mem::transmute::<OpenUrls, unsafe extern "C" fn()>(imp)),
            types.as_ptr() as *const c_char,
        );
    }
}

extern "C" fn open_urls(_this: &AnyObject, _cmd: Sel, _app: &AnyObject, urls: &NSArray<NSURL>) {
    let paths = urls
        .iter()
        .filter_map(|url| unsafe { url.path() })
        .map(|path| PathBuf::from(path.to_string()));
    crate::open_requests::push(paths);
}
