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
        self.keep_alive_busy = true;
        self.keep_alive_status = "Applying sleep prevention…".into();
        cx.notify();
        cx.spawn(async move |owner, cx| {
            let result = cx.background_spawn(async move {
                let status = crate::keep_alive_backend::set_keep_alive(next);
                if status.active != next || status.error.is_some() {
                    return (status.active, Err(status.error.unwrap_or_else(|| "Sleep prevention unavailable".into())));
                }
                if persist {
                    if let Err(error) = store.compare_and_set_keep_alive(previous, next) {
                        let restored = crate::keep_alive_backend::set_keep_alive(was_active);
                        return (restored.active, Err(error.to_string()));
                    }
                }
                (status.active, Ok(()))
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
                    Err(error) => view.keep_alive_status = format!("Keep-awake not applied: {error}"),
                }
                cx.notify();
            });
        }).detach();
    }

    pub(super) fn render_keep_alive_setting(&self, cx: &mut Context<Self>) -> gpui::AnyElement {
        let ready = self.native_settings_store.is_some() && !self.keep_alive_busy;
        let active = self.keep_alive_active;
        let enabled = self.native_settings.keep_alive_enabled;
        div().p_3().bg(rgb(PANEL)).flex().flex_col().gap_2()
            .child(div().flex().items_center().gap_2()
                .child(div().flex_1().text_sm().child(tr(self.settings_menu_locale, "Keep Computer Awake")))
                .child(native_components::compact_action("keep-awake-toggle", if enabled { "Disable" } else { "Enable" }, ready)
                    .on_click(cx.listener(move |view, _, _, cx| {
                        if view.settings_section.as_deref() == Some("application") {
                            view.apply_keep_alive(!enabled, true, cx);
                        }
                    }))))
            .child(div().text_xs().text_color(rgb(MUTED)).child("Prevents idle sleep and display sleep while Alera is running. Closing the lid follows the device power settings."))
            .child(div().text_xs().text_color(rgb(MUTED)).child(if self.keep_alive_status.is_empty() {
                if active { "Active".to_owned() } else { "Off".to_owned() }
            } else { self.keep_alive_status.clone() }))
            .into_any_element()
    }
}
