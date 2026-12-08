//! Cancel the Windows IMM composition belonging to the current GPUI UI HWND.
//! A GPUI input-to-input focus transfer does not trigger native WM_KILLFOCUS.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum CancelResult {
    NoFocus,
    InactiveWindow,
    NoContext,
    Cancelled,
    Rejected,
}

#[cfg(windows)]
pub(crate) fn cancel_focused_composition() -> CancelResult {
    use std::ffi::c_void;
    type Handle = *mut c_void;
    #[link(name = "user32")]
    extern "system" {
        fn GetFocus() -> Handle;
        fn GetForegroundWindow() -> Handle;
        fn GetAncestor(window: Handle, flags: u32) -> Handle;
    }
    #[link(name = "imm32")]
    extern "system" {
        fn ImmGetContext(window: Handle) -> Handle;
        fn ImmNotifyIME(context: Handle, action: u32, index: u32, value: u32) -> i32;
        fn ImmReleaseContext(window: Handle, context: Handle) -> i32;
    }
    // GA_ROOT, NI_COMPOSITIONSTR, CPS_CANCEL, NI_CLOSECANDIDATE.
    // Only touch the current foreground GPUI HWND, on its UI thread.
    unsafe {
        let focus = GetFocus();
        if focus.is_null() {
            return CancelResult::NoFocus;
        }
        let foreground = GetForegroundWindow();
        if foreground.is_null() || GetAncestor(focus, 2) != foreground {
            return CancelResult::InactiveWindow;
        }
        let context = ImmGetContext(focus);
        if context.is_null() {
            return CancelResult::NoContext;
        }
        let cancelled = ImmNotifyIME(context, 0x0015, 0x0004, 0) != 0;
        let _ = ImmNotifyIME(context, 0x0011, 0, 0);
        let _ = ImmReleaseContext(focus, context);
        if cancelled {
            CancelResult::Cancelled
        } else {
            CancelResult::Rejected
        }
    }
}

#[cfg(not(windows))]
pub(crate) fn cancel_focused_composition() -> CancelResult {
    CancelResult::NoFocus
}

/// Best-effort IMM-compatible indicator for the focused GPUI window.
/// Only a confirmed open IME in native conversion mode may suppress the
/// first ASCII phonetic KeyDown. Unknown/English modes preserve PTY typing.
fn imm_native_text_mode(open: bool, conversion: Option<u32>) -> bool {
    const IME_CMODE_NATIVE: u32 = 0x0001;
    const IME_CMODE_NOCONVERSION: u32 = 0x0100;
    open && conversion
        .is_some_and(|mode| mode & IME_CMODE_NATIVE != 0 && mode & IME_CMODE_NOCONVERSION == 0)
}

/// Classify only the shape of an opt-in diagnostic callback. This is not
/// a dispatch rule: direct commits and marked text are still handled by
/// the native input contract, regardless of language or installed TIP.
pub(crate) fn terminal_ime_text_shape(text: &str) -> &'static str {
    if text.is_empty() {
        return "empty";
    }
    if text.is_ascii() {
        return "ascii";
    }
    let is_bopomofo = |ch: char| matches!(ch,
        '\u{3100}'..='\u{312f}' | '\u{31a0}'..='\u{31bf}'
        | '\u{02c7}' | '\u{02ca}' | '\u{02cb}' | '\u{02d9}');
    if text.chars().all(is_bopomofo) {
        return "bopomofo";
    }
    if text.chars().all(|ch| matches!(ch,
        '\u{3400}'..='\u{4dbf}' | '\u{4e00}'..='\u{9fff}'
        | '\u{f900}'..='\u{faff}' | '\u{20000}'..='\u{323af}'))
    {
        return "han";
    }
    "other"
}

