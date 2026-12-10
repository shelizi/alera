//! Opt-in libghostty-vt 1.0.2 ABI adapter for the native terminal migration.
//! Owns only VT state. No PTY, host session, clipboard or external effects.
//! Keep the adapter thread-confined until the engine's threading contract is
//! explicitly verified. The live VtScreen still uses Alacritty during the experiment.

use std::ffi::{c_char, c_int, c_void, CStr};
use std::marker::PhantomData;
use std::ptr::{self, NonNull};
use std::rc::Rc;

#[path = "ghostty_vt_render.rs"]
mod render;
pub use render::{CellWidth, GhosttyCell, GhosttyFrame, GhosttyRow};
#[path = "ghostty_vt_grid.rs"]
mod grid;
#[path = "ghostty_vt_snapshot.rs"]
mod snapshot;
pub use snapshot::{GhosttyRestoreProgress, GhosttySnapshot, GhosttySnapshotRestore};
#[path = "ghostty_vt_input.rs"]
mod input;
pub use input::{
    GhosttyKey, GhosttyKeyAction, GhosttyKeyInput, GhosttyModifiers, GhosttyMouseAction,
    GhosttyMouseButton, GhosttyMouseGeometry, GhosttyMouseInput,
};
#[path = "ghostty_vt_selection.rs"]
mod selection;
pub use selection::{GhosttySelectionBounds, GhosttySelectionPoint};
#[path = "ghostty_vt_history.rs"]
mod history;
pub use history::{GhosttyModes, GhosttyScrollback, GhosttySearchProgress, ScrollbackLimits};

pub const REQUIRED_VERSION: &str = "1.0.2";
type Handle = *mut c_void;

#[link(name = "ghostty-vt")]
extern "C" {
    fn ghostty_version() -> *const c_char;
    fn ghostty_terminal_new(
        allocator: *const c_void,
        terminal: *mut Handle,
        cols: u16,
        rows: u16,
    ) -> c_int;
    fn ghostty_terminal_free(terminal: Handle);
    fn ghostty_terminal_reset(terminal: Handle);
    fn ghostty_terminal_set(terminal: Handle, option: c_int, value: *const c_void) -> c_int;
    fn ghostty_terminal_vt_write(terminal: Handle, data: *const u8, len: usize);
    fn ghostty_terminal_resize(
        terminal: Handle,
        cols: u16,
        rows: u16,
        cell_width_px: u32,
        cell_height_px: u32,
    ) -> c_int;
    fn ghostty_formatter_terminal_new(
        allocator: *const c_void,
        formatter: *mut Handle,
        terminal: Handle,
    ) -> c_int;
    fn ghostty_formatter_free(formatter: Handle);
    fn ghostty_formatter_format_alloc(
        formatter: Handle,
        allocator: *const c_void,
        out_ptr: *mut *mut u8,
        out_len: *mut usize,
    ) -> c_int;
    fn ghostty_free(allocator: *const c_void, ptr: *mut u8, len: usize);
}

#[derive(Debug, PartialEq, Eq)]
pub enum GhosttyError {
    UnsupportedVersion(String),
    InvalidSize,
    InvalidSearchQuery,
    InvalidSelection,
    SelectionTooLarge,
    InvalidInput,
    PasteConfirmationRequired,
    InvalidSnapshot,
    SnapshotTooLarge,
    SnapshotNotReady,
    SearchNotReady,
    Native {
        operation: &'static str,
        code: c_int,
    },
    NullHandle(&'static str),
    InvalidOutput,
}

impl std::fmt::Display for GhosttyError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{self:?}")
    }
}

impl std::error::Error for GhosttyError {}

fn check(operation: &'static str, code: c_int) -> Result<(), GhosttyError> {
    if code == 0 {
        Ok(())
    } else {
        Err(GhosttyError::Native { operation, code })
    }
}

fn handle(operation: &'static str, value: Handle) -> Result<NonNull<c_void>, GhosttyError> {
    NonNull::new(value).ok_or(GhosttyError::NullHandle(operation))
}

