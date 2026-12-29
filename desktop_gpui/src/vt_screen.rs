//! Bounded Alacritty Terminal ANSI/VT state for GPUI.
//!
//! The native GPUI frontend renders the mature alacritty_terminal grid through
//! the existing StyledRow boundary. Classic Flutter, Host/PTY ownership, and
//! authenticated Session management are deliberately left unchanged. The
//! preview cannot create, attach, resize or control the Host by itself.

use std::ops::Range;
#[cfg(feature = "ghostty-vt-experiment")]
use std::cell::RefCell;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Instant;

use crate::terminal_theme::TerminalTheme;
use alacritty_terminal::event::VoidListener;
use alacritty_terminal::grid::{Dimensions, Scroll};
use alacritty_terminal::index::{Column, Line};
use alacritty_terminal::term::cell::{Cell, Flags};
use alacritty_terminal::term::color::Colors;
use alacritty_terminal::term::{Config, Osc52, Term, TermMode};
use alacritty_terminal::vte::ansi::{Color, NamedColor, Processor, Rgb};

/// Match Classic's default; the Native preference remains local, and Host PTY
/// retention in bytes is separately controlled by the Runtime Host.
pub const DEFAULT_SCROLLBACK_LINES: usize = 10_000;
pub const MIN_SCROLLBACK_LINES: usize = 100;
pub const MAX_SCROLLBACK_LINES: usize = 200_000;
/// How many new rows are counted in one step. Below the 1000 rows that
/// Alacritty keeps in reserve, so trimming them never moves the buffer.
const COUNTED_ROWS: usize = 512;
const DEFAULT_ROWS: u16 = 24;
const DEFAULT_COLS: u16 = 80;
const MAX_RESIZE_CSI_BYTES: usize = 32;
pub const TERMINAL_DEFAULT_FG: u32 = 0xe1e4e8;
pub const TERMINAL_DEFAULT_BG: u32 = 0x15171b;
const CURSOR_FOREGROUND: u32 = 0x15171b;
const CURSOR_BACKGROUND: u32 = 0x93c5fd;

/// User-selected visual cursor. Host VT visibility is still authoritative.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TerminalCursorShape {
    #[default]
    Block,
    Bar,
    Underline,
}

