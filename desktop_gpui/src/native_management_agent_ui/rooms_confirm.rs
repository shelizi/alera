//! The buttons below a question of the group chat, and what is said once
//! nobody has to answer it any more.
use super::{
    rooms_accept::main_button,
    rooms_own_answer::{all_answered, is_answered},
    rooms_waiting::spot,
    selectable_text::selectable,
    *,
};
use alera_gpui_desktop::{
    management_bot_schedules::local_time,
    management_room_waiting::RoomQuestionEnd,
    management_rooms::{QuestionState, RoomMessage, RoomQuestions},
    native_i18n::tr,
};
use gpui_kit::component::button::Button;

/// Drawn both in the chat and in the list of what waits for the user.
pub(super) struct QuestionCard<'a> {
    pub message: &'a RoomMessage,
    pub asked: &'a RoomQuestions,
    pub chosen: &'a [BTreeSet<usize>],
    pub own: &'a [Option<String>],
    pub listed: bool,
}

impl QuestionCard<'_> {
    fn key(&self, part: &str) -> gpui::SharedString {
        format!("room-{part}-{}", self.message.id).into()
    }

    fn placed(&self, part: &str, button: Button) -> gpui::Div {
        let place = if self.listed { "list" } else { "chat" };
        let mark = spot(format!("{place}:{part}:{}", self.message.id));
        div()
            .relative()
            .flex_shrink_0()
            .child(button)
            .children(mark)
    }
}

impl NativeManagementPanel {
    /// What is confirmed is sent with one click, everything else with a
    /// button of its own. `next` is the page after this one, if any.
    pub(super) fn question_buttons(
        &self,
        card: &QuestionCard,
        next: Option<usize>,
        page: usize,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let id = card.message.id.clone();
        let free = !self.rooms.busy;
        // Agreeing to such a card is the press that sends its words.
        let sends = card.asked.sends_words();
        let confirms = card.asked.is_confirmation();
        let writes = confirms && card.own.iter().any(Option::is_some);
        let mut row = div().flex().flex_wrap().items_center().gap_2();
        if confirms && !writes {
            let decide = |option: usize| {
                let id = id.clone();
                cx.listener(move |panel: &mut Self, _: &gpui::ClickEvent, _, cx| {
                    panel.decide_in_room(&id, option, cx);
                })
            };
            let agree = match sends {
                true => tr(self.locale, "Send to Agent"),
                false => self.t("Agree"),
            };
            let agree = main_button(
                card.key("agree"),
                agree,
                UiIcon::Check,
                AGENT_WORKING,
                free,
                cx,
            );
            let refuse = Button::new(card.key("refuse"))
                .outline()
                .label(match sends {
                    true => tr(self.locale, "Don't Send"),
                    false => self.t("Don't"),
                })
                .disabled(!free)
                // The list has a tinted ground, on which other borders vanish.
                .border_color(gpui::Hsla::from(rgb(MUTED)).opacity(0.6))
                .h(px(28.));
            let agree = match sends {
                true => {
                    let id = id.clone();
                    agree.on_click(cx.listener(move |panel, _, _, cx| {
                        panel.send_to_agent(&id, cx);
                    }))
                }
                false => agree.on_click(decide(0)),
            };
            row = row
                .child(card.placed("agree", agree))
                .child(card.placed("refuse", refuse.on_click(decide(1))));
            if self.takes_own_answer(card.asked, 0) {
                let id = id.clone();
                let write = action(card.key("write"), self.t("Type an Answer"), free);
                let write = write.on_click(cx.listener(move |panel, _, window, cx| {
                    panel.choose_own_answer(&id, 0, window, cx);
                }));
                row = row.child(card.placed("write", write));
            }
        } else {
            let (part, label, glyph) = match next {
                Some(_) => ("next", "Next", UiIcon::ArrowRight),
                None => ("answer", "Send Answer", UiIcon::ArrowUp),
            };
            let ready = free
                && match next {
                    Some(_) => is_answered(card.chosen, card.own, page),
                    None => all_answered(card.chosen, card.own),
                };
            let send = main_button(
                card.key(part),
                self.t(label),
                glyph,
                AGENT_WORKING,
                ready,
                cx,
            );
            let to = id.clone();
            let send = send.on_click(cx.listener(move |panel, _, _, cx| match next {
                Some(page) => panel.show_question(&to, page, cx),
                None => panel.send_room_choices(&to, cx),
            }));
            row = row.child(card.placed(part, send));
            if writes {
                let id = id.clone();
                let back = action(card.key("write-back"), self.t("Back"), free);
                let back = back.on_click(cx.listener(move |panel, _, _, cx| {
                    panel.leave_own_answer(&id, 0);
                    cx.notify();
                }));
                row = row.child(card.placed("back", back));
            }
        }
        if card.asked.bot_creation.is_none() && self.can_dismiss(card.message) {
            let dismiss = action(card.key("dismiss"), self.t("Not Needed"), free)
                .text_color(rgb(MUTED))
                .on_click(cx.listener(move |panel, _, _, cx| panel.dismiss_question(&id, cx)));
            row = row.child(card.placed("dismiss", dismiss));
        }
        row
    }