pub fn library_version() -> Result<String, GhosttyError> {
    // The library owns this NUL-terminated string for its loaded lifetime.
    let version = unsafe { ghostty_version() };
    if version.is_null() {
        return Err(GhosttyError::NullHandle("version"));
    }
    Ok(unsafe { CStr::from_ptr(version) }
        .to_string_lossy()
        .into_owned())
}

pub struct GhosttyVt {
    terminal: NonNull<c_void>,
    rows: u16,
    cols: u16,
    renderer: Option<render::RenderReader>,
    search: Option<history::SearchReader>,
    input: Option<input::InputEncoders>,
    content_revision: u64,
    // No implicit sharing or transfer across the terminal's owner thread.
    _thread_confined: PhantomData<Rc<()>>,
}

struct Formatter(NonNull<c_void>);
impl Drop for Formatter {
    fn drop(&mut self) {
        unsafe { ghostty_formatter_free(self.0.as_ptr()) };
    }
}

struct FormattedBytes {
    ptr: *mut u8,
    len: usize,
}
impl Drop for FormattedBytes {
    fn drop(&mut self) {
        unsafe { ghostty_free(ptr::null(), self.ptr, self.len) };
    }
}

impl GhosttyVt {
    pub fn new(rows: u16, cols: u16) -> Result<Self, GhosttyError> {
        if !(5..=200).contains(&rows) || !(20..=512).contains(&cols) {
            return Err(GhosttyError::InvalidSize);
        }
        let version = library_version()?;
        if version != REQUIRED_VERSION {
            return Err(GhosttyError::UnsupportedVersion(version));
        }
        let mut terminal = ptr::null_mut();
        // Default allocator. The handle is exclusively owned until Drop.
        check("terminal_new", unsafe {
            ghostty_terminal_new(ptr::null(), &mut terminal, cols, rows)
        })?;
        let mut vt = Self {
            terminal: handle("terminal_new", terminal)?,
            rows,
            cols,
            renderer: None,
            search: None,
            input: None,
            content_revision: history::next_revision(),
            _thread_confined: PhantomData,
        };
        vt.configure_scrollback(ScrollbackLimits::default())?;
        vt.enable_snapshot_continuation()?;
        Ok(vt)
    }

    /// Update default colors without emitting PTY escape sequences.
    /// OSC application overrides remain distinct from these defaults.
    pub fn set_palette(
        &mut self,
        foreground: [u8; 3],
        background: [u8; 3],
        cursor: [u8; 3],
        palette: &[[u8; 3]; 256],
    ) -> Result<(), GhosttyError> {
        for (option, rgb) in [(12, foreground), (13, background), (14, cursor)] {
            check("terminal_set_color", unsafe {
                ghostty_terminal_set(self.terminal.as_ptr(), option, rgb.as_ptr().cast())
            })?;
        }
        check("terminal_set_palette", unsafe {
            ghostty_terminal_set(self.terminal.as_ptr(), 15, palette.as_ptr().cast())
        })
    }

    pub fn dimensions(&self) -> (u16, u16) {
        (self.rows, self.cols)
    }

    pub fn feed(&mut self, bytes: &[u8]) {
        if !bytes.is_empty() {
            self.invalidate_search();
            // Accept raw byte chunks, including split UTF-8 and escape sequences.
            unsafe {
                ghostty_terminal_vt_write(self.terminal.as_ptr(), bytes.as_ptr(), bytes.len())
            };
        }
    }

    pub fn resize(
        &mut self,
        rows: u16,
        cols: u16,
        cell_width_px: u32,
        cell_height_px: u32,
    ) -> Result<(), GhosttyError> {
        if !(5..=200).contains(&rows)
            || !(20..=512).contains(&cols)
            || cell_width_px == 0
            || cell_height_px == 0
        {
            return Err(GhosttyError::InvalidSize);
        }
        check("terminal_resize", unsafe {
            ghostty_terminal_resize(
                self.terminal.as_ptr(),
                cols,
                rows,
                cell_width_px,
                cell_height_px,
            )
        })?;
        self.rows = rows;
        self.cols = cols;
        self.invalidate_search();
        Ok(())
    }

