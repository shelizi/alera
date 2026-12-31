//! Web links under the terminal pointer: hovering underlines them and
//! Ctrl+Click (Cmd on macOS) opens them, as in Classic.
use super::*;
use alera_gpui_desktop::terminal_links::{underline_columns, TerminalLink};
use alera_gpui_desktop::vt_screen::{StyledRow, VtScreen};

type ScreenStamp = (u64, usize, (u16, u16));

fn stamp(screen: &VtScreen) -> ScreenStamp {
    (screen.search_revision(), screen.scrollback_offset(), screen.dimensions())
}

/// Classic's modifier and nothing else, so other chords keep their meaning.
fn opens_links(modifiers: gpui::Modifiers) -> bool {
    let (wanted, other) = if cfg!(target_os = "macos") {
        (modifiers.platform, modifiers.control)
    } else {
        (modifiers.control, modifiers.platform)
    };
    wanted && !other && !modifiers.shift && !modifiers.alt
}

/// One pointer over one terminal, in a pane or in its own window.
#[derive(Default)]
pub(super) struct TerminalLinkPointer {
    /// The cell looked at last, with what was found there.
    hover: Option<(ScreenStamp, (u16, u16), Option<TerminalLink>)>,
    pressed: Option<TerminalLink>,
}

impl TerminalLinkPointer {
    fn hovered(&self, screen: &VtScreen) -> Option<&TerminalLink> {
        let (at, _, link) = self.hover.as_ref()?;
        link.as_ref().filter(|_| *at == stamp(screen))
    }

    pub(super) fn is_over_link(&self, screen: &VtScreen) -> bool {
        self.hovered(screen).is_some()
    }

    pub(super) fn hovered_url(&self, screen: &VtScreen) -> Option<String> {
        self.hovered(screen).map(|link| link.uri.clone())
    }

    /// Returns whether the terminal has to be painted again.
    pub(super) fn move_to(&mut self, screen: &VtScreen, row: u16, column: u16) -> bool {
        let (at, cell) = (stamp(screen), (row, column));
        if self.hover.as_ref().is_some_and(|hover| hover.0 == at && hover.1 == cell) {
            return false;
        }
        let before = self.hovered(screen).cloned();
        // Moving along a link needs no new lookup.
        let link = before.clone().filter(|link| link.contains(usize::from(row), column))
            .or_else(|| screen.link_at_visible_cell(usize::from(row), column));
        let changed = before != link;
        self.hover = Some((at, cell, link));
        changed
    }

    pub(super) fn leave(&mut self) -> bool {
        self.hover.take().is_some_and(|(_, _, link)| link.is_some())
    }

    /// A press on a link starts neither a selection nor a mouse report.
    pub(super) fn press(
        &mut self, screen: &VtScreen, sample: &TerminalPointerSample, modifiers: gpui::Modifiers,
    ) -> bool {
        self.pressed = opens_links(modifiers)
            .then(|| screen.link_at_visible_cell(usize::from(sample.row), sample.column)).flatten();
        self.pressed.is_some()
    }

    /// None when no link was pressed. The address is only given back when the
    /// button is released on the same link.
    pub(super) fn release(
        &mut self, screen: Option<&VtScreen>, sample: Option<&TerminalPointerSample>,
    ) -> Option<Option<String>> {
        let pressed = self.pressed.take()?;
        let released = screen.zip(sample)
            .and_then(|(screen, sample)| screen.link_at_visible_cell(usize::from(sample.row), sample.column));
        Some(released.filter(|link| *link == pressed).map(|link| link.uri))
    }

    pub(super) fn underline(&self, screen: &VtScreen, rows: &mut [StyledRow]) {
        for (row, columns) in self.hovered(screen).into_iter().flat_map(|link| &link.cells) {
            if let Some(row) = rows.get_mut(*row) {
                underline_columns(row, columns);
            }
        }
    }
}

fn slot(pane: PaneSlot) -> usize {
    usize::from(pane == PaneSlot::Secondary)
}

impl Workbench {
    pub(super) fn press_terminal_link(
        &mut self, pane: PaneSlot, sample: &TerminalPointerSample, modifiers: gpui::Modifiers,
    ) -> bool {
        let Some(tab) = self.terminal_index_in_pane(pane).and_then(|index| self.terminals.tabs.get(index))
        else { return false };
        self.terminal_links[slot(pane)].press(&tab.screen, sample, modifiers)
    }

    pub(super) fn release_terminal_link(
        &mut self, pane: PaneSlot, sample: Option<&TerminalPointerSample>, cx: &mut Context<Self>,
    ) -> bool {
        let screen = self.terminal_index_in_pane(pane)
            .and_then(|index| self.terminals.tabs.get(index)).map(|tab| &tab.screen);
        let Some(uri) = self.terminal_links[slot(pane)].release(screen, sample) else { return false };
        if let Some(uri) = uri {
            cx.open_url(&uri);
        }
        true
    }

