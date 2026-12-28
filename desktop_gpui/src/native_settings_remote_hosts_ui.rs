//! Remote Hosts page: SSH targets on the left, one editor on the right.
use super::*;
use crate::native_settings_resource_layout::{
    confirm_settings_action, detail_group, empty_state, field, master_detail, master_header,
    master_item,
};
use crate::native_settings_row::{setting_dropdown, setting_note, setting_row, CONTROL_WIDTH};
use gpui::SharedString;

fn bootstrap_label(status: &str) -> &'static str {
    match status {
        "planned" => "Planned",
        "installing" => "Installing",
        "installed" => "Installed",
        "failed" => "Failed",
        "cancelled" => "Cancelled",
        _ => "Not installed",
    }
}

fn target_address(row: &Value) -> String {
    let text = |key: &str| row[key].as_str().unwrap_or("?");
    format!("{}@{}:{}", text("username"), text("host"), row["port"])
}

impl Workbench {
    fn choose_remote_host(
        &mut self,
        id: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let state = &mut self.remote_hosts_ui;
        if state.selected.is_none() || !state.dirty(cx) {
            state.select(id, cx);
            state.status.clear();
            cx.notify();
            return;
        }
        let locale = self.settings_menu_locale;
        confirm_settings_action(
            tr(locale, "Discard Unsaved Changes?"),
            tr(locale, "The changes to this host have not been saved."),
            tr(locale, "Discard"),
            tr(locale, "Cancel"),
            true,
            move |view, _, cx| {
                view.remote_hosts_ui.select(id.clone(), cx);
                view.remote_hosts_ui.status.clear();
                cx.notify();
            },
            window,
            cx,
        );
    }

    fn confirm_remove_remote_host(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let locale = self.settings_menu_locale;
        let Some(row) = self.remote_hosts_ui.selected_row() else { return };
        let name = row["alias"].as_str().unwrap_or_default().to_owned();
        let id = self.remote_hosts_ui.selected.clone();
        confirm_settings_action(
            tr(locale, "Remove {name}").replace("{name}", &name),
            tr(locale, "The host is removed from this list. Files on the remote computer are not deleted."),
            tr(locale, "Remove"),
            tr(locale, "Cancel"),
            true,
            move |view, window, cx| {
                if view.remote_hosts_ui.selected == id {
                    view.remote_hosts_action("remove", window, cx);
                }
            },
            window,
            cx,
        );
    }

    pub(crate) fn render_remote_hosts(&self, cx: &mut Context<Self>) -> gpui::AnyElement {
        master_detail(self.render_remote_host_list(cx), self.render_remote_host_editor(cx))
    }

    fn render_remote_host_list(&self, cx: &mut Context<Self>) -> gpui::Div {
        let locale = self.settings_menu_locale;
        let state = &self.remote_hosts_ui;
        let ready = state.loaded && !state.busy;
        let rows = state
            .targets
            .iter()
            .enumerate()
            .filter_map(|(index, row)| {
                let id = row["id"].as_str()?.to_owned();
                let selected = state.selected.as_deref() == Some(id.as_str());
                Some(
                    master_item(
                        ("remote-host-row", index),
                        row["alias"].as_str().unwrap_or_default().to_owned(),
                        target_address(row),
                        selected,
                        ready,
                    )
                    .on_click(cx.listener(move |view, _, window, cx| {
                        view.choose_remote_host(Some(id.clone()), window, cx)
                    })),
                )
            })
            .collect::<Vec<_>>();
        let empty = state.loaded && rows.is_empty();
        let actions = div()
            .flex()
            .gap_1()
            .child(
                icon_button("remote-host-refresh", UiIcon::Refresh, tr(locale, "Refresh"), false)
                    .disabled(state.busy)
                    .on_click(cx.listener(|view, _, _, cx| view.refresh_remote_hosts(cx))),
            )
            .child(
                icon_button("remote-host-new", UiIcon::Add, tr(locale, "New Host"), false)
                    .disabled(!ready)
                    .on_click(cx.listener(|view, _, window, cx| {
                        view.choose_remote_host(None, window, cx)
                    })),
            );
        div()
            .flex()
            .flex_col()
            .gap_1()
            .child(master_header(tr(locale, "SSH Targets"), actions))
            .children(rows)
            .when(empty, |list| {
                list.child(empty_state(
                    tr(locale, "No remote hosts"),
                    tr(locale, "Add an SSH target to bootstrap a runtime."),
                ))
            })
    }

