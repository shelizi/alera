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

/// Read the existing TSF document/context on the owning UI thread.
/// TF_GetThreadMgr does not activate a manager. Do not create, associate,
/// focus or modify a context, nor retrieve its contents.
#[cfg(windows)]
pub(crate) fn trace_isolated_context() {
    use windows::Win32::UI::TextServices::{ITfThreadMgr, TS_SD_READONLY, TS_SS_TRANSITORY};
    use windows_core::HRESULT;
    use std::ffi::c_void;
    // The installed SDK need not contain the msctf import library.
    // Query only an already loaded module; no LoadLibrary or COM activation.
    #[link(name = "kernel32")]
    extern "system" {
        fn GetModuleHandleW(name: *const u16) -> *mut c_void;
        fn GetProcAddress(module: *mut c_void, name: *const u8) -> *const c_void;
    }
    #[link(name = "user32")]
    extern "system" {
        fn GetFocus() -> *mut c_void;
        fn GetForegroundWindow() -> *mut c_void;
    }
    if std::env::var_os("ALERA_GPUI_TSF_TRACE").is_none()
        || std::env::var_os("ALERA_GPUI_ISOLATED_INPUT_MARKER").is_none() {
        return;
    }
    unsafe {
        let hwnd = GetFocus();
        if hwnd.is_null() || hwnd != GetForegroundWindow() { return; }
        let mut manager = None;
        let module_name = "msctf.dll\0".encode_utf16().collect::<Vec<_>>();
        let module = GetModuleHandleW(module_name.as_ptr());
        let proc = if module.is_null() { std::ptr::null() } else {
            GetProcAddress(module, b"TF_GetThreadMgr\0".as_ptr())
        };
        let available = if proc.is_null() { false } else {
            let get: unsafe extern "system" fn(*mut Option<ITfThreadMgr>) -> HRESULT =
                std::mem::transmute(proc);
            get(&mut manager).is_ok()
        };
        let manager = manager.filter(|_| available);
        let thread_focus = manager.as_ref().and_then(|m| m.IsThreadFocus().ok())
            .map(|value| if value.as_bool() { "yes" } else { "no" }).unwrap_or("unknown");
        let document = manager.as_ref().and_then(|m| m.GetFocus().ok());
        let context = document.as_ref().and_then(|d| d.GetTop().ok());
        let view = context.as_ref().and_then(|c| c.GetActiveView().ok());
        let view_window = match view.and_then(|v| v.GetWnd().ok()) {
            Some(window) if window.0 == hwnd => "owned",
            Some(window) if window.0.is_null() => "none",
            Some(_) => "other",
            None => "unknown",
        };
        let status = context.as_ref().and_then(|c| c.GetStatus().ok());
        let readonly = status.map(|s| if s.dwDynamicFlags & TS_SD_READONLY != 0 {"yes"} else {"no"}).unwrap_or("unknown");
        let transitory = status.map(|s| if s.dwStaticFlags & TS_SS_TRANSITORY != 0 {"yes"} else {"no"}).unwrap_or("unknown");
        if GetFocus() != hwnd || GetForegroundWindow() != hwnd { return; }
        eprintln!("Alera GPUI TSF: context manager={} thread_focus={thread_focus} document={} context={} view={view_window} readonly={readonly} transitory={transitory}",
            manager.is_some(), document.is_some(), context.is_some());
    }
}

#[cfg(not(windows))]
pub(crate) fn trace_isolated_context() {}

// A fixed vocabulary deliberately contains neither key codes nor input text.
// This is an observation of the HWND boundary, not another text input path.
#[cfg(any(windows, test))]
fn native_ime_message_class(message: u32, wparam: usize, lparam: isize) -> Option<&'static str> {
    Some(match message {
        0x0100 | 0x0104 => match wparam {
            0xe5 => "keydown-process",
            0xe7 => "keydown-packet",
            _ => "keydown-other",
        },
        0x0102 => if (0x20..=0x7e).contains(&wparam) {
            "char-ascii"
        } else if matches!(wparam, 0x3400..=0x9fff | 0xf900..=0xfaff) {
            "char-han"
        } else if matches!(wparam, 0x3100..=0x312f | 0x31a0..=0x31bf | 0x02c7 | 0x02ca | 0x02cb | 0x02d9) {
            "char-bopomofo"
        } else {
            "char-other"
        },
        0x010d => "ime-start",
        0x010e => "ime-end",
        0x010f => match (lparam & 0x0008 != 0, lparam & 0x0800 != 0) {
            (true, true) => "ime-composition-both",
            (true, false) => "ime-composition-preedit",
            (false, true) => "ime-composition-result",
            (false, false) => "ime-composition-other",
        },
        0x0281 => if wparam != 0 { "ime-context-active" } else { "ime-context-inactive" },
        0x0286 => "ime-char",
        _ => return None,
    })
}

