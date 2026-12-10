//! Opt-in mirror of authenticated Host raw VT snapshot/delta output.
//! The opt-in VtScreen facade may use this mirror as its visible backend.
use crate::ghostty_vt::{
    GhosttyError, GhosttyFrame, GhosttyRestoreProgress, GhosttySnapshot, GhosttySnapshotRestore,
    GhosttyVt, ScrollbackLimits,
};
use crate::terminal::TerminalTabContextTarget;
use crate::vt_screen::ConptyResizeProbe;

// Until the actual GPUI cell pixel geometry is plumbed into this path,
// these are placeholder text-only metrics. No Kitty image drawing or mouse
// reporting uses them. The PTY itself is never resized by this module.
const CELL_WIDTH: u32 = 8;
const CELL_HEIGHT: u32 = 16;

pub struct GhosttyStreamMirror {
    pub(crate) vt: GhosttyVt,
    resize_probe: ConptyResizeProbe,
    theme: Option<crate::terminal_theme::TerminalTheme>,
}
impl std::fmt::Debug for GhosttyStreamMirror {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("GhosttyStreamMirror")
            .field("geometry", &self.dimensions())
            .finish_non_exhaustive()
    }
}

impl GhosttyStreamMirror {
    pub(crate) fn new(rows: u16, cols: u16, lines: usize) -> Result<Self, GhosttyError> {
        let mut vt = GhosttyVt::new(rows.clamp(5, 200), cols.clamp(20, 512))?;
        vt.configure_scrollback(ScrollbackLimits {
            lines,
            ..Default::default()
        })?;
        Ok(Self {
            vt,
            resize_probe: Default::default(),
            theme: None,
        })
    }
    pub(crate) fn feed(&mut self, bytes: &[u8]) -> Result<(), GhosttyError> {
        let mut start = 0;
        for (offset, byte) in bytes.iter().copied().enumerate() {
            if let Some((rows, cols)) = self.resize_probe.observe(byte) {
                self.vt.feed(&bytes[start..=offset]);
                self.resize((rows, cols))?;
                start = offset + 1;
            }
        }
        self.vt.feed(&bytes[start..]);
        Ok(())
    }
    fn resize(&mut self, (rows, cols): (u16, u16)) -> Result<(), GhosttyError> {
        let dimensions = (rows.clamp(5, 200), cols.clamp(20, 512));
        if dimensions != self.dimensions() {
            self.vt
                .resize(dimensions.0, dimensions.1, CELL_WIDTH, CELL_HEIGHT)?;
        }
        Ok(())
    }
    pub(crate) fn dimensions(&self) -> (u16, u16) {
        self.vt.dimensions()
    }
    pub(crate) fn revision(&self) -> u64 {
        self.vt.content_revision()
    }
    pub(crate) fn frame(&mut self) -> Result<GhosttyFrame, GhosttyError> {
        self.vt.render_frame()
    }
    pub(crate) fn projected_rows(
        &mut self,
        theme: Option<&crate::terminal_theme::TerminalTheme>,
        cursor: crate::vt_screen::CursorPresentation,
    ) -> Result<Vec<crate::vt_screen::StyledRow>, GhosttyError> {
        use crate::{
            ghostty_projection,
            terminal_theme::TerminalTheme,
            vt_screen::{indexed_rgb, TERMINAL_DEFAULT_BG, TERMINAL_DEFAULT_FG},
        };
        let default = TerminalTheme {
            name: "Native preview",
            background: TERMINAL_DEFAULT_BG,
            foreground: TERMINAL_DEFAULT_FG,
            cursor: 0x93c5fd,
            selection: 0x3e4451,
            ansi: std::array::from_fn(|i| indexed_rgb(i as u8)),
        };
        let theme = theme.copied().or(self.theme).unwrap_or(default);
        if self.theme != Some(theme) {
            ghostty_projection::apply_theme(&mut self.vt, &theme)?;
            self.theme = Some(theme);
        }
        let mut frame = self.frame()?;
        if self.vt.scrollback()?.offset != 0 {
            frame.cursor_visible = false;
        }
        Ok(ghostty_projection::styled_rows(&frame, &theme, cursor))
    }

