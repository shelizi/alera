//! Local terminal selection. It stays on the selected text while the
//! terminal goes on printing, and copies the text as it was selected.

use super::terminal_text_anchor::TextAnchor;
use super::{TerminalPointerSample, TerminalTabContextTarget};
use crate::vt_screen::VtScreen;

/// One selection in exactly one tab. It ends when the selected text itself is
/// changed or removed, or when a resize lays the text out again.
#[derive(Debug, Clone)]
pub struct TerminalLineSelection {
    target: TerminalTabContextTarget,
    anchor: TextAnchor,
    dragging: bool,
    /// Lines per tick and the column of a drag held at the edge of the view.
    edge_scroll: Option<(i32, u16)>,
    /// Select All copies the terminal as it was, history included.
    whole_text: Option<String>,
}

impl TerminalLineSelection {
    fn new(target: TerminalTabContextTarget, anchor: TextAnchor) -> Self {
        Self { target, anchor, dragging: true, edge_scroll: None, whole_text: None }
    }

    /// One whole visible row, still held by the mouse button.
    pub fn begin_on_screen(target: TerminalTabContextTarget, screen: &VtScreen, row: usize) -> Option<Self> {
        let (rows, columns) = screen.dimensions();
        (row < usize::from(rows) && columns > 0)
            .then(|| Self::new(target, TextAnchor::at_range(screen, (row, 0), (row, columns - 1))))
    }

    /// Triple-click selects the entire visible row immediately.
    pub fn begin_line(target: TerminalTabContextTarget, screen: &VtScreen, row: usize) -> Option<Self> {
        let mut selection = Self::begin_on_screen(target, screen, row)?;
        selection.finish();
        Some(selection)
    }

    /// Select everything the terminal still holds, history included.
    pub fn select_all(target: TerminalTabContextTarget, screen: &VtScreen) -> Option<Self> {
        let text = screen.buffer_text();
        if text.is_empty() { return None; }
        let mut selection = Self::new(target, TextAnchor::at_everything(screen));
        selection.whole_text = Some(text);
        selection.finish();
        Some(selection)
    }

    pub fn begin_word(target: TerminalTabContextTarget, screen: &VtScreen, row: usize, column: u16, separators: Option<&str>) -> Option<Self> {
        let word = screen.word_at_visible_cell(row, column, separators)?;
        let (first, from) = word.columns.first()?;
        let (last, to) = word.columns.last()?;
        let end = (*last, to.end.saturating_sub(1));
        Some(Self::new(target, TextAnchor::at_range(screen, (*first, from.start), end)))
    }

    /// Start a cell-accurate drag gesture on both Ghostty and Alacritty.
    pub fn begin_pointer(target: TerminalTabContextTarget, screen: &VtScreen, row: usize, column: u16, rectangle: bool) -> Option<Self> {
        Some(Self::new(target, TextAnchor::at_cell(screen, row, column, rectangle)?))
    }

    pub fn belongs_to_target(&self, target: &TerminalTabContextTarget) -> bool {
        self.target == *target
    }

    /// Whether the selected text is still there, here or further up.
    pub fn is_current_on_screen(&self, target: &TerminalTabContextTarget, screen: &VtScreen) -> bool {
        self.belongs_to_target(target) && self.anchor.follow(screen, self.dragging)
    }

    /// Whether the user actually made a selection (dragged across cells,
    /// double-clicked a word, or selected rows) rather than a bare focus click.
    pub fn has_explicit_selection(&self) -> bool {
        self.anchor.dragged
    }

    pub fn word_columns(&self, row: usize) -> Option<std::ops::Range<u16>> {
        self.anchor.visible_columns(row)
    }

    pub fn includes_row(&self, row: usize) -> bool {
        self.anchor.covers_whole_row(row)
    }

    /// Only the original tab may extend a gesture. Output and scrolling move
    /// the view, while the start of the gesture stays on its text.
    pub fn extend_pointer(&mut self, target: &TerminalTabContextTarget, screen: &VtScreen, row: usize, column: u16) -> bool {
        self.dragging && self.belongs_to_target(target) && self.anchor.extend(screen, row, column)
    }

