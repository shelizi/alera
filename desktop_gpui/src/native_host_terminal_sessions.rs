use super::*;

impl Workbench {
    /// Keep the old Host owner until provisional text and pending input finish.
    fn terminal_handoff_busy(&self, cx: &App) -> bool {
        self.terminal_input.read(cx).composing()
            || self.secondary_terminal_input.read(cx).composing()
            || self.terminal_key_sending
            || !self.terminal_key_queue.is_empty()
            || self.terminal_pointer_capture.is_some()
    }

    pub(super) fn allow_terminal_handoff(&mut self, cx: &mut Context<Self>) -> bool {
        if !self.terminal_handoff_busy(cx) {
            return true;
        }
        self.terminals.status = "Finish Terminal input before switching tabs or panes".into();
        cx.notify();
        false
    }

    pub(super) fn save_terminal_layout(&mut self) {
        // Do not overwrite a previously saved layout with an empty view
        // while waiting for the first successful Host session listing.
        if self.terminal_layout_restore.is_some() && self.terminals.tabs.is_empty() {
            return;
        }
        // An explicit tab action supersedes deferred startup restoration.
        self.terminal_layout_restore = None;
        let Some(store) = &self.session_store else {
            return;
        };
        let layout = TerminalLayout {
            tabs: self
                .terminals
                .tabs
                .iter()
                .map(|tab| TerminalLayoutTab {
                    handle: tab.handle.clone(),
                    workspace_id: tab.workspace_id.clone(),
                    tab_id: tab.tab_id.clone(),
                })
                .collect(),
            active_handle: self.terminals.active().map(|tab| tab.handle.clone()),
            transcript_view: self.terminals.view_mode == TerminalViewMode::Transcript,
        };
        if let Err(error) = store.save_terminal_layout(self.model.root(), &layout) {
            self.terminals.status = format!("Terminal tab layout not saved: {error}");
        }
    }

    pub(super) fn load_terminal_layout(&mut self) {
        self.terminal_layout_restore = self.session_store.as_ref().and_then(|store| {
            match store.load_terminal_layout(self.model.root()) {
                Ok(value) => value,
                Err(error) => {
                    eprintln!("Alera GPUI terminal layout recovery refused: {error}");
                    None
                }
            }
        });
    }

