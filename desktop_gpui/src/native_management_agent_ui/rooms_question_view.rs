//! A question with choices in the group chat.
use super::rooms_choice_mark::{choice_ground, choice_mark};
use super::rooms_close_question::{asks_to_close, close_question};
use super::rooms_confirm::QuestionCard;
use super::rooms_handoff::{card_title, room_card};
use super::rooms_own_answer::{all_answered, fits, is_answered, NOT_WRITTEN};
use super::selectable_text::{dragged, selectable};
use super::{rooms_waiting::spot, *};
use alera_gpui_desktop::management_rooms::{RoomMessage, RoomQuestions};
use gpui_kit::base::TextSelection;
use gpui_kit::component::menu::PopupMenu;
use std::collections::BTreeSet;

const NOT_ANSWERED: &str = "The answer could not be sent. The question may be closed.";

impl NativeManagementPanel {
    /// What is marked: the answer, or what is chosen so far.
    pub(super) fn room_choices(
        &self,
        message: &str,
        asked: &RoomQuestions,
    ) -> Vec<BTreeSet<usize>> {
        let sent = asked.answers.as_ref();
        sent.or_else(|| self.rooms.choices.get(message).filter(|_| asked.open))
            .cloned()
            .unwrap_or_else(|| vec![BTreeSet::new(); asked.items.len()])
    }

    pub(super) fn choose_in_room(
        &mut self,
        message: &str,
        question: usize,
        option: usize,
        cx: &mut Context<Self>,
    ) {
        let asked = self.asked_message(message);
        let Some(asked) = asked.and_then(|message| message.question.as_ref()) else {
            return;
        };
        let mut chosen = self.room_choices(message, asked);
        let (Some(item), Some(marked)) = (asked.items.get(question), chosen.get_mut(question))
        else {
            return;
        };
        if !asked.open || self.rooms.busy {
            return;
        }
        if item.multiple {
            if !marked.remove(&option) {
                marked.insert(option);
            }
        } else {
            *marked = BTreeSet::from([option]);
        }
        let single = !item.multiple;
        self.rooms.choices.insert(message.to_owned(), chosen);
        if single {
            self.leave_own_answer(message, question);
        }
        cx.notify();
    }

    pub(super) fn send_room_choices(&mut self, message: &str, cx: &mut Context<Self>) {
        let asked = self.asked_message(message);
        let Some(asked) = asked.and_then(|message| message.question.as_ref()) else {
            return;
        };
        let chosen = self.room_choices(message, asked);
        let own = self.own_answers(message, asked, cx);
        if !asked.open || !all_answered(&chosen, &own) {
            return;
        }
        self.send_answer(message, chosen, own, cx);
    }

    /// Agrees to what is asked with 0, and refuses it with 1.
    pub(super) fn decide_in_room(&mut self, message: &str, option: usize, cx: &mut Context<Self>) {
        let asked = self.asked_message(message);
        let asked = asked.and_then(|message| message.question.as_ref());
        if asked.is_some_and(|asked| asked.open && asked.is_confirmation()) {
            self.send_answer(message, vec![BTreeSet::from([option])], vec![None], cx);
        }
    }

    fn send_answer(
        &mut self,
        message: &str,
        chosen: Vec<BTreeSet<usize>>,
        own: Vec<Option<String>>,
        cx: &mut Context<Self>,
    ) {
        let id = message.to_owned();
        let bot_creation = self
            .asked_message(message)
            .and_then(|message| message.question.as_ref())
            .and_then(|asked| asked.bot_creation.as_ref())
            .is_some();
        // The chat stays where it is when the list of what waits is used.
        let listed = self.listed_card() == Some(message);
        let message_id = uuid::Uuid::new_v4().to_string();
        let mut request = if bot_creation {
            json!({"messageId":message_id,"questionId":id,"approved":chosen.first().is_some_and(|set| set.contains(&0))})
        } else {
            json!({"messageId":message_id,"questionId":id,"choices":chosen})
        };
        // An older Host refuses what it does not know.
        if !bot_creation && own.iter().any(Option::is_some) {
            request["own"] = json!(own);
        }
        self.change_room(
            if bot_creation {
                "resolveBotCreationQuestion"
            } else {
                "answerRoomQuestion"
            },
            request,
            NOT_ANSWERED,
            move |panel, sent, cx| {
                if sent.is_some() {
                    panel.question_is_done(&id, cx);
                    // Above the chat, everything below stays where it is.
                    if panel.rooms.peek.is_none() && !listed {
                        panel.rooms.reader.follow(&panel.rooms.rows);
                    }
                }
            },
            cx,
        );
    }