    fn render_remote_host_editor(&self, cx: &mut Context<Self>) -> gpui::Div {
        let locale = self.settings_menu_locale;
        let state = &self.remote_hosts_ui;
        let ready = state.loaded && !state.busy;
        let editable = ready && !state.installing();
        let text_row = |label: &str, input: &Entity<QuickOpenInput>| {
            setting_row(tr(locale, label), "", CONTROL_WIDTH, field(input)).into_any_element()
        };
        let mut auth = vec![
            ("agent".to_owned(), SharedString::from(tr(locale, "Agent"))),
            ("key".to_owned(), tr(locale, "Key").into()),
        ];
        // Password is kept for hosts that already use it, never newly chosen.
        if state.auth == "password" {
            auth.push(("password".to_owned(), tr(locale, "Password").into()));
        }
        let connection = detail_group(
            tr(locale, "Connection"),
            tr(locale, "SSH target used by the runtime host."),
            vec![
                text_row("Alias", &state.alias),
                text_row("Host", &state.host),
                text_row("Username", &state.username),
                text_row("Port", &state.port),
                setting_row(
                    tr(locale, "Authentication"),
                    "",
                    CONTROL_WIDTH,
                    setting_dropdown(
                        "remote-host-auth",
                        &state.auth,
                        auth,
                        editable,
                        cx.listener(|view, value: &str, _, cx| {
                            view.remote_hosts_ui.auth = value.to_owned();
                            view.remote_hosts_ui.plan = None;
                            cx.notify();
                        }),
                    ),
                )
                .into_any_element(),
            ],
        );
        let platforms = [
            ("", tr(locale, "Auto")),
            ("macos", "macOS".to_owned()),
            ("linux", "Linux".to_owned()),
            ("windows", "Windows".to_owned()),
        ]
        .map(|(value, label)| (value.to_owned(), SharedString::from(label)));
        let architectures = [
            ("", tr(locale, "Auto")),
            ("x64", "x64".to_owned()),
            ("arm64", "arm64".to_owned()),
        ]
        .map(|(value, label)| (value.to_owned(), SharedString::from(label)));
        let bootstrap = detail_group(
            tr(locale, "Runtime Bootstrap"),
            tr(locale, "Install the Alera runtime sidecar on this host."),
            vec![
                setting_row(
                    tr(locale, "Platform"),
                    "",
                    CONTROL_WIDTH,
                    setting_dropdown(
                        "remote-host-platform",
                        &state.platform,
                        platforms,
                        editable,
                        cx.listener(|view, value: &str, _, cx| {
                            view.remote_hosts_ui.platform = value.to_owned();
                            view.remote_hosts_ui.plan = None;
                            cx.notify();
                        }),
                    ),
                )
                .into_any_element(),
                setting_row(
                    tr(locale, "Architecture"),
                    "",
                    CONTROL_WIDTH,
                    setting_dropdown(
                        "remote-host-arch",
                        &state.arch,
                        architectures,
                        editable,
                        cx.listener(|view, value: &str, _, cx| {
                            view.remote_hosts_ui.arch = value.to_owned();
                            view.remote_hosts_ui.plan = None;
                            cx.notify();
                        }),
                    ),
                )
                .into_any_element(),
                text_row("Install Directory", &state.install_dir),
                self.render_remote_host_buttons(ready, editable, cx)
                    .into_any_element(),
            ],
        );
        div()
            .flex()
            .flex_col()
            .gap_4()
            .child(connection)
            .child(bootstrap)
            .children(state.plan.as_ref().map(|plan| self.render_remote_host_plan(plan)))
            .children(self.render_remote_host_status())
    }

