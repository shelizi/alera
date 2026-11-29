//! A real Native window sharing the existing TerminalDock and observed
//! stream. Window close is re-docking, never Host terminate/restart.
use super::*;
use alera_gpui_desktop::detached_host_tab::DetachedHostTab;
use alera_gpui_desktop::detached_viewport::DetachedViewportGate;
use alera_gpui_desktop::terminal_stream_bridge::{ObservedResizeOutcome, StreamSessionIdentity};
use alera_gpui_desktop::vt_screen::StyledRow;

pub(super) struct DetachedHostWindow {
    pub placement: DetachedHostTab,
    main: gpui::AnyWindowHandle,
    child: Option<gpui::AnyWindowHandle>,
    viewport: DetachedViewportGate,
    viewport_status: Option<&'static str>,
}

struct DetachedTerminalView {
    owner: gpui::WeakEntity<Workbench>,
    placement: DetachedHostTab,
    input: Entity<QuickOpenInput>,
    focus: gpui::FocusHandle,
    feedback: Option<String>,
    last_title: String,
    last_proposed_viewport: Option<(u16, u16)>,
}

impl Workbench {
    pub(super) fn host_tab_is_detached(&self, target: &TerminalTabContextTarget) -> bool {
        self.detached_host_window
            .as_ref()
            .is_some_and(|entry| entry.placement.hides(self.workspace_generation, target))
    }

    pub(super) fn detached_index(&self) -> Option<usize> {
        let entry = self.detached_host_window.as_ref()?;
        if entry.placement.workspace_generation != self.workspace_generation {
            return None;
        }
        self.terminals.index_for_context(&entry.placement.target)
    }

    pub(super) fn can_detach_host_tab(&self, id: &WorkbenchTabIdentity, cx: &App) -> bool {
        let WorkbenchTabIdentity::Host(target) = id else {
            return false;
        };
        self.detached_host_window.is_none()
            && self.detached_editor_window.is_none()
            && self.runtime_bridge.is_some()
            && self.terminals.context_target_is_live(target)
            && self.mixed_tabs.contains(id)
            && self.mixed_layout_restore.is_none()
            && self.terminal_panes.secondary.is_none()
            && !self.main_terminal_resize_inflight.contains(&target.handle)
            && !self.terminal_key_sending
            && self.terminal_key_queue.is_empty()
            && !self.terminal_input.read(cx).composing()
            && !self.secondary_terminal_input.read(cx).composing()
            && !self.host_tab_closing.contains(&(
                target.handle.clone(),
                target.workspace_id().into(),
                target.tab_id().into(),
            ))
    }

    /// The legacy TerminalDock can choose the first live session on an
    /// inventory refresh. A detached tab is never a main-window fallback.
    pub(super) fn normalize_docked_terminal_selection(&mut self) {
        let Some(detached) = self.detached_index() else {
            return;
        };
        if self.terminals.active_tab == Some(detached) {
            let preferred = [
                self.mixed_panes.focused_pane(),
                PaneSlot::Primary,
                PaneSlot::Secondary,
            ]
            .into_iter()
            .filter_map(|pane| self.mixed_panes.active_in(pane))
            .find_map(|id| match id {
                WorkbenchTabIdentity::Host(target) if !self.host_tab_is_detached(target) => {
                    self.terminals.index_for_context(target)
                }
                _ => None,
            });
            self.terminals.active_tab = preferred
                .or_else(|| (0..self.terminals.tabs.len()).find(|index| *index != detached));
        }
    }

    pub(super) fn focus_detached_host_triple(
        &mut self,
        handle: &str,
        workspace: &str,
        tab: &str,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(entry) = self.detached_host_window.as_ref().filter(|entry| {
            entry.placement.matches_triple(handle, workspace, tab)
                && entry
                    .placement
                    .still_live(self.workspace_generation, &self.terminals)
        }) else {
            return false;
        };
        if let Some(child) = entry.child {
            let owner = cx.entity().downgrade();
            let ticket = entry.placement.ticket;
            cx.defer(move |cx| {
                if owner.upgrade().is_some_and(|owner| {
                    owner
                        .read(cx)
                        .detached_host_window
                        .as_ref()
                        .is_some_and(|entry| entry.placement.ticket == ticket)
                }) {
                    let _ = child.update(cx, |_, window, _| window.activate_window());
                }
            });
        }
        true
    }