    /// Any page at any time, whatever is answered.
    pub(super) fn show_question(&mut self, message: &str, page: usize, cx: &mut Context<Self>) {
        self.resize_entry(message);
        self.rooms.question_pages.insert(message.to_owned(), page);
        cx.notify();
    }

    /// One for each question, and one for all answers.
    fn question_tabs(
        &self,
        message: &RoomMessage,
        chosen: &[BTreeSet<usize>],
        own: &[Option<String>],
        shown: usize,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let tab = |page: usize| {
            let answered = match page < chosen.len() {
                true => is_answered(chosen, own, page),
                false => all_answered(chosen, own),
            };
            let number = (page + 1).to_string();
            let label = match page < chosen.len() {
                true => self.tf("Question {number}", &[("number", &number)]),
                false => self.t("Review"),
            };
            let mark = div()
                .flex_shrink_0()
                .size(px(14.))
                .flex()
                .items_center()
                .justify_center()
                .rounded_full()
                .border_1()
                .border_color(rgb(if answered { AGENT_DONE } else { MUTED }))
                .when(answered, |mark| {
                    mark.child(icon(UiIcon::Check, 10., AGENT_DONE))
                });
            let id = message.id.clone();
            div()
                .id(gpui::SharedString::from(format!(
                    "room-question-{id}-{page}"
                )))
                .flex()
                .items_center()
                .gap_1()
                .px_2()
                .h(px(28.))
                .border_b_2()
                .border_color(match page == shown {
                    true => rgb(AGENT_WORKING),
                    false => gpui::rgba(0),
                })
                .text_xs()
                .when(page != shown, |tab| tab.text_color(rgb(MUTED)))
                .cursor_pointer()
                .hover(|style| style.bg(rgb(ELEVATED)))
                .child(mark)
                .child(label)
                .on_click(cx.listener(move |panel, _, _, cx| panel.show_question(&id, page, cx)))
        };
        let tabs = (0..=chosen.len()).map(tab).collect::<Vec<_>>();
        div().flex().flex_wrap().gap_1().children(tabs)
    }

    /// A question with what was chosen, in two lines. Leads back to it.
    fn question_answer(
        &self,
        message: &RoomMessage,
        asked: &RoomQuestions,
        chosen: &[BTreeSet<usize>],
        own: &[Option<String>],
        at: usize,
        cx: &mut Context<Self>,
    ) -> gpui::Stateful<gpui::Div> {
        let item = &asked.items[at];
        let marked = chosen.get(at).into_iter().flatten();
        let labels = marked
            .filter_map(|option| item.options.get(*option))
            .map(|(label, _)| label.clone());
        let written = own.get(at).cloned().flatten();
        let missing = asked.open && written.as_deref().is_some_and(|text| !fits(text));
        let labels = labels
            .chain(written.map(|text| format!("{}: {text}", self.t("Other"))))
            .collect::<Vec<_>>();
        let id = message.id.clone();
        let part = |part: &str| format!("room-review-{part}-{id}-{at}");
        let open = asked.open;
        let answer =
            match (labels.is_empty() || missing, asked.open) {
                (false, open) => Some(
                    div()
                        .flex()
                        .items_start()
                        .gap(px(6.))
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .when(!open, |row| row.child(choice_mark(true, false, false)))
                        .child(div().flex_1().min_w_0().child(
                            selectable(part("given"), labels.join(", "), []).pressable(open),
                        )),
                ),
                (true, true) => Some(div().text_color(rgb(AGENT_WAITING)).child(self.t(
                    if missing {
                        NOT_WRITTEN
                    } else {
                        "Not answered yet"
                    },
                ))),
                (true, false) => None,
            };
        div()
            .id(gpui::SharedString::from(format!(
                "room-question-answer-{id}-{at}"
            )))
            .px_2()
            .py_1()
            .rounded_md()
            .child(
                div()
                    .text_xs()
                    .text_color(rgb(MUTED))
                    .child(selectable(part("question"), item.question.clone(), []).pressable(open)),
            )
            .children(answer)
            .when(asked.open, |row| {
                row.cursor_pointer()
                    .hover(|style| style.bg(rgb(ELEVATED)))
                    .on_click(cx.listener(move |panel, event, _, cx| {
                        if !dragged(event) {
                            panel.show_question(&id, at, cx)
                        }
                    }))
            })
    }