#[cfg(windows)]
pub(crate) fn focused_native_text_mode() -> bool {
    use std::ffi::c_void;
    type Handle = *mut c_void;
    #[link(name = "user32")]
    extern "system" {
        fn GetFocus() -> Handle;
        fn GetForegroundWindow() -> Handle;
        fn GetAncestor(window: Handle, flags: u32) -> Handle;
    }
    #[link(name = "imm32")]
    extern "system" {
        fn ImmGetContext(window: Handle) -> Handle;
        fn ImmGetOpenStatus(context: Handle) -> i32;
        fn ImmGetConversionStatus(context: Handle, conversion: *mut u32, sentence: *mut u32)
            -> i32;
        fn ImmReleaseContext(window: Handle, context: Handle) -> i32;
    }
    // Query only: never switch keyboard layout or alter unrelated windows.
    unsafe {
        let focus = GetFocus();
        let foreground = GetForegroundWindow();
        if focus.is_null() || foreground.is_null() || GetAncestor(focus, 2) != foreground {
            return false;
        }
        let context = ImmGetContext(focus);
        if context.is_null() {
            return false;
        }
        let open = ImmGetOpenStatus(context) != 0;
        let mut mode = 0u32;
        let conversion = if ImmGetConversionStatus(context, &mut mode, std::ptr::null_mut()) != 0 {
            Some(mode)
        } else {
            None
        };
        let _ = ImmReleaseContext(focus, context);
        imm_native_text_mode(open, conversion)
    }
}

#[cfg(not(windows))]
pub(crate) fn focused_native_text_mode() -> bool {
    false
}

// Identify the exact TIP and language profile, not just the HKL language ID.
#[cfg(windows)]
fn tsf_provider(
    langid: u16,
    profile_type: u32,
    clsid: windows_core::GUID,
    profile: windows_core::GUID,
) -> &'static str {
    use windows::Win32::UI::TextServices::{
        TF_PROFILETYPE_INPUTPROCESSOR, TF_PROFILETYPE_KEYBOARDLAYOUT,
    };
    use windows_core::GUID;
    if profile_type == TF_PROFILETYPE_KEYBOARDLAYOUT {
        return "keyboard-layout";
    }
    if profile_type != TF_PROFILETYPE_INPUTPROCESSOR {
        return "unknown";
    }
    if langid != 0x0404 {
        return "non-taiwan-tip";
    }
    match (clsid, profile) {
        (c, p) if c == GUID::from_u128(0xb115690a_ea02_48d5_a231_e3578d2fdf80)
            && p == GUID::from_u128(0xb2f9c502_1742_11d4_9790_0080c882687e) => "microsoft-bopomofo",
        (c, p) if c == GUID::from_u128(0xd9012138_88bf_46f4_b599_e69d8ba2fed6)
            && p == GUID::from_u128(0x2939307a_285f_47f9_b909_8089df8a7fdd) => "asus-bopomofo",
        (c, p) if c == GUID::from_u128(0xa3f4cded_b1e9_41ee_9ca6_7b4d0de6cb0a)
            && p == GUID::from_u128(0x3d02cab6_2b8e_4781_ba20_1c9267529467) => "weasel",
        _ => "other-taiwan-tip",
    }
}

/// Opt-in, read-only diagnostics on the owning foreground GPUI UI thread.
/// OLE is initialized by GPUI. Never activate a TIP or change settings.
#[cfg(windows)]
pub(crate) fn trace_focused_profile(phase: &'static str) {
    if std::env::var_os("ALERA_GPUI_TSF_TRACE").is_none() {
        return;
    }
    use std::ffi::c_void;
    use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_INPROC_SERVER};
    use windows::Win32::UI::TextServices::{
        ITfInputProcessorProfileMgr, CLSID_TF_InputProcessorProfiles, GUID_TFCAT_TIP_KEYBOARD,
        TF_INPUTPROCESSORPROFILE, TF_IPP_FLAG_ACTIVE,
    };
    type Handle = *mut c_void;
    #[link(name = "user32")]
    extern "system" {
        fn GetFocus() -> Handle;
        fn GetForegroundWindow() -> Handle;
        fn GetAncestor(window: Handle, flags: u32) -> Handle;
    }
    unsafe {
        let focus = GetFocus();
        let foreground = GetForegroundWindow();
        if focus.is_null() || foreground.is_null() || GetAncestor(focus, 2) != foreground {
            eprintln!("Alera GPUI TSF: profile phase={phase} unavailable=inactive-window");
            return;
        }
        let manager: ITfInputProcessorProfileMgr = match CoCreateInstance(
            &CLSID_TF_InputProcessorProfiles, None, CLSCTX_INPROC_SERVER,
        ) {
            Ok(manager) => manager,
            Err(err) => {
                eprintln!("Alera GPUI TSF: profile phase={phase} unavailable=com hresult={:08x}", err.code().0 as u32);
                return;
            }
        };
        let mut profile = TF_INPUTPROCESSORPROFILE::default();
        if let Err(err) = manager.GetActiveProfile(&GUID_TFCAT_TIP_KEYBOARD, &mut profile) {
            eprintln!("Alera GPUI TSF: profile phase={phase} unavailable=query hresult={:08x}", err.code().0 as u32);
            return;
        }
        if GetFocus() != focus || GetForegroundWindow() != foreground {
            eprintln!("Alera GPUI TSF: profile phase={phase} unavailable=focus-changed");
            return;
        }
        let provider = tsf_provider(profile.langid, profile.dwProfileType, profile.clsid, profile.guidProfile);
        eprintln!("Alera GPUI TSF: profile phase={phase} provider={provider} langid={:04x} active={} native={}",
            profile.langid, profile.dwFlags & TF_IPP_FLAG_ACTIVE != 0, focused_native_text_mode());
    }
}