    pub(super) fn request_detach_host_tab(
        &mut self,
        id: &WorkbenchTabIdentity,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let WorkbenchTabIdentity::Host(target) = id else {
            return;
        };
        if !self.can_detach_host_tab(id, cx) {
            self.model.set_status(tr(
                self.settings_menu_locale,
                "Detached terminal unavailable; return existing window or finish input first",
            ));
            cx.notify();
            return;
        }
        self.detached_host_ticket = self.detached_host_ticket.wrapping_add(1);
        let ticket = self.detached_host_ticket;
        let Some(placement) = DetachedHostTab::capture(
            ticket,
            self.workspace_generation,
            target.clone(),
            &self.terminals,
            &self.mixed_tabs,
            &self.mixed_panes,
        ) else {
            return;
        };
        let main = window.window_handle();
        let locale = self.settings_menu_locale;
        let owner = cx.entity().downgrade();
        let was_active = self.mixed_panes.active_in(self.mixed_panes.focused_pane()) == Some(id);
        self.detached_host_window = Some(DetachedHostWindow {
            placement: placement.clone(),
            main,
            child: None,
            viewport: DetachedViewportGate::default(),
            viewport_status: None,
        });
        self.clear_terminal_text_inputs(cx);
        self.terminal_line_selection = None;
        self.terminal_auto_resize.clear();
        self.sync_mixed_tabs(cx);
        if was_active {
            if let Some(next) = self
                .mixed_panes
                .active_in(self.mixed_panes.focused_pane())
                .cloned()
            {
                self.focus_mixed_tab(&next, window, cx);
            }
        }
        self.save_terminal_layout();
        self.save_mixed_pane_layout(cx);

        // Do not leave an unowned interactive child after the main workbench
        // closes. X on the child returns its tab first; main quit is then free.
        let close_owner = owner.clone();
        window.on_window_should_close(cx, move |_, cx| {
            close_owner
                .update(cx, |view, cx| {
                    if view.detached_host_window.is_some() {
                        view.model.set_status(tr(
                            view.settings_menu_locale,
                            "Return the detached terminal before closing the main window",
                        ));
                        cx.notify();
                        false
                    } else {
                        true
                    }
                })
                .unwrap_or(true)
        });

        // Creating a Root may render immediately. Defer until the main
        // Workbench's mutable entity lease has been released.
        cx.defer(move |cx| {
            let Some(parent) = owner.upgrade() else {
                return;
            };
            if !parent
                .read(cx)
                .detached_host_window
                .as_ref()
                .is_some_and(|entry| {
                    entry.placement == placement
                        && entry.child.is_none()
                        && placement.still_live(
                            parent.read(cx).workspace_generation,
                            &parent.read(cx).terminals,
                        )
                })
            {
                let _ = owner.update(cx, |view, cx| {
                    view.restore_detached_host_tab(ticket, cx);
                });
                return;
            }
            let bounds = Bounds::centered(None, size(px(900.0), px(600.0)), cx);
            let child_owner = owner.clone();
            let child_placement = placement.clone();
            let result = gpui_kit::open_window(
                WindowOptions {
                    window_bounds: Some(WindowBounds::Windowed(bounds)),
                    ..Default::default()
                },
                cx,
                move |window, cx| {
                    window.set_window_title(&tr(locale, "Detached Terminal"));
                    let close_owner = child_owner.clone();
                    let child = cx.new(|cx| {
                        DetachedTerminalView::new(child_owner, child_placement, window, cx)
                    });
                    let weak_child = child.downgrade();
                    window.on_window_should_close(cx, move |_, cx| {
                        let ready = weak_child
                            .update(cx, |view, cx| view.can_return(cx))
                            .unwrap_or(true);
                        if ready {
                            Self::dock_detached_window(&close_owner, ticket, cx);
                        }
                        ready
                    });
                    child
                },
            );
            let _ = owner.update(cx, |view, cx| {
                match result {
                    Ok((child, _)) => {
                        if let Some(entry) = view
                            .detached_host_window
                            .as_mut()
                            .filter(|entry| entry.placement.ticket == ticket)
                        {
                            entry.child = Some(child);
                            view.model
                                .set_status(tr(locale, "Terminal moved to a new window"));
                        } else {
                            cx.defer(move |cx| {
                                let _ = child.update(cx, |_, window, _| window.remove_window());
                            });
                        }
                    }
                    Err(_) => {
                        view.restore_detached_host_tab(ticket, cx);
                        view.model.set_status(tr(
                            locale,
                            "Could not open detached window; original tab kept",
                        ));
                    }
                }
                cx.notify();
            });
        });
        cx.notify();
    }