    /// Several questions are shown one at a time, and all answers once more
    /// before they are sent, so the card stays short. `listed` in the list of
    /// what waits for the user, `peeked` above the chat.
    pub(super) fn room_question(
        &self,
        message: &RoomMessage,
        asked: &RoomQuestions,
        listed: bool,
        peeked: bool,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let chosen = self.room_choices(&message.id, asked);
        let own = self.own_answers(&message.id, asked, cx);
        let muted = || div().text_xs().text_color(rgb(MUTED));
        let confirms = asked.is_confirmation();
        let answered = asked.was_answered();
        let place = if listed { "list" } else { "chat" };
        let mut card = room_card();
        if answered {
            let done = gpui::Hsla::from(rgb(AGENT_DONE));
            card = card.bg(done.opacity(0.06)).border_color(done.opacity(0.4));
        }
        if !asked.open {
            let key = format!("room-{place}-status-{}", message.id);
            card = card.child(self.question_status(asked, key));
        }
        // Above the question, which stays in view while this is folded.
        if let Some(details) = &asked.details {
            let part = format!("{place}-details");
            card = card.child(self.card_note(&message.id, &part, details, cx));
        }
        let paged = asked.items.len() > 1;
        let page = match self.rooms.question_pages.get(&message.id) {
            Some(page) if paged => (*page).min(asked.items.len()),
            _ => 0,
        };
        let reviews = paged && (!asked.open || page == asked.items.len());
        if paged && asked.open {
            card = card.child(self.question_tabs(message, &chosen, &own, page, cx));
        }
        if reviews {
            if asked.open {
                card =
                    card.child(muted().child(self.t("Check your answers before you send them.")));
            }
            for at in 0..asked.items.len() {
                card = card.child(self.question_answer(message, asked, &chosen, &own, at, cx));
            }
        }
        let parts = QuestionCard {
            message,
            asked,
            chosen: &chosen,
            own: &own,
            listed,
        };
        // They stay in their place when it is settled.
        let settled = (confirms && !asked.open).then(|| self.confirm_answer(&parts, cx));
        if let Some(bot) = asked.bot_creation.as_ref() {
            let words = |part: &str, text: String| {
                selectable(format!("room-{place}-bot-{part}-{}", message.id), text, [])
            };
            let value =
                |part: &str, label, value: &str| words(part, self.tf(label, &[("value", value)]));
            let default = self.t("Agent Default");
            let model = bot.model.as_deref().unwrap_or(&default);
            let effort = bot.effort.as_deref().unwrap_or(&default);
            card = card
                .child(card_title().child(self.t("Bot Setup Preview")))
                .child(value("name", "Name: {value}", &bot.name))
                .child(value(
                    "purpose",
                    if bot.purpose.is_empty() {
                        "Purpose / Instructions: None."
                    } else {
                        "Purpose / Instructions: {value}"
                    },
                    &bot.purpose,
                ))
                .child(value(
                    "agent",
                    "Agent: {value}",
                    crate::native_agent_quota_ui::sidebar_agent_display_name(&bot.provider),
                ))
                .child(value("model", "Model: {value}", model))
                .child(value("effort", "Thinking Level: {value}", effort))
                .child(value(
                    "avatar",
                    "Avatar: {value}",
                    bot_avatar_name(&bot.avatar),
                ));
            if let Some(answers) = asked.answers.as_ref().and_then(|answers| answers.first()) {
                if answers.contains(&0) {
                    card = card.child(self.t("Bot Created."));
                } else if answers.contains(&1) {
                    card = card.child(self.t("Bot Creation Cancelled."));
                }
            }
            card = card.children(settled);
        } else {
            let mut settled = settled;
            for (at, item) in asked.items.iter().enumerate() {
                if reviews || at != page {
                    continue;
                }
                // Only the Host writes these. Words of an Agent stay as they are.
                let hosts = confirms || asks_to_close(&item.question);
                let shown = |text: &String| if hosts { self.t(text) } else { text.clone() };
                let words = close_question(self.locale, &item.question);
                let key = format!("room-{place}-question-words-{}-{at}", message.id);
                let words = self.words_with_files(
                    key,
                    words,
                    None,
                    &message.file_links,
                    !message.external_agent,
                    cx,
                );
                card = card.child(card_title().child(words));
                if let Some(affects) = asked.affects.as_ref().filter(|_| confirms) {
                    let affects = self.tf("Affects: {text}", &[("text", affects)]);
                    let part = format!("{place}-affects");
                    card = card.child(self.card_note(&message.id, &part, &affects, cx));
                }
                if confirms && asked.open {
                    // Buttons take the place of the two choices.
                    let own = own.get(at).and_then(Option::as_ref);
                    let field = own.and_then(|own| self.own_field(&message.id, at, own, listed));
                    card = card.children(field);
                    continue;
                }
                if let Some(settled) = settled.take() {
                    let own = self.own_answer(message, asked, at, own.get(at), listed, cx);
                    card = card.child(settled).children(own);
                    continue;
                }
                if asked.open {
                    card = card.child(muted().child(self.t(if item.multiple {
                        "Choose one or more"
                    } else {
                        "Choose one"
                    })));
                }
                for (option, (label, description)) in item.options.iter().enumerate() {
                    let marked = chosen
                        .get(at)
                        .is_some_and(|marked| marked.contains(&option));
                    let mark = choice_mark(marked, item.multiple, asked.open);
                    let id = message.id.clone();
                    let spot = spot(format!("{place}:choice:{id}:{at}:{option}"));
                    card = card.child(
                        div()
                            .relative()
                            .children(spot)
                            // It must not look as if it could still be chosen.
                            .when(!asked.open && !marked, |row| row.opacity(0.5))
                            .id(gpui::SharedString::from(format!(
                                "room-choice-{id}-{at}-{option}"
                            )))
                            .flex()
                            .items_start()
                            .gap_2()
                            .px_2()
                            .py_1()
                            .rounded_md()
                            .when(marked, |row| row.bg(choice_ground(asked.open)))
                            .child(mark)
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .child(
                                        div()
                                            .when(marked && !asked.open, |words| {
                                                words.font_weight(gpui::FontWeight::SEMIBOLD)
                                            })
                                            .child(
                                                selectable(
                                                    format!(
                                                        "room-{place}-label-{id}-{at}-{option}"
                                                    ),
                                                    shown(label),
                                                    [],
                                                )
                                                .pressable(asked.open),
                                            ),
                                    )
                                    .when(!description.is_empty(), |text| {
                                        text.child(
                                            muted().child(
                                                selectable(
                                                    format!(
                                                        "room-{place}-about-{id}-{at}-{option}"
                                                    ),
                                                    shown(description),
                                                    [],
                                                )
                                                .pressable(asked.open),
                                            ),
                                        )
                                    }),
                            )
                            .when(asked.open, |row| {
                                row.cursor_pointer()
                                    .hover(|style| style.bg(rgb(ELEVATED)))
                                    .on_click(cx.listener(move |panel, event, _, cx| {
                                        if !dragged(event) {
                                            panel.choose_in_room(&id, at, option, cx)
                                        }
                                    }))
                            }),
                    );
                }
                card = card.children(self.own_answer(message, asked, at, own.get(at), listed, cx));
            }
        }
        if let Some(agent) = &asked.agent {
            card = card.child(self.question_agent(message, agent, place, cx));
        }
        card = card.children(self.answered_by(message, asked, peeked, cx));
        if asked.open {
            let next = (paged && !reviews).then_some(page + 1);
            card = card.child(self.question_buttons(&parts, next, page, cx));
        }
        // A card in the chat has the menu of its message.
        if listed {
            // Each needs an ID of its own, or their menus are one.
            let id = gpui::SharedString::from(format!("room-listed-card-{}", message.id));
            return card
                .id(id)
                .context_menu(self.copy_marked_menu())
                .into_any_element();
        }
        card.into_any_element()
    }

    /// Copies what is marked, on a right click.
    fn copy_marked_menu(
        &self,
    ) -> impl Fn(PopupMenu, &mut Window, &mut Context<PopupMenu>) -> PopupMenu + 'static {
        let label = self.t("Copy");
        move |menu, window, cx| with_copy(menu, label.clone(), window, cx)
    }
}

