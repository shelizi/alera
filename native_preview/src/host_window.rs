//! What the hosting window must provide before a native child can be seen.
//!
//! GPUI composes its DirectComposition visual above every child window, and its
//! top-level window does not clip children. Either one hides or paints over a
//! preview handler or web view, although the child window exists and is visible.
use std::{
    ffi::OsStr,
    sync::atomic::{AtomicBool, Ordering},
};
use windows::Win32::{
    Foundation::HWND,
    UI::WindowsAndMessaging::{
        GetWindowLongPtrW, SetWindowLongPtrW, SetWindowPos, GWL_STYLE, SWP_FRAMECHANGED,
        SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, WS_CLIPCHILDREN,
    },
};

/// Read once by GPUI while it creates the Windows platform.
pub const DISABLE_DIRECT_COMPOSITION: &str = "GPUI_DISABLE_DIRECT_COMPOSITION";

static REQUESTED: AtomicBool = AtomicBool::new(false);

/// Ask GPUI to draw into its window instead of above it. A value the user set
/// themselves is kept. Call before the UI starts, while there is one thread.
pub(crate) fn request_windowed_composition() {
    if should_request(std::env::var_os(DISABLE_DIRECT_COMPOSITION).as_deref()) {
        std::env::set_var(DISABLE_DIRECT_COMPOSITION, "1");
        REQUESTED.store(true, Ordering::SeqCst);
    }
}

/// Take the request back once the platform has read it, so terminals and other
/// programs started from the app do not inherit it.
pub fn release_composition_request() {
    if REQUESTED.swap(false, Ordering::SeqCst) {
        std::env::remove_var(DISABLE_DIRECT_COMPOSITION);
    }
}

fn should_request(existing: Option<&OsStr>) -> bool {
    existing.is_none()
}

/// Keep the window's own drawing out of its native children.
///
/// # Safety
/// `window` must be a live top-level HWND owned by the calling UI thread.
pub unsafe fn clip_native_children(window: usize) {
    let window = HWND(window as *mut _);
    let style = GetWindowLongPtrW(window, GWL_STYLE);
    let clip = WS_CLIPCHILDREN.0 as isize;
    if style == 0 || style & clip != 0 {
        return;
    }
    SetWindowLongPtrW(window, GWL_STYLE, style | clip);
    let _ = SetWindowPos(
        window,
        None,
        0,
        0,
        0,
        0,
        SWP_FRAMECHANGED | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_value_the_user_set_is_left_alone() {
        assert!(should_request(None));
        assert!(!should_request(Some(OsStr::new("0"))));
        assert!(!should_request(Some(OsStr::new("1"))));
    }

    #[test]
    fn the_app_start_requests_it_and_hands_it_back() {
        std::env::remove_var(DISABLE_DIRECT_COMPOSITION);
        assert_eq!(crate::dispatch_worker(Vec::new()), None);
        assert_eq!(
            std::env::var(DISABLE_DIRECT_COMPOSITION).as_deref(),
            Ok("1")
        );
        release_composition_request();
        assert!(std::env::var_os(DISABLE_DIRECT_COMPOSITION).is_none());
    }
}
