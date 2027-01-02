//! Agents settings that belong to this device: the registered `alera`
//! command, agent executables, Git Bash and keeping the computer awake.
use super::*;
use crate::native_settings_row::{
    divided_rows,
    owned_listener, setting_note, setting_row, setting_switch_row, SettingTextField, CONTROL_WIDTH,
    WIDE_CONTROL_WIDTH,
};
use alera_core::agent_descriptor::AGENT_DESCRIPTORS;
use alera_gpui_desktop::cli_registration::{RegistrationState, RegistrationStatus};
use alera_gpui_desktop::terminal::{AgentActivityState, TerminalSession};
use alera_gpui_desktop::workbench_toast::ToastTone;

/// Key of the Git Bash row in [`AgentsSettingsUi::notes`].
const GIT_BASH: &str = "git-bash";
/// Key of the keep-awake row in [`AgentsSettingsUi::notes`].
const KEEP_AWAKE: &str = "keep-awake";
/// Shown outside Windows, where Alera also asks the device about the lid.
const KEEP_AWAKE_WITH_LID: &str = "Keeps this computer and display awake while agents are working. Alera also asks this device to stay awake when the lid is closed, subject to its power policy.";
/// A turn that has not reported for this long no longer counts as working.
const STALE_WORK_HOURS: i64 = 2;

#[derive(Default)]
pub(super) struct AgentsSettingsUi {
    registration: Option<RegistrationStatus>,
    registration_error: Option<String>,
    registration_busy: bool,
    path_busy: bool,
    /// Last rejected value of one path row, shown under that row.
    notes: std::collections::BTreeMap<String, String>,
    keep_awake_busy: bool,
    /// Agents currently hold the sleep guard.
    pub(super) awake_active: bool,
}

/// Whether any Agent is in the middle of a turn that is still reporting.
fn agents_are_working(sessions: &[TerminalSession], now: chrono::DateTime<chrono::Utc>) -> bool {
    sessions.iter().any(|session| {
        session.running
            && session.agent_state == Some(AgentActivityState::Working)
            && session
                .agent_updated_at
                .as_deref()
                .and_then(|raw| chrono::DateTime::parse_from_rfc3339(raw).ok())
                .is_none_or(|at| {
                    now.signed_duration_since(at) < chrono::Duration::hours(STALE_WORK_HOURS)
                })
    })
}

