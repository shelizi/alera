//! Native tracked selection, with visible-only copy using safe owned grid data.
//! Never expose a native GridRef or allow a PTY sequence to write the OS clipboard.
use super::{check, grid::GridRef, GhosttyError, GhosttyVt, Handle};
use std::ffi::{c_int, c_void};
use std::ptr;

const NO_VALUE: c_int = -4;
const MAX_COPY_BYTES: usize = 1024 * 1024;
const MAX_COPY_CELLS: usize = 262_144;

#[repr(C)]
struct NativeSelection {
    start: GridRef,
    end: GridRef,
    rectangle: bool,
}

impl NativeSelection {
    fn empty() -> Self {
        Self {
            start: GridRef::empty(),
            end: GridRef::empty(),
            rectangle: false,
        }
    }
}

#[repr(C)]
struct WordOptions {
    size: usize,
    reference: GridRef,
    boundaries: *const u32,
    boundaries_len: usize,
}

#[repr(C)]
struct LineOptions {
    size: usize,
    reference: GridRef,
    whitespace: *const u32,
    whitespace_len: usize,
    semantic_prompt_boundary: bool,
}

extern "C" {
    fn ghostty_terminal_get(terminal: Handle, kind: c_int, value: *mut c_void) -> c_int;
    fn ghostty_terminal_select_word(
        terminal: Handle,
        options: *const WordOptions,
        out: *mut NativeSelection,
    ) -> c_int;
    fn ghostty_terminal_select_line(
        terminal: Handle,
        options: *const LineOptions,
        out: *mut NativeSelection,
    ) -> c_int;
}

/// A viewport-relative pointer position. Do not reuse coordinates after
/// the viewport scrolls; native selection tracks its own endpoints.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GhosttySelectionPoint {
    pub row: u16,
    pub column: u16,
}

/// Owned absolute screen coordinates, valid for the current content revision.
/// A selection is tracked by Ghostty, not these copied coordinates.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GhosttySelectionBounds {
    pub start: (u32, u16),
    pub end: (u32, u16),
    pub rectangle: bool,
    pub revision: u64,
}

impl GhosttyVt {
    fn selection_ref(&self, point: GhosttySelectionPoint) -> Result<GridRef, GhosttyError> {
        if point.row >= self.rows || point.column >= self.cols {
            return Err(GhosttyError::InvalidSelection);
        }
        self.grid_ref(point.column, u32::from(point.row), 1)
    }

    fn install_selection(&mut self, selection: &NativeSelection) -> Result<(), GhosttyError> {
        // The SDK copies both refs and tracks them internally before returning.
        check("set_selection", unsafe {
            super::ghostty_terminal_set(self.terminal.as_ptr(), 22, ptr::from_ref(selection).cast())
        })
    }

    pub fn clear_selection(&mut self) -> Result<(), GhosttyError> {
        check("clear_selection", unsafe {
            super::ghostty_terminal_set(self.terminal.as_ptr(), 22, ptr::null())
        })
    }

    /// Inclusive endpoints, linear or rectangular. A reverse drag is valid.
    pub fn select_range(
        &mut self,
        start: GhosttySelectionPoint,
        end: GhosttySelectionPoint,
        rectangle: bool,
    ) -> Result<(), GhosttyError> {
        let selection = NativeSelection {
            start: self.selection_ref(start)?,
            end: self.selection_ref(end)?,
            rectangle,
        };
        self.install_selection(&selection)
    }

    /// Select absolute retained-screen coordinates. Callers must fence the
    /// coordinates to the exact content revision. No GridRef escapes Rust.
    pub(crate) fn select_absolute_range(&mut self, start: (u32,u16), end: (u32,u16), rectangle: bool) -> Result<(), GhosttyError> {
        let total = self.scrollback()?.available + usize::from(self.rows);
        if start.0 as usize >= total || end.0 as usize >= total || start.1 >= self.cols || end.1 >= self.cols {
            return Err(GhosttyError::InvalidSelection);
        }
        let selection = NativeSelection {
            start: self.grid_ref(start.1, start.0, 2)?,
            end: self.grid_ref(end.1, end.0, 2)?,
            rectangle,
        };
        self.install_selection(&selection)
    }

