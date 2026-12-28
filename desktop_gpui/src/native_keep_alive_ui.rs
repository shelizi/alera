//! Reuse Classic's actual keepawake guard, rather than merely saving a flag.
use super::*;

impl Workbench {
    pub(super) fn restore_keep_alive(&mut self, cx: &mut Context<Self>) {
        if self.native_settings.keep_alive_enabled {
            self.apply_keep_alive(true, false, cx);
        }
    }

    fn apply_keep_alive(&mut self, next: bool, persist: bool, cx: &mut Context<Self>) {
        if self.keep_alive_busy { return; }
        let Some(store) = self.native_settings_store.clone() else { return; };
        let previous = self.native_settings.keep_alive_enabled;
        let was_active = self.keep_alive_active;
        // Agents at work can hold the same guard; turning the manual choice
        // off must not release it for them.
        let agents = self.agents_settings_ui.awake_active;
        let wanted = next || agents;
        self.keep_alive_busy = true;
        self.keep_alive_status = "Applying sleep prevention…".into();
        cx.notify();
        cx.spawn(async move |owner, cx| {
            let result = cx.background_spawn(async move {
                let status = crate::keep_alive_backend::set_keep_alive(wanted);
                if status.active != wanted || status.error.is_some() {
                    return (status.active, Err(status.error.unwrap_or_else(|| "Sleep prevention unavailable".into())));
                }
                if persist {
                    if let Err(error) = store.compare_and_set_keep_alive(previous, next) {
                        let restored = crate::keep_alive_backend::set_keep_alive(was_active || agents);
                        return (restored.active && was_active, Err(error.to_string()));
                    }
                }
                (status.active && next, Ok(()))
            }).await;
            let _ = owner.update(cx, |view, cx| {
                view.keep_alive_busy = false;
                view.keep_alive_active = result.0;
                match result.1 {
                    Ok(()) => {
                        view.native_settings.keep_alive_enabled = next;
                        view.keep_alive_status = if next {
                            "System and display sleep prevention active.".into()
                        } else { "Sleep prevention off.".into() };
                    }
                    Err(error) => {
                        view.show_toast(
                            alera_gpui_desktop::workbench_toast::ToastTone::Error,
                            format!("{} {error}", tr(view.settings_menu_locale, "Could not keep this computer awake.")),
                            cx,
                        );
                        view.keep_alive_status = format!("Keep-awake not applied: {error}");
                    }
                }
                cx.notify();
            });
        }).detach();
    }

    pub(super) fn render_keep_alive_chip(&self, cx: &mut Context<Self>) -> gpui::AnyElement {
        let locale = self.settings_menu_locale;
        let enabled = self.native_settings.keep_alive_enabled;
        let active = self.keep_alive_active;
        let has_error = !active && self.keep_alive_status.starts_with("Keep-awake not applied");
        let color = if has_error {
            AGENT_WAITING
        } else if active || enabled {
            AGENT_DONE
        } else {
            MUTED
        };
        let tooltip = if has_error {
            self.keep_alive_status.trim_start_matches("Keep-awake not applied: ").to_owned()
        } else if active || enabled {
            tr(self.settings_menu_locale, "Keeping this computer and display awake")
        } else {
            tr(self.settings_menu_locale, "Keep this computer and display awake")
        };
        // apply_keep_alive ignores a click while busy, so the chip does not
        // flash its disabled look for every toggle.
        let ready = self.native_settings_store.is_some();
        gpui_kit::component::button::Button::new("keep-alive-chip")
            .ghost()
            .compact()
            .rounded(px(0.0))
            .h(px(STATUS_BAR_HEIGHT))
            .flex_shrink_0()
            .px(px(8.0))
            .py_0()
            .border_l_1()
            .border_color(rgb(BORDER))
            .disabled(!ready)
            .tooltip(tooltip)
            .accessibility_label(tr(locale, "Keep Alive"))
            .on_click(cx.listener(move |view, _, _, cx| {
                view.apply_keep_alive(!enabled, true, cx);
            }))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.0))
                    .whitespace_nowrap()
                    .child(icon(UiIcon::Coffee, 13.0, color))
                    .child(
                        div()
                            .font_family("JetBrains Mono")
                            .text_size(px(10.0))
                            .text_color(rgb(color))
                            .child(tr(locale, "Keep Alive")),
                    ),
            )
            .into_any_element()
    }

    pub(super) fn render_keep_alive_setting(&self, cx: &mut Context<Self>) -> gpui::AnyElement {
        let ready = self.native_settings_store.is_some() && !self.keep_alive_busy;
        let locale = self.settings_menu_locale;
        let failed = self.keep_alive_status.starts_with("Keep-awake not applied");
        native_settings_row::setting_switch_row(
            "keep-awake-toggle",
            tr(locale, "Keep Computer Awake"),
            tr(locale, "Prevents idle sleep and display sleep while Alera is running. Closing the lid still follows this device's power settings."),
            self.native_settings.keep_alive_enabled,
            ready,
            cx.listener(|view, next: &bool, _, cx| {
                if view.settings_section.as_deref() == Some("application") {
                    view.apply_keep_alive(*next, true, cx);
                }
            }),
        )
        .when(failed, |row| {
            row.child(native_settings_row::setting_note(tr(
                locale,
                "Could not keep this computer awake.",
            )))
        })
        .into_any_element()
    }
}
