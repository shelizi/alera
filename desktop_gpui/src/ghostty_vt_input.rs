//! Ghostty native input encoders. Only return owned bytes; the caller is
//! responsible for IME deduplication, user confirmation and authenticated PTY
//! routing. These routines never install clipboard or write_pty callbacks.
use super::{check, handle, GhosttyError, GhosttyVt, Handle};
use std::ffi::{c_char, c_int, c_void};
use std::ptr::{self, NonNull};

const MAX_INPUT_BYTES: usize = 4096;
const OUT_OF_SPACE: c_int = -3;

#[repr(C)]
struct NativeString {
    ptr: *const u8,
    len: usize,
}

#[repr(C)]
struct NativePosition {
    x: f32,
    y: f32,
}

#[repr(C)]
struct NativeMouseSize {
    size: usize,
    screen_width: u32,
    screen_height: u32,
    cell_width: u32,
    cell_height: u32,
    padding_top: u32,
    padding_bottom: u32,
    padding_right: u32,
    padding_left: u32,
}

extern "C" {
    fn ghostty_key_encoder_new(allocator: *const c_void, out: *mut Handle) -> c_int;
    fn ghostty_key_encoder_free(encoder: Handle);
    fn ghostty_key_encoder_set_from_terminal(encoder: Handle, terminal: Handle) -> c_int;
    fn ghostty_key_encoder_encode(
        encoder: Handle,
        event: Handle,
        buf: *mut u8,
        len: usize,
        written: *mut usize,
    ) -> c_int;
    fn ghostty_key_event_new(allocator: *const c_void, out: *mut Handle) -> c_int;
    fn ghostty_key_event_free(event: Handle);
    fn ghostty_key_event_set_action(event: Handle, action: c_int) -> c_int;
    fn ghostty_key_event_set_key(event: Handle, key: c_int) -> c_int;
    fn ghostty_key_event_set_mods(event: Handle, mods: u16) -> c_int;
    fn ghostty_key_event_set_consumed_mods(event: Handle, mods: u16) -> c_int;
    fn ghostty_key_event_set_utf8(event: Handle, text: NativeString) -> c_int;
    fn ghostty_key_event_set_unshifted_codepoint(event: Handle, codepoint: u32) -> c_int;
    fn ghostty_mouse_encoder_new(allocator: *const c_void, out: *mut Handle) -> c_int;
    fn ghostty_mouse_encoder_free(encoder: Handle);
    fn ghostty_mouse_encoder_set_from_terminal(encoder: Handle, terminal: Handle) -> c_int;
    fn ghostty_mouse_encoder_set(encoder: Handle, option: c_int, value: *const c_void) -> c_int;
    fn ghostty_mouse_encoder_encode(
        encoder: Handle,
        event: Handle,
        buf: *mut u8,
        len: usize,
        written: *mut usize,
    ) -> c_int;
    fn ghostty_mouse_event_new(allocator: *const c_void, out: *mut Handle) -> c_int;
    fn ghostty_mouse_event_free(event: Handle);
    fn ghostty_mouse_event_set_action(event: Handle, action: c_int) -> c_int;
    fn ghostty_mouse_event_set_button(event: Handle, button: c_int) -> c_int;
    fn ghostty_mouse_event_set_mods(event: Handle, mods: u16) -> c_int;
    fn ghostty_mouse_event_set_position(event: Handle, position: NativePosition) -> c_int;
    fn ghostty_focus_encode(event: c_int, buf: *mut u8, len: usize, written: *mut usize) -> c_int;
    fn ghostty_paste_is_safe(data: *const c_char, len: usize) -> bool;
    fn ghostty_paste_encode(
        data: *mut c_char,
        len: usize,
        bracketed: bool,
        buf: *mut u8,
        cap: usize,
        written: *mut usize,
    ) -> c_int;
}

struct OwnedHandle {
    value: NonNull<c_void>,
    free: unsafe extern "C" fn(Handle),
}