    pub fn reset(&mut self) {
        self.invalidate_search();
        self.input = None;
        unsafe { ghostty_terminal_reset(self.terminal.as_ptr()) };
    }

    /// Capture physical viewport cells in owned Rust data; never borrow a
    /// pointer across updates. The caller can map this to the GPUI renderer.
    pub fn render_frame(&mut self) -> Result<GhosttyFrame, GhosttyError> {
        if self.renderer.is_none() {
            self.renderer = Some(render::RenderReader::new()?);
        }
        self.renderer
            .as_mut()
            .unwrap()
            .capture(self.terminal.as_ptr(), self.rows, self.cols)
    }

    /// Plain text from the current screen, for parity tests only.
    /// The production renderer will use RenderState, not this formatter.
    pub fn contents(&self) -> Result<String, GhosttyError> {
        let mut formatter = ptr::null_mut();
        check("formatter_new", unsafe {
            ghostty_formatter_terminal_new(ptr::null(), &mut formatter, self.terminal.as_ptr())
        })?;
        let formatter = Formatter(handle("formatter_new", formatter)?);
        let mut bytes = FormattedBytes {
            ptr: ptr::null_mut(),
            len: 0,
        };
        check("formatter_format_alloc", unsafe {
            ghostty_formatter_format_alloc(
                formatter.0.as_ptr(),
                ptr::null(),
                &mut bytes.ptr,
                &mut bytes.len,
            )
        })?;
        if bytes.len == 0 {
            return Ok(String::new());
        }
        if bytes.ptr.is_null() || bytes.len > isize::MAX as usize {
            return Err(GhosttyError::InvalidOutput);
        }
        // Copy before the native buffer is released using its own allocator.
        let slice = unsafe { std::slice::from_raw_parts(bytes.ptr, bytes.len) };
        String::from_utf8(slice.to_vec()).map_err(|_| GhosttyError::InvalidOutput)
    }
}

impl Drop for GhosttyVt {
    fn drop(&mut self) {
        // Release render-state handles before destroying the terminal.
        drop(self.input.take());
        drop(self.search.take());
        drop(self.renderer.take());
        unsafe { ghostty_terminal_free(self.terminal.as_ptr()) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pinned_version_and_geometry() {
        assert_eq!(library_version().unwrap(), REQUIRED_VERSION);
        assert!(matches!(
            GhosttyVt::new(0, 80),
            Err(GhosttyError::InvalidSize)
        ));
        let mut vt = GhosttyVt::new(24, 80).unwrap();
        assert_eq!(vt.dimensions(), (24, 80));
        assert!(vt.resize(0, 100, 8, 16).is_err());
        assert_eq!(vt.dimensions(), (24, 80));
        vt.resize(30, 100, 8, 16).unwrap();
        assert_eq!(vt.dimensions(), (30, 100));
    }

    #[test]
    fn utf8_and_escape_sequences_survive_split_reads() {
        let mut vt = GhosttyVt::new(24, 80).unwrap();
        let input = "hello \x1b[32m中文🙂\x1b[0m";
        for byte in input.as_bytes() {
            vt.feed(std::slice::from_ref(byte));
        }
        assert!(vt.contents().unwrap().contains("hello 中文🙂"));
    }

    #[test]
    fn cursor_overwrite_and_alternate_screen_restore() {
        let mut vt = GhosttyVt::new(24, 80).unwrap();
        vt.feed(b"old\rnew");
        assert!(vt.contents().unwrap().contains("new"));
        assert!(!vt.contents().unwrap().contains("old"));
        vt.feed(b"\x1b[?1049h\x1b[2J\x1b[Halternate");
        assert!(vt.contents().unwrap().contains("alternate"));
        vt.feed(b"\x1b[?1049l");
        assert!(vt.contents().unwrap().contains("new"));
        assert!(!vt.contents().unwrap().contains("alternate"));
        vt.reset();
        assert!(!vt.contents().unwrap().contains("new"));
    }
}
