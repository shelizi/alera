use super::*;

impl Workbench {
    /// Mouse selection is a bounded snapshot of primary VT screen rows;
    /// never forwards mouse/selection gestures to the running Host PTY.
    /// A mixed split owns one terminal surface per Pane; never choose the
    /// globally focused TerminalDock tab for a copy/selection in the other Pane.
    pub(super) fn terminal_index_in_pane(&self, pane: PaneSlot) -> Option<usize> {
        if self.mixed_panes.has_secondary() || self.detached_host_window.is_some() {
            self.mixed_panes.active_in(pane).and_then(|id| match id {
                WorkbenchTabIdentity::Host(target) => self.terminals.index_for_context(target),
                _ => None,
            })
        } else if pane == PaneSlot::Primary {
            self.terminals.active_tab
        } else {
            self.terminal_panes
                .interactive_secondary_index(&self.terminals, None)
        }
    }

    pub(super) fn is_legacy_terminal_preview(&self, pane: PaneSlot) -> bool {
        pane == PaneSlot::Secondary
            && !self.mixed_panes.has_secondary()
            && self.detached_host_window.is_none()
    }

    /// Every rendered preview callback captures its exact Host identity.
    /// The legacy focus swap or a recycled tab invalidates old hit regions.
    pub(super) fn legacy_preview_target_is_current(&self, target: &TerminalTabContextTarget) -> bool {
        self.center_view == CenterView::Terminal
            && !self.mixed_panes.has_secondary()
            && self.detached_host_window.is_none()
            && self
                .terminal_panes
                .interactive_secondary_index(&self.terminals, Some(target))
                .is_some()
    }

    pub(super) fn legacy_preview_frame_is_current(
        &self,
        target: &TerminalTabContextTarget,
        dimensions: (u16, u16),
    ) -> bool {
        self.legacy_preview_target_is_current(target)
            && self
                .terminals
                .index_for_context(target)
                .and_then(|i| self.terminals.tabs.get(i))
                .is_some_and(|tab| tab.screen.dimensions() == dimensions)
    }

    pub(super) fn finish_legacy_preview_gesture(
        &mut self,
        target: &TerminalTabContextTarget,
        cx: &mut Context<Self>,
    ) {
        if self.legacy_preview_target_is_current(target)
            && self
                .terminal_line_selection
                .as_ref()
                .is_some_and(|s| s.belongs_to_target(target))
        {
            self.finish_terminal_line_selection(cx);
        }
    }

    pub(super) fn terminal_pointer_down(
        &mut self,
        pane: PaneSlot,
        sample: TerminalPointerSample,
        clicks: usize,
        modifiers: gpui::Modifiers,
        cx: &mut Context<Self>,
    ) {
        self.terminal_pointer_press(
            pane,
            sample,
            clicks,
            modifiers,
            TerminalPointerButton::Left,
            cx,
        );
    }

    pub(super) fn terminal_pointer_press(
        &mut self,
        pane: PaneSlot,
        sample: TerminalPointerSample,
        clicks: usize,
        modifiers: gpui::Modifiers,
        button: TerminalPointerButton,
        cx: &mut Context<Self>,
    ) -> bool {
        if button == TerminalPointerButton::Left
            && self.press_terminal_link(pane, &sample, modifiers)
        {
            return true;
        }
        self.terminal_drag_edge_pane = None;
        if let Some(selection) = self.terminal_line_selection.as_mut() {
            selection.clear_drag_edge();
        }
        // GPUI supplies one pressed button per motion; don't replace a live
        // capture with a second button and leave the TUI's first one stuck.
        let stale = self
            .terminal_pointer_capture
            .as_ref()
            .is_some_and(|(_, capture)| {
                self.terminals
                    .index_for_context(&capture.target)
                    .and_then(|i| self.terminals.tabs.get(i))
                    .is_none_or(|tab| !capture.matches_screen(&capture.target, &tab.screen))
                    || !self.terminals.observed_screen_ready(&capture.target)
            });
        if stale {
            self.terminal_pointer_capture = None;
        }
        if self.terminal_pointer_capture.is_some() {
            return true;
        }
        let Some(index) = self.terminal_index_in_pane(pane) else {
            return false;
        };
        let Some(target) = self.terminals.context_target_at(index) else {
            return false;
        };
        let Some(tab) = self.terminals.tabs.get(index) else {
            return false;
        };
        let route = if self.is_legacy_terminal_preview(pane) {
            terminal_preview_pointer_route(
                &tab.screen,
                sample,
                TerminalPointerAction::ButtonPress(button),
                modifiers.control,
                modifiers.alt,
                true,
            )
        } else {
            terminal_pointer_route(
                &tab.screen,
                sample,
                TerminalPointerAction::ButtonPress(button),
                modifiers.shift,
                modifiers.control,
                modifiers.alt,
                true,
            )
        };
        match route {
            TerminalPointerRoute::Local if button == TerminalPointerButton::Left => {
                if clicks == 2 {
                    self.begin_terminal_word_selection_for_pane(
                        pane,
                        usize::from(sample.row),
                        sample.column,
                        cx,
                    );
                } else if clicks >= 3 {
                    self.terminal_line_selection = TerminalLineSelection::begin_line(
                        target,
                        &tab.screen,
                        usize::from(sample.row),
                    );
                    cx.notify();
                } else {
                    self.terminal_line_selection = TerminalLineSelection::begin_pointer(
                        target,
                        &tab.screen,
                        usize::from(sample.row),
                        sample.column,
                        modifiers.alt,
                    );
                    cx.notify();
                }
                true
            }
            TerminalPointerRoute::Local => false,
            TerminalPointerRoute::Report(payload) => {
                self.terminal_line_selection = None;
                let epoch = tab.screen.ghostty_input_epoch();
                if let Some(epoch) = epoch.filter(|_| {
                    self.terminals.active_tab == Some(index)
                        && self.terminals.observed_screen_ready(&target)
                        && self.terminal_key_queue.len() < 512
                        && self
                            .terminal_key_queue
                            .iter()
                            .map(String::len)
                            .sum::<usize>()
                            + payload.len()
                            <= 4096
                }) {
                    if self.enqueue_terminal_text_for_pane(pane, payload, cx) {
                        self.terminal_pointer_capture = Some((
                            pane,
                            TerminalPointerCapture {
                                target,
                                epoch,
                                sample,
                                button,
                                control: modifiers.control,
                                alt: modifiers.alt,
                            },
                        ));
                    }
                }
                cx.notify();
                true
            }
            TerminalPointerRoute::Consumed | TerminalPointerRoute::Unsupported => {
                self.terminal_line_selection = None;
                if matches!(route, TerminalPointerRoute::Unsupported) {
                    self.terminals.status =
                        "Terminal mouse protocol cannot be sent through UTF-8 input".into();
                }
                cx.notify();
                true
            }
        }
    }