    /// Release only the matching window ticket. An obsolete close callback
    /// from an earlier window cannot return a newly detached tab.
    fn restore_detached_host_tab(
        &mut self,
        ticket: u64,
        cx: &mut Context<Self>,
    ) -> Option<(gpui::AnyWindowHandle, Option<WorkbenchTabIdentity>)> {
        if self
            .detached_host_window
            .as_ref()
            .is_none_or(|entry| entry.placement.ticket != ticket)
        {
            return None;
        }
        let entry = self.detached_host_window.take()?;
        // Normal close waits for the outstanding receipt. If the platform
        // destroys the window anyway, retire the connection's old lease
        // before the main viewport can dispatch further geometry.
        if entry.viewport.pending() {
            self.terminal_stream = None;
            self.terminals.invalidate_stream_observers();
            self.terminal_stream_retry.recovered(Instant::now());
        }
        self.terminal_auto_resize.clear();
        self.sync_mixed_tabs(cx);
        let id = entry.placement.restore(
            self.workspace_generation,
            &self.terminals,
            &mut self.mixed_tabs,
            &mut self.mixed_panes,
        );
        if let Some(id) = id.as_ref() {
            if let Some(index) = self.terminals.index_for_context(&entry.placement.target) {
                self.terminals.activate(index);
            }
            if let Some(pin) = self
                .host_pin_snapshots
                .get(&(
                    entry.placement.target.workspace_id().into(),
                    entry.placement.target.tab_id().into(),
                ))
                .filter(|snapshot| snapshot.matches_target(&entry.placement.target))
            {
                self.mixed_tabs.set_pinned(id, pin.pinned);
            }
            self.center_view = CenterView::Terminal;
        }
        self.save_terminal_layout();
        self.save_mixed_pane_layout(cx);
        self.refresh_host_tab_pins(cx);
        self.model.set_status(tr(
            self.settings_menu_locale,
            "Terminal returned to main window",
        ));
        cx.notify();
        Some((entry.main, id))
    }

    fn dock_detached_window(owner: &gpui::WeakEntity<Self>, ticket: u64, cx: &mut App) {
        if let Ok(Some((main, id))) =
            owner.update(cx, |view, cx| view.restore_detached_host_tab(ticket, cx))
        {
            let owner = owner.clone();
            cx.defer(move |cx| {
                let _ = main.update(cx, |_, window, cx| {
                    window.activate_window();
                    if let Some(id) = id.as_ref() {
                        let _ = owner.update(cx, |view, cx| {
                            if view.detached_host_ticket == ticket
                                && view.detached_host_window.is_none()
                            {
                                view.focus_mixed_tab(id, window, cx);
                            }
                        });
                    }
                });
            });
        }
    }

    fn detached_live_index(&self, placement: &DetachedHostTab) -> Option<usize> {
        if self
            .detached_host_window
            .as_ref()
            .is_none_or(|entry| &entry.placement != placement)
            || !placement.still_live(self.workspace_generation, &self.terminals)
        {
            return None;
        }
        self.terminals.index_for_context(&placement.target)
    }

    fn observe_detached_viewport(
        &mut self,
        placement: &DetachedHostTab,
        dims: Option<(u16, u16)>,
        cx: &mut Context<Self>,
    ) {
        if self.detached_live_index(placement).is_none() {
            return;
        }
        if let Some(entry) = self.detached_host_window.as_mut() {
            if entry.viewport.observe(dims, Instant::now()) {
                entry.viewport_status = None;
                cx.notify();
            }
        }
    }

    pub(super) fn detached_resize_stream_lost(&mut self) {
        if let Some(entry) = self.detached_host_window.as_mut() {
            if entry.viewport.stream_lost() {
                entry.viewport_status =
                    Some("Detached terminal resize not confirmed; change window size to retry");
            }
        }
    }

