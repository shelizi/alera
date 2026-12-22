//! Compact Bot index and direct Home Chat navigation inside the dock.
use super::*;

impl NativeManagementPanel {
    pub(super) fn render_bot_index(
        &self,
        wide: bool,
        locked: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let t = |source| bot_text(self.locale, source);
        let row_locked = locked || self.bots.editor.is_some() || self.bots.picker.is_some();
        let mut rows = div()
            .id("native-bot-index-rows")
            .flex()
            .flex_col()
            .min_h_0()
            .gap_1()
            .overflow_y_scroll()
            .when(wide, |rows| rows.flex_1())
            .when(!wide, |rows| rows.max_h(px(156.)));
        let has_archived = self.bots.profiles.iter().any(|bot| bot.archived);
        let visible_count = self
            .bots
            .profiles
            .iter()
            .filter(|bot| self.bots.show_archived || !bot.archived)
            .count();
        for bot in self
            .bots
            .profiles
            .iter()
            .filter(|bot| self.bots.show_archived || !bot.archived)
        {
            let selected = self.bots.selected_bot.as_ref() == Some(&bot.id);
            let open = bot.id.clone();
            let detail = bot.id.clone();
            let title = bot.name.clone();
            let home_status = if bot.archived {
                "Archived"
            } else if bot.active_home(&self.bots.sessions).is_some() {
                "Home Chat"
            } else if bot.home_session_id.is_some() {
                "Home Chat unavailable"
            } else {
                "No Home Chat"
            };
            rows = rows.child(
                div()
                    .id(format!("native-bot-index-row-{}", bot.id))
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap_1()
                    .px_1()
                    .py_1()
                    .rounded_md()
                    .border_1()
                    .border_color(rgb(if selected { BORDER_ACTIVE } else { BORDER }))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .items_start()
                            .child(
                                Button::new(format!("native-bot-index-open-{}", bot.id))
                                    .small()
                                    .ghost()
                                    .child(icon(UiIcon::Bot, 14.0, TEXT))
                                    .label(title)
                                    .disabled(row_locked)
                                    .on_click(cx.listener(move |panel, _, _, cx| {
                                        panel.select_bot_row(&open, true, cx)
                                    })),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .px_1()
                                    .text_color(rgb(MUTED))
                                    .child(t(home_status)),
                            ),
                    )
                    .child(
                        icon_button(
                            format!("native-bot-index-details-{}", bot.id),
                            UiIcon::Settings,
                            &t("Bot Details"),
                            selected,
                        )
                        .disabled(row_locked)
                        .on_click(cx.listener(move |panel, _, _, cx| {
                            panel.select_bot_row(&detail, false, cx)
                        })),
                    ),
            );
        }
        if self.bots.ready && visible_count == 0 {
            rows = rows.child(
                div()
                    .text_xs()
                    .px_1()
                    .text_color(rgb(MUTED))
                    .child(t("No active Bots.")),
            );
        }
        div()
            .id("native-bot-index")
            .flex()
            .flex_col()
            .flex_shrink_0()
            .gap_1()
            .p_2()
            .border_color(rgb(BORDER))
            .when(wide, |pane| pane.w(px(217.)).min_h_0().border_r_1())
            .when(!wide, |pane| pane.border_b_1())
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap_1()
                    .child(
                        div()
                            .flex_1()
                            .text_xs()
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .text_color(rgb(MUTED))
                            .child(t("Bots")),
                    )
                    .child(
                        icon_button(
                            "bots-reload",
                            UiIcon::Refresh,
                            &t("Refresh Bots"),
                            self.bots.busy,
                        )
                        .disabled(self.bots.busy || self.bots.creation.is_some())
                        .on_click(cx.listener(|panel, _, _, cx| panel.refresh_bots(cx))),
                    )
                    .child(
                        icon_button("bots-new", UiIcon::Add, &t("New Bot"), false)
                            .disabled(row_locked)
                            .on_click(
                                cx.listener(|panel, _, _, cx| panel.begin_bot_edit(None, cx)),
                            ),
                    ),
            )
            .when(has_archived || self.bots.show_archived, |pane| {
                pane.child(
                    bot_button(
                        "bots-toggle-archived",
                        t(if self.bots.show_archived {
                            "Hide Archived"
                        } else {
                            "Show Archived"
                        }),
                        row_locked,
                    )
                    .on_click(cx.listener(|panel, _, _, cx| {
                        panel.bots.show_archived = !panel.bots.show_archived;
                        if !panel.bots.show_archived
                            && panel.bots.selected_bot.as_ref().is_some_and(|id| {
                                panel
                                    .bots
                                    .profiles
                                    .iter()
                                    .any(|bot| &bot.id == id && bot.archived)
                            })
                        {
                            panel.bots.selected_bot = None;
                        }
                        cx.notify();
                    })),
                )
            })
            .child(rows)
    }
}