    fn render_remote_host_buttons(
        &self,
        ready: bool,
        editable: bool,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let locale = self.settings_menu_locale;
        let state = &self.remote_hosts_ui;
        let selected = state.selected_row().is_some();
        let installable = editable && selected && state.auth != "password";
        let button = |action: &'static str, label: &str, primary: bool, enabled: bool| {
            native_components::action_button(
                SharedString::from(format!("remote-host-{action}")),
                tr(locale, label),
                primary,
                false,
            )
            .disabled(!enabled)
            .on_click(cx.listener(move |view, _, window, cx| {
                if action == "remove" {
                    view.confirm_remove_remote_host(window, cx);
                } else {
                    view.remote_hosts_action(action, window, cx);
                }
            }))
        };
        div()
            .p_4()
            .flex()
            .flex_wrap()
            .gap_2()
            .child(button("save", "Save", true, editable))
            .child(button("plan", "Plan", false, installable))
            .child(button("bootstrap", "Bootstrap", false, installable))
            .child(button("cancel", "Cancel", false, ready && state.installing()))
            .child(button("remove", "Remove", false, editable && selected))
    }

    fn render_remote_host_plan(&self, plan: &Value) -> gpui::AnyElement {
        let text = |key: &str| plan[key].as_str().unwrap_or("?").to_owned();
        let source = plan["artifactSource"].as_str().map_or_else(
            || text("trust"),
            |source| tr_message(self.settings_menu_locale, &format!("{} from {source}", text("trust"))),
        );
        let steps = plan["steps"].as_array().into_iter().flatten().filter_map(Value::as_str);
        let body = div()
            .p_4()
            .flex()
            .flex_col()
            .gap_1()
            .child(div().text_sm().child(source))
            .children(steps.map(|step| {
                div()
                    .flex()
                    .gap_2()
                    .child(setting_note("✓"))
                    .child(setting_note(step.to_owned()))
            }));
        detail_group(
            tr(self.settings_menu_locale, "Bootstrap Plan"),
            tr(self.settings_menu_locale, "{target} to {folder}")
                .replace("{target}", &format!("{} {}", text("platform"), text("arch")))
                .replace("{folder}", &text("installDir")),
            vec![body.into_any_element()],
        )
    }

    /// The last action's message, then what the Host reports for the target.
    fn render_remote_host_status(&self) -> Option<gpui::Div> {
        let locale = self.settings_menu_locale;
        let state = &self.remote_hosts_ui;
        let row = state
            .selected_row()
            .filter(|row| !matches!(row["bootstrapStatus"].as_str(), None | Some("notInstalled")));
        if state.status.is_empty() && row.is_none() {
            return None;
        }
        let mut panel = div().flex().flex_col().gap_1();
        if !state.status.is_empty() {
            panel = panel.child(setting_note(tr_message(locale, &state.status)));
        }
        if let Some(row) = row {
            let status = bootstrap_label(row["bootstrapStatus"].as_str().unwrap_or_default());
            let mut line = tr(locale, status);
            if let Some(version) = row["runtimeVersion"].as_str() {
                line = format!("{line} · {version}");
            }
            panel = panel.child(div().text_sm().child(line));
            if let Some(error) = row["lastError"].as_str() {
                panel = panel.child(
                    div()
                        .text_xs()
                        .text_color(rgb(AGENT_WAITING))
                        .child(tr_message(locale, &error)),
                );
            }
        }
        Some(panel)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn port_defaults_to_ssh_and_rejects_invalid_values() {
        assert_eq!(valid_port(""), Some(22));
        assert_eq!(valid_port(" 2222 "), Some(2222));
        assert_eq!(valid_port("0"), None);
        assert_eq!(valid_port("70000"), None);
    }

    #[test]
    fn target_rows_show_the_ssh_address() {
        let row = serde_json::json!({"username": "me", "host": "example", "port": 22});
        assert_eq!(target_address(&row), "me@example:22");
        assert_eq!(bootstrap_label("notInstalled"), "Not installed");
        assert_eq!(bootstrap_label("cancelled"), "Cancelled");
    }
}
