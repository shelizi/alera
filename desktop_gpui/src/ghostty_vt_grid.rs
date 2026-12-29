//! Read retained Ghostty rows for Alera-compatible search and selection.
//! GridRef is borrowed native storage: construct, use, and discard it in
//! one immutable call, never keep it across terminal mutations.
use super::{check, GhosttyError, GhosttyVt, Handle};
use std::ffi::{c_int, c_void};
use std::ptr;

const OUT_OF_SPACE: c_int = -3;
const INVISIBLE: u16 = 1 << 5;
const MAX_GRAPHEME_CODEPOINTS: usize = 16_384;
const MAX_ROW_BYTES: usize = 128 * 1024;

#[repr(C)]
#[derive(Clone, Copy)]
pub(super) struct Coordinate {
    pub(super) x: u16,
    pub(super) y: u32,
}

#[repr(C)]
union PointValue {
    coordinate: Coordinate,
    padding: [u64; 2],
}

#[repr(C)]
struct Point {
    tag: c_int,
    value: PointValue,
}

#[repr(C)]
pub(super) struct GridRef {
    node: *mut c_void,
    x: u16,
    y: u16,
}

#[repr(C)]
#[derive(Default)]
struct NativeStyle {
    fg: [u8; 4],
    bg: [u8; 4],
    underline: [u8; 4],
    flags: u16,
    reserved: u16,
}

extern "C" {
    fn ghostty_terminal_get(terminal: Handle, kind: c_int, value: *mut c_void) -> c_int;
    fn ghostty_terminal_grid_ref(terminal: Handle, point: Point, out: *mut GridRef) -> c_int;
    fn ghostty_grid_ref_cell(reference: *const GridRef, cell: *mut u64) -> c_int;
    fn ghostty_grid_ref_row(reference: *const GridRef, row: *mut u64) -> c_int;
    fn ghostty_row_get(row: u64, kind: c_int, out: *mut c_void) -> c_int;
    fn ghostty_terminal_point_from_grid_ref(
        terminal: Handle,
        reference: *const GridRef,
        tag: c_int,
        out: *mut Coordinate,
    ) -> c_int;
    fn ghostty_grid_ref_style(reference: *const GridRef, style: *mut NativeStyle) -> c_int;
    fn ghostty_grid_ref_graphemes(
        reference: *const GridRef,
        buf: *mut u32,
        len: usize,
        written: *mut usize,
    ) -> c_int;
    fn ghostty_cell_get_multi(
        cell: u64,
        count: usize,
        keys: *const c_int,
        values: *mut *mut c_void,
        written: *mut usize,
    ) -> c_int;
}

impl GhosttyVt {
    /// The existing Alera coordinate convention: negative rows are retained
    /// history, zero starts the active viewport. No scrolling or terminal
    /// mutation is needed to read an older row. Concealed cells are spaces.
    pub fn visible_search_row_text(&self, line: i32) -> Result<Option<String>, GhosttyError> {
        self.visible_grid_row_text(line, false)
    }

    pub(crate) fn visible_grid_row_text(
        &self,
        line: i32,
        preserve_trailing: bool,
    ) -> Result<Option<String>, GhosttyError> {
        let history = self.scrollback()?.available;
        if line >= i32::from(self.rows) {
            return Ok(None);
        }
        let absolute =
            i64::try_from(history).map_err(|_| GhosttyError::InvalidOutput)? + i64::from(line);
        if absolute < 0 {
            return Ok(None);
        }
        let y = u32::try_from(absolute).map_err(|_| GhosttyError::InvalidOutput)?;
        let mut text = String::with_capacity(usize::from(self.cols));
        for x in 0..self.cols {
            let cell = self.read_visible_cell(x, y)?;
            if cell.width == 2 {
                continue;
            }
            text.push_str(&cell.text);
            if text.len() > MAX_ROW_BYTES {
                return Err(GhosttyError::InvalidOutput);
            }
        }
        if !preserve_trailing {
            text.truncate(text.trim_end_matches(' ').len());
        }
        Ok(Some(text))
    }

