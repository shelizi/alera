//! The last choice of every question in the group chat, where the user writes
//! an own answer. The app adds it, so an Agent does not have to offer it.
use super::rooms_choice_mark::{choice_ground, choice_mark};
use super::rooms_close_question::asks_to_close;
use super::rooms_undo::taken_back_label;
use super::rooms_waiting::spot;
use super::selectable_text::{dragged, selectable};
use super::transcript_view::column;
use super::*;
use alera_gpui_desktop::editor_chat_context::split_editor_context;
use alera_gpui_desktop::management_rooms::{RoomMessage, RoomQuestions};
use std::collections::BTreeSet;

const MAX_CHARS: usize = 1000;
pub(super) const NOT_WRITTEN: &str = "Other is chosen, but nothing is written yet";

pub(super) struct OwnAnswer {
    chosen: bool,
    /// Keeps its words when another choice is tried in between.
    pub(super) field: Entity<QuickOpenInput>,
}

pub(super) fn fits(text: &str) -> bool {
    !text.is_empty() && text.chars().count() <= MAX_CHARS
}

pub(super) fn is_answered(chosen: &[BTreeSet<usize>], own: &[Option<String>], at: usize) -> bool {
    match own.get(at).and_then(Option::as_ref) {
        Some(text) => fits(text),
        None => chosen.get(at).is_some_and(|marked| !marked.is_empty()),
    }
}

pub(super) fn all_answered(chosen: &[BTreeSet<usize>], own: &[Option<String>]) -> bool {
    (0..chosen.len()).all(|at| is_answered(chosen, own, at))
}

impl NativeManagementPanel {
    /// The Host only knows the choices of its own questions.
    pub(super) fn takes_own_answer(&self, asked: &RoomQuestions, at: usize) -> bool {
        let item = asked.items.get(at);
        self.room_can("ownAnswers") && item.is_some_and(|item| !asks_to_close(&item.question))
    }

    /// What is written for each question, blank while it is not, and None when
    /// only choices answer it.
    pub(super) fn own_answers(
        &self,
        message: &str,
        asked: &RoomQuestions,
        cx: &gpui::App,
    ) -> Vec<Option<String>> {
        if !asked.open {
            let none = || vec![None; asked.items.len()];
            return asked.own.clone().unwrap_or_else(none);
        }
        let written = |at| {
            let own = self.rooms.own_answers.get(&(message.to_owned(), at))?;
            (own.chosen && self.takes_own_answer(asked, at))
                .then(|| own.field.read(cx).query().trim().to_owned())
        };
        (0..asked.items.len()).map(written).collect()
    }

    pub(super) fn leave_own_answer(&mut self, message: &str, at: usize) {
        self.resize_entry(message);
        if let Some(own) = self.rooms.own_answers.get_mut(&(message.to_owned(), at)) {
            own.chosen = false;
        }
    }

    pub(super) fn choose_own_answer(
        &mut self,
        message: &str,
        at: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let asked = self.asked_message(message);
        let Some(asked) = asked.and_then(|message| message.question.as_ref()) else {
            return;
        };
        if !asked.open || self.rooms.busy || !self.takes_own_answer(asked, at) {
            return;
        }
        let multiple = asked.items[at].multiple;
        let mut chosen = self.room_choices(message, asked);
        if !multiple {
            chosen[at].clear();
        }
        self.rooms.choices.insert(message.to_owned(), chosen);
        self.resize_entry(message);
        let key = (message.to_owned(), at);
        if !self.rooms.own_answers.contains_key(&key) {
            let hint = self.t("Your Own Answer");
            let field = cx.new(|cx| QuickOpenInput::automation_input(hint, true, cx));
            cx.observe(&field, |_, _, cx| cx.notify()).detach();
            let own = OwnAnswer {
                chosen: false,
                field,
            };
            self.rooms.own_answers.insert(key.clone(), own);
        }
        if let Some(own) = self.rooms.own_answers.get_mut(&key) {
            own.chosen = !multiple || !own.chosen;
            if own.chosen {
                let field = own.field.clone();
                field.update(cx, |field, cx| field.focus_native_form(window, cx));
            }
        }
        cx.notify();
    }