#[cfg(not(windows))]
pub(crate) fn trace_focused_profile(_: &'static str) {}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(windows)]
    #[test]
    fn tsf_provider_distinguishes_same_language_profiles() {
        use windows_core::GUID;
        let microsoft = GUID::from_u128(0xb115690a_ea02_48d5_a231_e3578d2fdf80);
        let bopomofo = GUID::from_u128(0xb2f9c502_1742_11d4_9790_0080c882687e);
        let asus = GUID::from_u128(0xd9012138_88bf_46f4_b599_e69d8ba2fed6);
        let asus_profile = GUID::from_u128(0x2939307a_285f_47f9_b909_8089df8a7fdd);
        let weasel = GUID::from_u128(0xa3f4cded_b1e9_41ee_9ca6_7b4d0de6cb0a);
        let weasel_profile = GUID::from_u128(0x3d02cab6_2b8e_4781_ba20_1c9267529467);
        assert_eq!(tsf_provider(0x0404, 1, microsoft, bopomofo), "microsoft-bopomofo");
        assert_eq!(tsf_provider(0x0404, 1, asus, asus_profile), "asus-bopomofo");
        assert_eq!(tsf_provider(0x0404, 1, weasel, weasel_profile), "weasel");
        assert_eq!(tsf_provider(0x0404, 1, microsoft, asus_profile), "other-taiwan-tip");
        assert_eq!(tsf_provider(0x0404, 2, microsoft, bopomofo), "keyboard-layout");
        assert_eq!(tsf_provider(0x0409, 1, microsoft, bopomofo), "non-taiwan-tip");
        assert_eq!(tsf_provider(0x0404, 0, microsoft, bopomofo), "unknown");
    }

    #[test]
    fn native_mode_only_uses_confirmed_open_conversion() {
        assert!(imm_native_text_mode(true, Some(0x0001)));
        assert!(!imm_native_text_mode(true, Some(0x0000)));
        assert!(!imm_native_text_mode(false, Some(0x0001)));
        assert!(!imm_native_text_mode(true, None));
        assert!(!imm_native_text_mode(true, Some(0x0101)));
    }

    #[test]
    fn ime_diagnostic_shape_contains_no_raw_text() {
        assert_eq!(terminal_ime_text_shape(""), "empty");
        assert_eq!(terminal_ime_text_shape("su3"), "ascii");
        assert_eq!(terminal_ime_text_shape("\u{310b}\u{3127}\u{02c7}"), "bopomofo");
        assert_eq!(terminal_ime_text_shape("\u{4f60}\u{597d}\u{20000}"), "han");
        assert_eq!(terminal_ime_text_shape("a\u{4f60}"), "other");
        assert_eq!(terminal_ime_text_shape("\u{1f642}"), "other");
    }

    #[test]
    fn cancellation_is_bounded_even_without_any_ime_context() {
        assert!(matches!(
            cancel_focused_composition(),
            CancelResult::NoFocus
                | CancelResult::InactiveWindow
                | CancelResult::NoContext
                | CancelResult::Cancelled
                | CancelResult::Rejected
        ));
    }
}