    pub(super) fn flush_detached_viewport(&mut self, cx: &mut Context<Self>) {
        let now = Instant::now();
        let Some(entry) = self.detached_host_window.as_ref() else {
            return;
        };
        if entry.viewport.timed_out(now) {
            // Bound the handoff wait even if the CLI/Host never replies.
            // No repeating unconfirmed resize at the same geometry.
            self.detached_resize_stream_lost();
            self.terminal_stream = None;
            self.terminals.invalidate_stream_observers();
            self.terminal_stream_retry.failed(now);
            cx.notify();
            return;
        }
        let target = entry.placement.target.clone();
        let Some(dims) = entry.viewport.ready(now) else {
            return;
        };
        if entry.child.is_none()
            || !entry
                .placement
                .still_live(self.workspace_generation, &self.terminals)
            || !self.terminals.observed_screen_ready(&target)
            || self.main_terminal_resize_inflight.contains(&target.handle)
        {
            return;
        }
        let Some(id) = self.terminal_stream.as_mut().and_then(|stream| {
            stream.resize_observed(
                &target.handle,
                target.workspace_id(),
                target.tab_id(),
                dims.0,
                dims.1,
            )
        }) else {
            return;
        };
        if let Some(entry) = self.detached_host_window.as_mut() {
            entry.viewport.sent(id, dims, now);
            entry.viewport_status = Some("Confirming detached terminal viewport");
        }
        cx.notify();
    }

    pub(super) fn apply_detached_viewport_receipt(
        &mut self,
        request_id: u64,
        identity: &StreamSessionIdentity,
        outcome: ObservedResizeOutcome,
    ) -> bool {
        let Some(entry) = self.detached_host_window.as_mut() else {
            return false;
        };
        if !entry.placement.matches_triple(
            &identity.session_id,
            &identity.workspace_id,
            &identity.tab_id,
        ) || !entry.viewport.complete(request_id)
        {
            return false;
        }
        let target = entry.placement.target.clone();
        if !entry
            .placement
            .still_live(self.workspace_generation, &self.terminals)
        {
            entry.viewport_status = Some("Original Terminal is no longer available");
            return true;
        }
        let dims = match outcome {
            ObservedResizeOutcome::Applied { cols, rows } => {
                entry.viewport_status = None;
                Some((cols, rows))
            }
            ObservedResizeOutcome::Deferred { cols, rows } => {
                entry.viewport_status = Some("Mobile client controls terminal viewport");
                Some((cols, rows))
            }
            ObservedResizeOutcome::Rejected => {
                entry.viewport_status =
                    Some("Detached terminal resize not confirmed; change window size to retry");
                None
            }
        };
        // Apply the actual geometry acknowledged by the original Host lease,
        // including the phone's actual geometry when the desktop is deferred.
        if let Some((cols, rows)) = dims {
            if self.terminals.observed_screen_ready(&target) {
                self.terminals
                    .apply_host_accepted_viewport(&target, cols, rows);
            }
        }
        true
    }

    /// No handle-only CLI fallback, even when the stream is reconnecting.
    /// Native's existing exact observed view lease remains authoritative.
    fn send_detached_terminal_bytes(&mut self, placement: &DetachedHostTab, text: &str) -> bool {
        if self.detached_live_index(placement).is_none() || text.is_empty() || text.len() > 4096 {
            return false;
        }
        let target = &placement.target;
        let sent = self.terminal_stream.as_mut().is_some_and(|stream| {
            stream.is_observing(&target.handle, target.workspace_id(), target.tab_id())
                && stream.write_observed(
                    &target.handle,
                    target.workspace_id(),
                    target.tab_id(),
                    text.as_bytes(),
                )
        });
        if sent {
            self.terminal_poll_cadence.record_activity(Instant::now());
        }
        sent
    }
}

impl DetachedTerminalView {
    fn new(
        owner: gpui::WeakEntity<Workbench>,
        placement: DetachedHostTab,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let input = cx.new(QuickOpenInput::terminal);
        let focus = cx.focus_handle();
        if let Some(parent) = owner.upgrade() {
            cx.observe(&parent, |_, _, cx| cx.notify()).detach();
            let child = window.window_handle();
            cx.observe_release(&parent, move |_, _, cx| {
                cx.defer(move |cx| {
                    let _ = child.update(cx, |_, window, _| window.remove_window());
                });
            })
            .detach();
        }
        cx.observe_in(&input, window, |view, input, window, cx| {
            let focused =
                window.is_window_active() && input.read(cx).focus_handle(cx).is_focused(window);
            let committed = input.update(cx, |input, _| input.take_terminal_committed());
            if focused {
                for text in committed {
                    view.send(&text, cx);
                }
            }
        })
        .detach();
        // Release callback also handles platform/window creation failures.
        // The ticket check makes normal return+release idempotent.
        let release_owner = owner.clone();
        let ticket = placement.ticket;
        cx.on_release(move |_, cx| {
            cx.defer(move |cx| {
                Workbench::dock_detached_window(&release_owner, ticket, cx);
            });
        })
        .detach();
        let initial_input = input.clone();
        window.defer(cx, move |window, cx| {
            window.focus(&initial_input.read(cx).focus_handle(cx), cx)
        });
        Self {
            owner,
            placement,
            input,
            focus,
            feedback: None,
            last_title: String::new(),
            last_proposed_viewport: None,
        }
    }

