use super::*;

impl Workbench {
    pub(super) fn begin_terminal_line_selection(&mut self, row: usize, cx: &mut Context<Self>) {
        self.begin_terminal_line_selection_for_pane(PaneSlot::Primary, row, cx);
    }

    pub(super) fn begin_terminal_line_selection_for_pane(
        &mut self,
        pane: PaneSlot,
        row: usize,
        cx: &mut Context<Self>,
    ) {
        let index = self.terminal_index_in_pane(pane);
        let Some((target, tab)) = index.and_then(|i| {
            self.terminals
                .context_target_at(i)
                .zip(self.terminals.tabs.get(i))
        }) else {
            self.terminal_line_selection = None;
            return;
        };
        self.terminal_line_selection =
            TerminalLineSelection::begin_on_screen(target, &tab.screen, row);
        cx.notify();
    }

    pub(super) fn begin_terminal_word_selection_for_pane(
        &mut self,
        pane: PaneSlot,
        row: usize,
        column: u16,
        cx: &mut Context<Self>,
    ) {
        let selection = self.terminal_index_in_pane(pane).and_then(|index| {
            let target = self.terminals.context_target_at(index)?;
            let tab = self.terminals.tabs.get(index)?;
            let separators = self
                .settings_extra_values
                .get("terminal.wordSeparators")
                .and_then(serde_json::Value::as_str);
            TerminalLineSelection::begin_word(target, &tab.screen, row, column, separators)
        });
        self.terminal_line_selection = selection;
        cx.notify();
    }

    pub(super) fn finish_terminal_line_selection(&mut self, cx: &mut Context<Self>) {
        self.terminal_drag_edge_pane = None;
        let mut completed = false;
        let mut clear_plain_click = false;
        if let Some(selection) = self.terminal_line_selection.as_mut() {
            if selection.is_dragging() {
                selection.finish();
                if selection.has_explicit_selection() {
                    completed = true;
                } else {
                    clear_plain_click = true;
                }
            }
        }
        if clear_plain_click {
            self.terminal_line_selection = None;
            cx.notify();
            return;
        }
        if completed {
            // Same opt-in as Classic. Identity checks remain in
            // copy_terminal_text_for_pane, so a recycled Host handle cannot
            // leak an old selection into the OS clipboard.
            if self
                .settings_extra_values
                .get("terminal.clipboardOnSelect")
                .and_then(serde_json::Value::as_bool)
                == Some(true)
            {
                // The selection can belong to either split Pane. Use the
                // exact Host identity instead of copying primary by default.
                let pane = self.terminal_line_selection.as_ref().and_then(|selection| {
                    [PaneSlot::Primary, PaneSlot::Secondary]
                        .into_iter()
                        .find(|pane| {
                            self.terminal_index_in_pane(*pane)
                                .and_then(|i| {
                                    self.terminals
                                        .context_target_at(i)
                                        .zip(self.terminals.tabs.get(i))
                                })
                                .is_some_and(|(target, tab)| {
                                    selection.copyable_text(&target, &tab.screen).is_some()
                                })
                        })
                });
                if let Some(pane) = pane {
                    self.copy_terminal_text_for_pane(pane, true, cx);
                }
            } else {
                cx.notify();
            }
        }
    }

    pub(super) fn has_copyable_terminal_selection_for_pane(&self, pane: PaneSlot) -> bool {
        if self.terminals.view_mode != TerminalViewMode::Screen {
            return false;
        }
        self.terminal_index_in_pane(pane)
            .and_then(|i| {
                self.terminals
                    .context_target_at(i)
                    .zip(self.terminals.tabs.get(i))
            })
            .is_some_and(|(target, tab)| {
                self.terminal_line_selection
                    .as_ref()
                    .and_then(|selection| selection.copyable_text(&target, &tab.screen))
                    .is_some()
            })
    }

    pub(super) fn copy_terminal_text_for_pane(
        &mut self,
        pane: PaneSlot,
        selected_only: bool,
        cx: &mut Context<Self>,
    ) {
        let index = self.terminal_index_in_pane(pane);
        let Some((target, tab)) = index.and_then(|i| {
            self.terminals
                .context_target_at(i)
                .zip(self.terminals.tabs.get(i))
        }) else {
            self.terminals.status = "No visible Host terminal in this Pane to copy".into();
            cx.notify();
            return;
        };
        let text = if let Some(selected) = self.terminal_line_selection.as_ref().and_then(|s| {
            (self.terminals.view_mode == TerminalViewMode::Screen)
                .then(|| s.copyable_text(&target, &tab.screen))
                .flatten()
        }) {
            selected
        } else if selected_only {
            self.terminals.status = "Select terminal text first to copy selection".into();
            cx.notify();
            return;
        } else if self.terminals.view_mode == TerminalViewMode::Screen {
            tab.screen.contents()
        } else {
            tab.transcript_page().text
        };
        if text.is_empty() {
            self.terminals.status = "No visible terminal text to copy".into();
        } else {
            let mut text = text;
            if text.len() > 128 * 1024 {
                let mut start = text.len() - 128 * 1024;
                while !text.is_char_boundary(start) {
                    start += 1;
                }
                text = text[start..].to_owned();
            }
            let bytes = text.len();
            cx.write_to_clipboard(gpui::ClipboardItem::new_string(text));
            self.terminals.status = format!("Copied {bytes} bytes of plain terminal text");
        }
        cx.notify();
    }
}