    /// Text of some cells of one row. A wide character counts from either half.
    pub(crate) fn visible_cells_text(
        &self,
        line: i32,
        columns: std::ops::Range<u16>,
    ) -> Result<Option<String>, GhosttyError> {
        let history = self.scrollback()?.available;
        let absolute =
            i64::try_from(history).map_err(|_| GhosttyError::InvalidOutput)? + i64::from(line);
        if absolute < 0 || line >= i32::from(self.rows) || columns.end > self.cols {
            return Ok(None);
        }
        let y = u32::try_from(absolute).map_err(|_| GhosttyError::InvalidOutput)?;
        let mut start = columns.start;
        if start > 0 && start < self.cols && self.read_visible_cell(start, y)?.width == 2 {
            start -= 1;
        }
        let mut text = String::new();
        for x in start..columns.end {
            let cell = self.read_visible_cell(x, y)?;
            if cell.width != 2 {
                text.push_str(&cell.text);
            }
        }
        Ok(Some(text))
    }

    pub(crate) fn visible_line_wraps(&self, line: i32) -> Result<bool, GhosttyError> {
        let absolute = i64::try_from(self.scrollback()?.available)
            .map_err(|_| GhosttyError::InvalidOutput)?
            + i64::from(line);
        if absolute < 0 || line >= i32::from(self.rows) {
            return Ok(false);
        }
        self.row_wraps(u32::try_from(absolute).map_err(|_| GhosttyError::InvalidOutput)?)
    }

    pub(crate) fn cursor_position(&self) -> Result<(u16, u16), GhosttyError> {
        let mut x = 0u16;
        let mut y = 0u16;
        // terminal.h: DATA_CURSOR_X=3, DATA_CURSOR_Y=4, both uint16_t.
        for (kind, out) in [(3, &mut x), (4, &mut y)] {
            check("cursor_position", unsafe {
                ghostty_terminal_get(self.terminal.as_ptr(), kind, ptr::from_mut(out).cast())
            })?;
        }
        if x >= self.cols || y >= self.rows {
            return Err(GhosttyError::InvalidOutput);
        }
        Ok((y, x))
    }

    pub(super) fn grid_ref(&self, x: u16, y: u32, tag: c_int) -> Result<GridRef, GhosttyError> {
        let mut value = PointValue { padding: [0; 2] };
        value.coordinate = Coordinate { x, y };
        let mut reference = GridRef::empty();
        check("grid_ref", unsafe {
            ghostty_terminal_grid_ref(self.terminal.as_ptr(), Point { tag, value }, &mut reference)
        })?;
        Ok(reference)
    }

    pub(super) fn screen_coordinate(
        &self,
        reference: &GridRef,
    ) -> Result<Coordinate, GhosttyError> {
        let mut coord = Coordinate { x: 0, y: 0 };
        check("grid_point", unsafe {
            ghostty_terminal_point_from_grid_ref(self.terminal.as_ptr(), reference, 2, &mut coord)
        })?;
        Ok(coord)
    }

    pub(super) fn row_wraps(&self, y: u32) -> Result<bool, GhosttyError> {
        let reference = self.grid_ref(0, y, 2)?;
        let mut row = 0u64;
        let mut wraps = false;
        check("grid_row", unsafe {
            ghostty_grid_ref_row(&reference, &mut row)
        })?;
        check("row_wrap", unsafe {
            ghostty_row_get(row, 1, ptr::from_mut(&mut wraps).cast())
        })?;
        Ok(wraps)
    }

