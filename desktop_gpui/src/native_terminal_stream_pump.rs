use super::*;

impl Workbench {
    pub(super) fn pump_native_terminal_stream(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(counts) = self.terminal_pump_tally.begin(Instant::now()) {
            native_diagnostics::record_counts(
                native_diagnostics::Level::Info,
                "terminal.pump",
                &counts,
            );
        }
        let osc52_target = if self.native_settings.terminal_allow_osc52_clipboard
            && !self.native_osc52_busy
            && self.native_settings_error.is_none()
            && window.is_window_active()
            && self.workbench_shortcut_ready(window, cx)
            && self.terminals.view_mode == TerminalViewMode::Screen
        {
            let pane = self.mixed_panes.focused_pane();
            let focused = match pane {
                PaneSlot::Primary => {
                    self.terminal_input
                        .read(cx)
                        .focus_handle(cx)
                        .is_focused(window)
                        || self.terminal_keyboard_focus.is_focused(window)
                }
                PaneSlot::Secondary => {
                    self.secondary_terminal_input
                        .read(cx)
                        .focus_handle(cx)
                        .is_focused(window)
                        || self.secondary_terminal_keyboard_focus.is_focused(window)
                }
            };
            if focused {
                self.terminal_tool_target(pane)
            } else {
                None
            }
        } else {
            None
        };
        let osc52_index = osc52_target
            .as_ref()
            .and_then(|target| self.terminals.index_for_context(target));
        self.terminals.invalidate_osc52_except(osc52_index);
        let live_views: Vec<_> = self
            .terminals
            .tabs
            .iter()
            .map(|tab| (tab.handle.clone(), tab.view_generation()))
            .collect();
        if live_views != self.terminal_stream_view_snapshot {
            if terminal_stream_views_need_restart(&self.terminal_stream_view_snapshot, &live_views)
            {
                // A tab was closed or its Host identity was recycled. Drop
                // stale leases before reopening. Merely adding/reordering
                // tabs must NOT replay every other Agent's history.
                self.detached_resize_stream_lost();
                self.composer_stream_lost(cx);
                self.terminal_stream = None;
                self.terminals.prepare_stream_reconnect();
                self.terminal_stream_retry.recovered(Instant::now());
            }
            self.terminal_stream_view_snapshot = live_views;
        }
        let mut visible = Vec::new();
        if let Some(tab) = self.terminals.active() {
            if tab.running {
                visible.push((
                    tab.handle.clone(),
                    tab.workspace_id.clone(),
                    tab.tab_id.clone(),
                ));
            }
        }
        let split_index = if self.mixed_panes.has_secondary() {
            self.mixed_panes
                .background_host_target()
                .and_then(|target| self.terminals.index_for_context(target))
        } else {
            self.terminal_panes.secondary_index(&self.terminals)
        };
        if let Some(tab) = split_index.and_then(|index| self.terminals.tabs.get(index)) {
            if tab.running && !visible.iter().any(|(id, _, _)| id == &tab.handle) {
                visible.push((
                    tab.handle.clone(),
                    tab.workspace_id.clone(),
                    tab.tab_id.clone(),
                ));
            }
        }
        // A detached viewport uses the same existing observed stream as the
        // main workbench. Keep its PTY subscribed without a second decoder.
        if let Some(index) = self.detached_index() {
            if let Some(tab) = self.terminals.tabs.get(index).filter(|tab| tab.running) {
                if !visible.iter().any(|(id, _, _)| id == &tab.handle) {
                    visible.push((
                        tab.handle.clone(),
                        tab.workspace_id.clone(),
                        tab.tab_id.clone(),
                    ));
                }
            }
        }
        // Protect every displayed view, even if its worker stopped while
        // hidden. The shared stream is recycled as one batch only after
        // pending interactive receipts have drained.
        let mut protected = visible
            .iter()
            .map(|(handle, _, _)| handle.clone())
            .collect::<Vec<_>>();
        for index in [
            self.terminals.active_tab,
            split_index,
            self.detached_index(),
        ]
        .into_iter()
        .flatten()
        {
            if let Some(tab) = self.terminals.tabs.get(index) {
                if !protected.contains(&tab.handle) {
                    protected.push(tab.handle.clone());
                }
            }
        }
        if self
            .terminals
            .prepare_visible_buffers(&protected, Instant::now())
        {
            cx.notify();
        }
        let memory_mb = self
            .settings_extra_values
            .get("terminal.bufferBudgetMegabytes")
            .and_then(serde_json::Value::as_u64)
            .unwrap_or(alera_core::desktop_settings_contract::DEFAULT_TERMINAL_MEMORY_BUDGET_MB)
            .min(4096);
        let budget_bytes = memory_mb.saturating_mul(1024 * 1024).min(usize::MAX as u64) as usize;
        if !self.terminal_key_sending
            && self.terminal_key_queue.is_empty()
            && self.main_terminal_resize_inflight.is_empty()
            && self
                .terminal_stream
                .as_ref()
                .is_none_or(|stream| stream.can_recycle_for_buffer_budget())
            && self
                .terminals
                .enforce_buffer_budget(budget_bytes, &protected)
                > 0
        {
            // The CLI sidecar has no per-lease unobserve command. Drop the
            // old observer connection, never terminate its Host PTYs.
            // Intact visible grids keep their validated resume cursors.
            self.terminal_stream = None;
            self.terminals.prepare_stream_reconnect();
            self.terminal_stream_retry.recovered(Instant::now());
            self.detached_resize_stream_lost();
            self.composer_stream_lost(cx);
            cx.notify();
        }
        // Even when a newly restarted Host temporarily reports zero live
        // sessions, display-only Native tabs may still have valid persistent
        // PTY Workers. Allow a private recover-only stream for those tabs;
        // it cannot mint a Shell or authorize input from a stale listing.
        if visible.is_empty() && self.terminals.tabs.is_empty() && self.terminal_stream.is_none() {
            return;
        }
        if (!visible.is_empty() || !self.terminals.tabs.is_empty())
            && self.terminal_stream.is_none()
            && self.terminal_stream_retry.can_attempt(Instant::now())
        {
            if let Some(cli) = self.runtime_bridge.as_ref() {
                match NativeTerminalStreamBridge::start_with_signal(
                    cli,
                    self.terminal_output_signal.clone(),
                ) {
                    Ok(bridge) => self.terminal_stream = Some(bridge),
                    Err(_) => self.terminal_stream_retry.failed(Instant::now()),
                }
            }
        }
        let Some(stream) = self.terminal_stream.as_mut() else {
            return;
        };
        // Restore only the Host Session map for inactive previews, without
        // subscribing background TUI output. A visible Terminal uses the
        // normal authenticated observe + VT snapshot path below.
        for tab in &self.terminals.tabs {
            if !visible.iter().any(|(id, _, _)| id == &tab.handle) {
                stream.ensure_recovering(&tab.handle, &tab.workspace_id, &tab.tab_id);
            }
        }
        for (session_id, workspace_id, tab_id) in &visible {
            let cursor = self
                .terminals
                .tabs
                .iter()
                .find(|tab| {
                    &tab.handle == session_id
                        && &tab.workspace_id == workspace_id
                        && &tab.tab_id == tab_id
                })
                .and_then(|tab| tab.retained_stream_resume_cursor());
            stream.ensure_observing_with_cursor(session_id, workspace_id, tab_id, cursor);
        }
        let updates = stream.poll_updates();
        let update_count = updates.len();
        #[cfg(debug_assertions)]
        let isolated_update_count = updates.len();
        let parse_started = Instant::now();
        let mut parsed_bytes = 0;
        let mut repaint = false;
        let mut disconnected = false;
        let mut unsafe_delta = false;
        for update in updates {
            match update {
                StreamViewUpdate::RecoveryReady {
                    session_id,
                    workspace_id,
                    tab_id,
                } => {
                    // Only this still-open, same-workspace preview can
                    // authorize an inventory refresh after Host recovery.
                    // Do not mark a tab running or send input on the basis
                    // of the private recovery reply alone.
                    if self.terminals.tabs.iter().any(|tab| {
                        tab.handle == session_id
                            && tab.workspace_id == workspace_id
                            && tab.tab_id == tab_id
                    }) {
                        self.refresh_terminals(cx);
                    }
                }
                StreamViewUpdate::Snapshot {
                    identity,
                    bytes,
                    cursor,
                    rows,
                    cols,
                } => {
                    if self.terminals.stage_stream_snapshot(
                        &identity.session_id,
                        &identity.workspace_id,
                        &identity.tab_id,
                        cursor,
                        rows,
                        cols,
                        &bytes,
                    ) {
                        parsed_bytes += bytes.len();
                    }
                }
                StreamViewUpdate::SnapshotComplete { identity } => {
                    if self.terminals.finish_stream_snapshot(
                        &identity.session_id,
                        &identity.workspace_id,
                        &identity.tab_id,
                    ) {
                        self.terminal_stream_retry.recovered(Instant::now());
                        // Present the entire reconstructed terminal in one
                        // frame, not the initial Host history line by line.
                        repaint = true;
                    }
                }
                StreamViewUpdate::Resumed {
                    identity,
                    from_cursor,
                    rows,
                    cols,
                } => {
                    if !self.terminals.resume_stream_delta(
                        &identity.session_id,
                        &identity.workspace_id,
                        &identity.tab_id,
                        from_cursor,
                        rows,
                        cols,
                    ) {
                        // No queued delta bytes may touch a changed emulator.
                        unsafe_delta = true;
                        disconnected = true;
                        break;
                    }
                    self.terminal_stream_retry.recovered(Instant::now());
                    repaint = true;
                }
                StreamViewUpdate::Output {
                    identity,
                    bytes,
                    clipboard_live,
                } => {
                    let allow = clipboard_live
                        && osc52_target.as_ref().is_some_and(|target| {
                            target.handle == identity.session_id
                                && target.workspace_id() == identity.workspace_id
                                && target.tab_id() == identity.tab_id
                                && self.terminals.context_target_is_live(target)
                        });
                    let (applied, clipboard) = self.terminals.apply_stream_output_with_clipboard(
                        &identity.session_id,
                        &identity.workspace_id,
                        &identity.tab_id,
                        &bytes,
                        allow,
                    );
                    if applied {
                        if let Some(text) = clipboard {
                            cx.write_to_clipboard(gpui::ClipboardItem::new_string(text));
                        }
                        parsed_bytes += bytes.len();
                        self.terminal_poll_cadence.record_activity(Instant::now());
                        // Output behind an Editor tab changes nothing on
                        // screen; opening the terminal draws its latest grid.
                        if self.terminal_view_in_front() {
                            self.terminal_poll_cadence
                                .record_visible_output(Instant::now());
                        }
                    }
                }
                StreamViewUpdate::AgentPresenceChanged { changes } => {
                    // Strict redacted Host status event, not a PTY update.
                    self.agent_activity.refresh_soon();
                    self.agent_presence_event_generation =
                        self.agent_presence_event_generation.wrapping_add(1);
                    if let Some(changes) = changes {
                        // Agent Context strings are intentionally removed by
                        // the status-only sidecar. On genuine content updates,
                        // fetch fresh private text from the authenticated Host
                        // without polling for every tool event.
                        let needs_context_refresh = changes.iter().any(|change| {
                            change.context_changed
                                && self.terminals.sessions.iter().any(|session| {
                                    session.running
                                        && session.handle == change.session_id
                                        && session.workspace_id == change.workspace_id
                                        && session.tab_id == change.tab_id
                                        && (session.agent_type.is_none()
                                            || session.agent_type.as_deref()
                                                == change.agent_type.as_deref())
                                })
                        });
                        if self.terminals.apply_agent_presence_changes(&changes) {
                            self.mixed_tabs
                                .refresh_agent_statuses(&self.terminals.sessions);
                            self.observe_agent_notification_status();
                            repaint = true;
                        }
                        if needs_context_refresh {
                            self.refresh_terminals(cx);
                        }
                        // Never auto-attach or create any Host session on
                        // account of an unrecognized/recycled event.
                    } else {
                        // Older Hosts publish invalidation without deltas.
                        self.refresh_terminals(cx);
                    }
                }
                StreamViewUpdate::ComposerReceipt {
                    request_id,
                    identity,
                    accepted,
                } => {
                    self.apply_composer_receipt(request_id, &identity, accepted, cx);
                    repaint = true;
                }
                StreamViewUpdate::ViewportResize {
                    request_id,
                    identity,
                    outcome,
                } => {
                    repaint |= self.apply_detached_viewport_receipt(request_id, &identity, outcome);
                }
                StreamViewUpdate::DriverChanged {
                    session_id,
                    mobile_device,
                    dims,
                } => {
                    self.apply_terminal_driver_change(&session_id, mobile_device, dims);
                    repaint = true;
                }
                StreamViewUpdate::DriverList(drivers) => {
                    self.terminal_drivers.replace_all(drivers);
                    repaint = true;
                }
                StreamViewUpdate::ReclaimReceipt {
                    session_id,
                    accepted,
                } => {
                    if !accepted && self.terminal_drivers.is_mobile_driven(&session_id) {
                        self.report_reclaim_failure(cx);
                    }
                }
                StreamViewUpdate::Failed(reason) => {
                    // A resync, failed lease, or refused input invalidates
                    // incremental output. Rehydrate from retained Host
                    // scrollback instead of keeping the broken stream alive.
                    disconnected = true;
                    unsafe_delta = true;
                    self.terminals.status =
                        format!("Terminal stream: {reason}; switching to CLI read fallback");
                    repaint = true;
                }
                StreamViewUpdate::Disconnected => {
                    disconnected = true;
                    self.terminals.status =
                        "Terminal stream disconnected; using existing CLI polling".into();
                    repaint = true;
                }
            }
        }
        self.terminal_pump_tally
            .processed(update_count, parsed_bytes);
        if let Some(stream) = self.terminal_stream.as_mut() {
            stream.note_ui_parse(parsed_bytes, parse_started.elapsed());
        }
        if disconnected {
            self.agent_notification_delivery.on_host_reconnected();
            self.detached_resize_stream_lost();
            self.composer_stream_lost(cx);
            self.terminal_stream = None;
            self.terminal_drivers.clear();
            if unsafe_delta {
                self.terminals.invalidate_stream_observers();
                self.terminals.status =
                    "Terminal stream could not safely resume; using existing CLI polling".into();
                repaint = true;
            } else {
                self.terminals.prepare_stream_reconnect();
            }
            self.terminal_stream_retry.failed(Instant::now());
        }
        #[cfg(debug_assertions)]
        if std::env::var_os("ALERA_GPUI_ISOLATED_STREAM_DIAGNOSTICS").is_some() {
            use std::sync::atomic::{AtomicU64, Ordering};
            static LAST_REPORTED: AtomicU64 = AtomicU64::new(0);
            let now = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_secs();
            if LAST_REPORTED.fetch_max(now, Ordering::Relaxed) < now {
                let (queued, active, pending) = self
                    .terminal_stream
                    .as_ref()
                    .map(|stream| stream.isolated_diagnostic_queues())
                    .unwrap_or((0, 0, 0));
                let tabs = self
                    .terminals
                    .tabs
                    .iter()
                    .map(|tab| (tab.next_cursor.unwrap_or(0), tab.running))
                    .collect::<Vec<_>>();
                eprintln!(
                    "GPUI_STREAM_DIAG clock={now} stream={} updates={} bytes={} q={} active={} pending={} tabs={tabs:?}",
                    self.terminal_stream.is_some(), isolated_update_count,
                    parsed_bytes, queued, active, pending,
                );
            }
        }
        // The local optimized candidate can prove that a real themed
        // native frame reached the grid, not merely that the DLL loaded.
        // Release acceptance requires an explicit bounded fixture marker
        // and emits only numeric counters and a Boolean marker match.
        #[cfg(all(
            feature = "ghostty-vt-experiment",
            any(debug_assertions, feature = "ghostty-vt-default-preview")
        ))]
        if std::env::var_os("ALERA_GPUI_ISOLATED_STREAM_DIAGNOSTICS").is_some() {
            use std::sync::atomic::{AtomicU64, Ordering};
            static LAST_GHOSTTY_REPORT: AtomicU64 = AtomicU64::new(0);
            let marker = std::env::var("ALERA_GPUI_ISOLATED_GHOSTTY_MARKER")
                .ok()
                .filter(|s| {
                    s.starts_with("GHOSTTY_PROBE_")
                        && s.len() <= 64
                        && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
                });
            if cfg!(debug_assertions) || marker.is_some() {
                let now = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap_or_default()
                    .as_secs();
                if LAST_GHOSTTY_REPORT.fetch_max(now, Ordering::Relaxed) < now {
                    if let Some(index) = self.terminal_index_in_pane(PaneSlot::Primary) {
                        if let Some(tab) = self.terminals.tabs.get(index) {
                            let ready =
                                self.terminals
                                    .context_target_at(index)
                                    .is_some_and(|target| {
                                        self.terminals.observed_screen_ready(&target)
                                    });
                            let frames = tab.screen.ghostty_projected_frames();
                            let visible_marker = marker
                                .as_ref()
                                .is_some_and(|s| tab.screen.contents().contains(s));
                            let native = tab.screen.ghostty_input_epoch().is_some();
                            eprintln!("GPUI_GHOSTTY_DIAG cursor={} native={} ready={} frames={} marker={} alternate={}",tab.next_cursor.unwrap_or(0),u8::from(native),u8::from(ready),frames,u8::from(visible_marker),u8::from(tab.screen.alternate_screen()));
                        }
                    }
                    // Explicit debug-only split fixture. Both counters come
                    // from distinct pane-owned, themed grid projections.
                    // Never report a hidden Tab as a second viewport or log
                    // the actual PTY content or Host identity.
                    #[cfg(debug_assertions)]
                    if std::env::var_os("ALERA_GPUI_ISOLATED_DUAL_GHOSTTY").is_some()
                        && self.center_view == CenterView::Terminal
                        && self.mixed_panes.has_secondary()
                    {
                        if let (Some(a), Some(b), Some(marker)) = (
                            self.terminal_index_in_pane(PaneSlot::Primary),
                            self.terminal_index_in_pane(PaneSlot::Secondary),
                            marker.as_ref(),
                        ) {
                            if a != b {
                                let pane = |index: usize, own: &str, other: &str| {
                                    let tab = &self.terminals.tabs[index];
                                    let ready =
                                        self.terminals.context_target_at(index).is_some_and(
                                            |target| self.terminals.observed_screen_ready(&target),
                                        );
                                    let contents = tab.screen.contents();
                                    (
                                        tab.next_cursor.unwrap_or(0),
                                        tab.screen.ghostty_input_epoch().is_some(),
                                        ready,
                                        tab.screen.ghostty_projected_frames(),
                                        contents.contains(own),
                                        contents.contains(other),
                                        tab.screen.alternate_screen(),
                                    )
                                };
                                let first = format!("{marker}_P0");
                                let second = format!("{marker}_P1");
                                eprintln!(
                                    "GPUI_GHOSTTY_DUAL primary={:?} secondary={:?}",
                                    pane(a, first.as_str(), second.as_str()),
                                    pane(b, second.as_str(), first.as_str())
                                );
                            }
                        }
                    }
                }
            }
        }
        let now = Instant::now();
        let mut waits_for_update = false;
        for tab in &mut self.terminals.tabs {
            waits_for_update |= tab.screen.synchronized_update_pending(now);
        }
        waits_for_update &= self.terminal_poll_cadence.may_wait_for_screen_update(now);
        if repaint
            || !waits_for_update
                && self
                    .terminal_poll_cadence
                    .output_paint_wait(now, self.terminal_output_fps())
                    .is_some_and(|wait| wait.is_zero())
        {
            self.terminal_poll_cadence.record_paint(now);
            self.terminal_pump_tally.painted();
            if repaint {
                cx.notify();
            } else {
                self.redraw_outside_panels(cx);
            }
        }
        if !self.terminal_key_sending && !self.terminal_key_queue.is_empty() {
            self.flush_terminal_key_queue(cx);
        }
    }

    pub(super) fn terminal_output_fps(&self) -> u64 {
        self.settings_extra_values
            .get("terminal.outputRefreshFps")
            .and_then(serde_json::Value::as_u64)
            .unwrap_or(alera_core::desktop_settings_contract::DEFAULT_OUTPUT_REFRESH_FPS)
    }

    /// Any pane, split or detached window that can show live terminal output.
    pub(super) fn terminal_view_in_front(&self) -> bool {
        self.center_view == CenterView::Terminal
            || self.mixed_panes.has_secondary()
                && [PaneSlot::Primary, PaneSlot::Secondary]
                    .into_iter()
                    .any(|pane| {
                        matches!(
                            self.mixed_panes.active_in(pane),
                            Some(WorkbenchTabIdentity::Host(_))
                        )
                    })
            || self.detached_index().is_some()
    }
}
