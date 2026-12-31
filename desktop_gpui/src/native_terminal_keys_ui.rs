use super::*;

impl Workbench {
    /// A pending composition or ASCII duplicate marker belongs to the
    /// previous Host tab, not the next pane/Workspace selection.
    pub(super) fn clear_terminal_text_inputs(&mut self, cx: &mut Context<Self>) {
        self.terminal_input.update(cx, |input, cx| input.clear(cx));
        self.secondary_terminal_input
            .update(cx, |input, cx| input.clear(cx));
    }

    /// Committed TextInput/IME text and raw control keys use the same
    /// identity-guarded, bounded Host queue. No duplicate local command bar.
    pub(super) fn enqueue_terminal_text(&mut self, encoded: String, cx: &mut Context<Self>) -> bool {
        if self.center_view != CenterView::Terminal {
            return false;
        }
        let Some(tab) = self.terminals.active() else {
            return false;
        };
        if !tab.running {
            return false;
        }
        let Some(target) = self
            .terminals
            .active_tab
            .and_then(|index| self.terminals.context_target_at(index))
        else {
            return false;
        };
        if self.host_tab_is_detached(&target) || !self.terminals.context_target_is_live(&target) {
            return false;
        }
        if encoded.is_empty() || self.terminal_is_mobile_driven(&target) {
            return false;
        }
        if self.terminal_key_queue.len() >= 512
            || self
                .terminal_key_queue
                .iter()
                .map(String::len)
                .sum::<usize>()
                + encoded.len()
                > 4096
        {
            self.terminals.status = "Terminal key queue full; stopped accepting input".into();
            cx.notify();
            return true;
        }
        if self.terminal_key_queue_target.as_ref() != Some(&target) {
            self.terminal_key_queue.clear();
            self.terminal_key_queue_target = Some(target);
        }
        self.terminal_key_queue.push_back(encoded);
        self.terminal_poll_cadence.record_input(Instant::now());
        self.flush_terminal_key_queue(cx);
        true
    }

    /// Native TextInput callbacks may be delayed until after focus has moved.
    /// The focused pane and globally active Host identity must still agree.
    pub(super) fn enqueue_terminal_text_for_pane(
        &mut self,
        pane: PaneSlot,
        encoded: String,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.mixed_panes.has_secondary() {
            let Some(active_target) = self
                .terminals
                .active_tab
                .and_then(|index| self.terminals.context_target_at(index))
            else {
                return false;
            };
            if !self
                .mixed_panes
                .authorizes_terminal_input(pane, &active_target)
                || !self.terminals.context_target_is_live(&active_target)
            {
                return false;
            }
        } else if pane != PaneSlot::Primary {
            return false;
        }
        self.enqueue_terminal_text(encoded, cx)
    }

    /// Native IME callbacks are asynchronous. The pane and Host identity
    /// can remain selected even after actual OS keyboard focus moved into
    /// Explorer, Settings, or another app. Never forward those stale commits.
    pub(super) fn enqueue_terminal_ime_text_for_pane(
        &mut self,
        pane: PaneSlot,
        input_has_os_focus: bool,
        encoded: String,
        cx: &mut Context<Self>,
    ) -> bool {
        if !input_has_os_focus {
            return false;
        }
        if self.mixed_panes.has_secondary() {
            let Some(active_target) = self
                .terminals
                .active_tab
                .and_then(|index| self.terminals.context_target_at(index))
            else {
                return false;
            };
            if !self.mixed_panes.authorizes_native_terminal_commit(
                pane,
                &active_target,
                input_has_os_focus,
            ) {
                return false;
            }
        }
        let sent = self.enqueue_terminal_text_for_pane(pane, encoded, cx);
        if sent {
            self.follow_terminal_input(pane);
        }
        sent
    }