    fn send(&mut self, text: &str, cx: &mut Context<Self>) -> bool {
        let sent = self
            .owner
            .update(cx, |view, _| {
                view.send_detached_terminal_bytes(&self.placement, text)
            })
            .unwrap_or(false);
        self.feedback = if sent {
            None
        } else {
            Some("Detached terminal input not sent; wait for Host connection".into())
        };
        cx.notify();
        sent
    }

    fn can_return(&mut self, cx: &mut Context<Self>) -> bool {
        if self.input.read(cx).composing() {
            self.feedback = Some("Finish composing before returning the detached terminal".into());
            cx.notify();
            false
        } else if self.owner.upgrade().is_some_and(|owner| {
            owner
                .read(cx)
                .detached_host_window
                .as_ref()
                .is_some_and(|entry| entry.placement == self.placement && entry.viewport.pending())
        }) {
            // A late resize must not override the returned main pane.
            // The lifecycle poll bounds this wait and retires a lost lease.
            cx.notify();
            false
        } else {
            true
        }
    }

    fn copy_screen(&mut self, cx: &mut Context<Self>) {
        let text = self.owner.upgrade().and_then(|owner| {
            let view = owner.read(cx);
            let index = view.detached_index()?;
            let tab = view.terminals.tabs.get(index)?;
            (view.detached_host_window.as_ref()?.placement == self.placement)
                .then(|| tab.screen.contents())
        });
        if let Some(text) = text.filter(|text| !text.is_empty()) {
            cx.write_to_clipboard(gpui::ClipboardItem::new_string(text));
        }
    }

    fn send_key(
        &mut self,
        event: &gpui::KeyDownEvent,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if !window.is_window_active() || !self.input.read(cx).focus_handle(cx).is_focused(window) {
            return false;
        }
        let composing = self.input.read(cx).composing();
        let key = &event.keystroke;
        if !composing
            && !win_ime::focused_native_text_mode()
            && key.modifiers.shift
            && !key.modifiers.control
            && !key.modifiers.alt
            && !key.modifiers.platform
            && matches!(key.key.as_str(), "pageup" | "pagedown")
        {
            let older = key.key == "pageup";
            let scrolled = self
                .owner
                .update(cx, |view, cx| {
                    let Some(index) = view.detached_live_index(&self.placement) else {
                        return false;
                    };
                    let screen = &mut view.terminals.tabs[index].screen;
                    if screen.alternate_screen() {
                        return false;
                    }
                    if screen.scroll_history_page(older) {
                        cx.notify();
                    }
                    true
                })
                .unwrap_or(false);
            if scrolled {
                return true;
            }
        }
        match terminal_key_dispatch(
            &key.key,
            key.key_char.as_deref(),
            key.modifiers.control,
            key.modifiers.shift,
            key.modifiers.alt,
            key.modifiers.platform,
            composing,
            win_ime::focused_native_text_mode(),
        ) {
            TerminalKeyDispatch::Composing => return true,
            TerminalKeyDispatch::NativeText => return false,
            TerminalKeyDispatch::Clipboard(TerminalClipboardShortcut::Copy) => {
                self.copy_screen(cx);
                return true;
            }
            TerminalKeyDispatch::Clipboard(TerminalClipboardShortcut::Paste) => {
                if let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) {
                    let bracketed = self.owner.upgrade().is_some_and(|owner| {
                        let view = owner.read(cx);
                        view.detached_live_index(&self.placement)
                            .is_some_and(|index| {
                                view.terminals.tabs[index].screen.bracketed_paste()
                            })
                    });
                    if let Some(payload) = terminal_clipboard_payload(&text, bracketed) {
                        self.send(&payload, cx);
                    }
                }
                return true;
            }
            TerminalKeyDispatch::Pty => {}
        }
        let Some(encoded) = encode_terminal_key(
            &key.key,
            key.key_char.as_deref(),
            key.modifiers.control,
            key.modifiers.alt,
            key.modifiers.platform,
        ) else {
            return false;
        };
        let ascii = !key.modifiers.control
            && !key.modifiers.alt
            && !key.modifiers.platform
            && encoded.len() == 1
            && (encoded.as_bytes()[0].is_ascii_graphic() || encoded == " ");
        self.send(&encoded, cx);
        // Consume the matching TextInput callback even after an explicit
        // refusal. Never retry a failed raw key into a different Host view.
        if ascii {
            self.input
                .update(cx, |input, _| input.note_terminal_ascii_key(&encoded));
        }
        true
    }
}