    /// Arm continuous scroll only on an actual drag at the outer half of
    /// the first/last visible cell row. Ordinary clicks never start a timer.
    pub fn update_drag_edge(&mut self, target: &TerminalTabContextTarget, screen: &VtScreen, sample: TerminalPointerSample) -> bool {
        self.clear_drag_edge();
        if !self.dragging || self.anchor.fixed || !self.is_current_on_screen(target, screen) || screen.alternate_screen() {
            return false;
        }
        let (rows, columns) = screen.dimensions();
        if sample.column >= columns || sample.row >= rows || !(0.0..1.0).contains(&sample.y_fraction) {
            return false;
        }
        let offset = screen.scrollback_offset();
        let lines = if sample.row == 0 && sample.y_fraction < 0.5 && offset < screen.scrollback_available() {
            2
        } else if sample.row + 1 == rows && sample.y_fraction >= 0.5 && offset > 0 {
            -2
        } else {
            return false;
        };
        self.edge_scroll = Some((lines, sample.column));
        true
    }

    pub fn clear_drag_edge(&mut self) {
        self.edge_scroll = None;
    }

    /// Revalidate before every tick, including after Host output or resize.
    pub fn tick_drag_edge(&mut self, target: &TerminalTabContextTarget, screen: &mut VtScreen) -> bool {
        let Some((lines, column)) = self.edge_scroll else { return false; };
        let row = if lines > 0 { 0 } else { usize::from(screen.dimensions().0.saturating_sub(1)) };
        let moved = self.dragging
            && self.is_current_on_screen(target, screen)
            && screen.scroll_history_lines(lines)
            && self.extend_pointer(target, screen, row, column);
        if !moved { self.clear_drag_edge(); }
        moved
    }

    pub fn selected_text_on_screen(&self, target: &TerminalTabContextTarget, screen: &VtScreen) -> Option<String> {
        self.is_current_on_screen(target, screen).then(|| self.selected_text())
    }

    /// The text to copy, never from another tab or a recycled handle.
    pub fn copyable_text(&self, target: &TerminalTabContextTarget, screen: &VtScreen) -> Option<String> {
        let available = self.has_explicit_selection()
            && (self.is_current_on_screen(target, screen)
                || self.belongs_to_target(target) && self.anchor.is_being_redrawn());
        available.then(|| self.selected_text()).filter(|text| !text.is_empty())
    }

    pub fn finish(&mut self) {
        self.dragging = false;
        self.clear_drag_edge();
    }

    pub fn is_dragging(&self) -> bool {
        self.dragging
    }

    pub fn selected_text(&self) -> String {
        self.whole_text.clone().unwrap_or_else(|| self.anchor.text())
    }
}

#[cfg(test)]
mod select_all_tests {
    use super::*;

    #[test]
    fn select_all_covers_the_history_and_survives_scrolling_and_new_output() {
        let target = TerminalTabContextTarget {
            handle: "one".into(), workspace_id: "w".into(), tab_id: "t".into(),
            generation: 1, workspace_generation: 1,
        };
        let mut screen = VtScreen::new(3, 20);
        screen.feed("one\r\ntwo\r\n\r\nfour\r\nfive");
        let selection = TerminalLineSelection::select_all(target.clone(), &screen).unwrap();
        assert!((0..3).all(|row| selection.includes_row(row)) && !selection.is_dragging());
        assert_eq!(selection.copyable_text(&target, &screen).as_deref(), Some("one\ntwo\n\nfour\nfive"));
        screen.scroll_history_page(true);
        assert!(selection.is_current_on_screen(&target, &screen));
        screen.scroll_to_live();
        screen.feed("\r\nsix");
        assert!(selection.is_current_on_screen(&target, &screen));
        assert!(selection.includes_row(3) && !selection.includes_row(4));
        assert_eq!(selection.selected_text(), "one\ntwo\n\nfour\nfive");
        let empty = VtScreen::new(3, 20);
        assert!(TerminalLineSelection::select_all(target, &empty).is_none());
    }

    #[test]
    fn wrapped_rows_are_copied_as_one_line() {
        let target = TerminalTabContextTarget {
            handle: "one".into(), workspace_id: "w".into(), tab_id: "t".into(),
            generation: 1, workspace_generation: 1,
        };
        let mut screen = VtScreen::new(4, 5);
        screen.feed("abcdefgh\r\nend");
        let selection = TerminalLineSelection::select_all(target, &screen).unwrap();
        assert_eq!(selection.selected_text(), "abcdefgh\nend");
    }
}
