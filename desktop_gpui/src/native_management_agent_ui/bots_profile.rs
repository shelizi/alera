use super::*;

impl NativeManagementPanel {
    pub(super) fn render_bot_profile(
        &self,
        bot: &BotProfile,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let t = |source| bot_text(self.locale, source);
        let locked = self.bots.busy || !self.current_bots_owner() || self.bots.creation.is_some();
        let id = bot.id.clone();
        let edit_id = id.clone();
        let archive = BotEdit::Archive(id.clone());
        let unarchive = BotEdit::Unarchive(id.clone());
        let link_bot = id.clone();
        let new_bot = id.clone();
        let action_locked = locked || bot.archived;
        let mut actions_row = div().flex().flex_wrap().gap_1();
        if bot.archived {
            actions_row = actions_row.child(
                bot_button(format!("bots-restore-{}", bot.id), t("Restore Bot"), locked)
                    .on_click(cx.listener(move |view, _, _, cx| {
                        view.edit_bot(unarchive.clone(), cx)
                    })),
            );
        } else {
            actions_row = actions_row
                .child(
                    bot_button(format!("bots-edit-{id}"), t("Edit"), locked).on_click(
                        cx.listener(move |view, _, _, cx| {
                            view.begin_bot_edit(Some(edit_id.clone()), cx)
                        }),
                    ),
                )
                .child(
                    bot_button(format!("bots-archive-{}", bot.id), t("Archive Bot"), locked)
                        .on_click(cx.listener(move |view, _, _, cx| {
                            view.edit_bot(archive.clone(), cx)
                        })),
                )
                .child(
                    bot_button(
                        format!("bots-choose-session-{}", bot.id),
                        t("Link Existing Session"),
                        locked,
                    )
                    .on_click(cx.listener(move |view, _, _, cx| {
                        view.begin_bot_picker(BotPicker::Link(link_bot.clone()), cx)
                    })),
                )
                .child(
                    bot_button(
                        format!("bots-new-session-{}", bot.id),
                        t("New Session"),
                        locked,
                    )
                    .on_click(cx.listener(move |view, _, _, cx| {
                        view.begin_bot_picker(
                            BotPicker::Provider(new_bot.clone(), Vec::new()),
                            cx,
                        )
                    })),
                );
        }
        let mut card = div()
            .id(format!("bot-profile-{id}"))
            .p_2()
            .flex()
            .flex_col()
            .gap_1()
            .border_1()
            .border_color(rgb(BORDER))
            .child(
                div()
                    .text_sm()
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .truncate()
                    .child(bot.name.clone()),
            )
            .when(!bot.purpose.is_empty(), |card| {
                card.child(
                    div()
                        .text_xs()
                        .text_color(rgb(MUTED))
                        .child(bot.purpose.clone()),
                )
            })
            .child(actions_row);
        for id in &bot.session_ids {
            let verified = self.bots.sessions.iter().find(|session| &session.id == id);
            let label = verified
                .map(session_label)
                .unwrap_or_else(|| t("Unverified Host session"));
            let (bot_id, open_id, choose_id) = (bot.id.clone(), id.clone(), id.clone());
            let is_home = bot.home_session_id.as_ref() == Some(id);
            let change_home = BotEdit::SetHome {
                bot: bot.id.clone(),
                session: (!is_home).then(|| id.clone()),
            };
            let unlink = BotEdit::Unlink {
                bot: bot.id.clone(),
                session: id.clone(),
            };
            let mut row = div()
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
                        format!("bots-open-{id}"),
                        label,
                        action_locked || verified.is_none(),
                    )
                    .on_click(cx.listener(move |view, _, _, cx| {
                        if view.current_bots_owner()
                            && valid_session_id(&open_id)
                            && view.bots.sessions.iter().any(|row| row.id == open_id)
                        {
                            view.list_due = true;
                            view.history_due = true;
                            view.select_with_policy(Some(open_id.clone()), true, cx);
                        }
                    })),
                );
            let mut actions = div()
                .flex()
                .gap_1()
                .flex_wrap()
                .child(
                    bot_button(
                        format!("bots-home-{id}"),
                        t(if is_home {
                            "Clear Home Chat"
                        } else {
                            "Set Home Chat"
                        }),
                        action_locked || (!is_home && verified.is_none()),
                    )
                    .on_click(
                        cx.listener(move |view, _, _, cx| view.edit_bot(change_home.clone(), cx)),
                    ),
                )
                .child(
                    bot_button(
                        format!("bots-save-target-{id}"),
                        t("Choose Worktree"),
                        action_locked || verified.is_none(),
                    )
                    .on_click(cx.listener(move |view, _, _, cx| {
                        view.begin_bot_picker(
                            BotPicker::Worktree(bot_id.clone(), choose_id.clone()),
                            cx,
                        )
                    })),
                )
                .when(verified.is_none(), |row| {
                    row.child(
                        div()
                            .text_xs()
                            .text_color(rgb(MUTED))
                            .child(t("Unverified links are not opened. Refresh to check the Host.")),
                    )
                })
                .child(
                    bot_button(format!("bots-unlink-{id}"), t("Unlink"), action_locked)
                        .when(verified.is_none(), |button| {
                            button.tooltip(t("Remove Unverified Link"))
                        })
                        .on_click(
                            cx.listener(move |view, _, _, cx| view.edit_bot(unlink.clone(), cx)),
                        ),
                );
            if let Some(target) = bot.worktrees_by_session.get(id).cloned() {
                let clear = BotEdit::SetWorktree {
                    bot: bot.id.clone(),
                    session: id.clone(),
                    target: None,
                };
                actions = actions
                    .child(
                        bot_button(
                            format!("bots-follow-target-{id}"),
                            t("Go to Worktree"),
                            action_locked || verified.is_none(),
                        )
                        .on_click(cx.listener(move |view, _, _, cx| {
                            view.go_to_bot_worktree(target.clone(), cx)
                        })),
                    )
                    .child(
                        bot_button(
                            format!("bots-clear-target-{id}"),
                            t("Clear Worktree"),
                            action_locked,
                        )
                        .on_click(
                            cx.listener(move |view, _, _, cx| view.edit_bot(clear.clone(), cx)),
                        ),
                    );
            }
            row = row.child(actions);
            card = card.child(row);
        }
        card
    }
}
