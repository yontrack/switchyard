//! Renders a web view to a PNG file (`commands.md` section 5, start-up scene, issue #23).
//!
//! macOS only: `WKWebView takeSnapshot` renders the app's own content, so no Screen Recording
//! permission is needed. Elsewhere every function returns [`SnapshotError::Unsupported`].
//!
//! The caller (the Tauri side) hands over the raw `WKWebView` and `NSWindow` pointers, which it
//! gets from `WebviewWindow::with_webview`. Everything here must run on the main thread, which is
//! where that closure runs. This crate does not depend on tauri.

use std::ffi::c_void;
use std::path::Path;

/// Why a snapshot or a window placement failed.
#[derive(Debug, thiserror::Error)]
pub enum SnapshotError {
    #[error("web view snapshots are not supported on this platform")]
    Unsupported,
    #[error("the web view or the window handle is null")]
    NullHandle,
    #[error("the web view could not render a snapshot")]
    Render,
    #[error("the snapshot could not be encoded as PNG")]
    Encode,
    #[error("the snapshot is not at 2x (a display that is asleep or missing reports 1x)")]
    Scale,
    #[error("the snapshot file could not be written")]
    Write,
}

/// Keeps the window out of every screen's visible area while leaving it ordered in, so WebKit
/// still considers the page visible and keeps painting (the decision of issue #23 in
/// `docs/decisions.md`). Nothing shows on screen and the window is not focused.
///
/// # Safety
///
/// `webview` must be a live `WKWebView*` and `ns_window` a live `NSWindow*`, and this must run on
/// the main thread.
pub unsafe fn keep_window_off_screen(
    webview: *mut c_void,
    ns_window: *mut c_void,
) -> Result<(), SnapshotError> {
    unsafe { imp::keep_window_off_screen(webview, ns_window) }
}

/// Renders the web view to a PNG at `path` (an absolute path, its folder existing) and calls
/// `done` once, on the main thread, with the outcome. The image has the backing scale of the
/// window's display and holds the web content only.
///
/// # Safety
///
/// `webview` must be a live `WKWebView*`, and this must run on the main thread. `done` runs on
/// that thread later (or at once on an immediate failure).
pub unsafe fn snapshot_to_png(
    webview: *mut c_void,
    path: &Path,
    done: impl FnOnce(Result<(), SnapshotError>) + 'static,
) {
    unsafe { imp::snapshot_to_png(webview, path, done) };
}

#[cfg(target_os = "macos")]
mod imp {
    use super::SnapshotError;
    use std::cell::Cell;
    use std::ffi::c_void;
    use std::path::{Path, PathBuf};

    use block2::RcBlock;
    use objc2::rc::Retained;
    use objc2::runtime::NSObjectProtocol;
    use objc2_app_kit::{NSBitmapImageFileType, NSBitmapImageRep, NSImage, NSWindow};
    use objc2_core_foundation::{CGPoint, CGRect, CGSize};
    use objc2_foundation::{MainThreadMarker, NSDictionary, NSError, NSNumber, NSPoint};
    use objc2_web_kit::{WKSnapshotConfiguration, WKWebView};

    pub unsafe fn keep_window_off_screen(
        webview: *mut c_void,
        ns_window: *mut c_void,
    ) -> Result<(), SnapshotError> {
        let window =
            unsafe { (ns_window as *const NSWindow).as_ref() }.ok_or(SnapshotError::NullHandle)?;
        let view =
            unsafe { (webview as *const WKWebView).as_ref() }.ok_or(SnapshotError::NullHandle)?;
        place(window);
        disable_occlusion_detection(view);
        Ok(())
    }

    fn place(window: &NSWindow) {
        // Fully transparent, click-through, and moved as far off every screen as macOS lets it
        // go (it keeps a corner of the window on a screen).
        window.setAlphaValue(0.0);
        window.setIgnoresMouseEvents(true);
        window.setFrameOrigin(NSPoint::new(-30000.0, -30000.0));
    }