    pub(super) fn hover_terminal_link(
        &mut self, pane: PaneSlot, sample: &TerminalPointerSample, pressed: bool, cx: &mut Context<Self>,
    ) {
        if pressed {
            return;
        }
        let Some(tab) = self.terminal_index_in_pane(pane).and_then(|index| self.terminals.tabs.get(index))
        else { return };
        if self.terminal_links[slot(pane)].move_to(&tab.screen, sample.row, sample.column) {
            cx.notify();
        }
    }

    pub(super) fn leave_terminal_link(&mut self, pane: PaneSlot, cx: &mut Context<Self>) {
        if self.terminal_links[slot(pane)].leave() {
            cx.notify();
        }
    }

    /// Whether the pointer rests on a link of this pane's visible terminal.
    pub(super) fn terminal_link_hovered(&self, pane: PaneSlot) -> bool {
        self.terminal_index_in_pane(pane).and_then(|index| self.terminals.tabs.get(index))
            .is_some_and(|tab| self.terminal_links[slot(pane)].is_over_link(&tab.screen))
    }

    pub(super) fn hovered_terminal_link_url(&self, pane: PaneSlot) -> Option<String> {
        self.terminal_index_in_pane(pane)
            .and_then(|index| self.terminals.tabs.get(index))
            .and_then(|tab| self.terminal_links[slot(pane)].hovered_url(&tab.screen))
    }

    pub(super) fn underline_terminal_link(&self, pane: PaneSlot, mut rows: Vec<StyledRow>) -> Vec<StyledRow> {
        if let Some(tab) = self.terminal_index_in_pane(pane).and_then(|index| self.terminals.tabs.get(index)) {
            self.terminal_links[slot(pane)].underline(&tab.screen, &mut rows);
        }
        rows
    }

    /// Classic selects the whole buffer, history included, instead of sending
    /// the key to the shell.
    pub(super) fn select_all_terminal_text(&mut self, pane: PaneSlot, cx: &mut Context<Self>) -> bool {
        let Some(index) = self.terminal_index_in_pane(pane) else { return false };
        if self.terminals.view_mode != TerminalViewMode::Screen { return false; }
        let Some((target, tab)) = self.terminals.context_target_at(index).zip(self.terminals.tabs.get(index))
        else { return false };
        self.terminal_line_selection = TerminalLineSelection::select_all(target, &tab.screen);
        cx.notify();
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample(row: u16, column: u16) -> TerminalPointerSample {
        TerminalPointerSample { row, column, x_fraction: 0.5, y_fraction: 0.5, cell_width: 8, cell_height: 16 }
    }

    fn link_modifier() -> gpui::Modifiers {
        gpui::Modifiers {
            control: !cfg!(target_os = "macos"), platform: cfg!(target_os = "macos"), ..gpui::Modifiers::none()
        }
    }

    #[test]
    fn a_link_opens_only_with_the_modifier_and_on_the_same_link() {
        let mut screen = VtScreen::new(3, 60);
        screen.feed("https://a.dev https://b.dev");
        let mut pointer = TerminalLinkPointer::default();
        assert!(!pointer.press(&screen, &sample(0, 2), gpui::Modifiers::none()));
        assert_eq!(pointer.release(Some(&screen), Some(&sample(0, 2))), None);
        assert!(pointer.press(&screen, &sample(0, 2), link_modifier()));
        assert_eq!(pointer.release(Some(&screen), Some(&sample(0, 5))), Some(Some("https://a.dev".into())));
        assert!(pointer.press(&screen, &sample(0, 2), link_modifier()));
        assert_eq!(pointer.release(Some(&screen), Some(&sample(0, 16))), Some(None));
        assert_eq!(pointer.release(Some(&screen), Some(&sample(0, 2))), None);
        let shifted = gpui::Modifiers { shift: true, ..link_modifier() };
        assert!(!pointer.press(&screen, &sample(0, 2), shifted));
    }

    #[test]
    fn hover_repaints_only_when_the_link_changes_and_ends_with_new_output() {
        let mut screen = VtScreen::new(3, 60);
        screen.feed("go https://a.dev");
        let mut pointer = TerminalLinkPointer::default();
        assert!(!pointer.move_to(&screen, 0, 0));
        assert!(pointer.move_to(&screen, 0, 4) && pointer.is_over_link(&screen));
        assert!(!pointer.move_to(&screen, 0, 6));
        screen.feed("!");
        assert!(!pointer.is_over_link(&screen));
        assert!(pointer.move_to(&screen, 0, 6) && pointer.leave() && !pointer.leave());
    }
}