    fn set_limits(&mut self, lines: usize) -> Result<(), GhosttyError> {
        let old = self.vt.configured_scrollback()?;
        if old.lines == lines {
            return Ok(());
        }
        self.vt
            .configure_scrollback(ScrollbackLimits { lines, ..old })
    }
    pub(crate) fn checkpoint(
        &self,
        target: TerminalTabContextTarget,
        cursor: u64,
    ) -> Result<GhosttyStreamCheckpoint, GhosttyError> {
        Ok(GhosttyStreamCheckpoint {
            target,
            cursor,
            source_revision: self.revision(),
            snapshot: self.vt.capture_snapshot()?,
            resize_probe: self.resize_probe.clone(),
        })
    }
    #[cfg(test)]
    pub(crate) fn history_contains(&self, needle: &str) -> Result<bool, GhosttyError> {
        let first = -(self.vt.scrollback()?.available as i32);
        for line in first..i32::from(self.vt.dimensions().0) {
            if self
                .vt
                .visible_search_row_text(line)?
                .is_some_and(|s| s.contains(needle))
            {
                return Ok(true);
            }
        }
        Ok(false)
    }
}

pub(crate) fn feed_or_disable(mirror: &mut Option<GhosttyStreamMirror>, bytes: &[u8]) {
    if mirror.as_mut().is_some_and(|m| m.feed(bytes).is_err()) {
        *mirror = None;
    }
}
pub(crate) fn resize_or_disable(mirror: &mut Option<GhosttyStreamMirror>, geometry: (u16, u16)) {
    if mirror.as_mut().is_some_and(|m| m.resize(geometry).is_err()) {
        *mirror = None;
    }
}
pub(crate) fn set_limits_or_disable(mirror: &mut Option<GhosttyStreamMirror>, lines: usize) {
    if mirror
        .as_mut()
        .is_some_and(|m| m.set_limits(lines).is_err())
    {
        *mirror = None;
    }
}

/// A checkpoint is bound to a single tab/workspace generation, cursor,
/// geometry and source revision. Never serialize or log its payload.
pub struct GhosttyStreamCheckpoint {
    target: TerminalTabContextTarget,
    cursor: u64,
    source_revision: u64,
    snapshot: GhosttySnapshot,
    resize_probe: ConptyResizeProbe,
}
impl GhosttyStreamCheckpoint {
    pub fn byte_len(&self) -> usize {
        self.snapshot.byte_len()
    }
    pub fn begin_restore(&self) -> Result<GhosttyStreamRestore<'_>, GhosttyError> {
        Ok(GhosttyStreamRestore {
            source: self,
            restore: self.snapshot.begin_restore()?,
        })
    }
}
pub struct GhosttyStreamRestore<'a> {
    source: &'a GhosttyStreamCheckpoint,
    restore: GhosttySnapshotRestore<'a>,
}
impl GhosttyStreamRestore<'_> {
    pub fn advance(&mut self, steps: usize) -> Result<GhosttyRestoreProgress, GhosttyError> {
        self.restore.advance(steps)
    }
    pub fn finish(self) -> Result<RestoredGhosttyCheckpoint, GhosttyError> {
        Ok(RestoredGhosttyCheckpoint {
            target: self.source.target.clone(),
            cursor: self.source.cursor,
            source_revision: self.source.source_revision,
            mirror: GhosttyStreamMirror {
                vt: self.restore.finish()?,
                resize_probe: self.source.resize_probe.clone(),
                theme: None,
            },
        })
    }
}
pub struct RestoredGhosttyCheckpoint {
    target: TerminalTabContextTarget,
    cursor: u64,
    source_revision: u64,
    mirror: GhosttyStreamMirror,
}
impl RestoredGhosttyCheckpoint {
    pub(crate) fn target(&self) -> &TerminalTabContextTarget {
        &self.target
    }
    pub(crate) fn cursor(&self) -> u64 {
        self.cursor
    }
    pub(crate) fn source_revision(&self) -> u64 {
        self.source_revision
    }
    pub(crate) fn dimensions(&self) -> (u16, u16) {
        self.mirror.dimensions()
    }
    pub(crate) fn into_mirror(self) -> GhosttyStreamMirror {
        self.mirror
    }
}