    fn send_terminal_key(
        &mut self,
        pane: PaneSlot,
        event: &gpui::KeyDownEvent,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some((target, encoded)) = self.terminal_index_in_pane(pane).and_then(|index| {
            let target = self.terminals.context_target_at(index)?;
            let encoded = encode_terminal_key_event_on_screen(
                &self.terminals.tabs.get(index)?.screen,
                &event.keystroke.key,
                event.keystroke.key_char.as_deref(),
                event.keystroke.modifiers.control,
                event.keystroke.modifiers.shift,
                event.keystroke.modifiers.alt,
                event.keystroke.modifiers.platform,
                event.is_held,
            )?;
            Some((target, encoded))
        }) else {
            return false;
        };
        let can_record = self.terminals.observed_screen_ready(&target)
            && self.terminal_key_queue.len() < 512
            && self
                .terminal_key_queue
                .iter()
                .map(String::len)
                .sum::<usize>()
                + encoded.payload.len()
                <= 4096;
        let sent = self.enqueue_terminal_text_for_pane(pane, encoded.payload, cx);
        if sent {
            self.follow_terminal_input(pane);
            if let Some(epoch) = encoded.release_epoch.filter(|_| can_record) {
                self.terminal_key_release_gate
                    .record(&target, epoch, &event.keystroke.key);
            }
            if let Some(ascii) = encoded.ascii_commit {
                let input = match pane {
                    PaneSlot::Primary => &self.terminal_input,
                    PaneSlot::Secondary => &self.secondary_terminal_input,
                };
                input.update(cx, |input, _| input.note_terminal_ascii_key(&ascii));
            }
        }
        sent
    }

