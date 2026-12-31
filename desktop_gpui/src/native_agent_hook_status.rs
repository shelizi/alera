use super::*;

impl Workbench {
    pub(super) fn refresh_agent_hook_switches(&mut self, cx: &mut Context<Self>) {
        if self.agent_hook_switches_loading || self.agent_hook_write_loading {
            return;
        }
        self.agent_hook_switches_last_refresh = Instant::now();
        if self.runtime_bridge.is_none() {
            self.runtime_bridge = RuntimeCliBridge::discover().ok();
        }
        let Some(bridge) = self.runtime_bridge.clone() else {
            self.agent_hook_switches = None;
            self.agent_notification_delivery.on_host_reconnected();
            return;
        };
        self.agent_hook_switches_loading = true;
        self.agent_hook_switches_request = self.agent_hook_switches_request.wrapping_add(1);
        let request = self.agent_hook_switches_request;
        cx.spawn(async move |view, cx| {
            let (result, elapsed_ms) = cx
                .background_spawn(async move {
                    let started = Instant::now();
                    let result = bridge.agent_hook_settings_versioned_snapshot();
                    (result, started.elapsed().as_millis() as u64)
                })
                .await;
            view.update(cx, |view, cx| {
                if view.agent_hook_switches_request != request {
                    return;
                }
                view.agent_hook_switches_loading = false;
                match result {
                    Ok(switches) => {
                        if view
                            .agent_hook_switches
                            .as_ref()
                            .map(|state| &state.switches)
                            != Some(&switches.switches)
                        {
                            view.agent_notification_delivery.on_host_reconnected();
                        }
                        view.agent_hook_switches = Some(switches);
                    }
                    Err(error) => {
                        let error_kind =
                            alera_gpui_desktop::native_rpc_client::classify_io_error_kind(&error);
                        native_diagnostics::record_error(
                            native_diagnostics::Level::Warning,
                            "runtime.agent_hooks_refresh_failed",
                            error_kind,
                            elapsed_ms,
                        );
                        if error.kind() == std::io::ErrorKind::TimedOut
                            && view.agent_hook_switches.is_some()
                        {
                            // Preserve already-confirmed hook switches across a
                            // transient timeout; never infer unconfirmed hooks.
                        } else {
                            // Older Host/CLI, malformed readback or disconnected:
                            // never infer which hooks were enabled.
                            view.agent_hook_switches = None;
                            view.agent_notification_delivery.on_host_reconnected();
                        }
                    }
                }
                view.observe_agent_notification_status();
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// A Provider toggle is never optimistic. Require a Host-authenticated
    /// versioned snapshot and exactly one in-flight CAS; any conflict or CLI
    /// incompatibility invalidates Native's local permission cache.
    pub(super) fn change_agent_hook_setting(
        &mut self,
        agent: &'static str,
        enabled: bool,
        cx: &mut Context<Self>,
    ) {
        if !alera_gpui_desktop::settings_menu_catalog::agent_hook_setting_id_supported(agent)
            || self.agent_hook_write_loading
        {
            return;
        }
        let Some(observed) = self.agent_hook_switches.clone() else {
            self.agent_hook_ui_status = "Host Hook settings unavailable; refresh required".into();
            cx.notify();
            return;
        };
        if observed.switches.get(agent).copied().unwrap_or(false) == enabled {
            return;
        }
        let Some(bridge) = self.runtime_bridge.clone() else {
            self.agent_hook_ui_status = "Existing Runtime Host unavailable".into();
            cx.notify();
            return;
        };
        self.agent_hook_write_loading = true;
        self.agent_hook_ui_status = format!("Saving {agent} Hook through Runtime Host…");
        // Discard any earlier in-flight read from before this CAS.
        self.agent_hook_switches_request = self.agent_hook_switches_request.wrapping_add(1);
        self.agent_hook_switches_loading = false;
        cx.notify();
        cx.spawn(async move |view, cx| {
            let result = cx
                .background_spawn(async move {
                    bridge.agent_hook_settings_compare_and_set(&observed, agent, enabled)
                })
                .await;
            view.update(cx, |view, cx| {
                view.agent_hook_write_loading = false;
                match result {
                    Ok(snapshot) => {
                        view.agent_hook_switches = Some(snapshot);
                        view.agent_hook_ui_status =
                            format!("Runtime Host confirmed {agent} Hook setting");
                    }
                    Err(_) => {
                        view.agent_hook_switches = None;
                        view.agent_hook_ui_status =
                            "Host Hook CAS rejected or unavailable; refresh and retry".into();
                    }
                }
                // No stale Waiting/Blocked notice may survive an operational
                // Hook toggle, even when the Host changes the provider set.
                view.agent_notification_delivery.on_host_reconnected();
                view.observe_agent_notification_status();
                view.agent_hook_switches_last_refresh = Instant::now()
                    .checked_sub(Duration::from_secs(30))
                    .unwrap_or_else(Instant::now);
                view.refresh_agent_hook_switches(cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn native_agent_notification_policy(&self) -> AgentNotificationPolicy {
        // The runtime Host is the only settings owner. Missing, stale or
        // incompatible settings fail closed, never invent an opt-in.
        let enabled = self.settings_shared_error.is_none()
            && self
                .settings_extra_values
                .get("agents.agentStatusNotificationsEnabled")
                .and_then(serde_json::Value::as_bool)
                == Some(true);
        let include_finished = self
            .settings_extra_values
            .get("agents.agentStatusFinishedNotificationsEnabled")
            .and_then(serde_json::Value::as_bool)
            == Some(true);
        let enabled_sessions = enabled_notice_sessions(
            &self.terminals.sessions,
            self.agent_hook_switches
                .as_ref()
                .map(|state| &state.switches),
        );
        let has_hook = !self.terminals.session_list_is_stale()
            && enabled_sessions
                .iter()
                .any(|s| s.running && s.agent_type.is_some() && s.agent_state.is_some());
        // Classic currently owns production Toast delivery. Only an
        // explicitly isolated *debug* process may exercise the Windows
        // presenter; release builds can never silently duplicate Classic.
        let manual_test_owner = cfg!(all(windows, debug_assertions))
            && std::env::var_os("ALERA_GPUI_AGENT_TOAST_EXCLUSIVE_TEST")
                == Some(std::ffi::OsString::from("1"));
        AgentNotificationPolicy {
            hooks_enabled: has_hook,
            notifications_enabled: enabled,
            include_finished,
            native_owns_delivery: manual_test_owner,
        }
    }

    pub(super) fn observe_agent_notification_status(&mut self) {
        #[cfg(windows)]
        {
            let count = alera_gpui_desktop::agent_status_visual::desktop_attention_count(
                &self.terminals.sessions,
                !self.terminals.session_list_is_stale(),
            );
            let show_badge = self.settings_shared_error.is_none()
                && self
                    .settings_extra_values
                    .get("general.showDockBadge")
                    .and_then(serde_json::Value::as_bool)
                    == Some(true);
            crate::native_tray::set_presence(count, show_badge);
        }
        let policy = self.native_agent_notification_policy();
        let now_ms = self.agent_notification_clock.elapsed().as_millis() as u64;
        let enabled_sessions = enabled_notice_sessions(
            &self.terminals.sessions,
            self.agent_hook_switches
                .as_ref()
                .map(|state| &state.switches),
        );
        self.agent_notification_delivery
            .observe(&enabled_sessions, now_ms, policy);
    }

    pub(super) fn flush_agent_notification_delivery(&mut self, cx: &mut Context<Self>) {
        self.sync_agent_awake(cx);
        self.observe_agent_notification_status();
        let policy = self.native_agent_notification_policy();
        let now_ms = self.agent_notification_clock.elapsed().as_millis() as u64;
        let enabled_sessions = enabled_notice_sessions(
            &self.terminals.sessions,
            self.agent_hook_switches
                .as_ref()
                .map(|state| &state.switches),
        );
        let notices = self
            .agent_notification_delivery
            .drain(&enabled_sessions, now_ms, policy);
        if !notices.is_empty() {
            #[cfg(windows)]
            if let Err(error) = self
                .agent_windows_toast
                .show(self.settings_menu_locale, &notices)
            {
                // Do not report a toast as delivered when Windows rejects
                // Native AUMID registration/notification permission.
                self.agent_status = format!("Windows Agent notice unavailable: {error}");
                cx.notify();
            }
        }
        // Toast.Show() can succeed before Windows reports an asynchronous
        // delivery error. Never silently present that as a delivered notice.
        #[cfg(windows)]
        if let Some(error) = self.agent_windows_toast.take_failure() {
            self.agent_status = format!("Windows Agent notice failed: {error}");
            cx.notify();
        }
        #[cfg(windows)]
        if let Some(clicked) = self.agent_windows_toast.take_activation() {
            self.agent_navigation
                .begin(clicked.into(), AgentNavigationSource::Toast);
            cx.notify();
        }
    }

    pub(super) fn activate_agent_target(
        &mut self,
        notice: AgentNavigationTarget,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // This identity has already been checked against the live Host.
        // Focus is allowed only while the original user-navigation intent
        // remains current; the deferred caller verifies the queue epoch.
        let source = self
            .agent_navigation
            .source()
            .unwrap_or(AgentNavigationSource::Dashboard);

        if self.terminal_list_loading {
            self.agent_navigation.hold(notice);
            return;
        }
        if self.terminals.session_list_is_stale() || self.terminals.sessions.is_empty() {
            if self.agent_navigation.retry(notice) {
                self.refresh_terminals(cx);
            } else {
                self.agent_navigation.cancel();
                self.terminals.status =
                    "Cannot verify Agent navigation: Host session list is unavailable".into();
                cx.notify();
            }
            return;
        }
        let verified = if source == AgentNavigationSource::Sidebar {
            alera_gpui_desktop::agent_status_notifications::validated_sidebar_navigation_target(
                &notice,
                &self.terminals.sessions,
            )
        } else {
            validated_agent_navigation_target(&notice, &self.terminals.sessions)
        };
        if verified.is_none() {
            self.agent_navigation.cancel();
            self.terminals.status =
                "Agent navigation target is stale; Host session no longer exists".into();
            cx.notify();
            return;
        }

        if self.focus_detached_host_triple(
            &notice.session_id,
            &notice.workspace_id,
            &notice.tab_id,
            cx,
        ) {
            self.agent_navigation.cancel();
            self.clear_dashboard_popup_state();
            self.global_agent_maximized = false;
            self.global_agent_history_open = false;
            cx.notify();
            return;
        }
        let current_workspace =
            select_registered_host_workspace(self.model.root(), &self.mcp_host_workspaces).ok();
        if current_workspace.as_deref() != Some(notice.workspace_id.as_str()) {
            // Never infer a Host workspace from a repo label. A successful
            // cross-workspace switch invalidates the old deferred epoch, and
            // the exact Host identity is explicitly requeued for fresh checks.
            if self.mcp_host_workspaces_loading {
                self.agent_navigation.hold(notice);
                return;
            }
            match resolve_registered_host_workspace_path(
                &notice.workspace_id,
                &self.mcp_host_workspaces,
            ) {
                Ok(target_root) => {
                    if self.model.root() == target_root.as_path() {
                        self.agent_navigation.cancel();
                        self.terminals.status =
                            "Host registered multiple Workspace IDs at one path; cannot select exact owner"
                                .into();
                        cx.notify();
                        return;
                    }
                    self.switch_workspace(target_root.clone(), cx);
                    if self.model.root() != target_root.as_path() {
                        self.agent_navigation.cancel();
                        self.terminals.status =
                            "Cannot switch Agent workspace; save your draft first".into();
                        cx.notify();
                        return;
                    }
                    self.agent_navigation.begin(notice, source);
                    cx.notify();
                }
                Err(_) if self.mcp_host_workspaces.is_empty() => {
                    if self.runtime_bridge.is_none() {
                        self.runtime_bridge = RuntimeCliBridge::discover().ok();
                    }
                    if self.runtime_bridge.is_some() && self.agent_navigation.retry(notice) {
                        self.refresh_mcp_host_workspaces(cx);
                    } else {
                        self.agent_navigation.cancel();
                        self.terminals.status =
                            "Cannot verify the registered Agent Workspace from Host".into();
                        cx.notify();
                    }
                }
                Err(error) => {
                    self.agent_navigation.cancel();
                    self.terminals.status =
                        format!("Cannot navigate to registered Agent workspace: {error}");
                    cx.notify();
                }
            }
            return;
        }

        if !self.terminals.tabs.iter().any(|tab| {
            tab.handle == notice.session_id
                && tab.workspace_id == notice.workspace_id
                && tab.tab_id == notice.tab_id
        }) {
            // Open only a local view of an existing, authenticated Host PTY.
            // This never starts a Shell, Agent or new provider Session.
            self.select_terminal(notice.session_id.clone(), cx);
            self.sync_mixed_tabs(cx);
        }
        // Plain Terminal rows use exactly the same workspace navigation,
        // without treating a shell as an Agent notification/history target.
        if source == AgentNavigationSource::Sidebar && notice.agent_type == "terminal" {
            if let Some(identity) = self
                .terminals
                .tabs
                .iter()
                .enumerate()
                .find(|(_, tab)| {
                    tab.handle == notice.session_id
                        && tab.workspace_id == notice.workspace_id
                        && tab.tab_id == notice.tab_id
                })
                .and_then(|(index, _)| self.terminals.context_target_at(index))
                .map(WorkbenchTabIdentity::Host)
            {
                self.agent_navigation.reset_retries();
                self.focus_mixed_tab(&identity, window, cx);
                self.global_agent_maximized = false;
                cx.notify();
            } else {
                self.agent_navigation.cancel();
                self.terminals.status = "Terminal Tab no longer available".into();
                cx.notify();
            }
            return;
        }
        let target = validated_agent_navigation_pane_target(
            &notice,
            &self.terminals.sessions,
            &self.mixed_tabs,
            &self.mixed_panes,
        );
        if let Some((id, _pane)) = target {
            let from_history = source == AgentNavigationSource::History;
            self.agent_navigation.reset_retries();
            self.focus_mixed_tab(&id, window, cx);
            let original_pane_active = [PaneSlot::Primary, PaneSlot::Secondary]
                .into_iter()
                .any(|pane| self.mixed_panes.active_in(pane) == Some(&id));
            let selected_exact = exact_navigation_focus_matches(
                &notice,
                self.terminals.active().and_then(|tab| {
                    self.terminals
                        .sessions
                        .iter()
                        .find(|session| session.handle == tab.handle)
                }),
                original_pane_active,
            );
            if selected_exact {
                // Close the fullscreen Dashboard only after the exact Host
                // Session and original Pane/Tab were successfully selected.
                // Failed navigation must preserve the user's Agent cards or
                // historical search results for safe retry and diagnosis.
                if self.global_agent_maximized {
                    self.global_agent_maximized = false;
                }
                if from_history {
                    self.global_agent_history_open = false;
                    self.global_agent_history_status =
                        "Opened original verified Agent Tab; no Agent started".into();
                }
                cx.notify();
            } else {
                self.terminals.status =
                    "Agent Host Tab could not be focused; history results preserved".into();
                cx.notify();
            }
        } else {
            self.agent_navigation.cancel();
            self.terminals.status = "Agent Host tab is no longer available".into();
            cx.notify();
        }
    }
}