    pub unsafe fn snapshot_to_png(
        webview: *mut c_void,
        path: &Path,
        done: impl FnOnce(Result<(), SnapshotError>) + 'static,
    ) {
        let Some(view) = (unsafe { (webview as *const WKWebView).as_ref() }) else {
            done(Err(SnapshotError::NullHandle));
            return;
        };
        let Some(mtm) = MainThreadMarker::new() else {
            done(Err(SnapshotError::NullHandle));
            return;
        };
        let path: PathBuf = path.to_path_buf();
        let (width_pts, expected_px) = target_width(view);
        // Always 2x, whatever the window's display reports: a sleeping or missing display makes
        // the window 1x, and the images must not depend on that.
        let done = Cell::new(Some(done));
        let block = RcBlock::new(move |image: *mut NSImage, _error: *mut NSError| {
            let Some(done) = done.take() else { return };
            let result = match unsafe { image.as_ref() } {
                Some(image) => write_png(image, &path, expected_px),
                None => Err(SnapshotError::Render),
            };
            done(result);
        });
        let config = unsafe { WKSnapshotConfiguration::new(mtm) };
        // The web view is as tall as the window frame, but the page lays out below the title bar
        // area; snapshot the laid-out part only, or a blank strip shows at the bottom.
        if let Some(window) = view.window() {
            let layout = window.contentLayoutRect();
            let bounds = view.bounds();
            if layout.size.height > 0.0 && layout.size.height < bounds.size.height {
                let rect = CGRect::new(
                    CGPoint::new(0.0, 0.0),
                    CGSize::new(bounds.size.width, layout.size.height),
                );
                unsafe { config.setRect(rect) };
            }
        }
        unsafe { config.setSnapshotWidth(Some(&NSNumber::new_f64(width_pts))) };
        unsafe { view.takeSnapshotWithConfiguration_completionHandler(Some(&config), &block) };
    }

    /// While the display sleeps or other windows cover the window, WebKit treats the page as
    /// hidden and stops `requestAnimationFrame`, so xterm's canvas does not paint. The private
    /// `_setWindowOcclusionDetectionEnabled:` switches that detection off for this view. It is
    /// only called when the view answers the selector, and only in a test-mode snapshot run.
    fn disable_occlusion_detection(view: &WKWebView) {
        let selector = objc2::sel!(_setWindowOcclusionDetectionEnabled:);
        if view.respondsToSelector(selector) {
            let _: () =
                unsafe { objc2::msg_send![view, _setWindowOcclusionDetectionEnabled: false] };
        }
    }

    /// The snapshot width in points that gives a 2x image on this window's display, and the pixel
    /// width to expect.
    fn target_width(view: &WKWebView) -> (f64, i64) {
        let width = view.bounds().size.width;
        let scale = view
            .window()
            .map_or(1.0, |w| w.backingScaleFactor())
            .max(1.0);
        (width * 2.0 / scale, (width * 2.0).round() as i64)
    }

    fn write_png(image: &NSImage, path: &Path, expected_px: i64) -> Result<(), SnapshotError> {
        let tiff = image.TIFFRepresentation().ok_or(SnapshotError::Encode)?;
        let rep = NSBitmapImageRep::imageRepWithData(&tiff).ok_or(SnapshotError::Encode)?;
        if rep.pixelsWide() as i64 != expected_px {
            return Err(SnapshotError::Scale);
        }
        let props = NSDictionary::new();
        let png: Retained<_> =
            unsafe { rep.representationUsingType_properties(NSBitmapImageFileType::PNG, &props) }
                .ok_or(SnapshotError::Encode)?;
        std::fs::write(path, png.to_vec()).map_err(|_| SnapshotError::Write)
    }
}

#[cfg(not(target_os = "macos"))]
mod imp {
    use super::SnapshotError;
    use std::ffi::c_void;
    use std::path::Path;

    pub unsafe fn keep_window_off_screen(
        _webview: *mut c_void,
        _ns_window: *mut c_void,
    ) -> Result<(), SnapshotError> {
        Err(SnapshotError::Unsupported)
    }

    pub unsafe fn snapshot_to_png(
        _webview: *mut c_void,
        _path: &Path,
        done: impl FnOnce(Result<(), SnapshotError>) + 'static,
    ) {
        done(Err(SnapshotError::Unsupported));
    }
}
