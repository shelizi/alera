//! Native scrollback, DEC input modes and incremental search. These are
//! experimental engine APIs only, not live GPUI session wiring.
use super::{check, handle, GhosttyError, GhosttyVt, Handle};
use std::ffi::{c_int, c_void};
use std::ptr::{self, NonNull};
use std::sync::atomic::{AtomicU64, Ordering};

const NO_VALUE: c_int = -4;
const MIN_LINES: usize = 100;
const MAX_LINES: usize = 200_000;
const MAX_BYTES: usize = 64 * 1024 * 1024;
const MAX_SEARCH_STEPS: usize = 32;

pub(super) fn next_revision() -> u64 {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    NEXT.fetch_add(1, Ordering::Relaxed)
}

#[repr(C)]
#[derive(Default)]
struct NativeScrollbar {
    total: u64,
    offset: u64,
    len: u64,
}

#[repr(C)]
union ScrollValue {
    delta: isize,
    row: usize,
    padding: [u64; 2],
}

#[repr(C)]
struct ScrollBehavior {
    tag: c_int,
    value: ScrollValue,
}

#[repr(C)]
struct ModeConfig {
    mode: u16,
    value: bool,
}

#[repr(C)]
struct NativeString {
    ptr: *const u8,
    len: usize,
}

extern "C" {
    fn ghostty_terminal_get(terminal: Handle, kind: c_int, value: *mut c_void) -> c_int;
    fn ghostty_terminal_scroll_viewport(terminal: Handle, behavior: ScrollBehavior) -> c_int;
    fn ghostty_search_new(allocator: *const c_void, out: *mut Handle, terminal: Handle) -> c_int;
    fn ghostty_search_free(search: Handle);
    fn ghostty_search_set(search: Handle, option: c_int, value: *const c_void) -> c_int;
    fn ghostty_search_get(search: Handle, kind: c_int, value: *mut c_void) -> c_int;
    fn ghostty_search_feed(search: Handle) -> c_int;
    fn ghostty_search_tick(search: Handle, status: *mut c_int) -> c_int;
    fn ghostty_search_select_next(search: Handle) -> c_int;
    fn ghostty_search_select_prev(search: Handle) -> c_int;
}

/// Ghostty prunes whole pages. Limits are therefore approximate, not a
/// promise to keep exactly this many lines or this many bytes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ScrollbackLimits {
    pub lines: usize,
    pub bytes: usize,
}