    pub(super) fn send_terminal_key_release(
        &mut self,
        pane: PaneSlot,
        event: &gpui::KeyUpEvent,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let input = match pane {
            PaneSlot::Primary => &self.terminal_input,
            PaneSlot::Secondary => &self.secondary_terminal_input,
        };
        if !window.is_window_active()
            || !input.read(cx).focus_handle(cx).is_focused(window)
            || input.read(cx).composing()
        {
            self.terminal_key_release_gate.clear();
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
        let Some(epoch) = tab.screen.ghostty_input_epoch() else {
            self.terminal_key_release_gate.clear();
            return false;
        };
        if !self
            .terminal_key_release_gate
            .take(&target, epoch, &event.keystroke.key)
        {
            return false;
        }
        if self.terminals.active_tab != Some(index)
            || !self.terminals.observed_screen_ready(&target)
        {
            return true;
        }
        let mods = event.keystroke.modifiers;
        if let Some(payload) = encode_terminal_key_release_on_screen(
            &tab.screen,
            &event.keystroke.key,
            mods.control,
            mods.shift,
            mods.alt,
            mods.platform,
            epoch,
        ) {
            self.enqueue_terminal_text_for_pane(pane, payload, cx);
        }
        true
    }

    pub(super) fn terminal_focus_changed(&mut self, pane: PaneSlot, focused: bool, cx: &mut Context<Self>) {
        self.terminal_key_release_gate.clear();
        if !focused && self.terminal_drag_edge_pane == Some(pane) {
            self.terminal_drag_edge_pane = None;
            if let Some(selection) = self.terminal_line_selection.as_mut() {
                selection.finish();
            }
        }
        if !focused {
            if let Some(button) = self
                .terminal_pointer_capture
                .as_ref()
                .filter(|(p, _)| *p == pane)
                .map(|(_, c)| c.button)
            {
                self.terminal_pointer_release(pane, None, button, cx);
            }
        }
        if focused {
            let Some(index) = self.terminal_index_in_pane(pane) else {
                return;
            };
            let Some(target) = self.terminals.context_target_at(index) else {
                return;
            };
            let Some(tab) = self.terminals.tabs.get(index) else {
                return;
            };
            let Some(epoch) = tab.screen.ghostty_input_epoch() else {
                return;
            };
            if self.terminals.active_tab != Some(index)
                || !self.terminals.observed_screen_ready(&target)
            {
                return;
            }
            if self
                .terminal_focus_lease
                .as_ref()
                .is_some_and(|(p, t, e)| *p == pane && t == &target && *e == epoch)
            {
                return;
            }
            if let Some(payload) = terminal_focus_payload(&tab.screen, true) {
                if self.enqueue_terminal_text_for_pane(pane, payload, cx) {
                    self.terminal_focus_lease = Some((pane, target, epoch));
                }
            }
        } else if self
            .terminal_focus_lease
            .as_ref()
            .is_some_and(|(p, _, _)| *p == pane)
        {
            let (_, target, epoch) = self.terminal_focus_lease.take().unwrap();
            let Some(index) = self.terminals.index_for_context(&target) else {
                return;
            };
            let Some(tab) = self.terminals.tabs.get(index) else {
                return;
            };
            if self.terminals.active_tab != Some(index)
                || !self.terminals.observed_screen_ready(&target)
                || tab.screen.ghostty_input_epoch() != Some(epoch)
            {
                return;
            }
            if let Some(payload) = terminal_focus_payload(&tab.screen, false) {
                self.enqueue_terminal_text_for_pane(pane, payload, cx);
            }
        }
    }

    /// Do not let both native pane surfaces forward keys via the shared
    /// TerminalDock active index. The clicked/focused pane must still own
    /// the exact authenticated Host tab at dispatch time.
    /// The Native VT owns the scrollback viewport; a full-screen TUI on
    /// Alacritty's alternate screen keeps receiving its own PageUp/PageDown.
    fn scroll_native_terminal_page(
        &mut self,
        pane: PaneSlot,
        toward_older: bool,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.terminals.view_mode != TerminalViewMode::Screen {
            return false;
        }
        let Some(index) = self.terminal_index_in_pane(pane) else {
            return false;
        };
        let Some(tab) = self.terminals.tabs.get_mut(index) else {
            return false;
        };
        if tab.screen.alternate_screen() {
            return false;
        }
        let changed = tab.screen.scroll_history_page(toward_older);
        let offset = tab.screen.scrollback_offset();
        if changed {
            self.terminals.status = if offset == 0 {
                "Terminal returned to live output".to_owned()
            } else {
                format!("Terminal viewing history: {offset} lines above live output")
            };
            cx.notify();
        }
        true
    }

    pub(super) fn send_terminal_key_for_pane(
        &mut self,
        pane: PaneSlot,
        event: &gpui::KeyDownEvent,
        cx: &mut Context<Self>,
    ) -> bool {
        let pane_is_live = if self.mixed_panes.has_secondary() {
            let Some(target) = self.mixed_panes.focused_host_target_for_input(pane) else {
                return false;
            };
            let Some(index) = self.terminals.index_for_context(target) else {
                return false;
            };
            if Some(index) != self.terminals.active_tab {
                return false;
            }
            self.terminals.context_target_is_live(target)
        } else if pane != PaneSlot::Primary {
            return false;
        } else {
            self.terminal_index_in_pane(pane)
                .and_then(|i| self.terminals.context_target_at(i))
                .is_some_and(|target| self.terminals.context_target_is_live(&target))
        };
        // The focused Native IME sink owns provisional Zhuyin text.
        // Both panes must block raw PTY keys and clipboard shortcuts while
        // candidate selection is composing; committed text comes through TSF.
        let composing = match pane {
            PaneSlot::Primary => self.terminal_input.read(cx).composing(),
            PaneSlot::Secondary => self.secondary_terminal_input.read(cx).composing(),
        };
        if !composing
            && is_terminal_selection_copy_shortcut(
                &event.keystroke.key,
                event.keystroke.modifiers.control,
                event.keystroke.modifiers.shift,
                event.keystroke.modifiers.alt,
                event.keystroke.modifiers.platform,
            )
            && self.has_copyable_terminal_selection_for_pane(pane)
        {
            self.copy_terminal_text_for_pane(pane, true, cx);
            self.terminal_line_selection = None;
            cx.notify();
            return true;
        }
        if !composing
            && is_terminal_select_all_shortcut(
                &event.keystroke.key,
                event.keystroke.modifiers.control,
                event.keystroke.modifiers.shift,
                event.keystroke.modifiers.alt,
                event.keystroke.modifiers.platform,
            )
            && self.select_all_terminal_text(pane, cx)
        {
            return true;
        }
        if !composing
            && !win_ime::focused_native_text_mode()
            && event.keystroke.modifiers.shift
            && !event.keystroke.modifiers.control
            && !event.keystroke.modifiers.alt
            && !event.keystroke.modifiers.platform
            && matches!(event.keystroke.key.as_str(), "pageup" | "pagedown")
            && self.scroll_native_terminal_page(pane, event.keystroke.key == "pageup", cx)
        {
            return true;
        }
        match terminal_key_dispatch(
            &event.keystroke.key,
            event.keystroke.key_char.as_deref(),
            event.keystroke.modifiers.control,
            event.keystroke.modifiers.shift,
            event.keystroke.modifiers.alt,
            event.keystroke.modifiers.platform,
            composing,
            win_ime::focused_native_text_mode(),
        ) {
            TerminalKeyDispatch::Composing => return true,
            TerminalKeyDispatch::NativeText => return false,
            TerminalKeyDispatch::Clipboard(TerminalClipboardShortcut::Copy) => {
                self.copy_terminal_text_for_pane(pane, true, cx);
                return true;
            }
            TerminalKeyDispatch::Clipboard(TerminalClipboardShortcut::Paste) => {
                if !pane_is_live {
                    return false;
                }
                self.paste_clipboard_into_terminal_pane(pane, cx);
                return true;
            }
            TerminalKeyDispatch::Pty => {}
        }
        if !pane_is_live {
            return false;
        }
        if self.terminal_line_selection.take().is_some() {
            cx.notify();
        }
        self.send_terminal_key(pane, event, cx)
    }

    pub(super) fn flush_terminal_key_queue(&mut self, cx: &mut Context<Self>) {
        if self.terminal_key_sending || self.terminal_key_queue.is_empty() {
            return;
        }
        let Some(bridge) = self.runtime_bridge.clone() else {
            self.terminals.status = "Cannot send raw terminal keys without CLI".into();
            self.terminal_key_queue.clear();
            self.terminal_key_queue_target = None;
            cx.notify();
            return;
        };
        let Some(tab) = self.terminals.active() else {
            self.terminal_key_queue.clear();
            self.terminal_key_queue_target = None;
            return;
        };
        let active_target = self
            .terminals
            .active_tab
            .and_then(|index| self.terminals.context_target_at(index));
        if !tab.running
            || !active_target.as_ref().is_some_and(|target| {
                !self.host_tab_is_detached(target)
                    && !self.terminal_is_mobile_driven(target)
                    && self.terminals.context_target_is_live(target)
            })
            || self.terminal_key_queue_target.as_ref() != active_target.as_ref()
        {
            self.terminal_key_queue.clear();
            self.terminal_key_queue_target = None;
            return;
        }
        let handle = tab.handle.clone();
        let workspace_id = tab.workspace_id.clone();
        let tab_id = tab.tab_id.clone();
        let sent_target = active_target.expect("live active terminal target exists");
        let generation = self.workspace_generation;
        let mut text = String::new();
        for _ in 0..self.terminal_key_queue.len().min(64) {
            let Some(next) = self.terminal_key_queue.front() else {
                break;
            };
            if text.len() + next.len() > 4096 {
                break;
            }
            text.push_str(&self.terminal_key_queue.pop_front().unwrap());
        }
        if text.is_empty() {
            return;
        }
        // Native's authenticated CLI stream is long-lived. Once this exact
        // Host tab is observed, raw input never needs per-key CLI spawn.
        let stream_result = self.terminal_stream.as_mut().and_then(|stream| {
            if stream.is_observing(&handle, &workspace_id, &tab_id) {
                Some(stream.write_observed(&handle, &workspace_id, &tab_id, text.as_bytes()))
            } else {
                None
            }
        });
        match stream_result {
            Some(true) => {
                self.terminal_key_sending = false;
                cx.notify();
                return;
            }
            Some(false) => {
                // Keep byte/keystroke ordering when the bounded private IPC
                // pipe is saturated; never race it with a new CLI process.
                self.terminal_key_queue.push_front(text);
                return;
            }
            None => {}
        }
        self.terminal_key_sending = true;
        cx.spawn(async move |view, cx| {
            let send_handle = handle.clone();
            let result = cx
                .background_spawn(async move { bridge.write_terminal(&send_handle, &text, false) })
                .await;
            view.update(cx, |view, cx| {
                if view.workspace_generation != generation {
                    return;
                }
                view.terminal_key_sending = false;
                let active_target = view
                    .terminals
                    .active_tab
                    .and_then(|index| view.terminals.context_target_at(index));
                let active_is_live = active_target
                    .as_ref()
                    .is_some_and(|target| view.terminals.context_target_is_live(target));
                let reply_is_for_active = active_target.as_ref() == Some(&sent_target);
                if raw_key_reply_may_drain(
                    &sent_target,
                    view.terminal_key_queue_target.as_ref(),
                    active_target.as_ref(),
                    active_is_live,
                    result.is_ok(),
                ) {
                    // A's late completion must let B's queued keys continue.
                    view.flush_terminal_key_queue(cx);
                } else {
                    view.terminal_key_queue.clear();
                    view.terminal_key_queue_target = None;
                    if reply_is_for_active {
                        if let Err(error) = result {
                            view.terminals.status =
                                format!("Raw terminal key send failed: {error}");
                        }
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }
}
