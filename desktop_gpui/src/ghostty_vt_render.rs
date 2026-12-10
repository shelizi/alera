//! RenderState bridge for libghostty-vt 1.0.2. All FFI values below are
//! derived from the verified release headers (render.h, screen.h, style.h).
//! No native pointer escapes capture(); physical columns are never flattened.

use super::{check, handle, GhosttyError, Handle};
use std::ffi::{c_int, c_void};
use std::ptr::{self, NonNull};

const NO_VALUE: c_int = -4;
const OUT_OF_SPACE: c_int = -3;

extern "C" {
    fn ghostty_render_state_new(allocator: *const c_void, state: *mut Handle) -> c_int;
    fn ghostty_render_state_free(state: Handle);
    fn ghostty_render_state_update(state: Handle, terminal: Handle) -> c_int;
    fn ghostty_render_state_clean(state: Handle) -> c_int;
    fn ghostty_render_state_get(state: Handle, kind: c_int, out: *mut c_void) -> c_int;
    fn ghostty_render_state_row_iterator_new(allocator: *const c_void, out: *mut Handle) -> c_int;
    fn ghostty_render_state_row_iterator_free(iterator: Handle);
    fn ghostty_render_state_row_iterator_next(iterator: Handle) -> bool;
    fn ghostty_render_state_row_get(iterator: Handle, kind: c_int, out: *mut c_void) -> c_int;
    fn ghostty_render_state_row_cells_new(allocator: *const c_void, out: *mut Handle) -> c_int;
    fn ghostty_render_state_row_cells_free(cells: Handle);
    fn ghostty_render_state_row_cells_next(cells: Handle) -> bool;
    fn ghostty_render_state_row_cells_get(cells: Handle, kind: c_int, out: *mut c_void) -> c_int;
    fn ghostty_cell_get(cell: u64, kind: c_int, out: *mut c_void) -> c_int;
}