#[cfg(windows)]
mod native_message_trace {
    use super::native_ime_message_class;
    use std::{ffi::c_void, io::Write};

    type Hwnd = *mut c_void;
    type SubclassProc = unsafe extern "system" fn(Hwnd, u32, usize, isize, usize, usize) -> isize;
    const TRACE_ID: usize = 0x414c_494d;

    #[link(name = "user32")]
    extern "system" {
        fn GetFocus() -> Hwnd;
        fn GetForegroundWindow() -> Hwnd;
    }

    #[link(name = "comctl32")]
    extern "system" {
        fn SetWindowSubclass(hwnd: Hwnd, callback: SubclassProc, id: usize, data: usize) -> i32;
        fn GetWindowSubclass(hwnd: Hwnd, callback: SubclassProc, id: usize, data: *mut usize) -> i32;
        fn RemoveWindowSubclass(hwnd: Hwnd, callback: SubclassProc, id: usize) -> i32;
        fn DefSubclassProc(hwnd: Hwnd, message: u32, wparam: usize, lparam: isize) -> isize;
    }

    unsafe extern "system" fn observe(
        hwnd: Hwnd, message: u32, wparam: usize, lparam: isize, _: usize, _: usize,
    ) -> isize {
        // WM_NCDESTROY: detach even after focus has moved. There is no
        // allocated callback state, and every message is forwarded intact.
        if message == 0x0082 {
            let _ = unsafe { RemoveWindowSubclass(hwnd, observe, TRACE_ID) };
        } else if unsafe { GetFocus() == hwnd && GetForegroundWindow() == hwnd } {
            if let Some(class) = native_ime_message_class(message, wparam, lparam) {
                let _ = writeln!(std::io::stderr().lock(), "Alera GPUI TSF: native-message class={class}");
            }
        }
        unsafe { DefSubclassProc(hwnd, message, wparam, lparam) }
    }

    pub(super) fn install() {
        // Never install for ordinary sessions, even with the general TSF
        // trace flag. The isolated input fixture must explicitly opt in too.
        if std::env::var_os("ALERA_GPUI_TSF_TRACE").is_none()
            || std::env::var_os("ALERA_GPUI_ISOLATED_INPUT_MARKER").is_none()
        {
            return;
        }
        // GetFocus returns the HWND owned by this UI thread. Require that
        // exact HWND to also be foreground; never attach to another process.
        unsafe {
            let hwnd = GetFocus();
            if hwnd.is_null() || hwnd != GetForegroundWindow() {
                return;
            }
            let mut data = 0usize;
            if GetWindowSubclass(hwnd, observe, TRACE_ID, &mut data) != 0 {
                return;
            }
            if SetWindowSubclass(hwnd, observe, TRACE_ID, 0) != 0 {
                let _ = writeln!(std::io::stderr().lock(), "Alera GPUI TSF: native-message observer=installed");
            }
        }
    }
}

pub(crate) fn install_isolated_message_trace() {
    #[cfg(windows)]
    native_message_trace::install();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn native_message_classes_do_not_expose_raw_input() {
        assert_eq!(native_ime_message_class(0x0100, 0xe5, 0), Some("keydown-process"));
        assert_eq!(native_ime_message_class(0x0100, 0x53, 0), Some("keydown-other"));
        assert_eq!(native_ime_message_class(0x0102, 0x73, 0), Some("char-ascii"));
        assert_eq!(native_ime_message_class(0x0102, 0x310b, 0), Some("char-bopomofo"));
        assert_eq!(native_ime_message_class(0x0102, 0x4f60, 0), Some("char-han"));
        assert_eq!(native_ime_message_class(0x010f, 0, 0x0008), Some("ime-composition-preedit"));
        assert_eq!(native_ime_message_class(0x010f, 0, 0x0800), Some("ime-composition-result"));
        assert_eq!(native_ime_message_class(0x010f, 0, 0x0808), Some("ime-composition-both"));
        assert_eq!(native_ime_message_class(0x000f, 0, 0), None);
    }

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