    /// A saved Tab layout is inert while Host is offline. Only a deliberate
    /// user click may bring back the Host and its own persisted PTYs.
    pub(super) fn restore_saved_host_tabs(&mut self, cx: &mut Context<Self>) {
        if self.terminal_restore_loading
            || self
                .terminal_layout_restore
                .as_ref()
                .is_none_or(|layout| layout.tabs.is_empty())
        {
            return;
        }
        let Some(bridge) = self
            .runtime_bridge
            .clone()
            .or_else(|| RuntimeCliBridge::discover().ok())
        else {
            self.terminals.status = "Cannot restore saved tabs: Alera CLI unavailable".into();
            cx.notify();
            return;
        };
        self.terminal_restore_loading = true;
        self.terminals.status = "Restoring saved Host tabs…".into();
        let generation = self.workspace_generation;
        cx.notify();
        cx.spawn(async move |view, cx| {
            let result = cx
                .background_spawn(async move { bridge.restore_saved_host_tabs_explicitly() })
                .await;
            view.update(cx, |view, cx| {
                if view.workspace_generation != generation {
                    return;
                }
                view.terminal_restore_loading = false;
                match result {
                    Ok(()) => {
                        view.terminals.status =
                            "Host started; reconnecting saved tab identities…".into();
                        view.refresh_terminals(cx);
                    }
                    Err(error) => {
                        view.terminals.status =
                            format!("Unable to restore saved Host tabs: {error}");
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Restore display-only tabs only after an authenticated Host session
    /// list matches every opaque session/workspace/tab identity. A stale
    /// handle is never treated as a request to start or attach a new PTY.
    fn restore_terminal_layout_from_host(&mut self, cx: &mut Context<Self>) {
        if self.terminals.sessions.is_empty() {
            return;
        }
        let Some(layout) = self.terminal_layout_restore.take() else {
            return;
        };
        if self.terminals.restore_previews_from_host_layout(&layout) > 0 {
            self.refresh_terminal_output(cx);
        }
    }

    pub(super) fn refresh_terminals(&mut self, cx: &mut Context<Self>) {
        if self.terminal_list_loading {
            return;
        }
        if self.runtime_bridge.is_none() {
            self.runtime_bridge = RuntimeCliBridge::discover().ok();
        }
        let Some(bridge) = self.runtime_bridge.clone() else {
            self.terminals.note_session_list_failure();
            self.terminals.status = "Cannot list sessions: install experimental Alera CLI".into();
            cx.notify();
            return;
        };
        self.terminal_list_loading = true;
        let generation = self.workspace_generation;
        let presence_generation = self.agent_presence_event_generation;
        // A list begun BEFORE the Host create reply (still Creating) cannot
        // verify the eventual result, even if its callback arrives later.
        // Bind this read to the exact outstanding marker, not a newer one.
        let create_journal_at_listing = (!self.terminal_create_flow.is_creating())
            .then(|| self.terminal_create_journal.clone())
            .flatten();
        // Ignore list reads begun before/in-flight with a remote Agent launch.
        let global_create_ticket_at_listing =
            (!self.global_agent_create_busy).then_some(self.global_agent_create_request);
        self.terminals.status = "Listing existing Host sessions…".into();
        cx.notify();
        cx.spawn(async move |view, cx| {
            let (result, elapsed_ms) = cx
                .background_spawn(async move {
                    let started = Instant::now();
                    let result = bridge.list_terminals();
                    (result, started.elapsed().as_millis() as u64)
                })
                .await;
            view.update(cx, |view, cx| {
                if view.terminals.workspace_generation() != generation {
                    return;
                }
                view.terminal_list_loading = false;
                // The Host status stream is newer than this async list
                // request; discard its result and read a fresh snapshot.
                if view.agent_presence_event_generation != presence_generation {
                    view.refresh_terminals(cx);
                    return;
                }
                let host_offline = matches!(&result, Err(error) if error.kind() == std::io::ErrorKind::NotConnected);
                match result {
                    Ok(sessions) => {
                        let was_disconnected = view.terminals.session_list_is_stale()
                            || view.terminals.sessions.is_empty();
                        if view.terminals.apply_session_list(generation, sessions) {
                            // Only an authenticated post-request inventory can
                            // authorize the user's explicit unknown-create acknowledgement.
                            if create_journal_at_listing.as_ref().is_some_and(|journal| {
                                view.terminal_create_flow.is_active()
                                    && view.terminal_create_journal.as_ref() == Some(journal)
                            }) {
                                view.terminal_create_inventory_verified = true;
                            }
                            if was_disconnected && !view.terminals.sessions.is_empty() {
                                view.terminal_poll.reset();
                                view.agent_notification_delivery.on_host_reconnected();
                                view.agent_activity.refresh_soon();
                            }
                            // Never fully reconcile/focus tabs on a periodic
                            // Host status refresh. Change only the Hook chip
                            // metadata; pane order, pins and user focus stay.
                            view.mixed_tabs
                                .refresh_agent_statuses(&view.terminals.sessions);
                            view.observe_agent_notification_status();
                            // Global Dashboard launch is cross-worktree and never
                            // attaches into a pane. Confirm its exact Host tab
                            // after a fresh authoritative global inventory.
                            if view.global_agent_create_journal.is_some()
                                && !view.global_agent_create_busy
                                && global_create_ticket_at_listing == Some(view.global_agent_create_request)
                            {
                                view.global_agent_create_inventory_verified = true;
                                let observed = view.terminals.sessions.clone();
                                view.confirm_global_agent_created(&observed);
                            }
                            // Dashboard hide is bounded view state, never a PTY operation.
                            view.global_agent_hidden.retain(|(handle, workspace, tab)| {
                                view.terminals.sessions.iter().any(|session| {
                                    session.running
                                        && session.handle == *handle
                                        && session.workspace_id == *workspace
                                        && session.tab_id == *tab
                                })
                            });
                            view.restore_terminal_layout_from_host(cx);
                            view.reconcile_current_workspace_sessions(cx);
                            view.refresh_host_tab_pins(cx);
                            // Direct Agent PTYs may start before Hooks report
                            // presence. Their typed Host create reply was
                            // corroborated before entering Awaiting, so only
                            // the exact live triple is needed; conflicting
                            // Hook agent types still fail closed. Plain
                            // terminals retain the original identity gate.
                            let direct_agent = view.terminal_create_pane.as_ref()
                                .and_then(|pending| pending.expected_agent_id.as_deref());
                            let confirmed = if let Some(agent_id) = direct_agent {
                                view.terminal_create_flow.confirm_sessions_with_host_verified_agent(
                                    &view.terminals.sessions,
                                    agent_id,
                                )
                            } else {
                                view.terminal_create_flow.confirm_sessions(
                                    &view.terminals.sessions,
                                )
                            };
                            if let Some(created) = confirmed {
                                view.retire_host_create_journal();
                                // Never redirect a delayed Host create result to
                                // whichever pane currently has global focus.
                                // Only the exact authenticated Host triple may
                                // be previewed in the still-existing origin.
                                let pending = view.terminal_create_pane.take();
                                let session = view.terminals.sessions.iter()
                                    .find(|session| created.matches_live_session(session))
                                    .cloned();
                                if let (Some(pending), Some(session)) = (pending, session) {
                                    if !view.host_pane_target_is_current(&pending.target) {
                                        view.terminals.status =
                                            "Host terminal created, but its pane changed; use the registered Workspace or the New Tab recovery menu (PTY kept alive)".into();
                                    } else if view.attach_live_terminal_to_pane(
                                        &session, &pending.target, cx,
                                    ).is_none() {
                                        view.terminals.status =
                                            "Host terminal created but Native attach was refused; use the registered Workspace or the New Tab recovery menu".into();
                                    } else if let Some(command) = pending.initial_command {
                                        view.run_command_in_new_terminal(session.handle.clone(), command, cx);
                                    } else if let Some(window) = pending.split_focus_window {
                                        // The create flow already verified the exact new
                                        // Host triple. Focus only its still-current view,
                                        // after releasing the parent entity lease.
                                        if let Some(id) = view.mixed_panes.active_in(PaneSlot::Secondary).cloned() {
                                            let generation = view.workspace_generation;
                                            let preview_ticket = pending.target.preview_ticket();
                                            let owner = cx.entity().downgrade();
                                            cx.defer(move |cx| {
                                                let _ = window.update(cx, |_, window, cx| {
                                                    let _ = owner.update(cx, |view, cx| {
                                                        if view.workspace_generation == generation
                                                            && view.mixed_panes.focused_pane() == PaneSlot::Secondary
                                                            && view.mixed_panes.active_in(PaneSlot::Secondary) == Some(&id)
                                                            && view.mixed_tab_is_current(&id, cx)
                                                            && view.workbench_shortcut_ready(window, cx)
                                                            && !view.global_agent_maximized {
                                                            if let Some(ticket) = preview_ticket {
                                                                // Placement already selected and refreshed this
                                                                // exact Secondary Host tab. Focus its input directly
                                                                // without repeating the selection side effects.
                                                                if view.exposed_legacy_preview_ticket() == Some(ticket) {
                                                                    window.focus(&view.secondary_terminal_input.read(cx).focus_handle(cx), cx);
                                                                }
                                                            } else {
                                                                view.focus_mixed_tab(&id, window, cx);
                                                            }
                                                        }
                                                    });
                                                });
                                            });
                                        }
                                    } else if let Some(agent_id) = pending.expected_agent_id.as_deref() {
                                        // Host PTY input can be ready before
                                        // the provider Hook reports an Agent.
                                        // Update the stale "Agent starting"
                                        // banner only after verified attachment
                                        // to the original pane succeeded.
                                        if let Some(feedback) =
                                            alera_gpui_desktop::terminal::direct_agent_ready_feedback(
                                                &session,
                                                agent_id,
                                            )
                                        {
                                            view.model.set_status(feedback);
                                        }
                                    }
                                } else {
                                    view.terminals.status =
                                        "Host terminal confirmed without a current pane request; use the registered Workspace or the New Tab recovery menu".into();
                                }
                            }
                            // Launch reply contains a Host workspace+tab id,
                            // not a trustworthy PTY handle. Resolve through
                            // a fresh authenticated session list and check
                            // the selected Profile adapter. Hook status can
                            // remain absent until after provider sign-in.
                            let found_agent = view.agent_pending_tab.as_ref()
                                .and_then(|pending| {
                                    view.agent_profiles.iter()
                                        .find(|profile| profile.id == pending.profile_id)
                                        .and_then(|profile| matching_agent_handle(
                                            pending, &view.terminals.sessions, &profile.agent_type,
                                        ))
                                })
                                .and_then(|handle| view.terminals.sessions.iter()
                                    .find(|session| session.handle == handle && session.running)
                                    .cloned());
                            if let Some(session) = found_agent {
                                let target = view.agent_launch_pane.clone();
                                if let Some(target) = target.filter(|pane| {
                                    pane.still_valid(view.workspace_generation, &view.mixed_panes)
                                }) {
                                    if view.attach_live_terminal_to_pane(&session, &target, cx).is_some() {
                                        view.agent_pending_tab = None;
                                        view.agent_launch_pane = None;
                                        view.agent_status = if session.agent_type.is_some() {
                                            "Host Agent Profile PTY attached; Hook recognized. Provider sign-in not verified."
                                        } else {
                                            "Host Agent Profile PTY attached; Hook not detected. Check Terminal for sign-in instructions."
                                        }.into();
                                        // A running shell/PTY or Hook status is
                                        // not proof of provider authentication.
                                        view.model.set_status(
                                            "Agent Profile terminal ready; provider sign-in not verified"
                                        );
                                    } else {
                                        view.agent_status =
                                            "Agent exists, but preview could not attach; close another tab and Refresh, or use the registered Workspace or the New Tab recovery menu".into();
                                    }
                                } else {
                                    // The Agent still belongs to Runtime Host.
                                    // Never redirect a stale async reply to
                                    // whichever pane now has keyboard focus.
                                    view.agent_pending_tab = None;
                                    view.agent_launch_pane = None;
                                    view.agent_status =
                                        "Agent created; origin pane closed. Use the registered Workspace or the New Tab recovery menu to place it manually".into();
                                }
                            }
                        }
                    }
                    Err(error) => {
                        let error_kind =
                            alera_gpui_desktop::native_rpc_client::classify_io_error_kind(&error);
                        if error.kind() == std::io::ErrorKind::TimedOut {
                            // Match Classic: a single timeout means the Host may be
                            // busy under CPU load, not offline. Preserve sessions
                            // and status dots until heartbeat probing declares death.
                            native_diagnostics::record_error(
                                native_diagnostics::Level::Warning,
                                "runtime.session_list_failed",
                                error_kind,
                                elapsed_ms,
                            );
                            view.terminals.status = "Host busy; retrying…".into();
                        } else {
                            // A failed list must not mark every PTY stopped or
                            // erase the old VT preview. The Host may restart
                            // and re-expose the same running Session later.
                            if !view.terminals.session_list_is_stale() {
                                native_diagnostics::record_error(
                                    native_diagnostics::Level::Warning,
                                    "runtime.session_list_failed",
                                    error_kind,
                                    elapsed_ms,
                                );
                            }
                            view.terminals.note_session_list_failure();
                            view.agent_notification_delivery.on_host_reconnected();
                            // A stale Host list cannot substantiate a live
                            // Working/Waiting/Blocked/Done status dot.
                            view.mixed_tabs.refresh_agent_statuses(&[]);
                            view.terminals.status =
                                if error.kind() == std::io::ErrorKind::NotConnected {
                                    "Runtime Host is offline · use + → New Terminal to start one"
                                        .into()
                                } else {
                                    format!("Session refresh failed: {error}")
                                };
                        }
                    }
                }
                view.drain_queued_terminal_creates(host_offline, cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Explicit + → Attach and confirmed + → New Terminal share this path.
    /// A menu snapshot with only a recycled handle is never authorization
    /// to attach an unrelated Host tab or steal focus from another pane.
    fn attach_live_terminal_to_pane(
        &mut self,
        expected: &TerminalSession,
        target: &PaneAttachGuard,
        cx: &mut Context<Self>,
    ) -> Option<WorkbenchTabIdentity> {
        if !self.host_pane_target_is_current(target) {
            self.terminals.status = "Pane closed or moved; reopen its New Tab menu".into();
            cx.notify();
            return None;
        }
        if self.focus_detached_host_triple(
            &expected.handle,
            &expected.workspace_id,
            &expected.tab_id,
            cx,
        ) {
            return None;
        }
        // An authenticated Host refresh may have invalidated an old pane
        // anchor without painting another GPUI frame yet. Reconcile *before*
        // opening the new local preview so a stale secondary cannot cause
        // that preview to be implicitly appended to Primary.
        self.sync_mixed_tabs(cx);
        if !self.host_pane_target_is_current(target) {
            self.terminals.status =
                "Original pane changed; Host session remains available to Attach again".into();
            cx.notify();
            return None;
        }
        if self.terminals.session_list_is_stale()
            || !self
                .terminals
                .sessions
                .iter()
                .any(|current| expected.matches_running_identity(current))
        {
            self.terminals.status =
                "Host session changed or stopped; refresh and choose the exact session again"
                    .into();
            cx.notify();
            return None;
        }
        // A split reserves a new sibling, not a move of the clicked tab.
        // Never steal the active input owner during a pending composition
        // or drop queued raw input to finish an asynchronous placement.
        if target.is_new_split()
            && (!self.split_input_handoff_ready(cx)
                || self.settings_section.is_some()
                || self.quick_open.is_some()
                || self.explorer_action.is_some()
                || self.sidebar_options_modal_open
                || self.global_agent_inspector.is_some()
                || self.global_agent_maximized
                || self.terminal_panes.secondary.is_some()
                || self.detached_host_window.is_some())
        {
            self.terminals.status =
                "Host terminal created; finish current input before placing it manually".into();
            cx.notify();
            return None;
        }
        let previous_primary = self.mixed_panes.active_in(PaneSlot::Primary).cloned();
        let preserve_preview = target.preview_ticket().is_some();
        self.select_terminal(expected.handle.clone(), cx);
        if preserve_preview {
            // Selecting the new Host terminal normally replaces the Primary
            // overlay. This request explicitly reserves a Secondary sibling.
            self.explorer_preview_active = true;
            self.center_view = CenterView::Editor;
        }
        let active_is_expected = self.terminals.active().is_some_and(|tab| {
            tab.handle == expected.handle
                && tab.workspace_id == expected.workspace_id
                && tab.tab_id == expected.tab_id
        });
        if !active_is_expected {
            self.terminals.status =
                "Cannot attach Host preview: terminal limit or session changed".into();
            cx.notify();
            return None;
        }
        self.sync_mixed_tabs(cx);
        let active = self
            .terminals
            .active_tab
            .and_then(|index| self.terminals.context_target_at(index))?;
        if !self.terminals.context_target_is_live(&active) {
            self.terminals.status = "Host session is no longer live".into();
            cx.notify();
            return None;
        }
        let identity = WorkbenchTabIdentity::Host(active);
        if !target.still_valid_after_host_arrival(
            self.workspace_generation,
            &self.mixed_panes,
            &identity,
        ) || !target.accepts_visible_preview(self.exposed_legacy_preview_ticket())
        {
            self.terminals.status = "Pane changed before Host attachment completed".into();
            cx.notify();
            return None;
        }
        let pane = target.pane();
        let positioned = if target.is_new_split() {
            target.place_new_split(
                self.workspace_generation,
                &identity,
                previous_primary.as_ref(),
                &mut self.mixed_panes,
            )
        } else if self.mixed_panes.tabs_in(pane).contains(&identity) {
            self.mixed_panes.activate(&identity);
            true
        } else {
            self.mixed_panes.move_to(&identity, pane)
        };
        if !positioned {
            self.terminals.status =
                "Host preview opened, but pane placement failed; choose Attach again".into();
            cx.notify();
            return None;
        }
        self.mixed_tabs.select(&identity);
        if self.mixed_panes.tabs_in(PaneSlot::Primary).is_empty() {
            if let Some(ticket) = target.preview_ticket() {
                // Explicitly keeping a visible document beside a new
                // Terminal makes it recoverable like a regular kept preview.
                self.model.keep_preview_open(ticket);
                self.persist_session();
            }
        }
        self.save_mixed_pane_layout(cx);
        self.refresh_terminal_split_output(cx);
        // Explicit Attach can happen just after the last Host pin read.
        // Query its authoritative state now rather than showing a default
        // unpinned chip until the next periodic session poll.
        self.refresh_host_tab_pins(cx);
        self.terminals.status = format!(
            "Attached Host session in {} pane",
            if (pane == PaneSlot::Secondary) != self.mixed_panes.secondary_first() {
                "second"
            } else {
                "first"
            }
        );
        // The two callers of this path have verified a newly-created Host
        // session. Do not apply Composer defaults to passive restoration.
        self.open_default_composer_for_created_terminal(&identity, cx);
        cx.notify();
        Some(identity)
    }

    pub(super) fn host_pane_target_is_current(&self, target: &PaneAttachGuard) -> bool {
        target.still_valid(self.workspace_generation, &self.mixed_panes)
            && target.accepts_visible_preview(self.exposed_legacy_preview_ticket())
    }

    pub(super) fn reconcile_current_workspace_sessions(&mut self, cx: &mut Context<Self>) {
        let Ok(workspace) =
            select_registered_host_workspace(self.model.root(), &self.mcp_host_workspaces)
        else {
            return;
        };
        self.sidebar_tab_orders.set_current(&workspace);
        if self.terminals.reconcile_workspace_sessions(&workspace) {
            self.sync_mixed_tabs(cx);
            self.save_terminal_layout();
            self.save_mixed_pane_layout(cx);
            self.refresh_terminal_output(cx);
        }
    }

    /// Explicit tab close is a Host mutation, not a preview detach. Keep both
    /// sidebar and Tab visible until the Host acknowledges the exact target.
    pub(super) fn close_verified_host_tab(
        &mut self,
        target: TerminalTabContextTarget,
        reviewed: bool,
        cx: &mut Context<Self>,
    ) {
        if self
            .native_settings
            .terminal_confirm_close_running_processes
            && !reviewed
        {
            self.terminals.status = "Terminal close requires busy-session review".into();
            cx.notify();
            return;
        }
        if self.host_tab_is_detached(&target) {
            self.model.set_info_status(tr(
                self.settings_menu_locale,
                "Return the detached terminal before closing its tab",
            ));
            cx.notify();
            return;
        }
        let key = (
            target.handle.clone(),
            target.workspace_id().to_owned(),
            target.tab_id().to_owned(),
        );
        if self.host_tab_closing.contains(&key) {
            return;
        }
        if self.terminals.session_list_is_stale() {
            self.terminals.status = "Refresh Host sessions before closing a Tab".into();
            self.refresh_terminals(cx);
            cx.notify();
            return;
        }
        if self.terminals.index_for_context(&target).is_none() {
            return;
        }
        let Some(bridge) = self.runtime_bridge.clone() else {
            self.terminals.status = "Host CLI unavailable; Tab was not closed".into();
            cx.notify();
            return;
        };
        self.shown_places
            .wish_close(&WorkbenchTabIdentity::Host(target.clone()));
        self.host_tab_closing.insert(key.clone());
        self.terminals.status = "Closing Host session...".into();
        cx.spawn(async move |view, cx| {
            let requested = target.clone();
            let result = cx
                .background_spawn(async move { bridge.close_verified_terminal(&requested) })
                .await;
            let _ = view.update(cx, |view, cx| {
                view.host_tab_closing.remove(&key);
                match result {
                    Ok(()) => {
                        // Invalidate inventory started before the close.
                        view.agent_presence_event_generation =
                            view.agent_presence_event_generation.wrapping_add(1);
                        view.terminals.confirm_workspace_session_closed(&target);
                        if view
                            .terminal_panes
                            .secondary_index(&view.terminals)
                            .is_none()
                        {
                            view.terminal_panes.close_secondary();
                        }
                        view.sync_mixed_tabs(cx);
                        view.save_terminal_layout();
                        view.save_mixed_pane_layout(cx);
                        view.terminals.status = "Host session closed".into();
                        view.refresh_terminal_output(cx);
                    }
                    Err(error) => {
                        view.terminals.status =
                            format!("Host close not confirmed: {error}. Refresh before retrying.");
                        view.model.set_status(view.terminals.status.clone());
                    }
                }
                view.refresh_terminals(cx);
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    pub(super) fn select_terminal(&mut self, handle: String, cx: &mut Context<Self>) {
        if self.terminal_handoff_busy(cx) {
            // A repeat click on the same live tab must not erase preedit.
            let same_live = self
                .terminals
                .active_tab
                .and_then(|i| self.terminals.context_target_at(i))
                .is_some_and(|t| t.handle == handle && self.terminals.context_target_is_live(&t));
            if !same_live {
                self.allow_terminal_handoff(cx);
            }
            return;
        }
        if let Some(target) = self
            .detached_host_window
            .as_ref()
            .filter(|entry| entry.placement.target.handle == handle)
            .map(|entry| entry.placement.target.clone())
        {
            if self.focus_detached_host_triple(&handle, target.workspace_id(), target.tab_id(), cx)
            {
                return;
            }
        }
        if self.terminals.open(&handle) {
            self.uncover_workspace();
            self.active_git_compare_tab = None;
            self.active_branch_range_tab = None;
            self.active_working_diff = None;
            self.markdown_previews.active = None;
            self.explorer_preview_active = false;
            self.terminal_line_selection = None;
            self.center_view = CenterView::Terminal;
            self.clear_terminal_text_inputs(cx);
            self.save_terminal_layout();
            self.refresh_terminal_output(cx);
        } else {
            cx.notify();
        }
    }
}