impl TerminalCursorShape {
    pub fn from_setting(value: Option<&str>) -> Self {
        match value {
            Some("bar") => Self::Bar,
            Some("underline") => Self::Underline,
            _ => Self::Block,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CursorPresentation {
    pub shape: TerminalCursorShape,
    pub opacity: f32,
    pub phase_visible: bool,
}

impl CursorPresentation {
    pub fn block(opacity: f32) -> Self {
        Self { shape: TerminalCursorShape::Block, opacity, phase_visible: true }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CursorMarker {
    pub shape: TerminalCursorShape,
    pub column: u16,
    pub width: u16,
    pub color: u32,
}

/// Materialized terminal attributes, independent of GPUI. Colors are RGB,
/// not escape sequences. Each style includes a cursor flag for testing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CellStyle {
    pub fg: u32,
    pub bg: u32,
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
    pub cursor: bool,
}

impl Default for CellStyle {
    fn default() -> Self {
        Self {
            fg: TERMINAL_DEFAULT_FG,
            bg: TERMINAL_DEFAULT_BG,
            bold: false,
            italic: false,
            underline: false,
            cursor: false,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StyleSpan {
    /// UTF-8 byte range into the row text, never a character index.
    pub range: Range<usize>,
    pub style: CellStyle,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StyledRow {
    pub text: String,
    pub spans: Vec<StyleSpan>,
    /// Physical VT columns, independent of fallback font metrics.
    pub columns: u16,
    pub cells: Vec<GridCell>,
    /// A complete fenced block ending on this visible row, never a partial
    /// TUI fragment. Only populated for display when copy buttons are on.
    pub code_copy: Option<String>,
    pub cursor_marker: Option<CursorMarker>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GridCell {
    pub column: u16,
    pub width: u16,
    /// UTF-8 byte range, including all combining marks of this cell.
    pub range: Range<usize>,
}

/// Classic accepts backtick/tilde fences with up to four leading spaces
/// and optional quote gutters. Return the exact prefix to strip from code.
/// xterm's default separators, shared with the Classic frontend. A
/// nonblank configured string replaces this set, just as in Classic.
pub const CLASSIC_WORD_SEPARATORS: &str = " \t'\"│`|:;,()[]{}<>$\0";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VtWordSelection {
    pub text: String,
    pub columns: Vec<(usize, Range<u16>)>,
    revision: u64,
    offset: usize,
    dimensions: (u16,u16),
}

impl VtWordSelection {
    pub fn matches_screen(&self,screen:&VtScreen)->bool {
        self.offset==screen.scrollback_offset()
            && self.dimensions==screen.dimensions()
            && self.revision==screen.search_revision()
    }
    pub fn columns_at(&self,row:usize)->Option<Range<u16>> {
        self.columns.iter().find(|(index,_)|*index==row).map(|(_,range)|range.clone())
    }
}

fn code_fence(text:&str)->Option<(&str,char,usize,&str)>{
    let text=text.trim_end();
    let mut pos=0;
    for ch in text.chars().take(4){
        if !matches!(ch,' '| '\t'){break;}
        pos+=ch.len_utf8();
    }
    if let Some(ch)=text[pos..].chars().next().filter(|ch|matches!(ch,'│'|'┃'|'>')){
        pos+=ch.len_utf8();
        if text[pos..].starts_with(' '){pos+=1;}
    }
    let marker=text[pos..].chars().next()?;
    if !matches!(marker,'`'|'~'){return None;}
    let count=text[pos..].chars().take_while(|c|*c==marker).count();
    if count<3{return None;}
    Some((&text[..pos],marker,count,text[pos+count..].trim()))
}

pub(crate) fn indexed_rgb(index: u8) -> u32 {
    const ANSI: [u32; 16] = [
        0x000000, 0xcd3131, 0x0dbc79, 0xe5e510, 0x2472c8, 0xbc3fbc, 0x11a8cd, 0xe5e5e5, 0x666666,
        0xf14c4c, 0x23d18b, 0xf5f543, 0x3b8eea, 0xd670d6, 0x29b8db, 0xffffff,
    ];
    match index {
        0..=15 => ANSI[index as usize],
        16..=231 => {
            let n = index - 16;
            let rgb_component = |v: u8| if v == 0 { 0 } else { 55 + 40 * u32::from(v) };
            (rgb_component(n / 36) << 16) | (rgb_component((n / 6) % 6) << 8) | rgb_component(n % 6)
        }
        232..=255 => {
            let g = 8 + 10 * u32::from(index - 232);
            (g << 16) | (g << 8) | g
        }
    }
}

fn rgb_value(rgb: Rgb) -> u32 {
    (u32::from(rgb.r) << 16) | (u32::from(rgb.g) << 8) | u32::from(rgb.b)
}

fn color_rgb(color: Color, colors: &Colors, default: u32, theme: Option<&TerminalTheme>) -> u32 {
    match color {
        // Keep explicit true color and OSC overrides unchanged.
        Color::Spec(rgb) => rgb_value(rgb),
        Color::Indexed(index) => colors[usize::from(index)]
            .map(rgb_value)
            .unwrap_or_else(|| {
                if index < 16 {
                    theme.map_or_else(|| indexed_rgb(index), |theme| theme.ansi[index as usize])
                } else {
                    indexed_rgb(index)
                }
            }),
        Color::Named(named) => {
            if let Some(value) = colors[named] {
                return rgb_value(value);
            }
            match named {
                NamedColor::Foreground
                | NamedColor::BrightForeground
                | NamedColor::DimForeground => {
                    theme.map_or(TERMINAL_DEFAULT_FG, |theme| theme.foreground)
                }
                NamedColor::Background => {
                    theme.map_or(TERMINAL_DEFAULT_BG, |theme| theme.background)
                }
                NamedColor::Cursor => theme.map_or(CURSOR_BACKGROUND, |theme| theme.cursor),
                _ => {
                    let index = named as usize;
                    if index < 16 {
                        theme.map_or_else(|| indexed_rgb(index as u8), |theme| theme.ansi[index])
                    } else if (259..=266).contains(&index) {
                        let bright = index - 259;
                        theme.map_or_else(|| indexed_rgb(bright as u8), |theme| theme.ansi[bright])
                    } else {
                        default
                    }
                }
            }
        }
    }
}

pub(crate) fn blend_cursor_rgb(base: u32, cursor: u32, opacity: f32) -> u32 {
    let alpha = if opacity.is_finite() { opacity.clamp(0.0, 1.0) } else { 1.0 };
    [16,8,0].into_iter().fold(0, |rgb, shift| {
        let a = ((base >> shift) & 255) as f32;
        let b = ((cursor >> shift) & 255) as f32;
        rgb | (((a + (b-a)*alpha).round() as u32) << shift)
    })
}

fn cell_style(
    cell: &Cell,
    colors: &Colors,
    cursor: bool,
    theme: Option<&TerminalTheme>,
    cursor_opacity: f32,
) -> CellStyle {
    let mut fg = color_rgb(
        cell.fg,
        colors,
        theme.map_or(TERMINAL_DEFAULT_FG, |theme| theme.foreground),
        theme,
    );
    let mut bg = color_rgb(
        cell.bg,
        colors,
        theme.map_or(TERMINAL_DEFAULT_BG, |theme| theme.background),
        theme,
    );
    if cell.flags.contains(Flags::INVERSE) {
        std::mem::swap(&mut fg, &mut bg);
    }
    if cursor {
        fg = blend_cursor_rgb(fg, theme.map_or(CURSOR_FOREGROUND, |theme| theme.background), cursor_opacity);
        bg = blend_cursor_rgb(bg, theme.map_or(CURSOR_BACKGROUND, |theme| theme.cursor), cursor_opacity);
    }
    CellStyle {
        fg,
        bg,
        bold: cell.flags.contains(Flags::BOLD),
        italic: cell.flags.contains(Flags::ITALIC),
        underline: cell.flags.intersects(Flags::ALL_UNDERLINES),
        cursor,
    }
}

/// Tracks only the bounded ConPTY/xterm window resize report
/// CSI 8;rows;cols t across incremental Host reads. Other control sequences
/// stay the responsibility of the Alacritty parser; this probe never consumes or
/// rewrites them and cannot trigger a Host resize.
#[derive(Default, Clone)]
pub(crate) struct ConptyResizeProbe {
    candidate: Vec<u8>,
}

impl ConptyResizeProbe {
    pub(crate) fn observe(&mut self, byte: u8) -> Option<(u16, u16)> {
        if byte == b'\x1b' {
            self.candidate.clear();
            self.candidate.push(byte);
            return None;
        }
        if self.candidate.is_empty() {
            return None;
        }
        self.candidate.push(byte);
        let candidate = self.candidate.as_slice();
        const PREFIX: &[u8] = b"\x1b[8;";
        if candidate.len() > MAX_RESIZE_CSI_BYTES
            || (candidate.len() <= PREFIX.len() && !PREFIX.starts_with(candidate))
        {
            self.candidate.clear();
            return None;
        }
        if candidate.len() <= PREFIX.len() {
            return None;
        }
        let args = &candidate[PREFIX.len()..];
        if args.last() == Some(&b't') {
            let payload = &args[..args.len() - 1];
            let mut values = payload.split(|byte| *byte == b';');
            let rows = values.next().and_then(parse_resize_number);
            let cols = values.next().and_then(parse_resize_number);
            let result = if values.next().is_none() {
                rows.zip(cols)
            } else {
                None
            };
            self.candidate.clear();
            return result;
        }
        if args
            .iter()
            .any(|byte| !byte.is_ascii_digit() && *byte != b';')
            || args.iter().filter(|byte| **byte == b';').count() > 1
        {
            self.candidate.clear();
        }
        None
    }
}

fn parse_resize_number(bytes: &[u8]) -> Option<u16> {
    (!bytes.is_empty() && bytes.iter().all(u8::is_ascii_digit))
        .then(|| std::str::from_utf8(bytes).ok()?.parse::<u16>().ok())
        .flatten()
        .filter(|value| *value > 0)
}

#[derive(Debug, Clone, Copy)]
struct PreviewDimensions {
    rows: usize,
    cols: usize,
}

impl Dimensions for PreviewDimensions {
    fn total_lines(&self) -> usize {
        self.rows
    }
    fn screen_lines(&self) -> usize {
        self.rows
    }
    fn columns(&self) -> usize {
        self.cols
    }
}

/// Search offsets use the current Alacritty grid coordinate (negative for
/// history), not a flattened transcript or ANSI byte offset. A screen revision
/// fences all coordinates across scrollback trimming, resize and replay.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TerminalSearchHit {
    pub line: i32,
    pub range: Range<usize>,
}

#[derive(Clone, Debug, Default)]
pub struct TerminalSearchResults {
    pub revision: u64,
    pub hits: Vec<TerminalSearchHit>,
    pub scanned_rows: usize,
    pub total_rows: usize,
    pub total_matches: usize,
}

// Bound work per UI update, not the total retained history.
pub const TERMINAL_SEARCH_CHUNK_ROWS: usize = 512;
pub const TERMINAL_SEARCH_MAX_HITS: usize = 4_096;

fn next_search_revision() -> u64 {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    NEXT.fetch_add(1, Ordering::Relaxed)
}

/// Fold Unicode while retaining original byte boundaries, including characters
/// such as capital dotted I whose lowercase expansion changes byte length.
pub(crate) fn literal_match_ranges(text: &str, needle: &str, folded_needle: &str) -> Vec<Range<usize>> {
    if needle.is_empty() || folded_needle.is_empty() {
        return Vec::new();
    }
    if text.is_ascii() && needle.is_ascii() {
        return text
            .to_ascii_lowercase()
            .match_indices(folded_needle)
            .map(|(start, matched)| start..start + matched.len())
            .collect();
    }
    let mut folded = String::with_capacity(text.len());
    let mut boundaries = Vec::with_capacity(text.chars().count() + 1);
    for (index, ch) in text.char_indices() {
        boundaries.push((folded.len(), index));
        folded.extend(ch.to_lowercase());
    }
    boundaries.push((folded.len(), text.len()));
    folded
        .match_indices(folded_needle)
        .filter_map(|(start, matched)| {
            let end = start + matched.len();
            let first = boundaries
                .partition_point(|(folded, _)| *folded <= start)
                .saturating_sub(1);
            let last = boundaries.partition_point(|(folded, _)| *folded < end);
            Some(boundaries.get(first)?.1..boundaries.get(last)?.1)
        })
        .collect()
}

/// GPUI-compatible screen facade over the Alacritty grid and VTE processor.
///
/// This layer materializes visible RGB spans but never owns or starts PTYs.
pub struct VtScreen {
    terminal: Term<VoidListener>,
    processor: Processor,
    rows: u16,
    cols: u16,
    scrollback_lines: usize,
    resize_probe: ConptyResizeProbe,
    osc52: crate::terminal_osc52::Osc52Probe,
    search_revision: AtomicU64,
    /// Changes when rows lose their numbers: a resize or another screen.
    text_epoch: u64,
    /// Rows that ever left the top of the main screen.
    scrolled_rows: i64,
    #[cfg(feature = "ghostty-vt-experiment")]
    pub(crate) ghostty: RefCell<Option<crate::ghostty_stream_mirror::GhosttyStreamMirror>>,
    #[cfg(feature = "ghostty-vt-experiment")]
    ghostty_visible: bool,
    #[cfg(feature = "ghostty-vt-experiment")]
    ghostty_input_epoch: u64,
    #[cfg(all(feature = "ghostty-vt-experiment", any(debug_assertions, feature = "ghostty-vt-default-preview")))]
    ghostty_projected_frames: AtomicU64,
}

impl std::fmt::Debug for VtScreen {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("VtScreen")
            .field("backend", &"alacritty_terminal")
            .field("rows", &self.rows)
            .field("cols", &self.cols)
            .finish_non_exhaustive()
    }
}

impl Default for VtScreen {
    fn default() -> Self {
        Self::new(DEFAULT_ROWS, DEFAULT_COLS)
    }
}

impl VtScreen {
    pub fn new(rows: u16, cols: u16) -> Self {
        Self::with_scrollback(rows, cols, DEFAULT_SCROLLBACK_LINES)
    }

    pub fn with_scrollback(rows: u16, cols: u16, scrollback_lines: usize) -> Self {
        let scrollback_lines = scrollback_lines.clamp(MIN_SCROLLBACK_LINES, MAX_SCROLLBACK_LINES);
        let rows = rows.clamp(5, 200);
        let cols = cols.clamp(20, 512);
        let config = Config {
            scrolling_history: scrollback_lines + COUNTED_ROWS,
            // A Host transcript must never trigger a GPUI clipboard read/write.
            osc52: Osc52::Disabled,
            ..Config::default()
        };
        let dims = PreviewDimensions {
            rows: usize::from(rows),
            cols: usize::from(cols),
        };
        let terminal = Term::new(config, &dims, VoidListener);
        Self {
            terminal,
            processor: Processor::new(),
            rows,
            cols,
            scrollback_lines,
            resize_probe: ConptyResizeProbe::default(),
            osc52: crate::terminal_osc52::Osc52Probe::default(),
            search_revision: AtomicU64::new(next_search_revision()),
            text_epoch: next_search_revision(),
            scrolled_rows: 0,
            #[cfg(feature = "ghostty-vt-experiment")]
            ghostty: RefCell::new(None),
            #[cfg(feature = "ghostty-vt-experiment")]
            ghostty_visible: false,
            #[cfg(feature = "ghostty-vt-experiment")]
            ghostty_input_epoch: next_search_revision(),
            #[cfg(all(feature = "ghostty-vt-experiment", any(debug_assertions, feature = "ghostty-vt-default-preview")))]
            ghostty_projected_frames: AtomicU64::new(0),
        }
    }

    /// Attach only to a newly staged authoritative Host snapshot.
    #[cfg(feature = "ghostty-vt-experiment")]
    pub(crate) fn start_ghostty(&mut self, visible: bool) {
        self.ghostty_visible = visible;
        self.ghostty_input_epoch = next_search_revision();
        #[cfg(any(debug_assertions, feature = "ghostty-vt-default-preview"))]
        self.ghostty_projected_frames.store(0, Ordering::Relaxed);
        *self.ghostty.get_mut() = crate::ghostty_stream_mirror::GhosttyStreamMirror::new(self.rows, self.cols, self.scrollback_lines).ok();
        self.search_revision.store(next_search_revision(), Ordering::Relaxed);
    }

    #[cfg(feature = "ghostty-vt-experiment")]
    pub(crate) fn disable_ghostty(&mut self) {
        if self.ghostty.get_mut().take().is_some() {
            self.search_revision.store(next_search_revision(), Ordering::Relaxed);
        }
        self.ghostty_visible = false;
    }

    #[cfg(feature = "ghostty-vt-experiment")]
    pub(crate) fn feed_ghostty_raw(&mut self, bytes: &[u8]) {
        if self.ghostty.get_mut().is_some() && !bytes.is_empty() {
            crate::ghostty_stream_mirror::feed_or_disable(self.ghostty.get_mut(), bytes);
            self.search_revision.store(next_search_revision(), Ordering::Relaxed);
        }
    }

    #[cfg(feature = "ghostty-vt-experiment")]
    pub(crate) fn resize_ghostty_to_preview(&mut self) {
        let dimensions = self.dimensions();
        let was_some = self.ghostty.get_mut().is_some();
        crate::ghostty_stream_mirror::resize_or_disable(self.ghostty.get_mut(), dimensions);
        if was_some && self.ghostty.get_mut().is_none() {
            self.search_revision.store(next_search_revision(), Ordering::Relaxed);
        }
    }

    #[cfg(feature = "ghostty-vt-experiment")]
    pub fn uses_ghostty(&self) -> bool {
        self.ghostty_visible && self.ghostty.borrow().is_some()
    }

    /// All visible operations use one backend. On native failure retire the
    /// entire mirror and invalidate every old selection/search coordinate.
    /// Never mix native data and backup data within a successful operation.
    #[cfg(feature = "ghostty-vt-experiment")]
    fn try_visible<T>(&self, action: impl FnOnce(&mut crate::ghostty_stream_mirror::GhosttyStreamMirror) -> Result<T, crate::ghostty_vt::GhosttyError>) -> Option<T> {
        if !self.ghostty_visible { return None; }
        let mut slot = self.ghostty.borrow_mut();
        match action(slot.as_mut()?) {
            Ok(value) => Some(value),
            Err(_) => {
                *slot = None;
                self.search_revision.store(next_search_revision(), Ordering::Relaxed);
                None
            }
        }
    }

    /// An input lease changes only on backend replacement, not on ordinary
    /// output. Do not use the content/search revision for held keys.
    pub fn ghostty_input_epoch(&self)->Option<u64>{
        #[cfg(feature = "ghostty-vt-experiment")]
        if self.uses_ghostty(){return Some(self.ghostty_input_epoch);}
        None
    }

    /// Successful themed Ghostty grid projections. Plain diagnostic reads
    /// cannot increment this isolated acceptance counter.
    #[cfg(all(feature = "ghostty-vt-experiment", any(debug_assertions, feature = "ghostty-vt-default-preview")))]
    pub fn ghostty_projected_frames(&self)->u64{
        self.ghostty_projected_frames.load(Ordering::Relaxed)
    }

    #[cfg(feature = "ghostty-vt-experiment")]
    pub(crate) fn ghostty_keyboard_flags(&self)->Option<u8>{
        if !self.ghostty_visible{return None;}
        self.ghostty.borrow().as_ref()?.vt.modes().ok().map(|m|m.kitty_keyboard_flags)
    }

    #[cfg(feature = "ghostty-vt-experiment")]
    pub(crate) fn ghostty_focus_bytes(&self,focused:bool)->Option<Result<Vec<u8>,crate::ghostty_vt::GhosttyError>>{
        if !self.ghostty_visible{return None;}
        self.ghostty.borrow().as_ref().map(|m|m.vt.encode_focus(focused))
    }

    // Return None only when the visible native backend is not enabled.
    // Encoder errors are not permission to resend a different sequence.
    #[cfg(feature = "ghostty-vt-experiment")]
    pub(crate) fn ghostty_key_bytes(&self, input: crate::ghostty_vt::GhosttyKeyInput<'_>) -> Option<Result<Vec<u8>, crate::ghostty_vt::GhosttyError>> {
        if !self.ghostty_visible { return None; }
        self.ghostty.borrow_mut().as_mut().map(|m| m.vt.encode_key(input))
    }

    #[cfg(feature = "ghostty-vt-experiment")]
    pub(crate) fn ghostty_paste_bytes(&self, text: &str) -> Option<Result<Vec<u8>, crate::ghostty_vt::GhosttyError>> {
        if !self.ghostty_visible { return None; }
        self.ghostty.borrow().as_ref().map(|m| m.vt.encode_paste(text, false))
    }

    #[cfg(feature = "ghostty-vt-experiment")]
    pub(crate) fn ghostty_mouse_bytes(&self, geometry: crate::ghostty_vt::GhosttyMouseGeometry, input: crate::ghostty_vt::GhosttyMouseInput) -> Option<Result<Vec<u8>, crate::ghostty_vt::GhosttyError>> {
        if !self.ghostty_visible { return None; }
        let mut slot = self.ghostty.borrow_mut();
        let mirror = slot.as_mut()?;
        let modes = match mirror.vt.modes() { Ok(m) => m, Err(e) => return Some(Err(e)) };
        let offset = match mirror.vt.scrollback() { Ok(s) => s.offset, Err(e) => return Some(Err(e)) };
        if !modes.mouse_tracking || offset != 0 { return None; }
        Some(mirror.vt.encode_mouse(geometry,input))
    }

    #[cfg(feature = "ghostty-vt-experiment")]
    pub(crate) fn replace_ghostty(&mut self, mirror: crate::ghostty_stream_mirror::GhosttyStreamMirror) {
        *self.ghostty.get_mut() = Some(mirror);
        self.ghostty_input_epoch = next_search_revision();
        #[cfg(any(debug_assertions, feature = "ghostty-vt-default-preview"))]
        self.ghostty_projected_frames.store(0, Ordering::Relaxed);
        self.search_revision.store(next_search_revision(), Ordering::Relaxed);
    }

    #[cfg(feature = "ghostty-vt-experiment")]
    fn align_backup_offset(&mut self, offset: usize) {
        let backup = self.terminal.grid().display_offset();
        let offset = offset.min(self.terminal.grid().history_size());
        self.terminal.scroll_display(Scroll::Delta(offset as i32 - backup as i32));
    }

    pub fn feed(&mut self, text: &str) {
        let _ = self.feed_with_osc52(text, false);
    }

    pub fn invalidate_pending_osc52(&mut self) {
        self.osc52.invalidate();
    }

    /// History and ordinary rendering use feed(), with effects disabled.
    /// Only the caller that verified a fresh foreground stream may opt in.
    pub fn feed_with_osc52(&mut self, text: &str, allow: bool) -> Option<String> {
        let clipboard = self.osc52.feed(text.as_bytes(), allow);
        if !text.is_empty() {
            self.search_revision.store(next_search_revision(), Ordering::Relaxed);
        }
        let bytes = text.as_bytes();
        let mut start = 0;
        for (offset, byte) in bytes.iter().copied().enumerate() {
            if let Some((rows, cols)) = self.resize_probe.observe(byte) {
                // Parse ConPTY's resize notification at the old size, then
                // adjust the local grid before processing the following redraw.
                // Incremental reads may split the CSI across several chunks.
                self.advance(&bytes[start..=offset]);
                self.set_preview_size(rows, cols);
                start = offset + 1;
            }
        }
        self.advance(&bytes[start..]);
        clipboard
    }

    fn advance(&mut self, bytes: &[u8]) {
        // A byte prints one new row at most, except for rare scroll commands.
        for part in bytes.chunks(COUNTED_ROWS) {
            self.count_scrolled_rows(|screen| screen.processor.advance(&mut screen.terminal, part));
        }
    }

    /// Once the history is full its size no longer tells how far the text
    /// moved, so it may grow a little further during each step.
    fn count_scrolled_rows(&mut self, step: impl FnOnce(&mut Self)) {
        let alternate = |screen: &Self| screen.terminal.mode().contains(TermMode::ALT_SCREEN);
        let (was_alternate, before) = (alternate(self), self.terminal.grid().history_size());
        step(self);
        if was_alternate != alternate(self) {
            self.text_epoch = next_search_revision();
        } else if !was_alternate {
            let after = self.terminal.grid().history_size();
            if after >= self.scrollback_lines + COUNTED_ROWS {
                self.text_epoch = next_search_revision();
            }
            self.scrolled_rows += after.saturating_sub(before) as i64;
        }
        self.trim_history();
    }

    fn trim_history(&mut self) {
        if !self.terminal.mode().contains(TermMode::ALT_SCREEN)
            && self.terminal.grid().history_size() > self.scrollback_lines
        {
            let grid = self.terminal.grid_mut();
            grid.update_history(self.scrollback_lines);
            grid.update_history(self.scrollback_lines + COUNTED_ROWS);
        }
    }

    pub(crate) fn text_epoch(&self) -> (u64, Option<u64>) {
        (self.text_epoch, self.ghostty_input_epoch())
    }

    pub(crate) fn scrolled_rows(&self) -> i64 {
        self.scrolled_rows
    }

    /// Text of some cells, where row 0 is the top of the live screen and
    /// negative rows are history. A wide character counts from either half.
    pub(crate) fn cells_text(&self, line: i64, columns: Range<u16>) -> Option<String> {
        let line = i32::try_from(line).ok()?;
        #[cfg(feature = "ghostty-vt-experiment")]
        if let Some(text) = self.try_visible(|m| m.vt.visible_cells_text(line, columns.clone())) { return text; }
        let grid = self.terminal.grid();
        if line < -(grid.history_size() as i32) || line >= i32::from(self.rows) || columns.end > self.cols {
            return None;
        }
        let row = &grid[Line(line)];
        let mut start = usize::from(columns.start);
        if start > 0 && start < usize::from(self.cols) && row[Column(start)].flags.contains(Flags::WIDE_CHAR_SPACER) {
            start -= 1;
        }
        let mut text = String::new();
        for column in start..usize::from(columns.end) {
            let cell = &row[Column(column)];
            if cell.flags.contains(Flags::WIDE_CHAR_SPACER) {
                continue;
            }
            if cell.flags.contains(Flags::HIDDEN) {
                text.push(' ');
                continue;
            }
            text.push(cell.c);
            text.extend(cell.zerowidth().into_iter().flatten());
        }
        Some(text)
    }

    pub(crate) fn row_wraps(&self, line: i64) -> bool {
        i32::try_from(line).is_ok_and(|line| self.line_wraps(line))
    }

    /// A program is between the start and end marks of one screen update
    /// (DEC mode 2026), so the grid still shows the previous picture. An
    /// update without its end mark is shown when its time is over.
    pub fn synchronized_update_pending(&mut self, now: Instant) -> bool {
        match self.processor.sync_timeout().sync_timeout() {
            None => false,
            Some(end) if now < end => true,
            Some(_) => {
                self.count_scrolled_rows(|screen| screen.processor.stop_sync(&mut screen.terminal));
                self.search_revision.store(next_search_revision(), Ordering::Relaxed);
                false
            }
        }
    }

    pub fn reset(&mut self) {
        *self = Self::with_scrollback(self.rows, self.cols, self.scrollback_lines);
    }

    pub fn scrollback_lines(&self) -> usize {
        self.scrollback_lines
    }

    /// Update the Alacritty ring in place. This applies to existing sessions
    /// without dropping their screen, dirty input, active PTY or ANSI state.
    pub fn set_scrollback_lines(&mut self, lines: usize) {
        let lines = lines.clamp(MIN_SCROLLBACK_LINES, MAX_SCROLLBACK_LINES);
        if lines == self.scrollback_lines {
            return;
        }
        self.scrollback_lines = lines;
        #[cfg(feature = "ghostty-vt-experiment")]
        crate::ghostty_stream_mirror::set_limits_or_disable(self.ghostty.get_mut(), lines);
        self.search_revision.store(next_search_revision(), Ordering::Relaxed);
        self.terminal.set_options(Config {
            scrolling_history: lines + COUNTED_ROWS,
            osc52: Osc52::Disabled,
            ..Config::default()
        });
        self.trim_history();
    }

    pub fn scrollback_offset(&self) -> usize {
        #[cfg(feature = "ghostty-vt-experiment")]
        if let Some(offset) = self.try_visible(|m| Ok(m.vt.scrollback()?.offset)) { return offset; }
        self.terminal.grid().display_offset()
    }

    pub fn scrollback_available(&self) -> usize {
        #[cfg(feature = "ghostty-vt-experiment")]
        if let Some(rows) = self.try_visible(|m| Ok(m.vt.scrollback()?.available)) { return rows; }
        self.terminal.grid().history_size()
    }

    /// Estimate live cell storage in both grids and primary scrollback.
    /// Allocator slack, extended graphemes and renderer caches are not RSS.
    pub fn estimated_buffer_bytes(&self) -> usize {
        let lines=self.scrollback_available().saturating_add(usize::from(self.rows)*2);
        lines.saturating_mul(
            usize::from(self.cols).saturating_mul(std::mem::size_of::<Cell>()).saturating_add(32),
        )
    }

    /// Scroll only the standard terminal buffer, never a full-screen TUI's
    /// alternate screen. Returning false lets the normal PTY key path work.
    pub fn scroll_history_page(&mut self, toward_older: bool) -> bool {
        #[cfg(feature = "ghostty-vt-experiment")]
        if let Some((changed, offset)) = self.try_visible(|m| {
            let changed = m.vt.scroll_history_page(toward_older)?;
            Ok((changed, m.vt.scrollback()?.offset))
        }) {
            self.align_backup_offset(offset);
            return changed;
        }
        if self.alternate_screen() {
            return false;
        }
        let before = self.scrollback_offset();
        self.terminal.scroll_display(if toward_older {
            Scroll::PageUp
        } else {
            Scroll::PageDown
        });
        self.scrollback_offset() != before
    }

    /// Scrolls through the history; positive lines go older. No PTY
    /// resize, output replay, or scroll inside alternate-screen TUI.
    pub fn scroll_history_lines(&mut self, lines: i32) -> bool {
        #[cfg(feature = "ghostty-vt-experiment")]
        if let Some((changed, offset)) = self.try_visible(|m| {
                let state=m.vt.scrollback()?;
                if m.vt.alternate_screen()? {return Ok((false,state.offset));}
                let desired=(state.offset as i64+i64::from(lines)).clamp(0,state.available as i64) as usize;
                let changed=m.vt.scroll_to_offset(desired)?;
                Ok((changed,m.vt.scrollback()?.offset))
        }) {
            self.align_backup_offset(offset);
            return changed;
        }
        if self.alternate_screen() {
            return false;
        }
        let before = self.scrollback_offset();
        self.terminal.scroll_display(Scroll::Delta(lines));
        self.scrollback_offset() != before
    }

    pub fn scroll_to_live(&mut self) -> bool {
        #[cfg(feature = "ghostty-vt-experiment")]
        if let Some(changed) = self.try_visible(|m| m.vt.scroll_to_live()) {
            self.align_backup_offset(0);
            return changed;
        }
        if self.alternate_screen() {
            return false;
        }
        let before = self.scrollback_offset();
        self.terminal.scroll_display(Scroll::Bottom);
        self.scrollback_offset() != before
    }

    pub fn search_revision(&self) -> u64 {
        self.search_revision.load(Ordering::Relaxed)
    }

    pub fn search_row_text(&self, line: i32) -> Option<String> {
        self.grid_row_text(line,false)
    }

    fn grid_row_text(&self, line: i32, preserve_trailing_cells: bool) -> Option<String> {
        #[cfg(feature = "ghostty-vt-experiment")]
        if let Some(row) = self.try_visible(|m| m.vt.visible_grid_row_text(line, preserve_trailing_cells)) { return row; }
        let history = self.terminal.grid().history_size() as i32;
        if line < -history || line >= i32::from(self.rows) {
            return None;
        }
        let grid = self.terminal.grid();
        let mut text = String::with_capacity(usize::from(self.cols));
        for col in 0..self.cols {
            let cell = &grid[Line(line)][Column(usize::from(col))];
            if cell.flags.contains(Flags::WIDE_CHAR_SPACER) {
                continue;
            }
            if cell.flags.contains(Flags::HIDDEN) {
                text.push(' ');
            } else {
                text.push(cell.c);
                if let Some(marks) = cell.zerowidth() {
                    text.extend(marks.iter().copied());
                }
            }
        }
        if !preserve_trailing_cells { text.truncate(text.trim_end_matches(' ').len()); }
        Some(text)
    }

    fn line_wraps(&self, line: i32) -> bool {
        #[cfg(feature = "ghostty-vt-experiment")]
        if let Some(wraps) = self.try_visible(|m| m.vt.visible_line_wraps(line)) { return wraps; }
        let history = self.terminal.grid().history_size() as i32;
        line >= -history && line < i32::from(self.rows)
            && self.terminal.grid()[Line(line)][Column(usize::from(self.cols.saturating_sub(1)))].flags.contains(Flags::WRAPLINE)
    }

    /// Match Classic's explicit Markdown fences, including quote gutters,
    /// bounded history lookback and wrapped lines. Never copy an open fence.
    fn visible_fenced_code_blocks(&self) -> Vec<(usize, String)> {
        const MAX_SCAN: i32 = 600;
        const MAX_BYTES: usize = 128 * 1024;
        let top = -(self.scrollback_offset() as i32);
        let end = top + i32::from(self.rows);
        let first = (top - MAX_SCAN).max(-(self.scrollback_available() as i32));
        let mut opening: Option<(i32, String, char, usize)> = None;
        let mut result = Vec::new();
        let mut total = 0usize;
        for line in first..end {
            if self.line_wraps(line-1) || self.line_wraps(line) { continue; }
            let Some(text)=self.search_row_text(line) else { continue; };
            let Some((prefix, marker, count, language)) = code_fence(&text) else { continue; };
            if let Some((start, old_prefix, old_marker, old_count))=opening.as_ref() {
                if marker==*old_marker && count>=*old_count && language.is_empty() {
                    if line>=top && line>*start+1 && line-*start<=MAX_SCAN {
                        // Claude's virtualized viewport marker means visible text
                        // may be only a fragment; defer to canonical recovery.
                        let suspect = ((line-8).max(first)..(line+13).min(end)).any(|i|self.search_row_text(i).is_some_and(|t|t.contains("Jump to bottom")));
                        if !suspect {
                            let mut code=String::new();
                            let mut complete=true;
                            for i in (*start+1)..line {
                                let wrapped=self.line_wraps(i-1);
                                let Some(text)=self.grid_row_text(i,self.line_wraps(i)) else {complete=false;break;};
                                if i>*start+1 && !wrapped {code.push('\n');}
                                let body=if wrapped {text.as_str()}else{text.strip_prefix(old_prefix.as_str()).unwrap_or(&text)};
                                code.push_str(body);
                                if code.len()>MAX_BYTES {complete=false;break;}
                            }
                            if complete && !code.trim().is_empty() && !code.contains("Jump to bottom") && total+code.len()<=MAX_BYTES {
                                total+=code.len();result.push(((line-top) as usize,code));
                            }
                        }
                    }
                    opening=None;
                    continue;
                }
                if language.is_empty(){continue;}
            }
            opening=Some((line,prefix.to_owned(),marker,count));
        }
        result
    }

    /// Start a search against the exact retained grid, not a fixed recent
    /// suffix. Callers on the UI thread advance it in bounded chunks.
    pub fn begin_literal_search(&self) -> TerminalSearchResults {
        let total_rows = self.scrollback_available() + usize::from(self.rows);
        TerminalSearchResults {
            revision: self.search_revision(),
            total_rows,
            ..Default::default()
        }
    }

    /// Visit at most max_rows additional rows, newest to oldest. Keep the
    /// newest bounded set of matches in chronological order. Refuse to mix
    /// coordinates from different revisions (output, resize, reset or trim).
    pub fn scan_literal_search_chunk(
        &self, query: &str, result: &mut TerminalSearchResults, max_rows: usize,
    ) -> bool {
        if result.revision != self.search_revision()
            || result.total_rows != self.scrollback_available() + usize::from(self.rows)
            || result.scanned_rows >= result.total_rows
            || query.is_empty() || query.len() > 512 || max_rows == 0
        {
            return false;
        }
        let folded = query.to_lowercase();
        let end = i32::from(self.rows) - result.scanned_rows as i32;
        #[cfg(feature = "ghostty-vt-experiment")]
        let max_rows = if self.uses_ghostty() { max_rows.min((16_384 / usize::from(self.cols)).max(1)) } else { max_rows };
        let count = (result.total_rows - result.scanned_rows).min(max_rows);
        let start = end - count as i32;
        let mut older_hits = Vec::new();
        for line in (start..end).rev() {
            result.scanned_rows += 1;
            let text = self.search_row_text(line);
            if result.revision != self.search_revision() { return false; }
            let Some(text) = text else { continue; };
            for range in literal_match_ranges(&text, query, &folded).into_iter().rev() {
                result.total_matches += 1;
                if result.hits.len() + older_hits.len() < TERMINAL_SEARCH_MAX_HITS {
                    older_hits.push(TerminalSearchHit { line, range });
                }
            }
        }
        if !older_hits.is_empty() {
            older_hits.reverse();
            older_hits.append(&mut result.hits);
            result.hits = older_hits;
        }
        true
    }

    /// Synchronous convenience for non-UI callers and regression tests.
    /// The native Workbench uses the incremental entry points above.
    pub fn search_literal(&self, query: &str) -> TerminalSearchResults {
        let mut result = self.begin_literal_search();
        while self.scan_literal_search_chunk(query, &mut result, usize::MAX) {}
        result
    }

    /// Jump only while the search still describes this exact buffer revision.
    /// The selected row is centered where possible; never scroll a TUI's
    /// alternate screen. Its on-screen matches are already visible.
    pub fn reveal_search_hit(&mut self, revision: u64, hit: &TerminalSearchHit) -> bool {
        if revision != self.search_revision()
            || self
                .search_row_text(hit.line)
                .is_none_or(|text| text.get(hit.range.clone()).is_none())
        {
            return false;
        }
        if revision != self.search_revision() { return false; }
        #[cfg(feature = "ghostty-vt-experiment")]
        if self.uses_ghostty() {
            let desired = (i32::from(self.rows) / 2 - hit.line).max(0) as usize;
            let Some(offset) = self.try_visible(|m| {
                if !m.vt.alternate_screen()? { m.vt.scroll_to_offset(desired)?; }
                Ok(m.vt.scrollback()?.offset)
            }) else { return false; };
            self.align_backup_offset(offset);
            return true;
        }
        if !self.alternate_screen() {
            let desired =
                (i32::from(self.rows) / 2 - hit.line).clamp(0, self.scrollback_available() as i32);
            self.terminal
                .scroll_display(Scroll::Delta(desired - self.scrollback_offset() as i32));
        }
        true
    }

    pub fn visible_search_row(&self, revision: u64, hit: &TerminalSearchHit) -> Option<usize> {
        if revision != self.search_revision() {
            return None;
        }
        let row = hit.line + self.scrollback_offset() as i32;
        if revision != self.search_revision() { return None; }
        (0..i32::from(self.rows))
            .contains(&row)
            .then_some(row as usize)
    }

    /// Visible text snapshot only. Escape and OSC control sequences cannot
    /// become text; OSC52 is disabled at the engine configuration boundary.
    pub fn contents(&self) -> String {
        let rows = self.styled_rows_inner(None, false, CursorPresentation::block(1.0));
        let mut lines: Vec<&str> = rows
            .iter()
            .map(|row| row.text.trim_end_matches(' '))
            .collect();
        while lines.last().is_some_and(|row| row.is_empty()) {
            lines.pop();
        }
        lines.join("\n")
    }

    /// Materialize the Alacritty visible grid as GPUI styled UTF-8 spans.
    /// Skip wide continuation cells, retaining any combining marks in the
    /// leading cell. Row/span work is bounded by the local 200 x 512 preview.
    pub fn styled_rows(&self) -> Vec<StyledRow> {
        self.styled_rows_inner(None, true, CursorPresentation::block(1.0))
    }

    pub fn visible_line_wraps(&self, row: usize) -> bool {
        let top = -(self.scrollback_offset() as i32);
        self.line_wraps(top + row as i32)
    }

    /// Select a word using the physical VT cell under the pointer, not a
    /// UTF-8 byte or character offset. Include visible soft-wrapped rows,
    /// but never return an apparently complete word cut by the viewport.
    pub fn word_at_visible_cell(&self,row:usize,column:u16,custom:Option<&str>)->Option<VtWordSelection>{
        let revision = self.search_revision();
        let rows=self.styled_rows();
        let clicked=rows.get(row)?;
        if column>=clicked.columns{return None;}
        let top=-(self.scrollback_offset() as i32);
        let mut first=row;
        while first>0 && self.line_wraps(top+first as i32-1){first-=1;}
        let mut last=row;
        while last+1<rows.len() && self.line_wraps(top+last as i32){last+=1;}
        let separators=custom.map(str::trim).filter(|s|!s.is_empty()).unwrap_or(CLASSIC_WORD_SEPARATORS);
        let mut cells=Vec::new();
        let mut hit=None;
        for index in first..=last {
            let current=&rows[index];
            // Alacritty materializes unused cells as spaces. Do not
            // mistake trailing blank padding for part of a custom word.
            let end=if self.line_wraps(top+index as i32){current.text.len()}else{current.text.trim_end_matches(' ').len()};
            for cell in &current.cells {
                if cell.range.start>=end {break;}
                let text=current.text.get(cell.range.clone())?;
                if index==row && column>=cell.column && column<cell.column+cell.width {hit=Some(cells.len());}
                cells.push((index,cell,text));
            }
        }
        let hit=hit?;
        let boundary=|text:&str|text.chars().next().is_none_or(|ch|separators.contains(ch));
        // Match Classic getWordBoundary: the end stops before a separator;
        // a click on a separator may select the word immediately to its left.
        let mut start=hit;
        while start>0 && !boundary(cells[start-1].2){start-=1;}
        let mut end=hit;
        while end<cells.len() && !boundary(cells[end].2){end+=1;}
        if start==end{return None;}
        if (start==0 && first==0 && self.line_wraps(top-1))
            || (end==cells.len() && last+1==rows.len() && self.line_wraps(top+last as i32)) {return None;}
        let mut text=String::new();
        let mut columns:Vec<(usize,Range<u16>)>=Vec::new();
        for &(index,cell,part) in &cells[start..end] {
            text.push_str(part);
            if text.len()>128*1024{return None;}
            if let Some((previous,range))=columns.last_mut(){
                if *previous==index {range.end=cell.column+cell.width;continue;}
            }
            columns.push((index,cell.column..cell.column+cell.width));
        }
        let offset = self.scrollback_offset();
        if text.trim().is_empty() || revision != self.search_revision(){return None;}
        Some(VtWordSelection{text,columns,revision,offset,dimensions:self.dimensions()})
    }

    /// The web link under a cell: an explicit hyperlink of the program first,
    /// then an address in the text, as Classic resolves them.
    pub fn link_at_visible_cell(&self,row:usize,column:u16)->Option<crate::terminal_links::TerminalLink>{
        if row>=usize::from(self.rows)||column>=self.cols{return None;}
        if let Some(link)=self.hyperlink_at_visible_cell(row,column){return Some(link);}
        let top=-(self.scrollback_offset() as i32);
        let mut first=row;
        while first>0&&self.line_wraps(top+first as i32-1){first-=1;}
        let mut last=row;
        while last+1<usize::from(self.rows)&&self.line_wraps(top+last as i32){last+=1;}
        // The pointer crosses many cells, so ordinary text is refused before
        // the styled grid is built.
        let mut text=String::new();
        for index in first..=last {text.push_str(&self.search_row_text(top+index as i32)?);}
        if !text.contains("://"){return None;}
        let rows=self.styled_rows();
        crate::terminal_links::link_at(rows.get(first..=last)?,first,self.line_wraps(top+last as i32),row,column)
    }

    /// The experimental engine keeps its own grid, which has no link lookup.
    fn hyperlink_at_visible_cell(&self,row:usize,column:u16)->Option<crate::terminal_links::TerminalLink>{
        #[cfg(feature = "ghostty-vt-experiment")]
        if self.ghostty_visible{return None;}
        let line=&self.terminal.grid()[Line(row as i32-self.scrollback_offset() as i32)];
        let at=|column:u16|line[Column(usize::from(column))].hyperlink();
        let link=at(column).filter(|link|crate::terminal_links::is_web_uri(link.uri()))?;
        let mut start=column;
        while start>0&&at(start-1).as_ref()==Some(&link){start-=1;}
        let mut end=column+1;
        while end<self.cols&&at(end).as_ref()==Some(&link){end+=1;}
        Some(crate::terminal_links::TerminalLink{uri:link.uri().to_owned(),cells:vec![(row,start..end)]})
    }

    /// All retained text, with wrapped rows joined, for Select All.
    pub fn buffer_text(&self)->String{
        let mut text=String::new();
        let mut blank=0;
        for line in -(self.scrollback_available() as i32)..i32::from(self.rows) {
            let wraps=self.line_wraps(line);
            let Some(row)=self.grid_row_text(line,wraps) else{continue;};
            if row.is_empty()&&!wraps {blank+=1;continue;}
            // Blank rows below the last output are not part of it.
            text.extend(std::iter::repeat_n('\n',std::mem::take(&mut blank)));
            text.push_str(&row);
            if !wraps {blank=1;}
        }
        text
    }

    /// Reproject the same VT grid with a Classic theme. The PTY output and
    /// scrollback stay untouched, so selecting a theme is immediate and safe.
    pub fn styled_rows_themed(&self, theme: &TerminalTheme) -> Vec<StyledRow> {
        self.styled_rows_themed_with_cursor_opacity(theme, 1.0)
    }

    pub fn styled_rows_themed_with_cursor_opacity(&self, theme: &TerminalTheme, cursor_opacity: f32) -> Vec<StyledRow> {
        self.styled_rows_inner(Some(theme), true, CursorPresentation::block(cursor_opacity))
    }

    pub fn styled_rows_for_display(&self, theme: &TerminalTheme, cursor_opacity: f32, copy_blocks: bool) -> Vec<StyledRow> {
        self.styled_rows_with_cursor(theme, CursorPresentation::block(cursor_opacity), copy_blocks)
    }

    pub fn styled_rows_with_cursor(&self, theme: &TerminalTheme, cursor: CursorPresentation, copy_blocks: bool) -> Vec<StyledRow> {
        let mut rows = self.styled_rows_inner(Some(theme), true, cursor);
        let revision = self.search_revision();
        if copy_blocks && rows.iter().any(|row|code_fence(&row.text).is_some_and(|(_,_,_,language)|language.is_empty())) {
            for (index, code) in self.visible_fenced_code_blocks() {
                if let Some(row)=rows.get_mut(index){row.code_copy=Some(code);}
            }
        }
        if revision != self.search_revision() {
            return self.styled_rows_inner(Some(theme), true, cursor);
        }
        rows
    }

    fn styled_rows_inner(&self, theme: Option<&TerminalTheme>, include_cells: bool, presentation: CursorPresentation) -> Vec<StyledRow> {
        #[cfg(feature = "ghostty-vt-experiment")]
        if let Some(mut rows) = self.try_visible(|m| m.projected_rows(theme, presentation)) {
            #[cfg(any(debug_assertions, feature = "ghostty-vt-default-preview"))]
            if theme.is_some()&&include_cells{self.ghostty_projected_frames.fetch_add(1,Ordering::Relaxed);}
            if !include_cells { for row in &mut rows { row.cells.clear(); } }
            return rows;
        }
        let grid = self.terminal.grid();
        let colors = self.terminal.colors();
        let cursor = grid.cursor.point;
        let offset = self.terminal.grid().display_offset() as i32;
        let show_cursor = presentation.phase_visible && offset == 0 && self.terminal.mode().contains(TermMode::SHOW_CURSOR);
        (0..self.rows)
            .map(|row| {
                let mut text = String::with_capacity(usize::from(self.cols) * 2);
                let mut spans: Vec<StyleSpan> = Vec::new();
                let mut cursor_marker = None;
                let mut cells = if include_cells {
                    Vec::with_capacity(usize::from(self.cols))
                } else {
                    Vec::new()
                };
                for col in 0..self.cols {
                    let cell = &grid[Line(i32::from(row) - offset)][Column(usize::from(col))];
                    if cell.flags.contains(Flags::WIDE_CHAR_SPACER) {
                        continue;
                    }
                    let is_cursor = show_cursor
                        && cursor.line.0 == i32::from(row)
                        && (cursor.column.0 == usize::from(col)
                            || (cursor.column.0 == usize::from(col) + 1
                                && cell.flags.contains(Flags::WIDE_CHAR)));
                    let block_opacity = if presentation.shape == TerminalCursorShape::Block { presentation.opacity } else { 0.0 };
                    let style = cell_style(cell, colors, is_cursor, theme, block_opacity);
                    if is_cursor && presentation.shape != TerminalCursorShape::Block && presentation.opacity > 0.0 {
                        cursor_marker = Some(CursorMarker {
                            shape: presentation.shape,
                            column: col,
                            width: if cell.flags.contains(Flags::WIDE_CHAR) { 2.min(self.cols-col) } else { 1 },
                            color: blend_cursor_rgb(style.bg, theme.map_or(CURSOR_BACKGROUND, |theme| theme.cursor), presentation.opacity),
                        });
                    }
                    let start = text.len();
                    if cell.flags.contains(Flags::HIDDEN) {
                        text.push(' ');
                    } else {
                        text.push(cell.c);
                        if let Some(zerowidth) = cell.zerowidth() {
                            text.extend(zerowidth.iter().copied());
                        }
                    }
                    let end = text.len();
                    if include_cells {
                        cells.push(GridCell {
                            column: col,
                            width: if cell.flags.contains(Flags::WIDE_CHAR) {
                                2.min(self.cols - col)
                            } else {
                                1
                            },
                            range: start..end,
                        });
                    }
                    if let Some(last) = spans.last_mut() {
                        if last.style == style {
                            last.range.end = end;
                            continue;
                        }
                    }
                    spans.push(StyleSpan {
                        range: start..end,
                        style,
                    });
                }
                StyledRow { text, spans, columns: self.cols, cells, code_copy:None, cursor_marker }
            })
            .collect()
    }

    pub fn cursor(&self) -> (u16, u16) {
        #[cfg(feature = "ghostty-vt-experiment")]
        if let Some(cursor) = self.try_visible(|m| m.vt.cursor_position()) { return cursor; }
        let point = self.terminal.grid().cursor.point;
        (point.line.0.max(0) as u16, point.column.0 as u16)
    }

    pub fn alternate_screen(&self) -> bool {
        #[cfg(feature = "ghostty-vt-experiment")]
        if let Some(enabled) = self.try_visible(|m| Ok(m.vt.modes()?.alternate_screen)) { return enabled; }
        self.terminal.mode().contains(TermMode::ALT_SCREEN)
    }

    pub fn bracketed_paste(&self) -> bool {
        #[cfg(feature = "ghostty-vt-experiment")]
        if let Some(enabled) = self.try_visible(|m| Ok(m.vt.modes()?.bracketed_paste)) { return enabled; }
        self.terminal.mode().contains(TermMode::BRACKETED_PASTE)
    }

    pub fn application_cursor_keys(&self) -> bool {
        #[cfg(feature = "ghostty-vt-experiment")]
        if let Some(enabled) = self.try_visible(|m| Ok(m.vt.modes()?.application_cursor_keys)) { return enabled; }
        self.terminal.mode().contains(TermMode::APP_CURSOR)
    }

    pub fn dimensions(&self) -> (u16, u16) {
        (self.rows, self.cols)
    }

    /// Local preview size only. Never assert to Host that it was resized.
    pub fn set_preview_size(&mut self, rows: u16, cols: u16) {
        if self.rows != rows.clamp(5, 200) || self.cols != cols.clamp(20, 512) {
            self.search_revision.store(next_search_revision(), Ordering::Relaxed);
        }
        let rows = rows.clamp(5, 200);
        let cols = cols.clamp(20, 512);
        if self.rows != rows || self.cols != cols {
            self.terminal.resize(PreviewDimensions {
                rows: usize::from(rows),
                cols: usize::from(cols),
            });
            self.rows = rows;
            self.cols = cols;
            self.text_epoch = next_search_revision();
            self.trim_history();
        }
    }
}

#[cfg(test)]
mod search_tests {
    use super::*;

    #[test]
    fn search_retained_grid_unicode_literal_and_live_rows() {
        let mut screen = VtScreen::new(5, 32);
        screen.feed(
            "FIRST [ABC]\r\n\x1b[31m中文 İtem\x1b[0m\r\nabc [abc]\r\nfour\r\nfive\r\nsix\r\nseven",
        );
        let result = screen.search_literal("[abc]");
        assert_eq!(result.total_matches, 2);
        assert_eq!(result.hits.len(), 2);
        assert!(result.hits[0].line < 0);
        let first = &result.hits[0];
        assert_eq!(
            &screen.search_row_text(first.line).unwrap()[first.range.clone()],
            "[ABC]"
        );
        assert!(screen.reveal_search_hit(result.revision, first));
        assert!(screen.visible_search_row(result.revision, first).is_some());
        let unicode = screen.search_literal("中文");
        assert_eq!(unicode.hits.len(), 1);
        let hit = &unicode.hits[0];
        assert_eq!(
            &screen.search_row_text(hit.line).unwrap()[hit.range.clone()],
            "中文"
        );
        let dotted = screen.search_literal("i");
        assert!(dotted
            .hits
            .iter()
            .any(|hit| &screen.search_row_text(hit.line).unwrap()[hit.range.clone()] == "İ"));
        let previous = result.revision;
        screen.feed("\r\nnew");
        assert!(!screen.reveal_search_hit(previous, first));
        assert!(screen.visible_search_row(previous, first).is_none());
    }

    #[test]
    fn search_never_reuses_coordinates_after_reset_resize_or_alternate_screen() {
        let mut screen = VtScreen::new(5, 32);
        screen.feed("old history");
        let old = screen.search_literal("old");
        screen.feed("\x1b[?1049hnew TUI");
        assert_eq!(screen.search_literal("old").total_matches, 0);
        let tui = screen.search_literal("TUI");
        assert!(screen.reveal_search_hit(tui.revision, &tui.hits[0]));
        assert_eq!(screen.scrollback_offset(), 0);
        screen.reset();
        assert!(!screen.reveal_search_hit(old.revision, &old.hits[0]));
        screen.feed("new");
        let before_resize = screen.search_literal("new");
        screen.set_preview_size(8, 40);
        assert!(!screen.reveal_search_hit(before_resize.revision, &before_resize.hits[0]));
    }

    #[test]
    fn incremental_search_reaches_older_retained_rows_and_preserves_order() {
        let mut screen = VtScreen::with_scrollback(5, 40, 20_000);
        screen.feed("OLD_NEEDLE\r\n");
        screen.feed(&"ordinary row\r\n".repeat(11_000));
        screen.feed("NEW_NEEDLE");
        let mut result = screen.begin_literal_search();
        assert!(screen.scan_literal_search_chunk("needle", &mut result, 512));
        assert_eq!(result.hits.len(), 1);
        let newest = result.hits[0].clone();
        while screen.scan_literal_search_chunk("needle", &mut result, 512) {}
        assert_eq!(result.scanned_rows, result.total_rows);
        assert_eq!(result.total_matches, 2);
        assert!(result.hits[0].line < -(DEFAULT_SCROLLBACK_LINES as i32));
        assert_eq!(result.hits[1], newest);
        assert!(screen.reveal_search_hit(result.revision, &result.hits[0]));
        let full = screen.search_literal("needle");
        assert_eq!(full.hits, result.hits);
        screen.feed("\r\nnew output");
        assert!(!screen.scan_literal_search_chunk("needle", &mut result, 512));
        assert!(!screen.reveal_search_hit(result.revision, &result.hits[0]));
    }

    #[test]
    fn search_caps_hits_reports_total_and_excludes_hidden_text() {
        let mut screen = VtScreen::with_scrollback(5, 20, 20_000);
        let line = "aaaaaaaaaaaaaaaaaaaa\r\n";
        screen.feed(&line.repeat(DEFAULT_SCROLLBACK_LINES + 220));
        let result = screen.search_literal("a");
        assert_eq!(result.scanned_rows, result.total_rows);
        assert!(result.total_rows > DEFAULT_SCROLLBACK_LINES + 200);
        assert_eq!(result.hits.len(), TERMINAL_SEARCH_MAX_HITS);
        assert!(result.total_matches > result.hits.len());
        screen.feed("\x1b[8mSECRET\x1b[0m");
        assert_eq!(screen.search_literal("SECRET").total_matches, 0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_unfinished_screen_update_is_held_and_then_shown() {
        let mut screen = VtScreen::new(4, 20);
        screen.feed("old\x1b[?2026h\rnew");
        assert!(screen.synchronized_update_pending(Instant::now()));
        assert!(screen.contents().contains("old"));
        assert!(!screen.synchronized_update_pending(Instant::now() + std::time::Duration::from_secs(1)));
        assert!(screen.contents().contains("new"));
        screen.feed("\x1b[?2026h\rend\x1b[?2026l");
        assert!(!screen.synchronized_update_pending(Instant::now()));
        assert!(screen.contents().contains("end"));
    }

    #[test]
    fn scrollback_lines_are_real_bounded_history_not_just_a_ui_preference() {
        let mut screen = VtScreen::with_scrollback(5, 20, 100);
        assert_eq!(screen.scrollback_lines(), 100);
        for i in 0..140 {
            screen.feed(&format!("line{i:03}\r\n"));
        }
        assert_eq!(screen.scrollback_available(), 100);
        assert_eq!(screen.scrollback_offset(), 0);
        let live = screen.contents();
        assert!(live.contains("line139"));
        assert!(screen.scroll_history_page(true));
        assert!(screen.scrollback_offset() > 0);
        assert_ne!(
            screen.contents(),
            live,
            "rendering must follow Alacritty display offset"
        );
        assert!(screen.scroll_to_live());
        assert_eq!(screen.contents(), live);
        screen.set_scrollback_lines(200);
        assert_eq!(screen.scrollback_lines(), 200);
        screen.feed("after-change\r\n");
        assert!(screen.contents().contains("after-change"));
        screen.reset();
        assert_eq!(
            screen.scrollback_lines(),
            200,
            "Host replay/reset must preserve chosen cap"
        );
    }

    #[test]
    fn alternate_screen_does_not_hijack_full_screen_tui_scrollback_keys() {
        let mut screen = VtScreen::with_scrollback(5, 20, 100);
        screen.feed("\u{1b}[?1049hfull screen TUI");
        assert!(screen.alternate_screen());
        assert!(!screen.scroll_history_page(true));
        assert_eq!(screen.scrollback_offset(), 0);
    }

    fn style_at(row: &StyledRow, byte: usize) -> CellStyle {
        row.spans
            .iter()
            .find(|span| span.range.contains(&byte))
            .expect("each displayed character must have a style")
            .style
    }

    #[test]
    fn terminal_mode_switches_are_backed_by_live_alacritty_state() {
        let mut screen = VtScreen::default();
        assert!(!screen.bracketed_paste());
        assert!(!screen.application_cursor_keys());
        screen.feed("\x1b[?2004h\x1b[?1h");
        assert!(screen.bracketed_paste());
        assert!(screen.application_cursor_keys());
        screen.feed("\x1b[?2004l\x1b[?1l");
        assert!(!screen.bracketed_paste());
        assert!(!screen.application_cursor_keys());
    }

    #[test]
    fn changing_classic_theme_recolors_live_vt_without_erasing_output_or_truecolor() {
        use crate::terminal_theme::theme_for_name;

        let mut screen = VtScreen::new(5, 20);
        screen.feed("a\x1b[31mR\x1b[91mB\x1b[38;2;17;34;51mT");
        let dark = theme_for_name("Dracula");
        let light = theme_for_name("GitHub Light");
        let first = &screen.styled_rows_themed(dark)[0];
        assert!(first.text.starts_with("aRBT"));
        assert_eq!(style_at(first, 0).fg, dark.foreground);
        assert_eq!(style_at(first, 0).bg, dark.background);
        assert_eq!(style_at(first, 1).fg, dark.ansi[1]);
        assert_eq!(style_at(first, 2).fg, dark.ansi[9]);
        assert_eq!(style_at(first, 3).fg, 0x112233);

        let second = &screen.styled_rows_themed(light)[0];
        assert!(second.text.starts_with("aRBT"));
        assert_eq!(style_at(second, 0).fg, light.foreground);
        assert_eq!(style_at(second, 0).bg, light.background);
        assert_eq!(style_at(second, 1).fg, light.ansi[1]);
        assert_eq!(style_at(second, 2).fg, light.ansi[9]);
        assert_eq!(style_at(second, 3).fg, 0x112233);
        assert!(screen.contents().starts_with("aRBT"));
    }

    #[test]
    fn fenced_copy_requires_complete_block_and_omits_fences(){
        let theme=crate::terminal_theme::theme_for_name("Dracula");
        let mut screen=VtScreen::new(8,40);
        screen.feed("intro\r\n```rust\r\n    let x = 1;\r\n```\r\n~~~txt\r\nunfinished");
        let rows=screen.styled_rows_for_display(theme,1.0,true);
        assert_eq!(rows[3].code_copy.as_deref(),Some("    let x = 1;"));
        assert_eq!(rows.iter().filter(|r|r.code_copy.is_some()).count(),1);
        assert!(screen.styled_rows_for_display(theme,1.0,false).iter().all(|r|r.code_copy.is_none()));
        let mut virtualized=VtScreen::new(8,40);
        virtualized.feed("```rust\r\npartial();\r\n```\r\nJump to bottom");
        assert!(virtualized.styled_rows_for_display(theme,1.0,true).iter().all(|r|r.code_copy.is_none()));
        assert_eq!(code_fence("  > ~~~~ rust").unwrap(),("  > ",'~',4,"rust"));
    }

    #[test]
    fn word_selection_uses_classic_delimiters_and_physical_wide_cells(){
        let mut screen=VtScreen::new(5,40);
        screen.feed("alpha-beta:中文e\u{0301} /tmp/test.rs");
        let default=screen.word_at_visible_cell(0,3,None).unwrap();
        assert_eq!(default.text,"alpha-beta");
        assert_eq!(default.columns_at(0),Some(0..10));
        assert!(default.matches_screen(&screen));
        let custom=screen.word_at_visible_cell(0,7,Some("-: ")).unwrap();
        assert_eq!(custom.text,"beta");
        assert_eq!(custom.columns_at(0),Some(6..10));
        // Clicking the second physical cell of a CJK glyph must resolve
        // to the whole glyph and retain following combining characters.
        let cjk=screen.word_at_visible_cell(0,12,None).unwrap();
        assert_eq!(cjk.text,"中文e\u{0301}");
        assert_eq!(cjk.columns_at(0),Some(11..16));
        assert_eq!(screen.word_at_visible_cell(0,19,None).unwrap().text,"/tmp/test.rs");
        assert!(screen.word_at_visible_cell(0,39,None).is_none());
        assert!(screen.word_at_visible_cell(9,0,None).is_none());
        screen.feed("!");
        assert!(!default.matches_screen(&screen));
    }

    #[test]
    fn word_selection_joins_soft_wrap_but_not_hard_newline(){
        let mut screen=VtScreen::new(5,20);
        screen.feed("0123456789abcdefghijklmnop\r\nnext");
        let selected=screen.word_at_visible_cell(1,2,None).unwrap();
        assert_eq!(selected.text,"0123456789abcdefghijklmnop");
        assert_eq!(selected.columns,vec![(0,0..20),(1,0..6)]);
        assert_eq!(screen.word_at_visible_cell(2,0,None).unwrap().text,"next");
        screen.set_preview_size(6,22);
        assert!(!selected.matches_screen(&screen));
    }

    #[test]
    fn cursor_shapes_and_blink_phase_preserve_vt_text_and_colors() {
        let theme=crate::terminal_theme::theme_for_name("Dracula");
        let mut screen=VtScreen::new(5,20);
        screen.feed("abc\x1b[2D");
        let hidden=screen.styled_rows_with_cursor(theme, CursorPresentation{shape:TerminalCursorShape::Block,opacity:1.0,phase_visible:false}, false);
        let block=screen.styled_rows_with_cursor(theme, CursorPresentation::block(1.0), false);
        assert_eq!(block[0].text,hidden[0].text);
        assert!(style_at(&block[0],1).cursor);
        assert_eq!(style_at(&block[0],1).bg,theme.cursor);
        assert!(!style_at(&hidden[0],1).cursor);
        assert!(hidden[0].cursor_marker.is_none());
        for shape in [TerminalCursorShape::Bar,TerminalCursorShape::Underline] {
            let rows=screen.styled_rows_with_cursor(theme,CursorPresentation{shape,opacity:0.5,phase_visible:true},false);
            let marker=rows[0].cursor_marker.unwrap();
            assert_eq!((marker.shape,marker.column,marker.width),(shape,1,1));
            assert_eq!(marker.color,blend_cursor_rgb(theme.background,theme.cursor,0.5));
            assert_eq!(style_at(&rows[0],1).fg,style_at(&hidden[0],1).fg);
            assert_eq!(style_at(&rows[0],1).bg,style_at(&hidden[0],1).bg);
            let transparent=screen.styled_rows_with_cursor(theme,CursorPresentation{shape,opacity:0.0,phase_visible:true},false);
            assert!(transparent[0].cursor_marker.is_none());
        }
        screen.feed("\x1b[?25l");
        let rows=screen.styled_rows_with_cursor(theme,CursorPresentation{shape:TerminalCursorShape::Bar,opacity:1.0,phase_visible:true},false);
        assert!(rows.iter().all(|r|r.cursor_marker.is_none() && r.spans.iter().all(|s|!s.style.cursor)));
    }

    #[test]
    fn cursor_opacity_only_changes_the_visible_cursor_cell() {
        let theme=crate::terminal_theme::theme_for_name("Dracula");
        let mut screen=VtScreen::new(5,20);
        screen.feed("abc");
        let full=screen.styled_rows_themed_with_cursor_opacity(theme,1.0);
        let transparent=screen.styled_rows_themed_with_cursor_opacity(theme,0.0);
        let half=screen.styled_rows_themed_with_cursor_opacity(theme,0.5);
        assert_eq!(full[0].text,transparent[0].text);
        assert_eq!(style_at(&full[0],0),style_at(&half[0],0));
        assert_eq!(style_at(&full[0],3).bg,theme.cursor);
        assert_eq!(style_at(&transparent[0],3).bg,theme.background);
        assert_eq!(style_at(&transparent[0],3).fg,theme.foreground);
        assert_eq!(style_at(&half[0],3).bg,blend_cursor_rgb(theme.background,theme.cursor,0.5));
        assert_ne!(style_at(&half[0],3).bg,theme.cursor);
        screen.feed("\x1b[?25l");
        assert!(!style_at(&screen.styled_rows_themed_with_cursor_opacity(theme,1.0)[0],3).cursor);
    }

    #[test]
    fn ansi_16_256_truecolor_foreground_and_background_are_preserved() {
        let mut screen = VtScreen::default();
        screen.feed("a\x1b[31mR\x1b[38;5;196mX\x1b[48;5;244mG\x1b[38;2;17;34;51mT");
        let row = &screen.styled_rows()[0];
        assert!(row.text.starts_with("aRXGT"));
        assert_eq!(style_at(row, 0).fg, TERMINAL_DEFAULT_FG);
        assert_eq!(style_at(row, 1).fg, 0xcd3131);
        assert_eq!(style_at(row, 2).fg, 0xff0000);
        assert_eq!(style_at(row, 3).bg, 0x808080);
        assert_eq!(style_at(row, 4).fg, 0x112233);
        assert_eq!(style_at(row, 4).bg, 0x808080);
    }

    #[test]
    fn inverse_bold_italic_underline_and_cursor_have_distinct_styles() {
        let mut screen = VtScreen::new(5, 20);
        screen.feed("\x1b[31;44;1;3;4;7mX\x1b[0m ");
        let row = &screen.styled_rows()[0];
        assert!(row.text.starts_with("X "));
        let x = style_at(row, 0);
        assert_eq!(x.fg, 0x2472c8);
        assert_eq!(x.bg, 0xcd3131);
        assert!(x.bold);
        assert!(x.italic);
        assert!(x.underline);
        let cursor = style_at(row, 2);
        assert!(cursor.cursor);
        assert_eq!(cursor.fg, CURSOR_FOREGROUND);
        assert_eq!(cursor.bg, CURSOR_BACKGROUND);
        screen.feed("\x1b[?25l");
        assert!(!screen.styled_rows()[0]
            .spans
            .iter()
            .any(|span| span.style.cursor));
    }

    #[test]
    fn unicode_wide_graphemes_keep_byte_boundaries_and_cell_alignment() {
        let mut screen = VtScreen::new(5, 20);
        screen.feed("你😀e\u{301}");
        let row = &screen.styled_rows()[0];
        assert!(row.text.starts_with("你😀e\u{301}"));
        assert!(!row.text.starts_with("你 😀"));
        assert_eq!(screen.cursor(), (0, 5));
        assert_eq!(row.columns, 20);
        assert_eq!(
            row.cells.iter().take(4).map(|cell| (
                cell.column, cell.width, &row.text[cell.range.clone()]
            )).collect::<Vec<_>>(),
            vec![(0, 2, "你"), (2, 2, "😀"), (4, 1, "e\u{301}"), (5, 1, " ")]
        );
        assert_eq!(row.text.chars().filter(|ch| *ch == '你').count(), 1);
        assert!(row.spans.iter().all(|span| {
            row.text.is_char_boundary(span.range.start) && row.text.is_char_boundary(span.range.end)
        }));
        let mut next = 0;
        for span in &row.spans {
            assert_eq!(span.range.start, next);
            next = span.range.end;
        }
        assert_eq!(next, row.text.len());
        assert!(row.spans.len() <= 20);
    }

    #[test]
    fn mixed_width_tui_borders_share_physical_columns() {
        let mut screen = VtScreen::new(5, 20);
        screen.feed("│ABC   │\r\n│中文AB│\r\n│😀e\u{301}XYZ│");
        for row in screen.styled_rows().iter().take(3) {
            let borders: Vec<_> = row.cells.iter()
                .filter(|cell| &row.text[cell.range.clone()] == "│")
                .map(|cell| cell.column)
                .collect();
            assert_eq!(borders, vec![0, 7]);
            assert_eq!(row.cells.last().unwrap().column, 19);
        }
    }

    #[test]
    fn wide_terminal_preview_uses_the_host_supported_512_column_limit() {
        let mut screen = VtScreen::new(120, 350);
        assert_eq!(screen.dimensions(), (120, 350));
        assert_eq!(screen.styled_rows().len(), 120);
        screen.set_preview_size(160, 384);
        assert_eq!(screen.dimensions(), (160, 384));
        assert_eq!(screen.styled_rows()[0].text.chars().count(), 384);
    }

    #[test]
    fn terminal_rows_are_bounded_and_osc_clipboard_does_not_leak() {
        let mut screen = VtScreen::new(u16::MAX, u16::MAX);
        screen.feed("visible\x1b]52;c;dG9rZW4=\x07\x1b[32mOK");
        let rows = screen.styled_rows();
        assert_eq!(rows.len(), 200);
        assert!(rows.iter().all(|row| row.spans.len() <= 512));
        assert!(rows[0].text.starts_with("visibleOK"));
        assert!(!rows[0].text.contains("dG9rZW4"));
    }

    #[test]
    fn renders_cursor_reposition_and_erase_not_escape_noise() {
        let mut screen = VtScreen::new(24, 80);
        screen.feed("hello\x1b[2DXY\x1b[K");
        let text = screen.contents();
        assert!(text.starts_with("helXY"), "{text:?}");
        assert!(!text.contains("\x1b"));
        screen.feed("\x1b[H\x1b[2Jfresh");
        let text = screen.contents();
        assert!(text.starts_with("fresh"), "{text:?}");
        assert!(!text.contains("helXY"));
    }

    #[test]
    fn supports_alternate_screen_and_restores_main_screen() {
        let mut screen = VtScreen::default();
        screen.feed("shell output");
        screen.feed("\x1b[?1049h\x1b[Htop");
        assert!(screen.alternate_screen());
        assert!(screen.contents().starts_with("top"));
        assert!(!screen.contents().contains("shell output"));
        screen.feed("\x1b[?1049l");
        assert!(!screen.alternate_screen());
        assert!(screen.contents().contains("shell output"));
    }

    #[test]
    fn unicode_and_split_escape_sequence_survive_incremental_reads() {
        let mut screen = VtScreen::default();
        screen.feed("繁體中文 e\u{301} 🚀 \x1b[");
        screen.feed("31m紅\x1b[0m");
        let content = screen.contents();
        assert!(content.contains("繁體中文"));
        assert!(content.contains("🚀"));
        assert!(content.contains("紅"));
        assert!(!content.contains("\x1b"));
    }

    #[test]
    fn osc_clipboard_data_is_not_exposed_as_terminal_text() {
        let mut screen = VtScreen::default();
        screen.feed("safe\x1b]52;c;c2VjcmV0\x07visible");
        let contents = screen.contents();
        assert!(contents.contains("safe"));
        assert!(contents.contains("visible"));
        assert!(!contents.contains("c2VjcmV0"));
    }

    #[test]
    fn preview_dimension_limits_and_reset_are_bounded() {
        let mut screen = VtScreen::new(0, u16::MAX);
        assert_eq!(screen.dimensions(), (5, 512));
        screen.set_preview_size(40, 120);
        assert_eq!(screen.dimensions(), (40, 120));
        screen.feed("hello");
        screen.reset();
        assert!(!screen.contents().contains("hello"));
        assert_eq!(screen.dimensions(), (40, 120));
    }

    #[test]
    fn conpty_resize_notification_updates_preview_before_redraw_across_reads() {
        let mut screen = VtScreen::default();
        screen.feed("old output");
        // Windows ConPTY redraw begins with the host's actual viewport size,
        // sometimes split between two incremental CLI reads. 80x24 must not
        // scroll away a 36x120 redraw into an apparently blank GPUI screen.
        screen.feed("\x1b[?25l\x1b[8;36;");
        screen.feed("120t\x1b[HMicrosoft Windows [Version test]\x1b[K\r\n");
        // Leave the last grid row available for the cursor; a CRLF on the
        // bottom row would intentionally scroll the first line away.
        for row in 1..35 {
            screen.feed(&format!("row{row}\x1b[K\r\n"));
        }
        screen.feed("\x1b[12;2H\x1b[?25h");
        assert_eq!(screen.dimensions(), (36, 120));
        assert_eq!(screen.styled_rows().len(), 36);
        assert!(
            screen
                .contents()
                .contains("Microsoft Windows [Version test]"),
            "ConPTY redraw disappeared after resize: {:?}",
            screen.contents()
        );
    }

    #[test]
    fn conpty_resize_notification_rejects_invalid_dimensions_and_clamps_sizes() {
        let mut screen = VtScreen::default();
        screen.feed("\x1b[8;0;120t");
        screen.feed("\x1b[8;not-a-number;120t");
        screen.feed("\x1b[8;99999;99999t");
        assert_eq!(screen.dimensions(), (24, 80));
        screen.feed("\x1b[8;120;512t");
        assert_eq!(screen.dimensions(), (120, 512));
        screen.feed("\x1b[8;24;80t");
        assert_eq!(screen.dimensions(), (24, 80));
    }
}