    /// The two buttons of a confirmation once nobody can press them any more,
    /// so the card keeps its look. The chosen one is filled and has the tick.
    pub(super) fn confirm_answer(&self, card: &QuestionCard, cx: &gpui::App) -> gpui::Div {
        let row = div().flex().flex_wrap().items_center().gap_2();
        let options = card.asked.items.iter().flat_map(|item| &item.options);
        row.children(options.enumerate().map(|(at, (label, _))| {
            let key = card.key(&format!("settled-{at}"));
            let chosen = card.chosen.first().is_some_and(|set| set.contains(&at));
            let label = match (card.asked.sends_words(), at) {
                (true, 0) => tr(self.locale, "Send to Agent"),
                (true, _) => tr(self.locale, "Don't Send"),
                (false, _) => self.t(label),
            };
            let button = if chosen {
                main_button(key, label, UiIcon::Check, AGENT_WORKING, false, cx)
            } else {
                let button = Button::new(key).outline().label(label);
                button.disabled(true).h(px(28.))
            };
            let place = if card.listed { "list" } else { "chat" };
            let mark = spot(format!("{place}:choice:{}:0:{at}", card.message.id));
            let place = div().relative().flex_shrink_0();
            place.child(button).children(mark)
        }))
    }

    /// The first line of a question that takes no answer any more: that the
    /// user answered it, or why nobody has to. Each has a sign of its own, so
    /// they differ without their colors.
    pub(super) fn question_status(&self, asked: &RoomQuestions, key: String) -> gpui::Div {
        let answered = asked.was_answered();
        let glyph = match asked.state() {
            QuestionState::Answered => UiIcon::Success,
            QuestionState::Withdrawn => UiIcon::Reset,
            QuestionState::NotNeeded => UiIcon::Blocked,
            QuestionState::Replaced => UiIcon::Refresh,
            QuestionState::Terminal => UiIcon::Terminal,
            QuestionState::Waiting | QuestionState::Closed => UiIcon::Secure,
        };
        let color = if answered { AGENT_DONE } else { MUTED };
        // When the card sent it, which has no line of its own in the chat.
        let sent = asked.card_answer_id().and_then(|id| {
            let message = self.rooms.page_with(id).message(id)?;
            local_time(message.created_at.as_deref())
        });
        let words = match (answered, sent) {
            (true, Some(time)) => format!("{} · {time}", self.t("You answered")),
            (true, None) => self.t("You answered"),
            (false, _) => self.question_end(asked),
        };
        div()
            .flex()
            .items_start()
            .gap(px(6.))
            .text_xs()
            .text_color(rgb(color))
            .when(answered, |line| {
                line.font_weight(gpui::FontWeight::SEMIBOLD)
            })
            .child(div().flex_shrink_0().child(icon(glyph, 14., color)))
            .child(div().flex_1().min_w_0().child(selectable(key, words, [])))
    }

    /// Why a question was closed without an answer.
    fn question_end(&self, asked: &RoomQuestions) -> String {
        match &asked.ended {
            Some(RoomQuestionEnd::Withdrawn {
                by: Some(by),
                reason,
            }) => self.tf(
                "Withdrawn by {name}: {reason}",
                &[("name", by), ("reason", reason)],
            ),
            Some(RoomQuestionEnd::Withdrawn { by: None, reason }) => {
                self.tf("Withdrawn: {reason}", &[("reason", reason)])
            }
            Some(RoomQuestionEnd::NotNeeded) => self.t("Marked as not needed"),
            Some(RoomQuestionEnd::Replaced) => self.t("Asked again in a newer message"),
            Some(RoomQuestionEnd::Terminal { words }) if words.is_empty() => {
                self.t("Handled in the Terminal")
            }
            Some(RoomQuestionEnd::Terminal { words }) => {
                self.tf("Handled in the Terminal: {reason}", &[("reason", words)])
            }
            None => self.t("This question is closed."),
        }
    }
}
