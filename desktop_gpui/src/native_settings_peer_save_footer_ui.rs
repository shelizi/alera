//! The save bar below the Other Computers page while something is not saved.
use super::*;
use crate::native_settings_row::setting_text;
use gpui_kit::component::Disableable as _;

impl Workbench {
    pub(super) fn peer_unsaved(&self, cx: &App) -> bool {
        let state = &self.peer_access_ui;
        let Some(draft) = state.draft.as_ref() else {
            return false;
        };
        state.is_dirty()
            || state.max_concurrent_input.read(cx).query().trim()
                != draft.max_concurrent.to_string()
            || state.daily_limit_input.read(cx).query().trim() != draft.daily_limit.to_string()
    }

    pub(crate) fn render_peer_save_footer(
        &self,
        section: &str,
        cx: &mut Context<Self>,
    ) -> Option<gpui::AnyElement> {
        let state = &self.peer_access_ui;
        if section != "peerAccess" || !self.peer_unsaved(cx) {
            return None;
        }
        let locale = self.settings_menu_locale;
        let ready = !state.busy;
        let asking = state
            .pending_active_work
            .as_ref()
            .filter(|pending| matches!(pending, PendingActiveWork::SaveDraft));
        let discard = native_components::action_button(
            "peer-discard",
            tr(locale, "Discard Changes"),
            false,
            false,
        )
        .disabled(!ready)
        .on_click(cx.listener(|view, _, _, cx| {
            if let Some(snapshot) = view.peer_access_ui.snapshot.clone() {
                view.peer_access_ui.install_snapshot(snapshot, true, cx);
                view.peer_access_ui.error_message.clear();
                view.peer_access_ui.pending_active_work = None;
                cx.notify();
            }
        }));
        let save = native_components::action_button(
            "peer-save",
            tr(locale, if ready { "Save Changes" } else { "Saving..." }),
            true,
            false,
        )
        .disabled(!ready)
        .on_click(cx.listener(|view, _, _, cx| view.request_peer_save(cx)));
        let bar = div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap_2()
            .px_4()
            .py_2()
            .child(div().flex_1().min_w_0().child(setting_text(
                tr(locale, "Unsaved changes"),
                state.error_message.clone(),
            )))
            .child(discard)
            .child(save);
        let footer = div()
            .flex_shrink_0()
            .flex()
            .flex_col()
            .border_t_1()
            .border_color(rgb(BORDER))
            .children(asking.map(|pending| self.render_peer_active_work_prompt(pending, cx)))
            .child(bar);
        Some(footer.into_any_element())
    }
}
