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
    cursor_blink: native_terminal_grid_ui::CursorBlinkClock,
    word_selection: Option<TerminalLineSelection>,
    links: native_terminal_links_ui::TerminalLinkPointer,
    pointer_capture: Option<TerminalPointerCapture>,
    drag_edge_clock: native_terminal_grid_ui::DragEdgeScrollClock,
    key_release_gate: TerminalKeyReleaseGate,
    focus_epoch: Option<u64>,
    last_proposed_viewport: std::rc::Rc<std::cell::Cell<Option<(u16, u16)>>>,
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

    pub(super) fn detached_viewport_resize_deadline(&self, now: Instant) -> Option<Instant> {
        self.detached_host_window
            .as_ref()
            .and_then(|entry| {
                entry
                    .viewport
                    .next_wake_deadline(now, Duration::from_millis(150))
            })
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
            self.model.set_error_status(tr(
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
                        view.model.set_info_status(tr(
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
                                .set_info_status(tr(locale, "Terminal moved to a new window"));
                        } else {
                            cx.defer(move |cx| {
                                let _ = child.update(cx, |_, window, _| window.remove_window());
                            });
                        }
                    }
                    Err(_) => {
                        view.restore_detached_host_tab(ticket, cx);
                        view.model.set_error_status(tr(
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
        self.model.set_info_status(tr(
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
                self.terminal_resize_signal.raise();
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
        self.terminal_resize_signal.raise();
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
        if self.terminal_is_mobile_driven(target) {
            return false;
        }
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
            self.terminal_poll_cadence.record_input(Instant::now());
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
            // Terminal output only redraws the Workbench.
            let redraw = parent.read(cx).terminal_redraw.clone();
            cx.observe(&redraw, |_, _, cx| cx.notify()).detach();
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
        let input_focus=input.read(cx).focus_handle(cx);
        cx.on_focus_in(&input_focus,window,|view,window,cx|{if window.is_window_active(){view.focus_changed(true,cx);}}).detach();
        cx.on_blur(&input_focus,window,|view,_,cx|view.focus_changed(false,cx)).detach();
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
            cursor_blink: Default::default(),
            word_selection: None,
            links: Default::default(),
            pointer_capture: None,
            drag_edge_clock: Default::default(),
            key_release_gate: Default::default(),
            focus_epoch: None,
            last_proposed_viewport: Default::default(),
        }
    }

    fn send(&mut self, text: &str, cx: &mut Context<Self>) -> bool {
        // The banner already says why; do not add a connection warning.
        if self.owner.upgrade().is_some_and(|owner| {
            owner.read(cx).terminal_is_mobile_driven(&self.placement.target)
        }) {
            return false;
        }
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

    /// The terminal of this window, wherever the owner keeps it now.
    fn screen_in<'a>(&self,view:&'a Workbench)->Option<&'a alera_gpui_desktop::vt_screen::VtScreen>{
        if view.detached_host_window.as_ref()?.placement!=self.placement{return None;}
        Some(&view.terminals.tabs.get(view.detached_index()?)?.screen)
    }

    fn hover_link(&mut self,sample:&TerminalPointerSample,cx:&mut Context<Self>){
        let changed=self.owner.upgrade().is_some_and(|owner|{
            let view=owner.read(cx);
            match self.screen_in(view){
                Some(screen)=>self.links.move_to(screen,sample.row,sample.column),
                None=>self.links.leave(),
            }
        });
        if changed{cx.notify();}
    }

    fn select_all(&mut self,cx:&mut Context<Self>)->bool{
        let selection=self.owner.upgrade().and_then(|owner|{
            let view=owner.read(cx);
            let screen=self.screen_in(view)?;
            let index=view.detached_index()?;
            TerminalLineSelection::select_all(view.terminals.context_target_at(index)?, screen)
        });
        if selection.is_none(){return false;}
        self.word_selection=selection;
        cx.notify();
        true
    }

    fn pointer_down(&mut self,sample:TerminalPointerSample,clicks:usize,modifiers:gpui::Modifiers,cx:&mut Context<Self>){
        self.pointer_press(sample,clicks,modifiers,TerminalPointerButton::Left,cx);
    }

    fn pointer_press(&mut self,sample:TerminalPointerSample,clicks:usize,modifiers:gpui::Modifiers,button:TerminalPointerButton,cx:&mut Context<Self>)->bool{
        if let Some(selection)=self.word_selection.as_mut(){selection.clear_drag_edge();}
        let Some(owner)=self.owner.upgrade()else{return false;};
        let view=owner.read(cx);
        if button==TerminalPointerButton::Left{
            if let Some(screen)=self.screen_in(view){
                if self.links.press(screen,&sample,modifiers){return true;}
            }
        }
        if view.detached_host_window.as_ref().is_none_or(|entry|entry.placement!=self.placement){return false;}
        let Some(index)=view.detached_index()else{return false;};
        let is_live=view.detached_live_index(&self.placement)==Some(index);
        let Some(tab)=view.terminals.tabs.get(index)else{return false;};
        if self.pointer_capture.as_ref().is_some_and(|c|!c.matches_screen(&self.placement.target,&tab.screen)){self.pointer_capture=None;}
        if self.pointer_capture.is_some(){return true;}
        let route=if is_live{
            terminal_pointer_route(&tab.screen,sample,TerminalPointerAction::ButtonPress(button),modifiers.shift,modifiers.control,modifiers.alt,true)
        }else{
            TerminalPointerRoute::Local
        };
        match route{
            TerminalPointerRoute::Local if button==TerminalPointerButton::Left=>{
                if clicks==2{self.select_word(usize::from(sample.row),sample.column,cx);}
                else if clicks>=3{
                    self.word_selection=TerminalLineSelection::begin_line(self.placement.target.clone(), &tab.screen,usize::from(sample.row));
                    cx.notify();
                }
                else{
                    self.word_selection=TerminalLineSelection::begin_pointer(self.placement.target.clone(), &tab.screen,usize::from(sample.row),sample.column,modifiers.alt);
                    cx.notify();
                }
                true
            }
            TerminalPointerRoute::Local=>false,
            TerminalPointerRoute::Report(payload)=>{
                self.word_selection=None;
                if let Some(epoch)=tab.screen.ghostty_input_epoch(){
                    if self.send(&payload,cx){
                        self.pointer_capture=Some(TerminalPointerCapture{target:self.placement.target.clone(),epoch,sample,button,control:modifiers.control,alt:modifiers.alt});
                    }
                }
                true
            }
            TerminalPointerRoute::Consumed|TerminalPointerRoute::Unsupported=>{
                self.word_selection=None;
                if matches!(route,TerminalPointerRoute::Unsupported){self.feedback=Some("Terminal mouse protocol cannot be sent through UTF-8 input".into());}
                cx.notify();true
            }
        }
    }

    fn pointer_move(&mut self,sample:TerminalPointerSample,button:Option<TerminalPointerButton>,modifiers:gpui::Modifiers,cx:&mut Context<Self>){
        if let Some(selection)=self.word_selection.as_mut(){selection.clear_drag_edge();}
        let Some(owner)=self.owner.upgrade()else{return;};
        let view=owner.read(cx);
        if view.detached_host_window.as_ref().is_none_or(|entry|entry.placement!=self.placement){return;}
        let Some(index)=view.detached_index()else{return;};
        let is_live=view.detached_live_index(&self.placement)==Some(index);
        let Some(tab)=view.terminals.tabs.get(index)else{return;};
        if let Some(capture)=self.pointer_capture.as_mut(){
            if !is_live||!capture.matches_screen(&self.placement.target,&tab.screen)||button!=Some(capture.button){return;}
            capture.sample=sample;
            if let TerminalPointerRoute::Report(payload)=terminal_pointer_route(&tab.screen,sample,TerminalPointerAction::ButtonMotion(capture.button),false,capture.control,capture.alt,true){self.send(&payload,cx);}
        }else if button==Some(TerminalPointerButton::Left){
            if let Some(selection)=self.word_selection.as_mut(){
                let changed=selection.extend_pointer(&self.placement.target, &tab.screen,usize::from(sample.row),sample.column);
                if selection.update_drag_edge(&self.placement.target, &tab.screen,sample){
                    self.drag_edge_clock.arm(cx,|view|&mut view.drag_edge_clock,Self::tick_drag_edge);
                }
                if changed{cx.notify();}
            }
        }else if is_live&&button.is_none()&&!self.word_selection.as_ref().is_some_and(|s|s.is_dragging()){
            if let TerminalPointerRoute::Report(payload)=terminal_pointer_route(&tab.screen,sample,TerminalPointerAction::Motion,modifiers.shift,modifiers.control,modifiers.alt,false){self.send(&payload,cx);}
        }
    }

    fn tick_drag_edge(&mut self,cx:&mut Context<Self>)->bool{
        if self.pointer_capture.is_some(){return false;}
        let placement=self.placement.clone();
        let Some(selection)=self.word_selection.as_mut()else{return false;};
        let result=self.owner.update(cx,|view,cx|{
            let Some(index)=view.detached_live_index(&placement)else{return false;};
            let Some(tab)=view.terminals.tabs.get_mut(index)else{return false;};
            let changed=selection.tick_drag_edge(&placement.target, &mut tab.screen);
            if changed{cx.notify();}
            changed
        }).unwrap_or(false);
        if result{cx.notify();}
        result
    }

    fn pointer_wheel(&mut self,sample:TerminalPointerSample,lines:i32,modifiers:gpui::Modifiers,cx:&mut Context<Self>)->bool{
        if lines==0{return false;}
        let route=self.owner.upgrade().and_then(|owner|{
            let view=owner.read(cx);
            let index=view.detached_live_index(&self.placement)?;
            let action=if lines>0{TerminalPointerAction::WheelUp}else{TerminalPointerAction::WheelDown};
            Some(terminal_pointer_route(&view.terminals.tabs.get(index)?.screen,sample,action,modifiers.shift,modifiers.control,modifiers.alt,self.pointer_capture.is_some()))
        });
        match route {
            Some(TerminalPointerRoute::Report(payload))=>{
                let repeat=self.owner.upgrade().and_then(|owner|owner.read(cx).settings_extra_values
                    .get("terminal.tuiScrollSensitivity").and_then(serde_json::Value::as_u64)).unwrap_or(1).clamp(1,10);
                self.send(&payload.repeat(repeat as usize),cx);true
            }
            Some(TerminalPointerRoute::Consumed|TerminalPointerRoute::Unsupported)=>true,
            Some(TerminalPointerRoute::Local) if self.pointer_capture.is_none()=>{
                let placement=self.placement.clone();
                let selection=&mut self.word_selection;
                let result=self.owner.update(cx,|view,cx|{
                    let index=view.detached_live_index(&placement)?;
                    let tab=view.terminals.tabs.get_mut(index)?;
                    if tab.screen.alternate_screen(){return None;}
                    let changed=tab.screen.scroll_history_lines(lines);
                    if changed {
                        if let Some(selection)=selection.as_mut(){
                            selection.extend_pointer(&placement.target,&tab.screen,usize::from(sample.row),sample.column);
                        }
                        cx.notify();
                    }
                    Some(changed)
                }).ok().flatten();
                if result==Some(true){cx.notify();}
                result.is_some()
            }
            _=>false,
        }
    }

    fn pointer_up(&mut self,sample:Option<TerminalPointerSample>,cx:&mut Context<Self>){
        self.pointer_release(sample,TerminalPointerButton::Left,cx);
    }

    fn pointer_release(&mut self,sample:Option<TerminalPointerSample>,button:TerminalPointerButton,cx:&mut Context<Self>)->bool{
        if button==TerminalPointerButton::Left{
            let released=self.owner.upgrade().and_then(|owner|{
                let view=owner.read(cx);
                let screen=self.screen_in(view);
                self.links.release(screen,sample.as_ref())
            });
            if let Some(uri)=released{
                if let Some(uri)=uri{cx.open_url(&uri);}
                return true;
            }
        }
        if self.pointer_capture.as_ref().is_some_and(|c|c.button==button){
            let capture=self.pointer_capture.take().unwrap();
            let route=self.owner.upgrade().and_then(|owner|{
                let view=owner.read(cx);
                let index=view.detached_live_index(&self.placement)?;
                let screen=&view.terminals.tabs.get(index)?.screen;
                if !capture.matches_screen(&self.placement.target,screen){return None;}
                Some(terminal_pointer_route(screen,sample.unwrap_or(capture.sample),TerminalPointerAction::ButtonRelease(button),false,capture.control,capture.alt,false))
            });
            if let Some(TerminalPointerRoute::Report(payload))=route{self.send(&payload,cx);}
            return true;
        }
        if button!=TerminalPointerButton::Left{return false;}
        if let Some(sample)=sample{self.pointer_move(sample,Some(button),gpui::Modifiers::default(),cx);}
        self.finish_word_selection(cx);
        true
    }

    fn select_word(&mut self,row:usize,column:u16,cx:&mut Context<Self>){
        self.word_selection=self.owner.upgrade().and_then(|owner|{
            let view=owner.read(cx);
            if view.detached_host_window.as_ref()?.placement!=self.placement{return None;}
            let index=view.detached_index()?;
            let tab=view.terminals.tabs.get(index)?;
            let target=view.terminals.context_target_at(index)?;
            let separators=view.settings_extra_values.get("terminal.wordSeparators").and_then(serde_json::Value::as_str);
            TerminalLineSelection::begin_word(target, &tab.screen,row,column,separators)
        });
        cx.notify();
    }
    fn finish_word_selection(&mut self,cx:&mut Context<Self>){
        let mut completed = false;
        let mut clear_plain_click = false;
        if let Some(selection) = self.word_selection.as_mut() {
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
            self.word_selection = None;
            cx.notify();
            return;
        }
        let copy=completed&&self.owner.upgrade().is_some_and(|owner|{
            owner.read(cx).settings_extra_values.get("terminal.clipboardOnSelect").and_then(serde_json::Value::as_bool)==Some(true)
        });
        if copy{self.copy_selection_only(cx);}
        if completed{cx.notify();}
    }

    fn has_copyable_selection(&self, cx: &App) -> bool {
        self.owner.upgrade().is_some_and(|owner| {
            let view = owner.read(cx);
            if view.detached_host_window.as_ref().is_none_or(|e| e.placement != self.placement) {
                return false;
            }
            let Some(index) = view.detached_index() else { return false; };
            let Some(tab) = view.terminals.tabs.get(index) else { return false; };
            let Some(target) = view.terminals.context_target_at(index) else { return false; };
            self.word_selection
                .as_ref()
                .and_then(|selection| selection.copyable_text(&target, &tab.screen))
                .is_some()
        })
    }

    fn copy_selection_only(&mut self, cx: &mut Context<Self>) -> bool {
        let text = self.owner.upgrade().and_then(|owner| {
            let view = owner.read(cx);
            if view.detached_host_window.as_ref()?.placement != self.placement { return None; }
            let index = view.detached_index()?;
            let tab = view.terminals.tabs.get(index)?;
            let target = view.terminals.context_target_at(index)?;
            self.word_selection
                .as_ref()?
                .copyable_text(&target, &tab.screen)
        });
        if let Some(text) = text.filter(|text| !text.is_empty()) {
            cx.write_to_clipboard(gpui::ClipboardItem::new_string(text));
            return true;
        }
        false
    }

    fn copy_screen(&mut self, cx: &mut Context<Self>) {
        let text = self.owner.upgrade().and_then(|owner| {
            let view = owner.read(cx);
            let index = view.detached_index()?;
            let tab = view.terminals.tabs.get(index)?;
            if view.detached_host_window.as_ref()?.placement!=self.placement{return None;}
            if let Some(selection)=self.word_selection.as_ref(){
                if let Some(target)=view.terminals.context_target_at(index){
                    if let Some(selected) = selection.copyable_text(&target, &tab.screen) {
                        return Some(selected);
                    }
                }
            }
            Some(tab.screen.contents())
        });
        if let Some(text) = text.filter(|text| !text.is_empty()) {
            cx.write_to_clipboard(gpui::ClipboardItem::new_string(text));
        }
    }

    fn paste_clipboard(&mut self, cx: &mut Context<Self>) {
        let Some(item) = cx.read_from_clipboard() else { return };
        if let Some(text) = item.text().filter(|text| !text.is_empty()) {
            self.paste_text(&text, cx);
            return;
        }
        let mut image = None;
        for entry in item.into_entries() {
            match entry {
                gpui::ClipboardEntry::ExternalPaths(paths) => {
                    self.paste_paths(paths.paths(), cx);
                    return;
                }
                gpui::ClipboardEntry::Image(found) => image = Some(found),
                _ => {}
            }
        }
        let Some(image) = image else { return };
        cx.spawn(async move |view, cx| {
            let saved = cx.background_spawn(async move {
                pasted_picture::save_clipboard_image(&image)
            }).await;
            let _ = view.update(cx, |view, cx| match saved {
                Ok(path) => view.paste_paths(&[path], cx),
                Err(_) => {
                    view.feedback = Some("Could not paste clipboard image.".into());
                    cx.notify();
                }
            });
        }).detach();
    }

    fn paste_paths(&mut self, paths: &[PathBuf], cx: &mut Context<Self>) {
        let Some(owner) = self.owner.upgrade() else { return };
        let text = native_project_sidebar_ui::terminal_paths_text(paths, owner.read(cx).model.root());
        self.paste_text(&text, cx);
    }

    fn paste_text(&mut self, text: &str, cx: &mut Context<Self>) {
        if !text.is_empty() {
            let bracketed = self.owner.upgrade().and_then(|owner| {
                let view = owner.read(cx);
                let index = view.detached_live_index(&self.placement)?;
                Some(view.terminals.tabs[index].screen.bracketed_paste())
            });
            let payload = bracketed.and_then(|bracketed| {
                alera_gpui_desktop::terminal::terminal_paste_payload(text, bracketed)
            });
            for part in payload.iter().flat_map(|payload| alera_gpui_desktop::terminal::split_terminal_paste(payload)) {
                if !self.send(part, cx) {
                    break;
                }
            }
        }
    }

    fn focus_changed(&mut self,focused:bool,cx:&mut Context<Self>){
        self.key_release_gate.clear();
        if !focused{if let Some(selection)=self.word_selection.as_mut(){selection.finish();}}
        if !focused {if let Some(button)=self.pointer_capture.as_ref().map(|c|c.button){self.pointer_release(None,button,cx);}}
        let old=self.focus_epoch.take();
        let current=self.owner.upgrade().and_then(|owner|{
            let view=owner.read(cx);let index=view.detached_live_index(&self.placement)?;
            let screen=&view.terminals.tabs.get(index)?.screen;
            let epoch=screen.ghostty_input_epoch()?;
            if !focused&&old!=Some(epoch){return None;}
            Some((epoch,terminal_focus_payload(screen,focused)?))
        });
        if let Some((epoch,payload))=current{
            if focused&&old==Some(epoch){self.focus_epoch=old;return;}
            if self.send(&payload,cx)&&focused{self.focus_epoch=Some(epoch);}
        }
    }

    fn send_key_release(&mut self,event:&gpui::KeyUpEvent,window:&Window,cx:&mut Context<Self>)->bool{
        if !window.is_window_active()||!self.input.read(cx).focus_handle(cx).is_focused(window)||self.input.read(cx).composing(){
            self.key_release_gate.clear();return false;
        }
        let Some(owner)=self.owner.upgrade() else{return false;};
        let view=owner.read(cx);
        let Some(index)=view.detached_live_index(&self.placement)else{return false;};
        let screen=&view.terminals.tabs[index].screen;
        let Some(epoch)=screen.ghostty_input_epoch()else{self.key_release_gate.clear();return false;};
        if !self.key_release_gate.take(&self.placement.target,epoch,&event.keystroke.key){return false;}
        let mods=event.keystroke.modifiers;
        if let Some(payload)=encode_terminal_key_release_on_screen(screen,&event.keystroke.key,mods.control,mods.shift,mods.alt,mods.platform,epoch){self.send(&payload,cx);}
        true
    }

    fn send_key(
        &mut self,
        event: &gpui::KeyDownEvent,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let input_focused = self.input.read(cx).focus_handle(cx).is_focused(window);
        let container_focused = self.focus.is_focused(window);
        if !window.is_window_active() || (!input_focused && !container_focused) {
            return false;
        }
        let composing = self.input.read(cx).composing();
        let key = &event.keystroke;
        if !composing
            && is_terminal_selection_copy_shortcut(
                &key.key,
                key.modifiers.control,
                key.modifiers.shift,
                key.modifiers.alt,
                key.modifiers.platform,
            )
            && self.copy_selection_only(cx)
        {
            self.word_selection = None;
            cx.notify();
            return true;
        }
        if !composing
            && is_terminal_select_all_shortcut(
                &key.key,
                key.modifiers.control,
                key.modifiers.shift,
                key.modifiers.alt,
                key.modifiers.platform,
            )
            && self.select_all(cx)
        {
            return true;
        }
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
                cx.notify();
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
                if !input_focused {
                    return false;
                }
                self.paste_clipboard(cx);
                return true;
            }
            TerminalKeyDispatch::Pty => {}
        }
        if !input_focused {
            return false;
        }
        if self.word_selection.take().is_some() {
            cx.notify();
        }
        let Some(encoded) = self.owner.upgrade().and_then(|owner| {
            let view = owner.read(cx);
            let index = view.detached_live_index(&self.placement)?;
            encode_terminal_key_event_on_screen(
                &view.terminals.tabs[index].screen, &key.key, key.key_char.as_deref(),
                key.modifiers.control, key.modifiers.shift, key.modifiers.alt, key.modifiers.platform,event.is_held,
            )
        }) else {
            return false;
        };
        let sent=self.send(&encoded.payload,cx);
        if sent {
            if let Some(epoch)=encoded.release_epoch{
                self.key_release_gate.record(&self.placement.target,epoch,&key.key);
            }
        }
        if let Some(ascii)=encoded.ascii_commit {
            self.input.update(cx,|input,_|input.note_terminal_ascii_key(&ascii));
        }
        true
    }
}

impl Render for DetachedTerminalView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let mut locale = UiLocale::default();
        let mut title = "Alera Terminal".to_owned();
        let mut theme = *alera_gpui_desktop::terminal_theme::theme_for_name("Alera Dark");
        let mut font_family = "JetBrains Mono".to_owned();
        let mut font_size = 13.0_f32;
        let mut line_height = 1.3_f32;
        let appearance = self.owner.upgrade().map(|owner|
            alera_gpui_desktop::terminal::TerminalGridAppearance::from_shared(&owner.read(cx).settings_extra_values)
        ).unwrap_or_default();
        let blink = appearance.cursor_blink && appearance.cursor_opacity > 0.0 && window.is_window_active()
            && (self.input.read(cx).focus_handle(cx).is_focused(window) || self.focus.is_focused(window));
        let phase = self.cursor_blink.phase(blink, cx, |view| &mut view.cursor_blink);
        let mut rows: Vec<StyledRow> = Vec::new();
        let mut word_columns: Vec<(bool, Option<std::ops::Range<u16>>)> = Vec::new();
        let mut cursor = (0, 0);
        let mut connected = false;
        let mut original_exists = false;
        let mut link_hovered = false;
        let mut viewport_status = None;
        let mut driver_overlay = None;
        if let Some(owner) = self.owner.upgrade() {
            let view = owner.read(cx);
            locale = view.settings_menu_locale;
            theme = alera_gpui_desktop::terminal::terminal_theme_from_shared(&view.settings_extra_values);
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
                    let weak = cx.entity().downgrade();
                    let session_id = self.placement.target.handle.clone();
                    // Below this window's own 38px toolbar.
                    driver_overlay = view.mobile_driver_overlay(&self.placement.target.handle, "detached", 50.0,
                        std::rc::Rc::new(move |action, window, cx| {
                            let _ = weak.update(cx, |child, cx| {
                                let _ = child.owner.update(cx, |view, cx| {
                                    view.handle_mobile_driver_action(&session_id, action, cx);
                                });
                                window.focus(&child.input.read(cx).focus_handle(cx), cx);
                            });
                        }));
                    viewport_status = view
                        .detached_host_window
                        .as_ref()
                        .and_then(|entry| entry.viewport_status);
                    title = view
                        .host_title_snapshot(&self.placement.target)
                        .and_then(|snapshot| snapshot.title.clone())
                        .unwrap_or_else(|| tab.title.clone());
                    rows = tab.screen.styled_rows_with_cursor(&theme, appearance.cursor(phase), view.native_settings.terminal_show_code_block_copy_button);
                    self.links.underline(&tab.screen, &mut rows);
                    link_hovered = self.links.is_over_link(&tab.screen);
                    if let Some(selection)=self.word_selection.as_ref().filter(|selection|
                        selection.is_current_on_screen(&self.placement.target, &tab.screen)){
                        word_columns=(0..rows.len()).map(|index|(selection.includes_row(index),selection.word_columns(index))).collect::<Vec<_>>();
                    }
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
        let cell_width = native_terminal_grid_ui::cell_width(window, &font_family, font_size, appearance);
        let viewport = window.viewport_size();
        let last_proposed_viewport = self.last_proposed_viewport.clone();
        let placement = self.placement.clone();
        let owner = self.owner.clone();
        let probe = native_terminal_grid_ui::viewport_probe(cell_width, line_px, appearance, move |size, cx| {
            let desired = if original_exists { size } else { None };
            if last_proposed_viewport.replace(desired) != desired {
                cx.defer(move |cx| {
                    let _ = owner.update(cx, |view, cx| {
                        view.observe_detached_viewport(&placement, desired, cx)
                    });
                });
            }
        });
        let anchor = alera_gpui_desktop::terminal::terminal_ime_anchor_with_appearance(
            cursor,
            f32::from(viewport.width),
            (f32::from(viewport.height) - 40.0).max(0.0),
            cell_width,
            line_px,
            appearance,
        )
        .unwrap_or((appearance.padding_x, appearance.padding_y));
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
            .relative()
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
                    .child(div().text_xs().text_color(rgb(MUTED)).child(tr_message(locale, &status)))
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
                    .on_hover(cx.listener(|view, hovered: &bool, _, cx| {
                        if !*hovered && view.links.leave() { cx.notify(); }
                    }))
                    .relative()
                    .child(probe)
                    .flex_1()
                    .min_h_0()
                    .min_w_0()
                    .overflow_x_scroll()
                    .overflow_y_scroll()
                    .px(px(appearance.padding_x))
                    .py(px(appearance.padding_y))
                    .key_context("AleraGpuiTerminalRaw")
                    .track_focus(&self.focus)
                    .font_family(font_family)
                    .font_weight(gpui::FontWeight(appearance.font_weight as f32))
                    .text_size(px(font_size))
                    .whitespace_nowrap()
                    .on_mouse_down(
                        gpui::MouseButton::Left,
                        cx.listener(|view, event:&gpui::MouseDownEvent, window, cx| {
                            if event.click_count!=2 && !view.word_selection.as_ref().is_some_and(|s|s.is_dragging()){view.word_selection=None;cx.notify();}
                            window.prevent_default();
                            window.focus(&view.input.read(cx).focus_handle(cx), cx)
                        }),
                    )
                    .on_mouse_up(
                        gpui::MouseButton::Left,
                        cx.listener(|view, _, window, cx| {
                            view.pointer_up(None,cx);
                            window.focus(&view.input.read(cx).focus_handle(cx), cx)
                        }),
                    )
                    .on_mouse_up_out(gpui::MouseButton::Left,cx.listener(|view,_,_,cx|view.pointer_up(None,cx)))
                    .on_mouse_up_out(gpui::MouseButton::Right,cx.listener(|view,_,_,cx|{view.pointer_release(None,TerminalPointerButton::Right,cx);}))
                    .on_mouse_up_out(gpui::MouseButton::Middle,cx.listener(|view,_,_,cx|{view.pointer_release(None,TerminalPointerButton::Middle,cx);}))
                    .on_key_down(cx.listener(|view, event: &gpui::KeyDownEvent, window, cx| {
                        if view.send_key(event, window, cx) {
                            cx.stop_propagation();
                        }
                    }))
                    .on_key_up(cx.listener(|view,event:&gpui::KeyUpEvent,window,cx|{
                        if view.send_key_release(event,window,cx){cx.stop_propagation();}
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
                        let (line_selected,word)=word_columns.get(index).cloned().unwrap_or_default();
                        let hit=native_terminal_grid_ui::RowHit::localized(locale);
                        let mouse_hit=hit.clone();
                        let move_hit=hit.clone();
                        let up_hit=hit.clone();
                        let wheel_hit=hit.clone();
                        let right_hit=hit.clone();let middle_hit=hit.clone();
                        let right_up=hit.clone();let middle_up=hit.clone();
                        let columns=row.columns;
                        div()
                            .id(("detached-terminal-row", index))
                            .when(link_hovered, |row| row.cursor_pointer())
                            .whitespace_nowrap()
                            .flex_shrink_0()
                            .h(px(line_px))
                            .line_height(px(line_px))
                            .bg(rgb(if line_selected { theme.selection } else { theme.background }))
                            .on_mouse_down(gpui::MouseButton::Left,cx.listener(move|view,event:&gpui::MouseDownEvent,window,cx|{
                                window.prevent_default();
                                window.focus(&view.input.read(cx).focus_handle(cx),cx);
                                if let Some(sample)=mouse_hit.pointer_sample(event.position,index,cell_width,line_px,columns,window.scale_factor()){
                                    view.pointer_down(sample,event.click_count,event.modifiers,cx);
                                    cx.stop_propagation();
                                }
                            }))
                            .on_mouse_down(gpui::MouseButton::Right,cx.listener(move|view,event:&gpui::MouseDownEvent,window,cx|{
                                if window.is_window_active(){if let Some(sample)=right_hit.pointer_sample(event.position,index,cell_width,line_px,columns,window.scale_factor()){
                                    if view.pointer_press(sample,event.click_count,event.modifiers,TerminalPointerButton::Right,cx){cx.stop_propagation();}
                                }}
                            }))
                            .on_mouse_up(gpui::MouseButton::Right,cx.listener(move|view,event:&gpui::MouseUpEvent,window,cx|{
                                let sample=right_up.pointer_sample(event.position,index,cell_width,line_px,columns,window.scale_factor());
                                if view.pointer_release(sample,TerminalPointerButton::Right,cx){cx.stop_propagation();}
                            }))
                            .on_mouse_down(gpui::MouseButton::Middle,cx.listener(move|view,event:&gpui::MouseDownEvent,window,cx|{
                                if window.is_window_active(){if let Some(sample)=middle_hit.pointer_sample(event.position,index,cell_width,line_px,columns,window.scale_factor()){
                                    if view.pointer_press(sample,event.click_count,event.modifiers,TerminalPointerButton::Middle,cx){cx.stop_propagation();}
                                }}
                            }))
                            .on_mouse_up(gpui::MouseButton::Middle,cx.listener(move|view,event:&gpui::MouseUpEvent,window,cx|{
                                let sample=middle_up.pointer_sample(event.position,index,cell_width,line_px,columns,window.scale_factor());
                                if view.pointer_release(sample,TerminalPointerButton::Middle,cx){cx.stop_propagation();}
                            }))
                            .on_mouse_move(cx.listener(move|view,event:&gpui::MouseMoveEvent,window,cx|{
                                if window.is_window_active(){if let Some(sample)=move_hit.pointer_sample(event.position,index,cell_width,line_px,columns,window.scale_factor()){
                                    let button=match event.pressed_button{Some(gpui::MouseButton::Left)=>Some(TerminalPointerButton::Left),Some(gpui::MouseButton::Right)=>Some(TerminalPointerButton::Right),Some(gpui::MouseButton::Middle)=>Some(TerminalPointerButton::Middle),None=>None,_=>return};
                                    if button.is_none(){view.hover_link(&sample,cx);}
                                    view.pointer_move(sample,button,event.modifiers,cx);
                                }}
                            }))
                            .on_scroll_wheel(cx.listener(move|view,event:&gpui::ScrollWheelEvent,window,cx|{
                                if let Some(sample)=wheel_hit.pointer_sample(event.position,index,cell_width,line_px,columns,window.scale_factor()){
                                    let lines=native_terminal_grid_ui::wheel_lines(event,line_px);
                                    if view.pointer_wheel(sample,lines,event.modifiers,cx){cx.stop_propagation();}
                                }
                            }))
                            .on_mouse_up(gpui::MouseButton::Left,cx.listener(move|view,event:&gpui::MouseUpEvent,window,cx|{
                                let sample=up_hit.pointer_sample(event.position,index,cell_width,line_px,columns,window.scale_factor());
                                view.pointer_up(sample,cx);
                            }))
                            .child(native_terminal_grid_ui::row_with_hit(
                                row, cell_width, line_px, font_size, theme.background, line_selected, appearance,Some(hit),word.map(|range|(range,theme.selection)).into_iter().collect(),
                            ))
                    }))
                    .context_menu({
                        let weak = cx.entity().downgrade();
                        move |mut menu, _window, cx| {
                            let (has_selection, can_paste) = weak
                                .upgrade()
                                .map(|entity| {
                                    let view = entity.read(cx);
                                    let can_paste = view.owner.upgrade().is_some_and(|owner| {
                                        owner.read(cx).detached_live_index(&view.placement).is_some()
                                    });
                                    (view.has_copyable_selection(cx), can_paste)
                                })
                                .unwrap_or((false, false));
                            if has_selection {
                                let copy_weak = weak.clone();
                                menu = menu.item(
                                    gpui_kit::component::menu::PopupMenuItem::new(tr(locale, "Copy"))
                                        .on_click(move |_, _, cx| {
                                            let _ = copy_weak.update(cx, |view, cx| {
                                                if view.copy_selection_only(cx) {
                                                    view.word_selection = None;
                                                    cx.notify();
                                                }
                                            });
                                        }),
                                );
                            }
                            let screen_weak = weak.clone();
                            menu = menu.item(
                                gpui_kit::component::menu::PopupMenuItem::new(tr(
                                    locale,
                                    "Copy visible terminal",
                                ))
                                .on_click(move |_, _, cx| {
                                    let _ = screen_weak.update(cx, |view, cx| view.copy_screen(cx));
                                }),
                            );
                            if can_paste {
                                let paste_weak = weak.clone();
                                menu = menu.item(
                                    gpui_kit::component::menu::PopupMenuItem::new(tr(
                                        locale, "Paste",
                                    ))
                                    .on_click(move |_, _, cx| {
                                        let _ = paste_weak
                                            .update(cx, |view, cx| view.paste_clipboard(cx));
                                    }),
                                );
                            }
                            if has_selection {
                                let clear_weak = weak.clone();
                                menu = menu.separator().item(
                                    gpui_kit::component::menu::PopupMenuItem::new(tr(
                                        locale,
                                        "Clear selection",
                                    ))
                                    .on_click(move |_, _, cx| {
                                        let _ = clear_weak.update(cx, |view, cx| {
                                            view.word_selection = None;
                                            cx.notify();
                                        });
                                    }),
                                );
                            }
                            menu
                        }
                    }),
            )
            .children(driver_overlay)
    }
}
