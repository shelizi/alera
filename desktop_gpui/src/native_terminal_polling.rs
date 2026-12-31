use super::*;

impl Workbench {
    pub(super) fn refresh_terminal_output(&mut self, cx: &mut Context<Self>) {
        if self.terminal_read_loading.is_some() {
            return;
        }
        if let Some(tab) = self.terminals.active() {
            if tab.defer_stream_fallback()
                || self.terminal_stream.as_ref().is_some_and(|bridge| {
                    bridge.is_observing(&tab.handle, &tab.workspace_id, &tab.tab_id)
                })
            {
                return;
            }
        }
        let Some(bridge) = self.runtime_bridge.clone() else {
            self.terminals.status = "CLI unavailable".into();
            cx.notify();
            return;
        };
        let Some(ticket) = self.terminals.active_ticket() else {
            return;
        };
        let handle = ticket.handle.clone();
        let cursor = ticket.cursor;
        let max_bytes = ticket.max_bytes;
        let generation = self.workspace_generation;
        self.terminal_read_loading = Some(handle.clone());
        cx.spawn(async move |view, cx| {
            let result = cx
                .background_spawn(async move {
                    bridge.read_terminal_bounded(&handle, cursor, max_bytes)
                })
                .await;
            view.update(cx, |view, cx| {
                if view.terminals.workspace_generation() != generation {
                    return;
                }
                view.terminal_read_loading = None;
                let mut needs_repaint = false;
                match result {
                    Ok(chunk) => {
                        if view.terminals.active_ticket().as_ref() == Some(&ticket) {
                            // Successful reads with no new output still
                            // reset previous failure backoff.
                            view.terminal_poll.reset();
                        }
                        let had_output = !chunk.text.is_empty();
                        if view
                            .terminals
                            .apply_workspace_read(generation, &ticket, chunk)
                        {
                            if had_output {
                                view.terminal_poll_cadence.record_activity(Instant::now());
                            }
                            needs_repaint = true;
                        }
                    }
                    Err(error) => {
                        if view.terminals.active_ticket().as_ref() == Some(&ticket) {
                            view.terminal_poll.failed();
                            view.terminals.status = format!("Terminal read failed: {error}");
                            needs_repaint = true;
                        }
                    }
                }
                // Empty read responses are common; painting the entire
                // Workbench at each idle poll was needless UI thread work.
                if needs_repaint {
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    pub(super) fn toggle_terminal_split(&mut self, cx: &mut Context<Self>) {
        if self.mixed_panes.has_secondary() {
            self.terminals.status =
                "Close the Workbench split before opening a legacy Terminal preview".into();
            cx.notify();
            return;
        }
        if self.detached_host_window.is_some() {
            // The legacy Terminal-only split chooses arbitrary Dock entries.
            // Mixed Workbench splits already exclude detached identities.
            self.model.set_info_status(tr(
                self.settings_menu_locale,
                "Return the detached terminal before using the legacy Terminal split",
            ));
            cx.notify();
            return;
        }
        if self.terminal_panes.secondary.is_some() {
            if let Some(target) = self
                .terminal_panes
                .secondary_index(&self.terminals)
                .and_then(|i| self.terminals.context_target_at(i))
            {
                if self
                    .terminal_line_selection
                    .as_ref()
                    .is_some_and(|s| s.belongs_to_target(&target))
                {
                    self.terminal_line_selection = None;
                }
            }
            if self.terminal_drag_edge_pane == Some(PaneSlot::Secondary) {
                self.terminal_drag_edge_pane = None;
            }
            self.terminal_panes.close_secondary();
            self.terminals.status =
                "Second terminal preview pane closed; Host sessions remain alive".into();
        } else if self.terminal_panes.split(&self.terminals) {
            self.terminals.status =
                "Split Terminal opened with an existing attached session".into();
            self.refresh_terminal_split_output(cx);
        } else {
            self.terminals.status =
                "Attach a second running Host session before splitting Terminal".into();
        }
        cx.notify();
    }

    pub(super) fn switch_terminal_split_focus(&mut self, cx: &mut Context<Self>) -> bool {
        if self.detached_host_window.is_some() || self.mixed_panes.has_secondary() {
            return false;
        }
        // Preserve the existing focus-swap semantics. Never move a queued
        // key, an IME composition or an unreleased TUI button to another PTY.
        if !self.allow_terminal_handoff(cx) {
            return false;
        }
        let switched = self.terminal_panes.switch_focus(&mut self.terminals);
        if switched {
            self.terminal_drag_edge_pane = None;
            if let Some(selection) = self.terminal_line_selection.as_mut() {
                selection.finish();
            }
            self.terminal_key_release_gate.clear();
            self.terminal_focus_lease = None;
            self.clear_terminal_text_inputs(cx);
            self.terminal_key_queue_target = None;
            self.save_terminal_layout();
            self.refresh_terminal_output(cx);
            self.refresh_terminal_split_output(cx);
        }
        cx.notify();
        switched
    }

    pub(super) fn refresh_terminal_split_output(&mut self, cx: &mut Context<Self>) {
        if self.terminal_split_read_loading {
            return;
        }
        // The legacy Host-only split and the mixed Workbench split share the
        // same guarded read path. In a mixed split, poll whichever Host pane
        // is *not* focused; don't allow the global TerminalDock active tab to
        // cause one Host to be polled twice while the other stays frozen.
        let index = if self.mixed_panes.has_secondary() {
            self.mixed_panes
                .background_host_target()
                .and_then(|target| self.terminals.index_for_context(target))
        } else {
            self.terminal_panes.secondary_index(&self.terminals)
        };
        let Some(index) = index else {
            return;
        };
        let Some(ticket) = self.terminals.ticket_at(index) else {
            return;
        };
        if let Some(tab) = self.terminals.tabs.get(index) {
            if tab.defer_stream_fallback()
                || self.terminal_stream.as_ref().is_some_and(|bridge| {
                    bridge.is_observing(&tab.handle, &tab.workspace_id, &tab.tab_id)
                })
            {
                return;
            }
        }
        if self.terminals.active_ticket().as_ref() == Some(&ticket) {
            return;
        }
        let Some(bridge) = self.runtime_bridge.clone() else {
            return;
        };
        let generation = self.workspace_generation;
        self.terminal_split_read_loading = true;
        cx.spawn(async move |view, cx| {
            let handle = ticket.handle.clone();
            let cursor = ticket.cursor;
            let max_bytes = ticket.max_bytes;
            let result = cx
                .background_spawn(async move {
                    bridge.read_terminal_bounded(&handle, cursor, max_bytes)
                })
                .await;
            view.update(cx, |view, cx| {
                if view.workspace_generation != generation {
                    return;
                }
                view.terminal_split_read_loading = false;
                let still_visible = if view.mixed_panes.has_secondary() {
                    view.mixed_panes
                        .background_host_target()
                        .and_then(|target| view.terminals.index_for_context(target))
                        .and_then(|index| view.terminals.ticket_at(index))
                        .as_ref()
                        == Some(&ticket)
                } else {
                    view.terminal_panes
                        .secondary_index(&view.terminals)
                        .and_then(|index| view.terminals.ticket_at(index))
                        .as_ref()
                        == Some(&ticket)
                };
                if !still_visible {
                    return;
                }
                if let Ok(chunk) = result {
                    let had_output = !chunk.text.is_empty();
                    if view
                        .terminals
                        .apply_workspace_read(generation, &ticket, chunk)
                    {
                        if had_output {
                            view.terminal_poll_cadence.record_activity(Instant::now());
                        }
                        cx.notify();
                    }
                }
            })
            .ok();
        })
        .detach();
    }

    pub(super) fn start_terminal_polling(
        &mut self,
        terminal_window: gpui::AnyWindowHandle,
        cx: &mut Context<Self>,
    ) {
        // File watcher callbacks wake immediately; active semantic stamps
        // retain their atomic check cadence and external files keep a slow
        // fallback without waking the Git scan every 250ms.
        let git_wake = self.git_watch_signal.clone();
        cx.spawn(async move |view, cx| {
            let mut last_pump = None;
            let mut pump_requested = false;
            loop {
                if !pump_requested {
                    let delay = view
                        .update(cx, |view, _| {
                            workbench_idle_timers::git_watch_fallback_delay(
                                view.semantic_navigation.freshness.is_some(),
                            )
                        })
                        .unwrap_or(Duration::from_secs(2));
                    if git_wake
                        .raised_or(cx.background_executor().timer(delay))
                        .await
                    {
                        if view
                            .update(cx, |view, _| {
                                if let Some(watch) = view.git_watch_service.as_mut() {
                                    watch.observe_events(Instant::now());
                                }
                            })
                            .is_err()
                        {
                            break;
                        }
                    }
                    pump_requested = true;
                }
                let (now, debounce_delay) = match view.update(cx, |view, _| {
                    let now = Instant::now();
                    let debounce_delay = view
                        .git_watch_service
                        .as_ref()
                        .and_then(|watch| watch.next_wake_delay(now));
                    (now, debounce_delay)
                }) {
                    Ok(deadlines) => deadlines,
                    Err(_) => break,
                };
                if let Some(wait) = workbench_idle_timers::git_pump_wait(
                    now,
                    last_pump,
                    debounce_delay,
                )
                .filter(|wait| !wait.is_zero())
                {
                    if git_wake
                        .raised_or(cx.background_executor().timer(wait))
                        .await
                    {
                        if view
                            .update(cx, |view, _| {
                                if let Some(watch) = view.git_watch_service.as_mut() {
                                    watch.observe_events(Instant::now());
                                }
                            })
                            .is_err()
                        {
                            break;
                        }
                        continue;
                    }
                }
                if view.update(cx, |view, cx| view.pump_git_watch(cx)).is_err() {
                    break;
                }
                last_pump = Some(Instant::now());
                pump_requested = view
                    .update(cx, |view, _| {
                        view.git_watch_service
                            .as_ref()
                            .and_then(|watch| watch.next_wake_delay(Instant::now()))
                            .is_some()
                    })
                    .unwrap_or(false);
            }
        })
        .detach();
        // Native Host push uses the local Output Refresh FPS during activity.
        // Idle and hidden views back off; legacy reads keep their adaptive
        // 100/350/1500ms request gate.
        // One lifecycle-bound timer, never one timer per Terminal tab.
        let output = self.terminal_output_signal.clone();
        cx.spawn(async move |view, cx| {
            let mut wake = (TerminalPollCadence::WAKE_INTERVAL, true);
            let mut last_pump = Instant::now();
            loop {
                let timer = cx.background_executor().timer(wake.0);
                if wake.1 {
                    output.raised_or(timer).await
                } else {
                    timer.await
                }
                // Leave the UI thread time for input and drawing in a flood.
                let gap = TerminalPollCadence::BACKLOG_INTERVAL.saturating_sub(last_pump.elapsed());
                if !gap.is_zero() {
                    cx.background_executor().timer(gap).await;
                }
                let next = terminal_window.update(cx, |_, window, cx| {
                    view.update(cx, |view, cx| {
                        view.pump_native_terminal_stream(window, cx);
                        let foreground = view.terminal_view_in_front();
                        let fps = view.terminal_output_fps();
                        let now = Instant::now();
                        let mut next_wake = view.terminal_poll_cadence.workbench_wake_interval(
                            now,
                            view.terminal_stream.is_some(),
                            foreground,
                            !view.terminals.tabs.is_empty(),
                            fps,
                        );
                        let backlog = view
                            .terminal_stream
                            .as_ref()
                            .is_some_and(NativeTerminalStreamBridge::has_backlog);
                        if backlog {
                            next_wake = TerminalPollCadence::BACKLOG_INTERVAL;
                        } else if let Some(wait) =
                            view.terminal_poll_cadence.output_paint_wait(now, fps)
                        {
                            next_wake =
                                next_wake.min(wait.max(TerminalPollCadence::BACKLOG_INTERVAL));
                        }
                        let next_wake = (next_wake, foreground && !backlog);
                        if (view.terminals.active_ticket().is_none()
                            && view.mixed_panes.background_host_target().is_none())
                            || !view
                                .terminal_poll_cadence
                                .is_due(Instant::now(), foreground)
                            || !view.terminal_poll.tick()
                        {
                            return next_wake;
                        }
                        view.refresh_terminal_output(cx);
                        view.refresh_terminal_split_output(cx);
                        next_wake
                    })
                });
                last_pump = Instant::now();
                match next {
                    Ok(Ok(next)) => wake = next,
                    _ => break,
                }
            }
        })
        .detach();
        // Viewport probes wake this driver only for new geometry. One 300ms
        // quiet deadline preserves the resize debounce; detached requests
        // keep one bounded acknowledgement timeout while they are pending.
        let resize_wake = self.terminal_resize_signal.clone();
        cx.spawn(async move |view, cx| loop {
            let deadline = match view.update(cx, |view, _| {
                let now = Instant::now();
                let main_deadline = view
                    .terminal_auto_resize
                    .next_wake_deadline(&view.main_terminal_resize_inflight)
                    .map(|deadline| {
                        if view.runtime_bridge.is_some() || deadline > now {
                            deadline
                        } else {
                            now + Duration::from_secs(1)
                        }
                    });
                let detached_deadline = view.detached_viewport_resize_deadline(now);
                workbench_idle_timers::next_deadline_delay(
                    now,
                    [main_deadline, detached_deadline],
                )
            }) {
                Ok(deadline) => deadline,
                Err(_) => break,
            };
            let signaled = if let Some(wait) = deadline {
                resize_wake
                    .raised_or(cx.background_executor().timer(wait))
                    .await
            } else {
                resize_wake.raised().await;
                true
            };
            if signaled {
                if view
                    .update(cx, |view, _| view.observe_auto_terminal_viewports())
                    .is_err()
                {
                    break;
                }
                continue;
            }
            if view.update(cx, |view, cx| view.flush_auto_terminal_resizes(cx)).is_err() {
                break;
            }
        })
        .detach();
        // Keep this deadline owner at 1.5s: it drains the legacy MCP event
        // receiver, advances the terminal-create timeout, and checks shared
        // Host state whose owners expose no change signal. Each Host read or
        // redraw below is still guarded by its own due/active state.
        cx.spawn(async move |view, cx| loop {
            cx.background_executor().timer(Duration::from_millis(1500)).await;
            if view
                .update(cx, |view, cx| {
                    view.terminal_tick = view.terminal_tick.wrapping_add(1);
                    view.poll_native_mcp_commands(cx);
                    if view.scratch_tabs_last_refresh.elapsed() >= Duration::from_secs(5) {
                        view.scratch_tabs_last_refresh = Instant::now();
                        view.refresh_shared_scratch_tabs(terminal_window, cx);
                    }
                    // Classic and GPUI may remain open simultaneously.
                    // Poll a narrow six-field Host snapshot off the UI
                    // thread: fast while Settings is open, bounded otherwise.
                    let settings_refresh_secs =
                        alera_gpui_desktop::agent_quota::shared_quota_pin_poll_seconds(
                            view.settings_section.is_some(), view.status_bar.read(cx).quota_surface_visible(),
                        );
                    if view.settings_shared_last_refresh.elapsed()
                        >= Duration::from_secs(settings_refresh_secs)
                    {
                        view.refresh_shared_desktop_settings(cx);
                    }
                    let hook_refresh_secs =
                        if view.settings_section.is_some() { 3 } else { 15 };
                    if !view.agent_hook_switches_loading
                        && view.agent_hook_switches_last_refresh.elapsed()
                            >= Duration::from_secs(hook_refresh_secs)
                    {
                        view.refresh_agent_hook_switches(cx);
                    }
                    view.poll_status_bar(cx);
                    view.poll_shared_git_favorites_if_due(cx);
                    if view.native_settings.editor_autosave_enabled {
                        let debounce = view.settings_extra_values
                            .get("editor.autosaveDelaySeconds")
                            .and_then(serde_json::Value::as_u64)
                            .unwrap_or(1);
                        for editor in view.all_editor_owners() {
                            editor.update(cx, |editor, cx| editor.autosave_if_idle(debounce, cx));
                        }
                    }
                    if view.native_settings.auto_git_fetch_enabled
                        && view.last_auto_git_fetch.elapsed()
                            >= Duration::from_secs(view.native_settings.auto_git_fetch_interval_minutes * 60)
                        && !view.git_action_busy
                        && !view.mcp_workspace_create_busy
                        && !view.worktree_busy
                    {
                        view.last_auto_git_fetch = Instant::now();
                        view.run_git_action(GitUiAction::Fetch, cx);
                    }
                    if view.terminal_tick % 20 == 1 && view.mcp_ui_bridge.is_none() {
                        view.connect_mcp_ui_bridge(cx);
                    }
                    view.maybe_open_initial_workspace_terminal(cx);
                    match view.terminal_create_flow.tick() {
                        TerminalCreateTick::RefreshSessions => {
                            // Retry only authenticated Host session listing.
                            // Never call terminal.create again from a timer.
                            view.refresh_terminals(cx);
                        }
                        TerminalCreateTick::TimedOut => {
                            view.terminals.status =
                                "Host confirmation timed out after 30s. Retry checking or Cancel; the PTY may still exist"
                                    .into();
                            cx.notify();
                        }
                        TerminalCreateTick::None => {}
                    }
                    view.drain_queued_terminal_creates(false, cx);
                    if alera_gpui_desktop::terminal::agent_presence_refresh_due(
                        view.terminal_tick,
                        &view.terminals.sessions,
                    ) {
                        view.refresh_terminals(cx);
                    }
                    view.flush_agent_notification_delivery(cx);
                })
                .is_err()
            {
                break;
            }
        })
        .detach();
    }
}