#[repr(C)]
struct Buffer {
    ptr: *mut u8,
    cap: usize,
    len: usize,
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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CellWidth {
    Narrow,
    Wide,
    SpacerTail,
    SpacerHead,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GhosttyCell {
    pub text: String,
    pub width: CellWidth,
    pub foreground: Option<[u8; 3]>,
    pub background: Option<[u8; 3]>,
    /// Native style flags: bits 0..7 for decorations, 8..10 for underline.
    pub flags: u16,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GhosttyRow {
    pub dirty: bool,
    /// Inclusive physical column range of the native tracked selection.
    pub selection: Option<(u16, u16)>,
    pub cells: Vec<GhosttyCell>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GhosttyFrame {
    /// 0 = clean, 1 = partial, 2 = full; sourced from native RenderState.
    pub dirty: i32,
    pub cursor: Option<(u16, u16)>,
    pub cursor_visible: bool,
    pub default_foreground: [u8; 3],
    pub default_background: [u8; 3],
    pub cursor_color: Option<[u8; 3]>,
    pub rows: Vec<GhosttyRow>,
}

#[repr(C)]
struct NativeRowSelection {
    size: usize,
    start_x: u16,
    end_x: u16,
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

pub(super) struct RenderReader {
    // Drop in dependency order: cells, row iterator, render state.
    cells: OwnedHandle,
    iterator: OwnedHandle,
    state: OwnedHandle,
}

impl RenderReader {
    pub(super) fn new() -> Result<Self, GhosttyError> {
        let state = OwnedHandle::new(
            "render_state_new",
            ghostty_render_state_new,
            ghostty_render_state_free,
        )?;
        let iterator = OwnedHandle::new(
            "row_iterator_new",
            ghostty_render_state_row_iterator_new,
            ghostty_render_state_row_iterator_free,
        )?;
        let cells = OwnedHandle::new(
            "row_cells_new",
            ghostty_render_state_row_cells_new,
            ghostty_render_state_row_cells_free,
        )?;
        Ok(Self {
            cells,
            iterator,
            state,
        })
    }

    pub(super) fn capture(
        &mut self,
        terminal: Handle,
        rows: u16,
        cols: u16,
    ) -> Result<GhosttyFrame, GhosttyError> {
        let state = self.state.raw();
        let iterator = self.iterator.raw();
        let cells = self.cells.raw();
        check("render_update", unsafe {
            ghostty_render_state_update(state, terminal)
        })?;

        // Every output type is the exact type for its release-header data kind.
        let mut dirty: c_int = 0;
        let mut cursor_visible = false;
        let mut cursor_has_value = false;
        let mut x: u16 = 0;
        let mut y: u16 = 0;
        let mut actual_cols: u16 = 0;
        let mut actual_rows: u16 = 0;
        macro_rules! state_get {
            ($kind:expr, $value:ident) => {
                check("render_state_get", unsafe {
                    ghostty_render_state_get(state, $kind, ptr::from_mut(&mut $value).cast())
                })?
            };
        }
        state_get!(1, actual_cols);
        state_get!(2, actual_rows);
        if (actual_rows, actual_cols) != (rows, cols) {
            return Err(GhosttyError::InvalidOutput);
        }
        state_get!(3, dirty);
        let mut default_background = [0u8; 3];
        let mut default_foreground = [0u8; 3];
        let mut has_cursor_color = false;
        let mut explicit_cursor = [0u8; 3];
        state_get!(5, default_background);
        state_get!(6, default_foreground);
        state_get!(8, has_cursor_color);
        if has_cursor_color {
            state_get!(7, explicit_cursor);
        }
        state_get!(11, cursor_visible);
        state_get!(14, cursor_has_value);
        let cursor = if cursor_has_value {
            state_get!(15, x);
            state_get!(16, y);
            Some((x, y))
        } else {
            None
        };
        let mut iterator_output = iterator;
        state_get!(4, iterator_output);
        if iterator_output != iterator {
            return Err(GhosttyError::InvalidOutput);
        }

        let mut result = Vec::with_capacity(usize::from(rows));
        while unsafe { ghostty_render_state_row_iterator_next(iterator) } {
            if result.len() >= usize::from(rows) {
                return Err(GhosttyError::InvalidOutput);
            }
            let mut row_dirty = false;
            let mut cells_output = cells;
            check("row_dirty", unsafe {
                ghostty_render_state_row_get(iterator, 1, (&mut row_dirty as *mut bool).cast())
            })?;
            check("row_cells", unsafe {
                ghostty_render_state_row_get(iterator, 3, (&mut cells_output as *mut Handle).cast())
            })?;
            if cells_output != cells {
                return Err(GhosttyError::InvalidOutput);
            }
            let mut native_selection = NativeRowSelection {
                size: std::mem::size_of::<NativeRowSelection>(),
                start_x: 0,
                end_x: 0,
            };
            let code = unsafe {
                ghostty_render_state_row_get(
                    iterator,
                    4,
                    ptr::from_mut(&mut native_selection).cast(),
                )
            };
            let selection = if code == NO_VALUE {
                None
            } else {
                check("row_selection", code)?;
                if native_selection.start_x > native_selection.end_x
                    || native_selection.end_x >= cols
                {
                    return Err(GhosttyError::InvalidOutput);
                }
                Some((native_selection.start_x, native_selection.end_x))
            };
            let mut row = Vec::with_capacity(usize::from(cols));
            while unsafe { ghostty_render_state_row_cells_next(cells) } {
                if row.len() >= usize::from(cols) {
                    return Err(GhosttyError::InvalidOutput);
                }
                row.push(read_cell(cells)?);
            }
            if row.len() != usize::from(cols) {
                return Err(GhosttyError::InvalidOutput);
            }
            result.push(GhosttyRow {
                dirty: row_dirty,
                selection,
                cells: row,
            });
        }
        if result.len() != usize::from(rows) {
            return Err(GhosttyError::InvalidOutput);
        }
        // This adapter takes a complete owned copy, including clean rows.
        check("render_clean", unsafe { ghostty_render_state_clean(state) })?;
        Ok(GhosttyFrame {
            dirty,
            cursor,
            cursor_visible,
            default_foreground,
            default_background,
            cursor_color: has_cursor_color.then_some(explicit_cursor),
            rows: result,
        })
    }
}

fn read_cell(cells: Handle) -> Result<GhosttyCell, GhosttyError> {
    let mut raw: u64 = 0;
    check("cell_raw", unsafe {
        ghostty_render_state_row_cells_get(cells, 1, (&mut raw as *mut u64).cast())
    })?;
    let mut wide: c_int = 0;
    check("cell_width", unsafe {
        ghostty_cell_get(raw, 3, (&mut wide as *mut c_int).cast())
    })?;
    let width = match wide {
        0 => CellWidth::Narrow,
        1 => CellWidth::Wide,
        2 => CellWidth::SpacerTail,
        3 => CellWidth::SpacerHead,
        _ => return Err(GhosttyError::InvalidOutput),
    };
    let mut style = NativeStyle::default();
    check("cell_style", unsafe {
        ghostty_render_state_row_cells_get(cells, 2, (&mut style as *mut NativeStyle).cast())
    })?;
    let mut small = [0u8; 32];
    let mut buffer = Buffer {
        ptr: small.as_mut_ptr(),
        cap: small.len(),
        len: 0,
    };
    let code = unsafe {
        ghostty_render_state_row_cells_get(cells, 9, (&mut buffer as *mut Buffer).cast())
    };
    let text = if code == OUT_OF_SPACE {
        if buffer.len > 65536 || buffer.len <= small.len() {
            return Err(GhosttyError::InvalidOutput);
        }
        let mut big = vec![0u8; buffer.len];
        buffer = Buffer {
            ptr: big.as_mut_ptr(),
            cap: big.len(),
            len: 0,
        };
        check("cell_grapheme", unsafe {
            ghostty_render_state_row_cells_get(cells, 9, (&mut buffer as *mut Buffer).cast())
        })?;
        if buffer.len > big.len() {
            return Err(GhosttyError::InvalidOutput);
        }
        big.truncate(buffer.len);
        String::from_utf8(big).map_err(|_| GhosttyError::InvalidOutput)?
    } else {
        check("cell_grapheme", code)?;
        let bytes = small.get(..buffer.len).ok_or(GhosttyError::InvalidOutput)?;
        String::from_utf8(bytes.to_vec()).map_err(|_| GhosttyError::InvalidOutput)?
    };
    Ok(GhosttyCell {
        text,
        width,
        foreground: read_color(cells, 6)?,
        background: read_color(cells, 5)?,
        flags: style.flags,
    })
}

fn read_color(cells: Handle, kind: c_int) -> Result<Option<[u8; 3]>, GhosttyError> {
    let mut rgb = [0u8; 3];
    let code = unsafe { ghostty_render_state_row_cells_get(cells, kind, rgb.as_mut_ptr().cast()) };
    if code == NO_VALUE {
        return Ok(None);
    }
    check("cell_color", code)?;
    Ok(Some(rgb))
}

#[cfg(test)]
mod tests {
    use super::super::GhosttyVt;
    use super::*;

    #[test]
    fn frame_retains_physical_width_truecolor_style_and_cursor() {
        let mut vt = GhosttyVt::new(5, 20).unwrap();
        vt.feed("\x1b[1;38;2;1;2;3;48;2;4;5;6m中A\x1b[0m".as_bytes());
        let frame = vt.render_frame().unwrap();
        assert_eq!(frame.rows.len(), 5);
        assert_eq!(frame.rows[0].cells.len(), 20);
        assert_eq!(frame.rows[0].cells[0].text, "中");
        assert_eq!(frame.rows[0].cells[0].width, CellWidth::Wide);
        assert_eq!(frame.rows[0].cells[1].width, CellWidth::SpacerTail);
        assert_eq!(frame.rows[0].cells[2].text, "A");
        assert_eq!(frame.rows[0].cells[0].foreground, Some([1, 2, 3]));
        assert_eq!(frame.rows[0].cells[0].background, Some([4, 5, 6]));
        assert_eq!(frame.rows[0].cells[0].flags & 1, 1);
        assert_eq!(frame.cursor, Some((3, 0)));
    }

    #[test]
    fn frame_can_be_reused_after_updates_and_resize() {
        let mut vt = GhosttyVt::new(5, 20).unwrap();
        vt.feed(b"abc");
        let first = vt.render_frame().unwrap();
        let second = vt.render_frame().unwrap();
        assert_eq!(first.rows[0].cells, second.rows[0].cells);
        assert_eq!(second.dirty, 0);
        vt.feed(b"\rZ");
        let changed = vt.render_frame().unwrap();
        assert_ne!(changed.dirty, 0);
        assert_eq!(changed.rows[0].cells[0].text, "Z");
        assert_eq!(first.rows[0].cells[0].text, "a");
        vt.resize(6, 22, 8, 16).unwrap();
        let resized = vt.render_frame().unwrap();
        assert_eq!(resized.rows.len(), 6);
        assert_eq!(resized.rows[0].cells.len(), 22);
    }
}