    pub(super) fn read_visible_cell(&self, x: u16, y: u32) -> Result<VisibleCell, GhosttyError> {
        let reference = self.grid_ref(x, y, 2)?;
        let mut cell = 0u64;
        check("grid_cell", unsafe {
            ghostty_grid_ref_cell(&reference, &mut cell)
        })?;
        let mut codepoint = 0u32;
        let mut tag: c_int = 0;
        let mut wide: c_int = 0;
        let mut styled = false;
        let keys: [c_int; 4] = [1, 2, 3, 5];
        let mut values = [
            ptr::from_mut(&mut codepoint).cast(),
            ptr::from_mut(&mut tag).cast(),
            ptr::from_mut(&mut wide).cast(),
            ptr::from_mut(&mut styled).cast(),
        ];
        let mut written = 0usize;
        check("grid_cell_data", unsafe {
            ghostty_cell_get_multi(
                cell,
                keys.len(),
                keys.as_ptr(),
                values.as_mut_ptr(),
                &mut written,
            )
        })?;
        if written != keys.len() || !(0..=3).contains(&wide) || !(0..=3).contains(&tag) {
            return Err(GhosttyError::InvalidOutput);
        }
        // 2 is trailing spacer; 3 is a soft-wrap spacer. Never duplicate a wide glyph.
        let mut result = VisibleCell {
            text: String::new(),
            width: wide,
            concealed: false,
        };
        if wide == 2 {
            return Ok(result);
        }
        if wide == 3 || codepoint == 0 {
            result.text.push(' ');
            return Ok(result);
        }
        if styled {
            let mut style = NativeStyle::default();
            check("grid_style", unsafe {
                ghostty_grid_ref_style(&reference, &mut style)
            })?;
            if style.flags & INVISIBLE != 0 {
                result.text.push(' ');
                result.concealed = true;
                return Ok(result);
            }
        }
        if tag == 1 {
            append_grapheme(&reference, &mut result.text)?;
        } else {
            result
                .text
                .push(char::from_u32(codepoint).ok_or(GhosttyError::InvalidOutput)?);
        }
        Ok(result)
    }
}

impl GridRef {
    pub(super) fn empty() -> Self {
        Self {
            node: ptr::null_mut(),
            x: 0,
            y: 0,
        }
    }
}

pub(super) struct VisibleCell {
    pub(super) text: String,
    pub(super) width: c_int,
    pub(super) concealed: bool,
}

fn append_grapheme(reference: &GridRef, text: &mut String) -> Result<(), GhosttyError> {
    let mut small = [0u32; 16];
    let mut count = 0usize;
    let code = unsafe {
        ghostty_grid_ref_graphemes(reference, small.as_mut_ptr(), small.len(), &mut count)
    };
    if code == OUT_OF_SPACE {
        if count <= small.len() || count > MAX_GRAPHEME_CODEPOINTS {
            return Err(GhosttyError::InvalidOutput);
        }
        let mut big = vec![0u32; count];
        check("grid_grapheme", unsafe {
            ghostty_grid_ref_graphemes(reference, big.as_mut_ptr(), big.len(), &mut count)
        })?;
        for cp in big.get(..count).ok_or(GhosttyError::InvalidOutput)? {
            text.push(char::from_u32(*cp).ok_or(GhosttyError::InvalidOutput)?);
        }
    } else {
        check("grid_grapheme", code)?;
        for cp in small.get(..count).ok_or(GhosttyError::InvalidOutput)? {
            text.push(char::from_u32(*cp).ok_or(GhosttyError::InvalidOutput)?);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn ghostty_grid_reads_history_without_scrolling_or_concealed_text() {
        let mut vt = GhosttyVt::new(5, 40).unwrap();
        vt.feed("Äbc 中e\u{301} \x1b[8mSECRET\x1b[0m visible\r\n".as_bytes());
        for _ in 0..20 {
            vt.feed(b"filler\r\n");
        }
        let offset = vt.scrollback().unwrap();
        let line = -(offset.available as i32);
        assert_eq!(
            vt.visible_search_row_text(line).unwrap().unwrap(),
            "Äbc 中e\u{301}        visible"
        );
        assert_eq!(vt.scrollback().unwrap(), offset);
        assert!(vt.visible_search_row_text(line - 1).unwrap().is_none());
        assert!(vt.visible_search_row_text(5).unwrap().is_none());
    }
}