    pub(super) fn own_answer(
        &self,
        message: &RoomMessage,
        asked: &RoomQuestions,
        at: usize,
        own: Option<&Option<String>>,
        listed: bool,
        cx: &mut Context<Self>,
    ) -> Option<gpui::Div> {
        let text = own.and_then(Option::as_ref);
        if !(text.is_some() || asked.open && self.takes_own_answer(asked, at)) {
            return None;
        }
        let id = message.id.clone();
        let muted = || div().text_xs().text_color(rgb(MUTED));
        let place = if listed { "list" } else { "chat" };
        let mark = spot(format!("{place}:other:{id}:{at}"));
        let sent = text.filter(|_| !asked.open).cloned();
        let key = format!("room-{place}-own-{id}-{at}");
        let row = div()
            .id(gpui::SharedString::from(format!("room-other-{id}-{at}")))
            .flex()
            .items_start()
            .gap_2()
            .px_2()
            .py_1()
            .rounded_md()
            .relative()
            .children(mark)
            .when(text.is_some(), |row| row.bg(choice_ground(asked.open)))
            .child(choice_mark(
                text.is_some(),
                asked.items[at].multiple,
                asked.open,
            ))
            .child(div().flex_1().min_w_0().map(|words| {
                match sent {
                    Some(sent) => words
                        .child(
                            div()
                                .font_weight(gpui::FontWeight::SEMIBOLD)
                                .child(selectable(key, sent, [])),
                        )
                        .child(muted().child(self.t("Your Own Answer"))),
                    None => words.child(self.t("Other")),
                }
            }))
            .when(asked.open, |row| {
                row.cursor_pointer()
                    .hover(|style| style.bg(rgb(ELEVATED)))
                    .on_click(cx.listener(move |panel, _, window, cx| {
                        panel.choose_own_answer(&id, at, window, cx)
                    }))
            });
        let field = text.filter(|_| asked.open);
        let field = field.and_then(|text| self.own_field(&message.id, at, text, listed));
        Some(div().flex().flex_col().gap_1().child(row).children(field))
    }

    /// Shows a card answer with its question, or a separate typed reply as a
    /// preview that leads to its message.
    pub(super) fn answered_by(
        &self,
        message: &RoomMessage,
        asked: &RoomQuestions,
        peeked: bool,
        cx: &mut Context<Self>,
    ) -> Option<gpui::AnyElement> {
        let by = asked
            .answered_by
            .as_ref()
            .filter(|_| asked.was_answered())?;
        if asked.card_answer_id() == Some(by.id.as_str()) {
            let answer = self.rooms.page_with(&by.id).message(&by.id)?;
            return self.card_answer(answer, asked.has_typed_words(), cx);
        }
        // Blank when only files were sent.
        let text = by.text.as_ref()?.trim().to_owned();
        let shows = peeked || self.shows_relations();
        let key = format!("room-answered-words-{}", message.id);
        let words = div()
            .flex_1()
            .min_w_0()
            .when(!text.is_empty(), |words| {
                let text = div()
                    .line_clamp(3)
                    .child(selectable(key, text, []).pressable(shows));
                words.child(text.font_weight(gpui::FontWeight::SEMIBOLD))
            })
            .child(
                div()
                    .text_xs()
                    .text_color(rgb(MUTED))
                    .child(self.t("Your Own Answer")),
            );
        let row = div()
            .id(gpui::SharedString::from(format!(
                "room-answered-by-{}",
                message.id
            )))
            .relative()
            .children(spot(format!("chat:answered-by:{}", message.id)))
            .flex()
            .items_start()
            .gap_2()
            .px_2()
            .py_1()
            .rounded_md()
            .bg(choice_ground(false))
            .child(choice_mark(true, false, false))
            .child(words);
        if !shows {
            return Some(row.into_any_element());
        }
        let label = self.t("Go to Your Answer");
        let id = by.id.clone();
        Some(
            row.child(icon(UiIcon::ArrowRight, 14., MUTED).flex_shrink_0())
                .cursor_pointer()
                .hover(|style| style.bg(rgb(ELEVATED)))
                .tooltip(move |window, cx| {
                    gpui_kit::component::tooltip::Tooltip::new(label.clone()).build(window, cx)
                })
                .on_click(
                    cx.listener(move |panel, event, _, cx| match (dragged(event), peeked) {
                        (true, _) => {}
                        (false, true) => panel.peek_message(&id, cx),
                        (false, false) => panel.go_to_message(id.clone(), cx),
                    }),
                )
                .into_any_element(),
        )
    }

