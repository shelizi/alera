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
        let mut rows = div()
            .id("native-bot-index-rows")
            .flex()
            .flex_col()
            .min_h_0()
            .gap_1()
            .overflow_y_scroll()
            .when(wide, |rows| rows.flex_1())
            .when(!wide, |rows| rows.max_h(px(156.)));
        let shown = list_bots(
            &self.bots.profiles,
            &self.bots.sessions,
            self.bots.sort,
            "",
            self.bots.show_archived,
        );
        let empty = shown.is_empty();
        for bot in shown {
            let selected = self.bots.selected_bot.as_ref() == Some(&bot.id);
            let (open, detail) = (bot.id.clone(), bot.id.clone());
            let presence = bot.presence(&self.bots.sessions);
            let note = if bot.archived {
                Some("Archived")
            } else {
                presence_label(presence)
            };
            rows = rows.child(
                div()
                    .id(gpui::SharedString::from(format!(
                        "native-bot-index-row-{}",
                        bot.id
                    )))
                    .flex()
                    .items_center()
                    .gap_1()
                    .px_1()
                    .py_1()
                    .rounded_md()
                    .cursor_pointer()
                    .hover(|row| row.bg(rgb(ELEVATED)))
                    .when(selected, |row| row.bg(rgb(ACTIVE)))
                    .on_click(cx.listener(move |panel, _, _, cx| {
                        panel.run_bot_command(BotCommand::Open(open.clone()), cx)
                    }))
                    .child(bot_picture(bot.avatar.as_deref(), presence))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(div().truncate().child(bot.name.clone()))
                            .when_some(note, |cell, note| {
                                cell.child(div().text_xs().text_color(rgb(MUTED)).child(t(note)))
                            }),
                    )
                    .child(
                        icon_button(
                            format!("native-bot-index-details-{}", bot.id),
                            UiIcon::Settings,
                            &t("Bot Details"),
                            false,
                        )
                        .disabled(locked)
                        .on_click(cx.listener(move |panel, _, _, cx| {
                            cx.stop_propagation();
                            panel.run_bot_command(BotCommand::Details(detail.clone()), cx)
                        })),
                    ),
            );
        }
        if self.bots.ready && empty {
            rows = rows.child(
                div()
                    .text_xs()
                    .px_1()
                    .text_color(rgb(MUTED))
                    .child(t("No active Bots.")),
            );
        }
        let has_archived = self.bots.profiles.iter().any(|bot| bot.archived);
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
                        icon_button("bots-reload", UiIcon::Refresh, &t("Refresh Bots"), false)
                            .disabled(self.bots.busy)
                            .on_click(cx.listener(|panel, _, _, cx| panel.refresh_bots(cx))),
                    )
                    .child(
                        icon_button("bots-new", UiIcon::Add, &t("New Bot"), false)
                            .disabled(locked)
                            .on_click(cx.listener(|panel, _, _, cx| {
                                panel.run_bot_command(BotCommand::Create(None), cx)
                            })),
                    ),
            )
            .when(has_archived, |pane| {
                pane.child(
                    bot_button(
                        "bots-toggle-archived",
                        t(if self.bots.show_archived {
                            "Hide Archived"
                        } else {
                            "Show Archived"
                        }),
                        false,
                    )
                    .on_click(cx.listener(|panel, _, _, cx| {
                        panel.run_bot_command(BotCommand::ToggleArchived, cx)
                    })),
                )
            })
            .child(rows)
    }
}