    /// Native double-click word selection. Supply the Classic separator list
    /// for exact Alera policy; None uses Ghostty defaults.
    pub fn select_word(
        &mut self,
        point: GhosttySelectionPoint,
        separators: Option<&str>,
    ) -> Result<bool, GhosttyError> {
        if separators.is_some_and(|s| s.len() > 4096) {
            return Err(GhosttyError::InvalidSelection);
        }
        let boundaries: Vec<u32> = separators.unwrap_or("").chars().map(u32::from).collect();
        let options = WordOptions {
            size: std::mem::size_of::<WordOptions>(),
            reference: self.selection_ref(point)?,
            boundaries: if boundaries.is_empty() {
                ptr::null()
            } else {
                boundaries.as_ptr()
            },
            boundaries_len: boundaries.len(),
        };
        let mut selection = NativeSelection::empty();
        let code = unsafe {
            ghostty_terminal_select_word(self.terminal.as_ptr(), &options, &mut selection)
        };
        if code == NO_VALUE {
            self.clear_selection()?;
            return Ok(false);
        }
        check("select_word", code)?;
        self.install_selection(&selection)?;
        Ok(true)
    }

    pub fn select_line(&mut self, point: GhosttySelectionPoint) -> Result<bool, GhosttyError> {
        let options = LineOptions {
            size: std::mem::size_of::<LineOptions>(),
            reference: self.selection_ref(point)?,
            whitespace: ptr::null(),
            whitespace_len: 0,
            semantic_prompt_boundary: false,
        };
        let mut selection = NativeSelection::empty();
        let code = unsafe {
            ghostty_terminal_select_line(self.terminal.as_ptr(), &options, &mut selection)
        };
        if code == NO_VALUE {
            self.clear_selection()?;
            return Ok(false);
        }
        check("select_line", code)?;
        self.install_selection(&selection)?;
        Ok(true)
    }

    pub fn selection_bounds(&self) -> Result<Option<GhosttySelectionBounds>, GhosttyError> {
        let mut selection = NativeSelection::empty();
        let code = unsafe {
            ghostty_terminal_get(
                self.terminal.as_ptr(),
                31,
                ptr::from_mut(&mut selection).cast(),
            )
        };
        if code == NO_VALUE {
            return Ok(None);
        }
        check("get_selection", code)?;
        let start = self.screen_coordinate(&selection.start)?;
        let end = self.screen_coordinate(&selection.end)?;
        let mut a = (start.y, start.x);
        let mut b = (end.y, end.x);
        if selection.rectangle {
            (a, b) = ((a.0.min(b.0), a.1.min(b.1)), (a.0.max(b.0), a.1.max(b.1)));
        } else if a > b {
            std::mem::swap(&mut a, &mut b);
        }
        let total = self.scrollback()?.available + usize::from(self.rows);
        if b.0 as usize >= total || a.1 >= self.cols || b.1 >= self.cols {
            return Err(GhosttyError::InvalidOutput);
        }
        Ok(Some(GhosttySelectionBounds {
            start: a,
            end: b,
            rectangle: selection.rectangle,
            revision: self.content_revision(),
        }))
    }