    /// The answer a card sent, inside that card. The card has the words, so
    /// this is only its files and what became of it, without a frame, and
    /// nothing at all once there is none of that.
    fn card_answer(
        &self,
        message: &RoomMessage,
        typed: bool,
        cx: &mut Context<Self>,
    ) -> Option<gpui::AnyElement> {
        let muted = || div().min_w_0().text_xs().text_color(rgb(MUTED));
        let key = format!("room-{}", message.id);
        let files = self.sent_files(&self.rooms.files, &key, &message.files(), cx);
        let (_, context) = split_editor_context(&message.text);
        let copies = typed || files.is_some() || context.is_some();
        let apart = message.is_apart();
        let problem = message.problem.as_ref().filter(|_| !apart);
        let (busy, delivery) = match apart {
            true => (None, None),
            false => self.room_progress(message),
        };
        let taken_back = message.taken_back.filter(|_| !apart).map(taken_back_label);
        let taken_back =
            taken_back.map(|(label, tint)| muted().text_color(rgb(tint)).child(self.t(label)));
        let actions = self.room_actions(message, false, cx);
        let foot = copies
            || busy.is_some()
            || delivery.is_some()
            || taken_back.is_some()
            || !actions.is_empty();
        if !foot && !apart && problem.is_none() {
            return None;
        }
        let mut entry = div().min_w_0().flex().flex_col().gap(px(2.));
        if let Some(context) = context {
            let id = format!("management-room-editor-{}", message.id);
            entry = entry.child(
                div()
                    .flex()
                    .child(self.editor_context_card(&id, &context, cx)),
            );
        }
        entry = entry.children(files);
        if apart {
            entry = entry.children(message.targets.iter().map(|each| self.sent_line(each)));
        }
        entry = entry.children(problem.map(|problem| muted().child(self.problem_text(problem))));
        if foot {
            let tools = copies.then(|| self.entry_buttons(message, false, cx));
            entry = entry.child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap_1()
                    .children(busy.as_ref().map(|busy| self.busy_mark(busy)))
                    .children(delivery.map(|label| muted().child(self.t(label))))
                    .children(taken_back)
                    .children(actions)
                    .children(tools),
            );
        }
        Some(column(self.with_menu(message, entry, true, cx)).into_any_element())
    }

    /// Where the answer is written. While the card is open in the list of what
    /// waits, only that one has the field, because it cannot be in two places.
    pub(super) fn own_field(
        &self,
        message: &str,
        at: usize,
        text: &str,
        listed: bool,
    ) -> Option<gpui::Div> {
        let own = self.rooms.own_answers.get(&(message.to_owned(), at))?;
        let muted = || div().text_xs().text_color(rgb(MUTED));
        // Below a choice it stands under its words.
        let asked = self
            .asked_message(message)
            .and_then(|one| one.question.as_ref());
        let indent = px(if asked.is_some_and(RoomQuestions::is_confirmation) {
            0.
        } else {
            30.
        });
        let elsewhere = !listed && self.listed_card() == Some(message);
        if elsewhere {
            return Some(div().pl(indent).pr_2().child(text.to_owned()));
        }
        Some({
            // Always one line, so the card keeps its height while one writes.
            let hint = match (text.is_empty(), fits(text)) {
                (true, _) => self.t("Write your answer to go on."),
                (_, false) => self.t("Up to 1,000 characters."),
                _ => String::new(),
            };
            div()
                .pl(indent)
                .pr_2()
                .flex()
                .flex_col()
                .gap_1()
                .child(own.field.clone())
                .child(
                    muted()
                        .h(px(16.))
                        .text_color(rgb(AGENT_WAITING))
                        .child(hint),
                )
        })
    }
}