    pub(super) fn terminal_pointer_move(
        &mut self,
        pane: PaneSlot,
        sample: TerminalPointerSample,
        button: Option<TerminalPointerButton>,
        modifiers: gpui::Modifiers,
        cx: &mut Context<Self>,
    ) {
        self.hover_terminal_link(pane, &sample, button.is_some(), cx);
        self.terminal_drag_edge_pane = None;
        if let Some(selection) = self.terminal_line_selection.as_mut() {
            selection.clear_drag_edge();
        }
        let Some(index) = self.terminal_index_in_pane(pane) else {
            return;
        };
        let Some(target) = self.terminals.context_target_at(index) else {
            return;
        };
        let Some(tab) = self.terminals.tabs.get(index) else {
            return;
        };
        if let Some((origin, capture)) = self.terminal_pointer_capture.as_mut() {
            if *origin != pane
                || !capture.matches_screen(&target, &tab.screen)
                || button != Some(capture.button)
            {
                return;
            }
            capture.sample = sample;
            let route = terminal_pointer_route(
                &tab.screen,
                sample,
                TerminalPointerAction::ButtonMotion(capture.button),
                false,
                capture.control,
                capture.alt,
                true,
            );
            if let TerminalPointerRoute::Report(payload) = route {
                if self.terminals.active_tab == Some(index)
                    && self.terminals.observed_screen_ready(&target)
                {
                    self.enqueue_terminal_text_for_pane(pane, payload, cx);
                }
            }
        } else if button == Some(TerminalPointerButton::Left) {
            if let Some(selection) = self.terminal_line_selection.as_mut() {
                let changed = selection.extend_pointer(
                    &target,
                    &tab.screen,
                    usize::from(sample.row),
                    sample.column,
                );
                if selection.update_drag_edge(&target, &tab.screen, sample) {
                    self.terminal_drag_edge_pane = Some(pane);
                    self.terminal_drag_edge_clock.arm(
                        cx,
                        |view| &mut view.terminal_drag_edge_clock,
                        Self::tick_terminal_drag_edge,
                    );
                }
                if changed {
                    cx.notify();
                }
            }
        } else if button.is_none()
            && !self
                .terminal_line_selection
                .as_ref()
                .is_some_and(|s| s.is_dragging())
            && self.terminals.active_tab == Some(index)
            && self.terminals.observed_screen_ready(&target)
        {
            if let TerminalPointerRoute::Report(payload) = terminal_pointer_route(
                &tab.screen,
                sample,
                TerminalPointerAction::Motion,
                modifiers.shift,
                modifiers.control,
                modifiers.alt,
                false,
            ) {
                self.enqueue_terminal_text_for_pane(pane, payload, cx);
            }
        }
    }

    pub(super) fn tick_terminal_drag_edge(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(pane) = self.terminal_drag_edge_pane else {
            return false;
        };
        let result = (|| {
            if self.center_view != CenterView::Terminal || self.terminal_pointer_capture.is_some() {
                return None;
            }
            let index = self.terminal_index_in_pane(pane)?;
            let target = self.terminals.context_target_at(index)?;
            let tab = self.terminals.tabs.get_mut(index)?;
            let selection = self.terminal_line_selection.as_mut()?;
            Some(selection.tick_drag_edge(&target, &mut tab.screen))
        })()
        .unwrap_or(false);
        if result {
            cx.notify();
        } else {
            self.terminal_drag_edge_pane = None;
        }
        result
    }