/// Offers to copy what is marked, when anything is.
pub(super) fn with_copy(
    menu: PopupMenu,
    label: String,
    window: &mut Window,
    cx: &mut Context<PopupMenu>,
) -> PopupMenu {
    let marked = TextSelection::selected_text(window, cx);
    if marked.is_empty() {
        return menu;
    }
    menu.item(PopupMenuItem::new(label).on_click(move |_, _, cx| {
        cx.write_to_clipboard(gpui::ClipboardItem::new_string(marked.clone()));
    }))
}

fn bot_avatar_name(id: &str) -> &str {
    match id {
        "bot" => "Bot",
        "rocket" => "Rocket",
        "review" => "Review",
        "bug" => "Bug",
        "test" => "Test",
        "docs" => "Docs",
        "search" => "Search",
        "shield" => "Shield",
        "chart" => "Chart",
        "idea" => "Idea",
        "owl" => "Owl",
        "pet" => "Pet",
        _ => id,
    }
}

#[cfg(test)]
mod tests {
    use super::bot_avatar_name;
    use alera_gpui_desktop::native_i18n::{management_tr, UiLocale};

    #[test]
    fn bot_avatar_ids_are_shown_as_translated_names() {
        assert_eq!(
            management_tr(UiLocale::TraditionalChinese, bot_avatar_name("owl")),
            "貓頭鷹"
        );
        assert_eq!(bot_avatar_name("custom"), "custom");
    }
}