impl Workbench {
    pub(super) fn refresh_cli_registration(&mut self, register: bool, cx: &mut Context<Self>) {
        if self.agents_settings_ui.registration_busy {
            return;
        }
        let Some(bridge) = self
            .runtime_bridge
            .clone()
            .or_else(|| RuntimeCliBridge::discover().ok())
        else {
            self.agents_settings_ui.registration_error =
                Some(tr(self.settings_menu_locale, "The Alera CLI was not found."));
            cx.notify();
            return;
        };
        self.agents_settings_ui.registration_busy = true;
        cx.spawn(async move |owner, cx| {
            let result = cx
                .background_spawn(async move {
                    let registration = bridge.cli_registration();
                    if register { registration.register() } else { registration.status() }
                })
                .await;
            let _ = owner.update(cx, |view, cx| {
                let locale = view.settings_menu_locale;
                let ui = &mut view.agents_settings_ui;
                ui.registration_busy = false;
                match result {
                    Ok(status) => {
                        ui.registration = Some(status);
                        ui.registration_error = None;
                    }
                    Err(error) => {
                        let title = if register {
                            "Registration failed"
                        } else {
                            "Registration check failed"
                        };
                        ui.registration_error = Some(format!("{}: {error}", tr(locale, title)));
                    }
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    pub(super) fn render_cli_command_setting(
        &self,
        title: &str,
        detail: &str,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let locale = self.settings_menu_locale;
        let ui = &self.agents_settings_ui;
        let status = ui.registration.as_ref();
        let state = status.map(|status| status.state);
        let action = match state {
            Some(RegistrationState::Stale) => "Update",
            Some(RegistrationState::Installed) => "Registered",
            _ => "Register",
        };
        let color = match state {
            _ if ui.registration_error.is_some() => AGENT_WAITING,
            Some(RegistrationState::Conflict | RegistrationState::Unsupported) => AGENT_WAITING,
            Some(RegistrationState::Installed) if status.is_some_and(|s| s.on_path) => AGENT_DONE,
            _ => MUTED,
        };
        let summary = match (&ui.registration_error, status) {
            (Some(error), _) => error.clone(),
            (None, Some(status)) => tr(locale, status.summary()),
            (None, None) => tr(locale, "Checking registration..."),
        };
        let row_detail = status
            .filter(|_| ui.registration_error.is_none())
            .map(|status| {
                tr(locale, status.detail)
                    .replace("{path}", &status.path)
                    .replace("{other}", &status.other)
            });
        let controls = div()
            .flex()
            .flex_col()
            .items_end()
            .gap_2()
            .child(
                div()
                    .flex()
                    .gap_2()
                    .child(
                        native_components::action_button(
                            "cli-registration-refresh",
                            tr(locale, "Refresh"),
                            false,
                            false,
                        )
                        .disabled(ui.registration_busy)
                        .on_click(cx.listener(|view, _, _, cx| {
                            view.refresh_cli_registration(false, cx)
                        })),
                    )
                    .child(
                        native_components::action_button(
                            "cli-registration-install",
                            tr(locale, action),
                            true,
                            false,
                        )
                        .disabled(
                            ui.registration_busy || !status.is_some_and(|s| s.can_register()),
                        )
                        .on_click(cx.listener(|view, _, _, cx| {
                            view.refresh_cli_registration(true, cx)
                        })),
                    ),
            )
            .child(div().text_xs().text_color(rgb(color)).child(summary));
        setting_row(tr(locale, title), tr(locale, detail), WIDE_CONTROL_WIDTH, controls)
            .when_some(row_detail, |row, detail| row.child(setting_note(detail)))
            .into_any_element()
    }

    /// `None` as the adapter saves the Git Bash path.
    fn save_agent_device_path(
        &mut self,
        agent: Option<&'static str>,
        raw: String,
        cx: &mut Context<Self>,
    ) {
        let locale = self.settings_menu_locale;
        let Some(store) = self.native_settings_store.clone() else { return };
        if self.agents_settings_ui.path_busy {
            return;
        }
        let key = agent.unwrap_or(GIT_BASH).to_owned();
        let next = Some(raw.trim().to_owned()).filter(|path| !path.is_empty());
        let expected = match agent {
            Some(id) => self.native_settings.agent_executable_paths.get(id).cloned(),
            None => self.native_settings.git_bash_executable_path.clone(),
        };
        let bridge = self.runtime_bridge.clone();
        self.agents_settings_ui.path_busy = true;
        self.agents_settings_ui.notes.remove(&key);
        cx.spawn(async move |owner, cx| {
            let result = cx
                .background_spawn(async move {
                    let Some(id) = agent else {
                        return store.compare_and_set_git_bash(expected.as_deref(), next.as_deref());
                    };
                    let saved = store.compare_and_set_agent_executable_path(
                        id,
                        expected.as_deref(),
                        next.as_deref(),
                    )?;
                    // The local value is already saved. An offline Host reads
                    // the same list when settings next connect.
                    if let Some(bridge) = bridge.or_else(|| RuntimeCliBridge::discover().ok()) {
                        let _ = bridge.publish_agent_executables(&saved.agent_executable_paths);
                    }
                    Ok(saved)
                })
                .await;
            let _ = owner.update(cx, |view, cx| {
                view.agents_settings_ui.path_busy = false;
                match result {
                    Ok(saved) => {
                        view.native_settings = saved;
                        view.show_toast(ToastTone::Success, tr(locale, "Executable path saved"), cx);
                        if agent.is_some() {
                            // A scan started with the old path must not win.
                            view.installed_agent_clis_loading = false;
                            view.installed_agent_clis_request =
                                view.installed_agent_clis_request.wrapping_add(1);
                            view.refresh_installed_agent_clis(cx);
                        }
                    }
                    Err(error) => {
                        view.agents_settings_ui
                            .notes
                            .insert(key, tr(locale, &error.to_string()));
                    }
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn render_agent_device_path(
        &self,
        agent: Option<&'static str>,
        title: String,
        detail: String,
        hint: &'static str,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let saved = match agent {
            Some(id) => self.native_settings.agent_executable_paths.get(id).cloned(),
            None => self.native_settings.git_bash_executable_path.clone(),
        };
        let key = agent.unwrap_or(GIT_BASH);
        setting_row(
            title,
            detail,
            CONTROL_WIDTH,
            SettingTextField::new(
                format!("agent-executable-{key}"),
                saved.unwrap_or_default(),
                hint,
                self.native_settings_store.is_some() && !self.agents_settings_ui.path_busy,
                owned_listener(cx, move |view, raw: String, _, cx| {
                    view.save_agent_device_path(agent, raw, cx)
                }),
            ),
        )
        .when_some(self.agents_settings_ui.notes.get(key).cloned(), |row, note| {
            row.child(div().text_xs().text_color(rgb(AGENT_WAITING)).child(note))
        })
        .into_any_element()
    }

    pub(super) fn render_agent_executables_setting(
        &self,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let locale = self.settings_menu_locale;
        let rows: Vec<gpui::AnyElement> = AGENT_DESCRIPTORS
            .iter()
            .map(|agent| {
                self.render_agent_device_path(
                    Some(agent.id),
                    tr(locale, "{agent} Executable").replace("{agent}", agent.display_name),
                    tr(locale, "Full path to the {agent} executable. Default: {command}")
                        .replace("{agent}", agent.display_name)
                        .replace("{command}", agent.default_command),
                    agent.default_command,
                    cx,
                )
            })
            .collect();
        divided_rows(rows).into_any_element()
    }

    pub(super) fn render_git_bash_setting(
        &self,
        title: &str,
        detail: &str,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let locale = self.settings_menu_locale;
        self.render_agent_device_path(
            None,
            tr(locale, title),
            tr(locale, detail),
            r"C:\Program Files\Git\git-bash.exe",
            cx,
        )
    }

    pub(super) fn render_agent_keep_awake_setting(
        &self,
        title: &str,
        detail: &str,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let locale = self.settings_menu_locale;
        let detail = if cfg!(windows) { detail } else { KEEP_AWAKE_WITH_LID };
        setting_switch_row(
            "agent-keep-awake",
            tr(locale, title),
            tr(locale, detail),
            self.native_settings.keep_awake_while_agents_work,
            self.native_settings_store.is_some() && !self.agents_settings_ui.keep_awake_busy,
            cx.listener(|view, next: &bool, _, cx| view.change_agent_keep_awake(*next, cx)),
        )
        .when_some(
            self.agents_settings_ui.notes.get(KEEP_AWAKE).cloned(),
            |row, note| row.child(setting_note(note)),
        )
        .into_any_element()
    }

    fn change_agent_keep_awake(&mut self, next: bool, cx: &mut Context<Self>) {
        let expected = self.native_settings.keep_awake_while_agents_work;
        let Some(store) = self.native_settings_store.clone() else { return };
        if self.agents_settings_ui.keep_awake_busy || next == expected {
            return;
        }
        self.agents_settings_ui.keep_awake_busy = true;
        cx.spawn(async move |owner, cx| {
            let result = cx
                .background_spawn(async move {
                    store.compare_and_set_agent_keep_awake(expected, next)
                })
                .await;
            let _ = owner.update(cx, |view, cx| {
                view.agents_settings_ui.keep_awake_busy = false;
                match result {
                    Ok(saved) => {
                        view.native_settings = saved;
                        view.sync_agent_awake(cx);
                    }
                    Err(error) => view.show_toast(ToastTone::Error, error.to_string(), cx),
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    /// Hold or release the sleep guard as Agents start and finish. The manual
    /// Keep Alive choice keeps its own state and wins while it is on.
    pub(super) fn sync_agent_awake(&mut self, cx: &mut Context<Self>) {
        let wanted = self.native_settings.keep_awake_while_agents_work
            && !self.terminals.session_list_is_stale()
            && agents_are_working(&self.terminals.sessions, chrono::Utc::now());
        // A manual change in progress finishes first; the next status
        // refresh comes back here.
        if wanted == self.agents_settings_ui.awake_active || self.keep_alive_busy {
            return;
        }
        self.keep_alive_busy = true;
        let hold = wanted || self.native_settings.keep_alive_enabled;
        cx.spawn(async move |owner, cx| {
            let status = cx
                .background_spawn(async move { crate::keep_alive_backend::set_keep_alive(hold) })
                .await;
            let _ = owner.update(cx, |view, cx| {
                view.keep_alive_busy = false;
                let ui = &mut view.agents_settings_ui;
                if status.active == hold {
                    ui.awake_active = wanted;
                    ui.notes.remove(KEEP_AWAKE);
                } else {
                    let title = tr(
                        view.settings_menu_locale,
                        "Could not keep this computer awake.",
                    );
                    let error = status.error.unwrap_or_default();
                    ui.notes.insert(KEEP_AWAKE.into(), format!("{title} {error}"));
                }
                cx.notify();
            });
        })
        .detach();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn session(state: AgentActivityState, updated: &str) -> TerminalSession {
        TerminalSession {
            handle: "pty".into(),
            workspace_id: "w".into(),
            tab_id: "t".into(),
            running: true,
            agent_type: Some("codex".into()),
            display_agent_type: None,
            agent_state: Some(state),
            interrupted: false,
            agent_state_started_at: None,
            agent_updated_at: Some(updated.into()),
            agent_context: None,
            builtin_mcp_status: None,
            shell_family: None,
            awaits_confirmation: false,
        }
    }

    #[test]
    fn only_recent_running_work_keeps_the_computer_awake() {
        let now = chrono::DateTime::parse_from_rfc3339("2026-01-01T12:00:00Z")
            .unwrap()
            .with_timezone(&chrono::Utc);
        let check = |session| agents_are_working(&[session], now);
        assert!(check(session(AgentActivityState::Working, "2026-01-01T11:00:00Z")));
        assert!(!check(session(AgentActivityState::Working, "2026-01-01T09:00:00Z")));
        assert!(!check(session(AgentActivityState::Waiting, "2026-01-01T11:59:00Z")));
        let mut stopped = session(AgentActivityState::Working, "2026-01-01T11:59:00Z");
        stopped.running = false;
        assert!(!check(stopped));
    }
}