    pub(super) fn terminal_pointer_wheel(
        &mut self,
        pane: PaneSlot,
        sample: TerminalPointerSample,
        lines: i32,
        modifiers: gpui::Modifiers,
        cx: &mut Context<Self>,
    ) -> bool {
        if lines == 0 {
            return false;
        }
        let Some(index) = self.terminal_index_in_pane(pane) else {
            return false;
        };
        let Some(target) = self.terminals.context_target_at(index) else {
            return false;
        };
        let Some(tab) = self.terminals.tabs.get(index) else {
            return false;
        };
        let action = if lines > 0 {
            TerminalPointerAction::WheelUp
        } else {
            TerminalPointerAction::WheelDown
        };
        let route = if self.is_legacy_terminal_preview(pane) {
            terminal_preview_pointer_route(
                &tab.screen,
                sample,
                action,
                modifiers.control,
                modifiers.alt,
                false,
            )
        } else {
            terminal_pointer_route(
                &tab.screen,
                sample,
                action,
                modifiers.shift,
                modifiers.control,
                modifiers.alt,
                self.terminal_pointer_capture.is_some(),
            )
        };
        match route {
            TerminalPointerRoute::Report(payload) => {
                if self.terminals.active_tab == Some(index)
                    && self.terminals.observed_screen_ready(&target)
                {
                    let repeat = self
                        .settings_extra_values
                        .get("terminal.tuiScrollSensitivity")
                        .and_then(serde_json::Value::as_u64)
                        .unwrap_or(1)
                        .clamp(1, 10);
                    self.enqueue_terminal_text_for_pane(pane, payload.repeat(repeat as usize), cx);
                }
                true
            }
            TerminalPointerRoute::Consumed | TerminalPointerRoute::Unsupported => true,
            TerminalPointerRoute::Local => {
                if tab.screen.alternate_screen() || self.terminal_pointer_capture.is_some() {
                    return false;
                }
                let tab = &mut self.terminals.tabs[index];
                if tab.screen.scroll_history_lines(lines) {
                    if let Some(selection) = self.terminal_line_selection.as_mut() {
                        selection.extend_pointer(
                            &target,
                            &tab.screen,
                            usize::from(sample.row),
                            sample.column,
                        );
                    }
                    cx.notify();
                }
                true
            }
        }
    }

    pub(super) fn terminal_pointer_up(
        &mut self,
        pane: PaneSlot,
        sample: Option<TerminalPointerSample>,
        cx: &mut Context<Self>,
    ) {
        self.terminal_pointer_release(pane, sample, TerminalPointerButton::Left, cx);
    }

    pub(super) fn terminal_pointer_release(
        &mut self,
        pane: PaneSlot,
        sample: Option<TerminalPointerSample>,
        button: TerminalPointerButton,
        cx: &mut Context<Self>,
    ) -> bool {
        if button == TerminalPointerButton::Left
            && self.release_terminal_link(pane, sample.as_ref(), cx)
        {
            return true;
        }
        if self
            .terminal_pointer_capture
            .as_ref()
            .is_some_and(|(origin, capture)| *origin == pane && capture.button == button)
        {
            let (_, capture) = self.terminal_pointer_capture.take().unwrap();
            if let Some(index) = self
                .terminal_index_in_pane(pane)
                .filter(|i| self.terminals.context_target_at(*i).as_ref() == Some(&capture.target))
            {
                let tab = &self.terminals.tabs[index];
                if self.terminals.active_tab == Some(index)
                    && self.terminals.observed_screen_ready(&capture.target)
                    && capture.matches_screen(&capture.target, &tab.screen)
                {
                    if let TerminalPointerRoute::Report(payload) = terminal_pointer_route(
                        &tab.screen,
                        sample.unwrap_or(capture.sample),
                        TerminalPointerAction::ButtonRelease(button),
                        false,
                        capture.control,
                        capture.alt,
                        false,
                    ) {
                        self.enqueue_terminal_text_for_pane(pane, payload, cx);
                    }
                }
            }
            return true;
        }
        if button != TerminalPointerButton::Left {
            return false;
        }
        // A mouse-up outside the original pane must not finish or copy a
        // different pane's selection. Its own mouse-up/out handler owns it.
        if let Some(selection) = self.terminal_line_selection.as_ref() {
            let matches = self
                .terminal_index_in_pane(pane)
                .and_then(|i| self.terminals.context_target_at(i))
                .is_some_and(|target| selection.belongs_to_target(&target));
            if !matches {
                return false;
            }
        }
        if let Some(sample) = sample {
            self.terminal_pointer_move(pane, sample, Some(button), gpui::Modifiers::default(), cx);
        }
        self.finish_terminal_line_selection(cx);
        true
    }
}