impl Default for ScrollbackLimits {
    fn default() -> Self {
        Self {
            lines: 10_000,
            bytes: 32 * 1024 * 1024,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GhosttyScrollback {
    /// Rows preceding the active viewport.
    pub available: usize,
    /// Rows between the displayed viewport and the active viewport (0 = live).
    pub offset: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GhosttyModes {
    pub alternate_screen: bool,
    pub bracketed_paste: bool,
    pub application_cursor_keys: bool,
    pub application_keypad: bool,
    pub mouse_tracking: bool,
    pub focus_reporting: bool,
    pub kitty_keyboard_flags: u8,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct GhosttySearchProgress {
    pub total_matches: usize,
    /// Native ordering: newest first, zero-based.
    pub selected_index: Option<usize>,
    pub complete: bool,
}

impl GhosttyVt {
    /// Both limits apply. Zero bytes explicitly disables and clears history.
    /// Apply the byte ceiling first to avoid a temporarily unbounded buffer.
    pub fn configure_scrollback(&mut self, limits: ScrollbackLimits) -> Result<(), GhosttyError> {
        let bytes = limits.bytes.min(MAX_BYTES);
        let lines = limits.lines.clamp(MIN_LINES, MAX_LINES);
        self.invalidate_search();
        for (option, limit) in [(28, bytes), (29, lines)] {
            check("scrollback_limit", unsafe {
                super::ghostty_terminal_set(
                    self.terminal.as_ptr(),
                    option,
                    ptr::from_ref(&limit).cast(),
                )
            })?;
        }
        Ok(())
    }

    pub fn configured_scrollback(&self) -> Result<ScrollbackLimits, GhosttyError> {
        let mut bytes = 0usize;
        let mut lines = 0usize;
        check("scrollback_bytes", unsafe {
            ghostty_terminal_get(self.terminal.as_ptr(), 34, ptr::from_mut(&mut bytes).cast())
        })?;
        check("scrollback_lines", unsafe {
            ghostty_terminal_get(self.terminal.as_ptr(), 35, ptr::from_mut(&mut lines).cast())
        })?;
        Ok(ScrollbackLimits { bytes, lines })
    }

    pub fn scrollback(&self) -> Result<GhosttyScrollback, GhosttyError> {
        let mut bar = NativeScrollbar::default();
        check("scrollbar", unsafe {
            ghostty_terminal_get(self.terminal.as_ptr(), 9, ptr::from_mut(&mut bar).cast())
        })?;
        let available = bar
            .total
            .checked_sub(bar.len)
            .ok_or(GhosttyError::InvalidOutput)?;
        let offset = available
            .checked_sub(bar.offset)
            .ok_or(GhosttyError::InvalidOutput)?;
        Ok(GhosttyScrollback {
            available: usize::try_from(available).map_err(|_| GhosttyError::InvalidOutput)?,
            offset: usize::try_from(offset).map_err(|_| GhosttyError::InvalidOutput)?,
        })
    }

    pub fn alternate_screen(&self) -> Result<bool, GhosttyError> {
        let mut active: c_int = 0;
        check("active_screen", unsafe {
            ghostty_terminal_get(self.terminal.as_ptr(), 6, ptr::from_mut(&mut active).cast())
        })?;
        match active {
            0 => Ok(false),
            1 => Ok(true),
            _ => Err(GhosttyError::InvalidOutput),
        }
    }

    fn dec_mode(&self, mode: u16) -> Result<bool, GhosttyError> {
        // modes.h: DEC private mode = low 15 bits with ANSI flag clear.
        let mut config = ModeConfig { mode, value: false };
        check("dec_mode", unsafe {
            ghostty_terminal_get(
                self.terminal.as_ptr(),
                37,
                ptr::from_mut(&mut config).cast(),
            )
        })?;
        Ok(config.value)
    }

    pub fn modes(&self) -> Result<GhosttyModes, GhosttyError> {
        let mut mouse_tracking = false;
        let mut kitty_keyboard_flags = 0u8;
        check("mouse_tracking", unsafe {
            ghostty_terminal_get(
                self.terminal.as_ptr(),
                11,
                ptr::from_mut(&mut mouse_tracking).cast(),
            )
        })?;
        check("kitty_keyboard_flags", unsafe {
            ghostty_terminal_get(
                self.terminal.as_ptr(),
                8,
                ptr::from_mut(&mut kitty_keyboard_flags).cast(),
            )
        })?;
        Ok(GhosttyModes {
            alternate_screen: self.alternate_screen()?,
            bracketed_paste: self.dec_mode(2004)?,
            application_cursor_keys: self.dec_mode(1)?,
            application_keypad: self.dec_mode(66)?,
            mouse_tracking,
            focus_reporting: self.dec_mode(1004)?,
            kitty_keyboard_flags,
        })
    }

    /// Matches the existing Alera offset coordinate system, with zero at live.
    /// An alternate-screen TUI is never scrolled by the history controls.
    pub fn scroll_to_offset(&mut self, offset: usize) -> Result<bool, GhosttyError> {
        if self.alternate_screen()? {
            return Ok(false);
        }
        let before = self.scrollback()?;
        let desired = offset.min(before.available);
        if desired == before.offset {
            return Ok(false);
        }
        let mut value = ScrollValue { padding: [0; 2] };
        value.row = before.available - desired;
        check("scroll_viewport", unsafe {
            ghostty_terminal_scroll_viewport(
                self.terminal.as_ptr(),
                ScrollBehavior { tag: 3, value },
            )
        })?;
        let changed = self.scrollback()?.offset != before.offset;
        if changed {
            self.invalidate_native_search();
        }
        Ok(changed)
    }

    pub fn scroll_history_page(&mut self, toward_older: bool) -> Result<bool, GhosttyError> {
        let offset = self.scrollback()?.offset;
        let page = usize::from(self.rows);
        self.scroll_to_offset(if toward_older {
            offset.saturating_add(page)
        } else {
            offset.saturating_sub(page)
        })
    }

    pub fn scroll_to_live(&mut self) -> Result<bool, GhosttyError> {
        self.scroll_to_offset(0)
    }

    pub fn content_revision(&self) -> u64 {
        self.content_revision
    }

    pub(super) fn invalidate_search(&mut self) {
        self.content_revision = next_revision();
        self.invalidate_native_search();
    }

    fn invalidate_native_search(&mut self) {
        if let Some(search) = &mut self.search {
            search.needs_feed = true;
        }
    }

    /// Native matching folds ASCII case only; Unicode case folding and
    /// concealed-cell filtering must be reconciled before live UI adoption.
    /// Keep raw native results private to the experimental engine.
    pub fn set_search_query(&mut self, query: &str) -> Result<(), GhosttyError> {
        if query.len() > 512 {
            return Err(GhosttyError::InvalidSearchQuery);
        }
        if query.is_empty() {
            self.search = None;
            return Ok(());
        }
        if self.search.is_none() {
            self.search = Some(SearchReader::new(self.terminal.as_ptr())?);
        }
        self.search.as_mut().unwrap().set_query(query)
    }

    /// Feed/tick at most max_steps (capped to 32) per UI scheduling turn.
    /// Never invoke the native blocking search_run on a render callback.
    pub fn advance_search(
        &mut self,
        max_steps: usize,
    ) -> Result<GhosttySearchProgress, GhosttyError> {
        match &mut self.search {
            None => Ok(GhosttySearchProgress {
                complete: true,
                ..Default::default()
            }),
            Some(search) => search.advance(max_steps.min(MAX_SEARCH_STEPS)),
        }
    }

    /// Selecting a match may run the native search synchronously. Only allow
    /// it after the incremental pass has caught up with the current screen.
    pub fn select_search_match(
        &mut self,
        toward_older: bool,
    ) -> Result<Option<GhosttySearchProgress>, GhosttyError> {
        let Some(search) = &mut self.search else {
            return Ok(None);
        };
        if search.needs_feed || search.status()? != 2 {
            return Err(GhosttyError::SearchNotReady);
        }
        let code = unsafe {
            if toward_older {
                ghostty_search_select_next(search.raw())
            } else {
                ghostty_search_select_prev(search.raw())
            }
        };
        if code == NO_VALUE {
            return Ok(None);
        }
        check("search_select", code)?;
        Ok(Some(search.progress()?))
    }
}

pub(super) struct SearchReader {
    value: NonNull<c_void>,
    needs_feed: bool,
}

impl SearchReader {
    fn new(terminal: Handle) -> Result<Self, GhosttyError> {
        let mut value = ptr::null_mut();
        check("search_new", unsafe {
            ghostty_search_new(ptr::null(), &mut value, terminal)
        })?;
        Ok(Self {
            value: handle("search_new", value)?,
            needs_feed: true,
        })
    }
    fn raw(&self) -> Handle {
        self.value.as_ptr()
    }

    fn set_query(&mut self, query: &str) -> Result<(), GhosttyError> {
        let input = NativeString {
            ptr: query.as_ptr(),
            len: query.len(),
        };
        check("search_query", unsafe {
            ghostty_search_set(self.raw(), 1, ptr::from_ref(&input).cast())
        })?;
        self.needs_feed = true;
        Ok(())
    }

    fn status(&self) -> Result<c_int, GhosttyError> {
        let mut status: c_int = 0;
        check("search_status", unsafe {
            ghostty_search_get(self.raw(), 1, ptr::from_mut(&mut status).cast())
        })?;
        if !(0..=2).contains(&status) {
            return Err(GhosttyError::InvalidOutput);
        }
        Ok(status)
    }

    fn progress(&self) -> Result<GhosttySearchProgress, GhosttyError> {
        if self.needs_feed {
            return Ok(GhosttySearchProgress::default());
        }
        let mut count = 0usize;
        let mut selected = 0usize;
        check("search_count", unsafe {
            ghostty_search_get(self.raw(), 3, ptr::from_mut(&mut count).cast())
        })?;
        let code =
            unsafe { ghostty_search_get(self.raw(), 4, ptr::from_mut(&mut selected).cast()) };
        let selected_index = if code == NO_VALUE {
            None
        } else {
            check("search_selected", code)?;
            if selected >= count {
                return Err(GhosttyError::InvalidOutput);
            }
            Some(selected)
        };
        Ok(GhosttySearchProgress {
            total_matches: count,
            selected_index,
            complete: self.status()? == 2,
        })
    }

    fn advance(&mut self, steps: usize) -> Result<GhosttySearchProgress, GhosttyError> {
        for _ in 0..steps {
            match if self.needs_feed { 1 } else { self.status()? } {
                0 => check("search_tick", unsafe {
                    ghostty_search_tick(self.raw(), ptr::null_mut())
                })?,
                1 => {
                    check("search_feed", unsafe { ghostty_search_feed(self.raw()) })?;
                    self.needs_feed = false;
                }
                2 => break,
                _ => return Err(GhosttyError::InvalidOutput),
            }
        }
        self.progress()
    }
}

impl Drop for SearchReader {
    fn drop(&mut self) {
        unsafe { ghostty_search_free(self.raw()) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fill(vt: &mut GhosttyVt, rows: usize) {
        for i in 0..rows {
            vt.feed(format!("row-{i:04}\r\n").as_bytes());
        }
    }

    fn search_complete(vt: &mut GhosttyVt) -> GhosttySearchProgress {
        for _ in 0..500 {
            let p = vt.advance_search(1).unwrap();
            if p.complete {
                return p;
            }
        }
        panic!("bounded native search did not converge")
    }

    #[test]
    fn ghostty_history_limits_and_disable_preserve_live_screen() {
        let mut vt = GhosttyVt::new(5, 80).unwrap();
        assert_eq!(
            vt.configured_scrollback().unwrap(),
            ScrollbackLimits::default()
        );
        fill(&mut vt, 600);
        assert!(vt.scrollback().unwrap().available >= 590);
        vt.feed(b"live-tail");
        vt.configure_scrollback(ScrollbackLimits {
            lines: 100,
            bytes: 8 * 1024 * 1024,
        })
        .unwrap();
        let reduced = vt.scrollback().unwrap().available;
        assert!(reduced < 590, "history not pruned: {reduced}");
        vt.configure_scrollback(ScrollbackLimits {
            lines: 100,
            bytes: 0,
        })
        .unwrap();
        assert_eq!(vt.scrollback().unwrap().available, 0);
        assert!(vt.contents().unwrap().contains("live-tail"));
    }

    #[test]
    fn ghostty_history_scroll_round_trip_and_tui_guard() {
        let mut vt = GhosttyVt::new(5, 40).unwrap();
        fill(&mut vt, 30);
        let live = vt.scrollback().unwrap();
        assert_eq!(live.offset, 0);
        assert!(vt.scroll_history_page(true).unwrap());
        assert_eq!(vt.scrollback().unwrap().offset, 5);
        assert!(vt.scroll_to_offset(usize::MAX).unwrap());
        assert_eq!(vt.scrollback().unwrap().offset, live.available);
        assert!(!vt.scroll_history_page(true).unwrap());
        let frame = vt.render_frame().unwrap();
        assert!(frame.rows[0]
            .cells
            .iter()
            .map(|c| c.text.as_str())
            .collect::<String>()
            .contains("row-0000"));
        assert!(vt.scroll_to_live().unwrap());
        assert_eq!(vt.scrollback().unwrap().offset, 0);
        vt.feed(b"\x1b[?1049h\x1b[HTUI");
        assert!(vt.alternate_screen().unwrap());
        assert!(!vt.scroll_history_page(true).unwrap());
        assert!(!vt.scroll_to_live().unwrap());
        assert!(vt.contents().unwrap().contains("TUI"));
        vt.feed(b"\x1b[?1049l");
        assert!(!vt.alternate_screen().unwrap());
        assert_eq!(vt.scrollback().unwrap().available, live.available);
    }

    #[test]
    fn ghostty_modes_follow_actual_dec_sequences() {
        let mut vt = GhosttyVt::new(5, 40).unwrap();
        let initial = vt.modes().unwrap();
        assert!(
            !initial.bracketed_paste && !initial.application_cursor_keys && !initial.mouse_tracking
        );
        vt.feed(b"\x1b[?2004h\x1b[?1h\x1b[?66h\x1b[?1000h\x1b[?1004h");
        let enabled = vt.modes().unwrap();
        assert!(
            enabled.bracketed_paste
                && enabled.application_cursor_keys
                && enabled.application_keypad
        );
        assert!(enabled.mouse_tracking && enabled.focus_reporting);
        vt.feed(b"\x1b[?2004l\x1b[?1l\x1b[?66l\x1b[?1000l\x1b[?1004l");
        assert_eq!(vt.modes().unwrap(), initial);
    }

    #[test]
    fn ghostty_native_search_incremental_history_navigation_and_refresh() {
        let mut vt = GhosttyVt::new(5, 40).unwrap();
        vt.feed("old NEEDLE 中文\r\n".as_bytes());
        fill(&mut vt, 200);
        vt.feed(b"new needle");
        vt.set_search_query("needle").unwrap();
        assert!(!vt.advance_search(0).unwrap().complete);
        assert_eq!(
            vt.select_search_match(true),
            Err(GhosttyError::SearchNotReady)
        );
        let found = search_complete(&mut vt);
        assert_eq!(found.total_matches, 2);
        let mut selected = None;
        for _ in 0..2 {
            selected = vt.select_search_match(true).unwrap();
            if vt.scrollback().unwrap().offset > 0 {
                break;
            }
        }
        assert!(selected.unwrap().selected_index.is_some());
        assert!(vt.scrollback().unwrap().offset > 0);
        vt.scroll_to_live().unwrap();
        vt.feed(b"\r\nthird NEEDLE");
        assert_eq!(
            vt.select_search_match(true),
            Err(GhosttyError::SearchNotReady)
        );
        assert_eq!(search_complete(&mut vt).total_matches, 3);
        vt.set_search_query("中文").unwrap();
        assert_eq!(search_complete(&mut vt).total_matches, 1);
        vt.set_search_query("").unwrap();
        assert_eq!(vt.advance_search(1).unwrap().total_matches, 0);
        assert_eq!(vt.select_search_match(true).unwrap(), None);
    }

    #[test]
    fn ghostty_search_refreshes_when_switching_screens_and_resetting() {
        let mut vt = GhosttyVt::new(5, 40).unwrap();
        vt.feed(b"primary match");
        vt.set_search_query("match").unwrap();
        assert_eq!(search_complete(&mut vt).total_matches, 1);
        vt.feed(b"\x1b[?1049h\x1b[Halternate");
        assert_eq!(search_complete(&mut vt).total_matches, 0);
        vt.feed(b"\x1b[?1049l");
        assert_eq!(search_complete(&mut vt).total_matches, 1);
        vt.reset();
        assert_eq!(search_complete(&mut vt).total_matches, 0);
    }
}