impl Render for DetachedTerminalView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let mut locale = UiLocale::default();
        let mut title = "Alera Terminal".to_owned();
        let mut theme = alera_gpui_desktop::terminal_theme::theme_for_name("Alera Dark");
        let mut font_family = "JetBrains Mono".to_owned();
        let mut font_size = 13.0_f32;
        let mut line_height = 1.3_f32;
        let mut rows: Vec<StyledRow> = Vec::new();
        let mut cursor = (0, 0);
        let mut connected = false;
        let mut original_exists = false;
        let mut viewport_status = None;
        if let Some(owner) = self.owner.upgrade() {
            let view = owner.read(cx);
            locale = view.settings_menu_locale;
            theme = alera_gpui_desktop::terminal_theme::theme_for_name(
                view.settings_extra_values
                    .get("terminal.themeName")
                    .and_then(serde_json::Value::as_str)
                    .unwrap_or("Alera Dark"),
            );
            font_family = view
                .settings_extra_values
                .get("terminal.fontFamily")
                .and_then(serde_json::Value::as_str)
                .unwrap_or("JetBrains Mono")
                .to_owned();
            font_size = view.native_settings.terminal_font_size as f32;
            line_height = view
                .settings_extra_values
                .get("terminal.lineHeight")
                .and_then(serde_json::Value::as_f64)
                .unwrap_or(1.3) as f32;
            if view
                .detached_host_window
                .as_ref()
                .is_some_and(|entry| entry.placement == self.placement)
            {
                if let Some(index) = view.detached_index() {
                    let tab = &view.terminals.tabs[index];
                    viewport_status = view
                        .detached_host_window
                        .as_ref()
                        .and_then(|entry| entry.viewport_status);
                    title = view
                        .host_title_snapshot(&self.placement.target)
                        .and_then(|snapshot| snapshot.title.clone())
                        .unwrap_or_else(|| tab.title.clone());
                    rows = tab.screen.styled_rows_themed(theme);
                    cursor = tab.screen.cursor();
                    original_exists = true;
                    let target = &self.placement.target;
                    connected = view.detached_live_index(&self.placement).is_some()
                        && view.terminal_stream.as_ref().is_some_and(|stream| {
                            stream.is_observing(
                                &target.handle,
                                target.workspace_id(),
                                target.tab_id(),
                            )
                        });
                }
            }
        }
        let safe_title: String = title
            .chars()
            .filter(|ch| !ch.is_control())
            .take(120)
            .collect();
        let caption = format!("{} - {}", safe_title, tr(locale, "Detached Terminal"));
        if caption != self.last_title {
            window.set_window_title(&caption);
            self.last_title = caption;
        }
        let line_px = font_size * line_height;
        let cell_width = {
            let mut text_style = window.text_style();
            text_style.font_family = font_family.clone().into();
            let line = window.text_system().shape_line(
                "0".into(),
                px(font_size),
                &[text_style.to_run(1)],
                None,
            );
            let measured = f32::from(line.x_for_index(1));
            if (3.0..=64.0).contains(&measured) {
                measured
            } else {
                font_size * 0.62
            }
        };
        let viewport = window.viewport_size();
        let desired = original_exists
            .then(|| {
                estimate_terminal_viewport_with_cell_metrics(
                    f32::from(viewport.width),
                    (f32::from(viewport.height) - 38.0).max(0.0),
                    cell_width,
                    line_px,
                )
            })
            .flatten();
        if self.last_proposed_viewport != desired {
            self.last_proposed_viewport = desired;
            let placement = self.placement.clone();
            let owner = self.owner.clone();
            // Child renders may be triggered by a main entity notification.
            // Publish changed geometry outside render and avoid repaint loops.
            cx.defer(move |cx| {
                let _ = owner.update(cx, |view, cx| {
                    view.observe_detached_viewport(&placement, desired, cx)
                });
            });
        }
        let anchor = terminal_ime_anchor_with_cell_metrics(
            cursor,
            f32::from(viewport.width),
            (f32::from(viewport.height) - 40.0).max(0.0),
            cell_width,
            line_px,
        )
        .unwrap_or((12.0, 12.0));
        let input = self.input.clone();
        let status = if let Some(feedback) = self.feedback.as_ref() {
            tr(locale, feedback)
        } else if connected {
            tr(locale, viewport_status.unwrap_or("Detached Terminal"))
        } else if original_exists {
            tr(locale, "Waiting for original Host terminal stream")
        } else {
            tr(locale, "Original Terminal is no longer available")
        };
        div()
            .size_full()
            .key_context("AleraGpuiDetachedTerminal")
            .flex()
            .flex_col()
            .bg(rgb(theme.background))
            .text_color(rgb(theme.foreground))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .px_3()
                    .h(px(38.0))
                    .flex_shrink_0()
                    .bg(rgb(TOOLBAR))
                    .child(div().flex_1().min_w_0().truncate().text_sm().child(title))
                    .child(div().text_xs().text_color(rgb(MUTED)).child(status))
                    .child(
                        native_components::action_button(
                            "detached-copy-screen",
                            tr(locale, "Copy terminal screen"),
                            false,
                            false,
                        )
                        .on_click(cx.listener(|view, _, _, cx| view.copy_screen(cx))),
                    )
                    .child(
                        native_components::action_button(
                            "dock-terminal-window",
                            tr(locale, "Move to Main Window"),
                            true,
                            false,
                        )
                        .on_click(cx.listener(|view, _, window, cx| {
                            if view.can_return(cx) {
                                Workbench::dock_detached_window(
                                    &view.owner,
                                    view.placement.ticket,
                                    cx,
                                );
                                window.remove_window();
                            }
                        })),
                    ),
            )
            .child(
                div()
                    .id("detached-terminal-viewport")
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .min_w_0()
                    .overflow_x_scroll()
                    .overflow_y_scroll()
                    .px_3()
                    .py_3()
                    .key_context("AleraGpuiTerminalRaw")
                    .track_focus(&self.focus)
                    .font_family(font_family)
                    .text_size(px(font_size))
                    .whitespace_nowrap()
                    .on_mouse_down(
                        gpui::MouseButton::Left,
                        cx.listener(|view, _, window, cx| {
                            window.focus(&view.input.read(cx).focus_handle(cx), cx)
                        }),
                    )
                    .on_mouse_up(
                        gpui::MouseButton::Left,
                        cx.listener(|view, _, window, cx| {
                            window.focus(&view.input.read(cx).focus_handle(cx), cx)
                        }),
                    )
                    .on_key_down(cx.listener(|view, event: &gpui::KeyDownEvent, window, cx| {
                        if view.send_key(event, window, cx) {
                            cx.stop_propagation();
                        }
                    }))
                    .child(
                        div()
                            .absolute()
                            .left(px(anchor.0))
                            .top(px(anchor.1))
                            .w(px(1.0))
                            .h(px(1.0))
                            .child(input),
                    )
                    .children(rows.into_iter().enumerate().map(|(index, row)| {
                        div()
                            .id(("detached-terminal-row", index))
                            .whitespace_nowrap()
                            .flex_shrink_0()
                            .h(px(line_px))
                            .line_height(px(line_px))
                            .child(gpui::StyledText::new(row.text).with_highlights(
                                row.spans.into_iter().map(|span| {
                                    let style = span.style;
                                    (
                                        span.range,
                                        gpui::HighlightStyle {
                                            color: Some(rgb(style.fg).into()),
                                            background_color: Some(rgb(style.bg).into()),
                                            font_weight: style
                                                .bold
                                                .then_some(gpui::FontWeight::BOLD),
                                            font_style: style
                                                .italic
                                                .then_some(gpui::FontStyle::Italic),
                                            underline: style.underline.then_some(
                                                gpui::UnderlineStyle {
                                                    thickness: px(1.0),
                                                    color: Some(rgb(style.fg).into()),
                                                    wavy: false,
                                                },
                                            ),
                                            ..Default::default()
                                        },
                                    )
                                }),
                            ))
                    })),
            )
    }
}