impl OwnedHandle {
    fn new(
        operation: &'static str,
        create: unsafe extern "C" fn(*const c_void, *mut Handle) -> c_int,
        free: unsafe extern "C" fn(Handle),
    ) -> Result<Self, GhosttyError> {
        let mut value = ptr::null_mut();
        check(operation, unsafe { create(ptr::null(), &mut value) })?;
        Ok(Self {
            value: handle(operation, value)?,
            free,
        })
    }
    fn raw(&self) -> Handle {
        self.value.as_ptr()
    }
}
impl Drop for OwnedHandle {
    fn drop(&mut self) {
        unsafe { (self.free)(self.raw()) };
    }
}

pub(super) struct InputEncoders {
    key: OwnedHandle,
    mouse: OwnedHandle,
}
impl InputEncoders {
    fn new() -> Result<Self, GhosttyError> {
        let key = OwnedHandle::new(
            "key_encoder_new",
            ghostty_key_encoder_new,
            ghostty_key_encoder_free,
        )?;
        let mouse = OwnedHandle::new(
            "mouse_encoder_new",
            ghostty_mouse_encoder_new,
            ghostty_mouse_encoder_free,
        )?;
        check("mouse_track_last_cell", unsafe {
            ghostty_mouse_encoder_set(mouse.raw(), 5, ptr::from_ref(&true).cast())
        })?;
        Ok(Self { key, mouse })
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct GhosttyModifiers {
    pub shift: bool,
    pub control: bool,
    pub alt: bool,
    pub super_key: bool,
    pub caps_lock: bool,
    pub num_lock: bool,
}
impl GhosttyModifiers {
    fn bits(self) -> u16 {
        u16::from(self.shift)
            | u16::from(self.control) << 1
            | u16::from(self.alt) << 2
            | u16::from(self.super_key) << 3
            | u16::from(self.caps_lock) << 4
            | u16::from(self.num_lock) << 5
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(i32)]
pub enum GhosttyKeyAction {
    Release = 0,
    Press = 1,
    Repeat = 2,
}

/// Physical key code, validated against key/event.h for the pinned ABI.
/// Do not derive a physical key from localized IME commit text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GhosttyKey(c_int);
impl GhosttyKey {
    pub const UNIDENTIFIED: Self = Self(0);
    pub const ENTER: Self = Self(58);
    pub const ESCAPE: Self = Self(120);
    pub const UP: Self = Self(78);
    pub const DOWN: Self = Self(75);
    pub const LEFT: Self = Self(76);
    pub const RIGHT: Self = Self(77);
    pub fn from_name(name: &str) -> Option<Self> {
        let lower = name.to_ascii_lowercase();
        let code = match lower.as_str() {
            "enter" | "return" => 58,
            "backspace" => 53,
            "tab" => 64,
            "escape" | "esc" => 120,
            "space" | " " => 63,
            "up" | "arrowup" => 78,
            "down" | "arrowdown" => 75,
            "left" | "arrowleft" => 76,
            "right" | "arrowright" => 77,
            "home" => 71,
            "end" => 69,
            "insert" => 72,
            "delete" => 68,
            "pageup" => 74,
            "pagedown" => 73,
            "shift" | "shiftleft" => 61,
            "shiftright" => 62,
            "ctrl" | "control" | "controlleft" => 56,
            "controlright" => 57,
            "alt" | "altleft" => 51,
            "altright" => 52,
            "meta" | "metaleft" | "super" => 59,
            "metaright" => 60,
            "capslock" => 54,
            "numlock" => 79,
            "`" => 1,
            "\\" => 2,
            "[" => 3,
            "]" => 4,
            "," => 5,
            "=" => 16,
            "-" => 46,
            "." => 47,
            "'" => 48,
            ";" => 49,
            "/" => 50,
            _ if lower.len() == 1 && lower.as_bytes()[0].is_ascii_lowercase() => {
                20 + c_int::from(lower.as_bytes()[0] - b'a')
            }
            _ if lower.len() == 1 && lower.as_bytes()[0].is_ascii_digit() => {
                6 + c_int::from(lower.as_bytes()[0] - b'0')
            }
            _ if lower.starts_with('f') => {
                let n = lower[1..].parse::<i32>().ok()?;
                if !(1..=12).contains(&n) {
                    return None;
                }
                120 + n
            }
            _ if lower.starts_with("numpad") => match &lower[6..] {
                "enter" => 97,
                "add" => 90,
                "subtract" => 107,
                "multiply" => 104,
                "divide" => 96,
                "decimal" => 95,
                s if s.len() == 1 && s.as_bytes()[0].is_ascii_digit() => {
                    80 + c_int::from(s.as_bytes()[0] - b'0')
                }
                _ => return None,
            },
            _ => return None,
        };
        Some(Self(code))
    }
}

#[derive(Debug, Clone, Copy)]
pub struct GhosttyKeyInput<'a> {
    pub key: GhosttyKey,
    pub action: GhosttyKeyAction,
    pub modifiers: GhosttyModifiers,
    pub consumed_modifiers: GhosttyModifiers,
    /// Printable text before Ctrl/Meta transforms. Borrowed until event free.
    pub text: &'a str,
    pub unshifted: Option<char>,
    pub composing: bool,
}
impl<'a> GhosttyKeyInput<'a> {
    pub fn press(key: GhosttyKey, text: &'a str) -> Self {
        Self {
            key,
            action: GhosttyKeyAction::Press,
            modifiers: Default::default(),
            consumed_modifiers: Default::default(),
            text,
            unshifted: None,
            composing: false,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(i32)]
pub enum GhosttyMouseAction {
    Press = 0,
    Release = 1,
    Motion = 2,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(i32)]
pub enum GhosttyMouseButton {
    Left = 1,
    Right = 2,
    Middle = 3,
    WheelUp = 4,
    WheelDown = 5,
    WheelLeft = 6,
    WheelRight = 7,
}

#[derive(Debug, Clone, Copy)]
pub struct GhosttyMouseGeometry {
    pub cell_width: u32,
    pub cell_height: u32,
    pub padding_top: u32,
    pub padding_bottom: u32,
    pub padding_right: u32,
    pub padding_left: u32,
}

#[derive(Debug, Clone, Copy)]
pub struct GhosttyMouseInput {
    pub action: GhosttyMouseAction,
    pub button: Option<GhosttyMouseButton>,
    pub modifiers: GhosttyModifiers,
    pub x: f32,
    pub y: f32,
    pub any_button_pressed: bool,
}

fn encode_bounded(
    operation: &'static str,
    mut encode: impl FnMut(*mut u8, usize, *mut usize) -> c_int,
) -> Result<Vec<u8>, GhosttyError> {
    let mut small = [0u8; 128];
    let mut written = 0usize;
    let code = encode(small.as_mut_ptr(), small.len(), &mut written);
    if code == OUT_OF_SPACE {
        if written <= small.len() || written > MAX_INPUT_BYTES {
            return Err(GhosttyError::InvalidInput);
        }
        let mut buf = vec![0; written];
        check(operation, encode(buf.as_mut_ptr(), buf.len(), &mut written))?;
        if written > buf.len() {
            return Err(GhosttyError::InvalidOutput);
        }
        buf.truncate(written);
        Ok(buf)
    } else {
        check(operation, code)?;
        Ok(small
            .get(..written)
            .ok_or(GhosttyError::InvalidOutput)?
            .to_vec())
    }
}

impl GhosttyVt {
    fn encoders(&mut self) -> Result<&InputEncoders, GhosttyError> {
        if self.input.is_none() {
            self.input = Some(InputEncoders::new()?);
        }
        Ok(self.input.as_ref().unwrap())
    }

    /// Do not send composition/preedit keystrokes. Committed IME text remains
    /// on the existing native text input/commit gate, not this raw key path.
    pub fn encode_key(&mut self, input: GhosttyKeyInput<'_>) -> Result<Vec<u8>, GhosttyError> {
        if input.composing {
            return Ok(Vec::new());
        }
        if input.text.len() > 128
            || input
                .text
                .chars()
                .any(|c| c.is_control() || ('\u{f700}'..='\u{f8ff}').contains(&c))
        {
            return Err(GhosttyError::InvalidInput);
        }
        if input.consumed_modifiers.bits() & !input.modifiers.bits() != 0 {
            return Err(GhosttyError::InvalidInput);
        }
        let terminal = self.terminal.as_ptr();
        let encoder = self.encoders()?.key.raw();
        check("key_sync_modes", unsafe {
            ghostty_key_encoder_set_from_terminal(encoder, terminal)
        })?;
        // Drop this event before the borrowed input text leaves scope.
        let event = OwnedHandle::new(
            "key_event_new",
            ghostty_key_event_new,
            ghostty_key_event_free,
        )?;
        let raw = event.raw();
        unsafe {
            check(
                "key_action",
                ghostty_key_event_set_action(raw, input.action as c_int),
            )?;
            check("key_code", ghostty_key_event_set_key(raw, input.key.0))?;
            check(
                "key_mods",
                ghostty_key_event_set_mods(raw, input.modifiers.bits()),
            )?;
            check(
                "key_consumed_mods",
                ghostty_key_event_set_consumed_mods(raw, input.consumed_modifiers.bits()),
            )?;
            check(
                "key_text",
                ghostty_key_event_set_utf8(
                    raw,
                    NativeString {
                        ptr: input.text.as_ptr(),
                        len: input.text.len(),
                    },
                ),
            )?;
            if let Some(c) = input.unshifted {
                check(
                    "key_unshifted",
                    ghostty_key_event_set_unshifted_codepoint(raw, u32::from(c)),
                )?;
            }
        }
        encode_bounded("key_encode", |buf, len, written| unsafe {
            ghostty_key_encoder_encode(encoder, raw, buf, len, written)
        })
    }

    /// Native mouse protocols are used only when the live screen requests
    /// mouse reporting. GPUI must separately choose selection vs reporting.
    /// Pixel coordinates include padding and use the same scale as geometry.
    pub fn encode_mouse(
        &mut self,
        geometry: GhosttyMouseGeometry,
        input: GhosttyMouseInput,
    ) -> Result<Vec<u8>, GhosttyError> {
        if !self.modes()?.mouse_tracking || self.scrollback()?.offset != 0 {
            return Ok(Vec::new());
        }
        if geometry.cell_width == 0
            || geometry.cell_height == 0
            || !input.x.is_finite()
            || !input.y.is_finite()
            || (input.action != GhosttyMouseAction::Motion && input.button.is_none())
        {
            return Err(GhosttyError::InvalidInput);
        }
        let width = u32::from(self.cols)
            .checked_mul(geometry.cell_width)
            .and_then(|v| v.checked_add(geometry.padding_left))
            .and_then(|v| v.checked_add(geometry.padding_right))
            .ok_or(GhosttyError::InvalidInput)?;
        let height = u32::from(self.rows)
            .checked_mul(geometry.cell_height)
            .and_then(|v| v.checked_add(geometry.padding_top))
            .and_then(|v| v.checked_add(geometry.padding_bottom))
            .ok_or(GhosttyError::InvalidInput)?;
        if width > 1_000_000
            || height > 1_000_000
            || input.x < 0.0
            || input.y < 0.0
            || input.x >= width as f32
            || input.y >= height as f32
        {
            return Ok(Vec::new());
        }
        let size = NativeMouseSize {
            size: std::mem::size_of::<NativeMouseSize>(),
            screen_width: width,
            screen_height: height,
            cell_width: geometry.cell_width,
            cell_height: geometry.cell_height,
            padding_top: geometry.padding_top,
            padding_bottom: geometry.padding_bottom,
            padding_right: geometry.padding_right,
            padding_left: geometry.padding_left,
        };
        let terminal = self.terminal.as_ptr();
        let encoder = self.encoders()?.mouse.raw();
        unsafe {
            check(
                "mouse_sync_modes",
                ghostty_mouse_encoder_set_from_terminal(encoder, terminal),
            )?;
            check(
                "mouse_size",
                ghostty_mouse_encoder_set(encoder, 3, ptr::from_ref(&size).cast()),
            )?;
            check(
                "mouse_pressed",
                ghostty_mouse_encoder_set(
                    encoder,
                    4,
                    ptr::from_ref(&input.any_button_pressed).cast(),
                ),
            )?;
        }
        let event = OwnedHandle::new(
            "mouse_event_new",
            ghostty_mouse_event_new,
            ghostty_mouse_event_free,
        )?;
        let raw = event.raw();
        unsafe {
            check(
                "mouse_action",
                ghostty_mouse_event_set_action(raw, input.action as c_int),
            )?;
            if let Some(button) = input.button {
                check(
                    "mouse_button",
                    ghostty_mouse_event_set_button(raw, button as c_int),
                )?;
            }
            check(
                "mouse_mods",
                ghostty_mouse_event_set_mods(raw, input.modifiers.bits()),
            )?;
            check(
                "mouse_position",
                ghostty_mouse_event_set_position(
                    raw,
                    NativePosition {
                        x: input.x,
                        y: input.y,
                    },
                ),
            )?;
        }
        // Mouse reports are short; the persistent encoder tracks motion cells.
        let mut buf = [0u8; 128];
        let mut written = 0;
        check("mouse_encode", unsafe {
            ghostty_mouse_encoder_encode(encoder, raw, buf.as_mut_ptr(), buf.len(), &mut written)
        })?;
        Ok(buf
            .get(..written)
            .ok_or(GhosttyError::InvalidOutput)?
            .to_vec())
    }

    pub fn encode_focus(&self, focused: bool) -> Result<Vec<u8>, GhosttyError> {
        if !self.modes()?.focus_reporting {
            return Ok(Vec::new());
        }
        encode_bounded("focus_encode", |buf, len, written| unsafe {
            ghostty_focus_encode(if focused { 0 } else { 1 }, buf, len, written)
        })
    }

    /// Clipboard paste requires explicit caller confirmation for unsafe
    /// multiline/unbracketed input or a forged bracketed-paste terminator.
    /// Even confirmed data is sanitized by Ghostty, and the existing Host
    /// payload budget is enforced. No clipboard is read by this routine.
    pub fn encode_paste(&self, text: &str, allow_unsafe: bool) -> Result<Vec<u8>, GhosttyError> {
        if text.is_empty() {
            return Ok(Vec::new());
        }
        if text.len() > MAX_INPUT_BYTES || text.contains('\0') {
            return Err(GhosttyError::InvalidInput);
        }
        let bracketed = self.modes()?.bracketed_paste;
        let safe = unsafe { ghostty_paste_is_safe(text.as_ptr().cast(), text.len()) };
        if !allow_unsafe && !safe && (!bracketed || text.contains("\x1b[201~")) {
            return Err(GhosttyError::PasteConfirmationRequired);
        }
        if text.len() + if bracketed { 12 } else { 0 } > MAX_INPUT_BYTES {
            return Err(GhosttyError::InvalidInput);
        }
        let mut data = text.as_bytes().to_vec();
        encode_bounded("paste_encode", |buf, len, written| unsafe {
            ghostty_paste_encode(
                data.as_mut_ptr().cast(),
                data.len(),
                bracketed,
                buf,
                len,
                written,
            )
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn key(name: &str) -> GhosttyKey {
        GhosttyKey::from_name(name).unwrap()
    }

    #[test]
    fn ghostty_key_encoding_tracks_modes_and_control_c() {
        let mut vt = GhosttyVt::new(5, 40).unwrap();
        assert_eq!(
            vt.encode_key(GhosttyKeyInput::press(GhosttyKey::UP, ""))
                .unwrap(),
            b"\x1b[A"
        );
        vt.feed(b"\x1b[?1h");
        assert_eq!(
            vt.encode_key(GhosttyKeyInput::press(GhosttyKey::UP, ""))
                .unwrap(),
            b"\x1bOA"
        );
        assert_eq!(
            vt.encode_key(GhosttyKeyInput::press(GhosttyKey::ENTER, ""))
                .unwrap(),
            b"\r"
        );
        let mut ctrl = GhosttyKeyInput::press(key("c"), "c");
        ctrl.modifiers.control = true;
        ctrl.unshifted = Some('c');
        assert_eq!(vt.encode_key(ctrl).unwrap(), b"\x03");
        let mut shift = GhosttyKeyInput::press(key("tab"), "");
        shift.modifiers.shift = true;
        assert_eq!(vt.encode_key(shift).unwrap(), b"\x1b[Z");
    }

    #[test]
    fn ghostty_key_composition_and_utf8_are_not_double_sent() {
        let mut vt = GhosttyVt::new(5, 40).unwrap();
        let mut composing = GhosttyKeyInput::press(key("a"), "a");
        composing.composing = true;
        assert!(vt.encode_key(composing).unwrap().is_empty());
        assert_eq!(
            vt.encode_key(GhosttyKeyInput::press(key("a"), "a"))
                .unwrap(),
            b"a"
        );
        let mut released = GhosttyKeyInput::press(key("a"), "a");
        released.action = GhosttyKeyAction::Release;
        assert!(vt.encode_key(released).unwrap().is_empty());
        assert!(vt
            .encode_key(GhosttyKeyInput::press(key("a"), "\x1b"))
            .is_err());
        assert!(GhosttyKey::from_name("unknown-key").is_none());
    }

    #[test]
    fn ghostty_kitty_keyboard_release_and_repeat_follow_terminal_flags() {
        let mut vt = GhosttyVt::new(5, 40).unwrap();
        vt.feed(b"\x1b[>3u");
        assert_eq!(vt.modes().unwrap().kitty_keyboard_flags & 3, 3);
        let mut k = GhosttyKeyInput::press(GhosttyKey::ESCAPE, "");
        k.action = GhosttyKeyAction::Release;
        assert_eq!(vt.encode_key(k).unwrap(), b"\x1b[27;1:3u");
        k.action = GhosttyKeyAction::Repeat;
        assert_eq!(vt.encode_key(k).unwrap(), b"\x1b[27;1:2u");
    }

    #[test]
    fn ghostty_paste_confirmation_and_focus_encoding() {
        let mut vt = GhosttyVt::new(5, 40).unwrap();
        assert!(vt.encode_focus(true).unwrap().is_empty());
        assert_eq!(
            vt.encode_paste("one\ntwo", false),
            Err(GhosttyError::PasteConfirmationRequired)
        );
        assert_eq!(vt.encode_paste("one\ntwo", true).unwrap(), b"one\rtwo");
        vt.feed(b"\x1b[?2004h\x1b[?1004h");
        assert_eq!(
            vt.encode_paste("中文\nOK", false).unwrap(),
            "\x1b[200~中文\nOK\x1b[201~".as_bytes()
        );
        assert_eq!(vt.encode_focus(true).unwrap(), b"\x1b[I");
        assert_eq!(vt.encode_focus(false).unwrap(), b"\x1b[O");
        assert_eq!(
            vt.encode_paste("bad\x1b[201~", false),
            Err(GhosttyError::PasteConfirmationRequired)
        );
        let safe = vt.encode_paste("bad\x1b[201~", true).unwrap();
        assert_eq!(safe.windows(6).filter(|s| *s == b"\x1b[201~").count(), 1);
    }

    #[test]
    fn ghostty_sgr_mouse_coordinates_and_same_cell_motion() {
        let mut vt = GhosttyVt::new(5, 40).unwrap();
        let geometry = GhosttyMouseGeometry {
            cell_width: 8,
            cell_height: 16,
            padding_left: 4,
            padding_right: 4,
            padding_top: 8,
            padding_bottom: 8,
        };
        let mut input = GhosttyMouseInput {
            action: GhosttyMouseAction::Press,
            button: Some(GhosttyMouseButton::Left),
            modifiers: Default::default(),
            x: 13.0,
            y: 25.0,
            any_button_pressed: true,
        };
        assert!(vt.encode_mouse(geometry, input).unwrap().is_empty());
        vt.feed(b"\x1b[?1002h\x1b[?1006h");
        assert_eq!(vt.encode_mouse(geometry, input).unwrap(), b"\x1b[<0;2;2M");
        input.action = GhosttyMouseAction::Motion;
        assert!(vt.encode_mouse(geometry, input).unwrap().is_empty());
        input.x = 21.0;
        assert_eq!(vt.encode_mouse(geometry, input).unwrap(), b"\x1b[<32;3;2M");
        input.action = GhosttyMouseAction::Release;
        input.any_button_pressed = false;
        assert_eq!(vt.encode_mouse(geometry, input).unwrap(), b"\x1b[<0;3;2m");
        vt.feed(b"\x1b[?1002l");
        assert!(vt.encode_mouse(geometry, input).unwrap().is_empty());
    }
}
