//! Details of one Bot: who it is, its actions and its own chats.
use super::menu::{bot_menu_items, chat_menu_items, BotMenuItem};
use super::*;

impl NativeManagementPanel {
    fn bot_actions(&self, key: &str, items: Vec<BotMenuItem>, cx: &mut Context<Self>) -> gpui::Div {
        let locked = self.bots.busy || !self.current_bots_owner();
        let mut actions = div().flex().flex_wrap().gap_1();
        for (label, command) in items.into_iter().flatten() {
            if matches!(command, BotCommand::Details(_)) {
                continue;
            }
            actions = actions.child(
                bot_button(
                    format!("bots-{key}-{label}"),
                    bot_text(self.locale, label),
                    locked,
                )
                .on_click(
                    cx.listener(move |view, _, _, cx| view.run_bot_command(command.clone(), cx)),
                ),
            );
        }
        actions
    }

    pub(super) fn render_bot_profile(
        &self,
        bot: &BotProfile,
        cx: &mut Context<Self>,
    ) -> gpui::Stateful<gpui::Div> {
        let t = |source| bot_text(self.locale, source);
        let leads = self.bots.lead.as_ref() == Some(&bot.id);
        let mut card = div()
            .id(gpui::SharedString::from(format!("bot-profile-{}", bot.id)))
            .flex()
            .flex_col()
            .gap_2()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(bot_picture(
                        bot.avatar.as_deref(),
                        bot.presence(&self.bots.sessions),
                    ))
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .child(bot.name.clone()),
                    ),
            )
            .when(!bot.purpose.is_empty(), |card| {
                card.child(
                    div()
                        .text_xs()
                        .text_color(rgb(MUTED))
                        .child(bot.purpose.clone()),
                )
            })
            .when(leads, |card| {
                card.child(
                    div()
                        .text_xs()
                        .text_color(rgb(MUTED))
                        .child(t("The lead of the group chat always stays.")),
                )
            })
            .child(self.bot_actions(
                &bot.id,
                bot_menu_items(bot, self.bots.work.get(&bot.id).map(|work| &**work), leads),
                cx,
            ));
        for chat in &bot.session_ids {
            let title = self.bot_chat_title(chat).unwrap_or_else(|| t("New Chat"));
            let is_home = bot.home() == Some(chat.as_str());
            let open = BotCommand::OpenChat(bot.id.clone(), chat.clone());
            card =
                card.child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_1()
                        .py_1()
                        .border_t_1()
                        .border_color(rgb(BORDER))
                        .when(is_home, |row| {
                            row.child(div().text_xs().text_color(rgb(MUTED)).child(t("Home Chat")))
                        })
                        .child(
                            bot_button(
                                format!("bots-open-{chat}"),
                                title,
                                self.bots.busy || bot.archived,
                            )
                            .on_click(cx.listener(
                                move |view, _, _, cx| view.run_bot_command(open.clone(), cx),
                            )),
                        )
                        .when(!bot.archived, |row| {
                            row.child(self.bot_actions(chat, chat_menu_items(bot, chat), cx))
                        }),
                );
        }
        card
    }
}