    /// Copy is explicit and side-effect free; the UI owns clipboard writes.
    /// Bound native reads and allocation, preserve hard newlines, join soft
    /// wraps, include whole wide graphemes even if only their tail is selected.
    /// Never return concealed text or raw OSC/ANSI bytes.
    pub fn selected_text(&self) -> Result<Option<String>, GhosttyError> {
        let Some(bounds) = self.selection_bounds()? else {
            return Ok(None);
        };
        let (first, last) = (bounds.start.0, bounds.end.0);
        let row_count = (last - first) as usize + 1;
        if row_count.saturating_mul(usize::from(self.cols)) > MAX_COPY_CELLS {
            return Err(GhosttyError::SelectionTooLarge);
        }
        let mut result = String::new();
        for y in first..=last {
            let mut start = if bounds.rectangle || y == first {
                bounds.start.1
            } else {
                0
            };
            let end = if bounds.rectangle || y == last {
                bounds.end.1
            } else {
                self.cols - 1
            };
            if start > 0 && self.read_visible_cell(start, y)?.width == 2 {
                start -= 1;
            }
            let wraps = self.row_wraps(y)?;
            let mut row = String::new();
            for x in start..=end {
                let cell = self.read_visible_cell(x, y)?;
                if cell.width == 2 || (!bounds.rectangle && cell.width == 3 && wraps) {
                    continue;
                }
                row.push_str(&cell.text);
                if cell.concealed && cell.width == 1 {
                    row.push(' ');
                }
                if row.len() > MAX_COPY_BYTES {
                    return Err(GhosttyError::SelectionTooLarge);
                }
            }
            if !bounds.rectangle && (!wraps || y == last) {
                row.truncate(row.trim_end_matches(' ').len());
            }
            result.push_str(&row);
            if y < last && (bounds.rectangle || !wraps) {
                result.push('\n');
            }
            if result.len() > MAX_COPY_BYTES {
                return Err(GhosttyError::SelectionTooLarge);
            }
        }
        Ok(Some(result))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn p(row: u16, column: u16) -> GhosttySelectionPoint {
        GhosttySelectionPoint { row, column }
    }

    #[test]
    fn ghostty_selection_reverse_drag_wide_and_concealed_copy() {
        let mut vt = GhosttyVt::new(5, 40).unwrap();
        vt.feed("A中e\u{301}\x1b[8mSECRET\x1b[0mZ".as_bytes());
        vt.select_range(p(0, 10), p(0, 2), false).unwrap();
        assert_eq!(
            vt.selected_text().unwrap().as_deref(),
            Some("中e\u{301}      Z")
        );
        vt.select_range(p(0, 2), p(0, 2), false).unwrap();
        assert_eq!(vt.selected_text().unwrap().as_deref(), Some("中"));
        assert!(vt.select_range(p(99, 0), p(0, 1), false).is_err());
        vt.clear_selection().unwrap();
        assert_eq!(vt.selected_text().unwrap(), None);
    }

    #[test]
    fn ghostty_selection_joins_soft_wrap_and_preserves_hard_newline() {
        let mut vt = GhosttyVt::new(5, 20).unwrap();
        vt.feed(b"0123456789abcdefghijklmnop\r\nnext");
        vt.select_range(p(0, 0), p(2, 3), false).unwrap();
        assert_eq!(
            vt.selected_text().unwrap().as_deref(),
            Some("0123456789abcdefghijklmnop\nnext")
        );
        assert!(vt.select_word(p(1, 2), Some(" \t,;")).unwrap());
        assert_eq!(
            vt.selected_text().unwrap().as_deref(),
            Some("0123456789abcdefghijklmnop")
        );
        assert!(vt.select_line(p(2, 1)).unwrap());
        assert_eq!(vt.selected_text().unwrap().as_deref(), Some("next"));
    }

    #[test]
    fn ghostty_selection_rectangle_and_viewport_history_tracking() {
        let mut vt = GhosttyVt::new(5, 40).unwrap();
        vt.feed(b"abcde\r\n12345\r\n");
        vt.select_range(p(1, 3), p(0, 1), true).unwrap();
        assert_eq!(vt.selected_text().unwrap().as_deref(), Some("bcd\n234"));
        vt.clear_selection().unwrap();
        for _ in 0..20 {
            vt.feed(b"filler\r\n");
        }
        vt.scroll_to_offset(usize::MAX).unwrap();
        vt.select_range(p(0, 0), p(1, 4), false).unwrap();
        let before = vt.selected_text().unwrap();
        assert_eq!(before.as_deref(), Some("abcde\n12345"));
        vt.scroll_to_live().unwrap();
        assert_eq!(vt.selected_text().unwrap(), before);
        vt.reset();
        assert_eq!(vt.selected_text().unwrap(), None);
    }
}
