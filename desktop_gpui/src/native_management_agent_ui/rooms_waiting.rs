//! What waits for the user, first in the list of everyone who works in the
//! group chat. A question can be answered there with its own card.
use super::{
    rooms_close_question::host_words, rooms_view::first_line, rooms_working::{RoomPlace, WorkPart},
    *,
};
use gpui_kit::component::menu::{ContextMenuExt as _, PopupMenu, PopupMenuItem};
use alera_gpui_desktop::{
    management_room_waiting::{can_be_dismissed, RoomWaitingBot},
    management_rooms::{RoomMessage, RoomState},
};

const NOT_CLOSED: &str = "The question could not be closed. It may be closed already.";
/// As high as the list gets, so that a card fits.
pub(super) const MOST_LIST: f32 = 360.;
/// The heading of the chat, the one line and the composer.
const AROUND_LIST: f32 = 220.;
/// Only a Bot in the middle of its work gets this.
const GO_ON: &str = "Not needed. Go on without this decision, or end the work.";

/// Where something was drawn, so that a test can click it. Its parent has to
/// be positioned. Nothing outside of the tests.
#[cfg(all(feature = "workbench-graph-smoke", debug_assertions))]
pub(super) fn spot(key: impl Into<String>) -> Option<gpui::AnyElement> {
    let key = key.into();
    let mark = gpui::canvas(
        |_, _, _| {},
        move |bounds, _, window, _| {
            let seen = bounds.intersect(&window.content_mask().bounds);
            if seen.size.width > px(1.) && seen.size.height > px(1.) {
                selectable_text::LINKS.with_borrow_mut(|links| links.insert(key, seen));
            }
        },
    );
    Some(mark.absolute().inset_0().into_any_element())
}

#[cfg(not(all(feature = "workbench-graph-smoke", debug_assertions)))]
pub(super) fn spot(_: impl Into<String>) -> Option<gpui::AnyElement> {
    None
}

/// What one line of the list says, as it is copied.
fn line_words(name: &str, words: &str, below: &str) -> String {
    let known = [name, words].into_iter().filter(|part| !part.is_empty());
    let first = known.collect::<Vec<_>>().join(" · ");
    let lines = [first.as_str(), below].into_iter();
    let lines = lines.filter(|line| !line.is_empty());
    lines.collect::<Vec<_>>().join("\n")
}

impl NativeManagementPanel {
    /// A press on a line leads somewhere, so its words are not marked with the
    /// mouse. The right button copies them all.
    fn copy_line_menu(
        &self,
        words: String,
    ) -> impl Fn(PopupMenu, &mut Window, &mut Context<PopupMenu>) -> PopupMenu + 'static {
        let label = self.t("Copy");
        move |menu, _, _| {
            let words = words.clone();
            menu.item(PopupMenuItem::new(label.clone()).on_click(move |_, _, cx| {
                cx.write_to_clipboard(gpui::ClipboardItem::new_string(words.clone()));
            }))
        }
    }

    pub(super) fn waiting_count(&self) -> usize {
        self.rooms
            .state
            .as_ref()
            .map_or(0, RoomState::waits_for_user)
    }

    fn open_question(&self, id: &str) -> Option<&RoomMessage> {
        let mut open = self.rooms.state.iter().flat_map(|state| &state.questions);
        open.find(|message| message.id == id)
    }

    /// A question of the chat, or one that is only known as waiting because
    /// the chat shows another project.
    pub(super) fn asked_message(&self, id: &str) -> Option<&RoomMessage> {
        let shown = self.rooms.page_with(id).message(id);
        shown.or_else(|| self.open_question(id))
    }

    /// The question whose card shows in the list right now.
    pub(super) fn listed_card(&self) -> Option<&str> {
        let open = self.rooms.waiting_open.as_deref();
        let listed = matches!(self.rooms.working_part, None | Some(WorkPart::Waiting));
        open.filter(|_| self.rooms.working_open && listed)
    }

    /// Its card in the chat has the field for an own answer again, or no
    /// longer. Reading goes on at the same place.
    pub(super) fn remeasure_listed(&mut self) {
        let Some(id) = &self.rooms.waiting_open else {
            return;
        };
        let messages = &self.rooms.page.messages;
        if let Some(at) = messages.iter().position(|message| message.id == *id) {
            self.rooms.rows.remeasure_items(at..at + 1);
        }
    }

    /// Leaves room for the composer in a low window.
    pub(super) fn list_height(&self, most: f32) -> gpui::Pixels {
        px(most).min(self.rooms.list_room.get())
    }

    /// Tells `list_height` how much there is, without anything to see.
    pub(super) fn measure_list_room(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let (room, owner) = (self.rooms.list_room.clone(), cx.entity().downgrade());
        let measure = move |bounds: Bounds<gpui::Pixels>, _: &mut Window, cx: &mut gpui::App| {
            let left = (bounds.size.height - px(AROUND_LIST)).clamp(px(80.), px(MOST_LIST));
            if room.replace(left) != left {
                cx.defer(move |cx| {
                    let _ = owner.update(cx, |_, cx| cx.notify());
                });
            }
        };
        gpui::canvas(measure, |_, _, _, _| {}).absolute().inset_0()
    }

    fn toggle_waiting(&mut self, id: &str, cx: &mut Context<Self>) {
        self.remeasure_listed();
        let opens = self.rooms.waiting_open.as_deref() != Some(id);
        self.rooms.waiting_open = opens.then(|| id.to_owned());
        self.remeasure_listed();
        let mut asked = self.rooms.state.iter().flat_map(|state| &state.questions);
        if let Some(at) = asked.position(|message| message.id == id).filter(|_| opens) {
            // The heading is above them.
            self.rooms.waiting_scroll.scroll_to_item(at + 1);
        }
        cx.notify();
    }

    /// The card goes with its question, whoever answered it.
    pub(super) fn forget_answered(&mut self) {
        let open = self.rooms.waiting_open.as_deref();
        if open.is_some_and(|id| self.open_question(id).is_none()) {
            self.remeasure_listed();
            self.rooms.waiting_open = None;
        }
    }

    /// The Host has the answer, or knows that none is needed. Its row goes with
    /// the next look, together with what its Agent does then.
    pub(super) fn question_is_done(&mut self, id: &str) {
        self.rooms.choices.remove(id);
        self.rooms.question_pages.remove(id);
        self.rooms
            .own_answers
            .retain(|(message, _), _| message != id);
        if self.rooms.waiting_open.as_deref() == Some(id) {
            self.remeasure_listed();
            self.rooms.waiting_open = None;
        }
    }

    pub(super) fn can_dismiss(&self, message: &RoomMessage) -> bool {
        let id = message.assignment_id.as_ref();
        let mut workers = self.rooms.state.iter().flat_map(|state| &state.workers);
        let worker = id.and_then(|id| {
            let shown = self.rooms.page_with(&message.id).workers.get(id);
            shown.or_else(|| workers.find(|worker| worker.id == *id))
        });
        self.room_can("waiting") && can_be_dismissed(message, worker)
    }

    pub(super) fn dismiss_question(&mut self, id: &str, cx: &mut Context<Self>) {
        let known = self.asked_message(id);
        if !known.is_some_and(|message| self.can_dismiss(message)) {
            return;
        }
        let request = json!({"messageId":uuid::Uuid::new_v4().to_string(),"questionId":id,
            "text":self.t(GO_ON)});
        let id = id.to_owned();
        self.change_room(
            "dismissRoomQuestion",
            request,
            NOT_CLOSED,
            move |panel, closed, _| {
                if closed.is_some() {
                    panel.question_is_done(&id);
                }
            },
            cx,
        );
    }

    /// The first line of what is asked, in the language of the app when the
    /// Host wrote it.
    fn asked_line(&self, message: &RoomMessage) -> String {
        let asked = message
            .question
            .as_ref()
            .and_then(|asked| asked.items.first());
        let text = asked.map_or(&message.text, |item| &item.question);
        host_words(self.locale, &first_line(text.trim()))
    }

    /// The beginning of the one line. `alone` when nobody works, so there is
    /// room to say what the only one is about.
    pub(super) fn waiting_summary(&self, alone: bool) -> Vec<(String, u32)> {
        let count = self.waiting_count();
        let Some(state) = self.rooms.state.as_ref().filter(|_| count > 0) else {
            return Vec::new();
        };
        let words = self.tf("{count} Waiting for You", &[("count", &count.to_string())]);
        let mut parts = vec![(words, AGENT_WAITING)];
        if alone && count == 1 {
            let questions = state.questions.iter();
            let questions = questions.map(|one| [one.author_name.clone(), self.asked_line(one)]);
            let approvals = state.waiting_for_approval().into_iter();
            let approvals = approvals.map(|one| [one.name, one.title]);
            let workers = state.waiting_workers().into_iter();
            let workers = workers.map(|one| [one.profile_name.clone(), one.title.clone()]);
            let about = questions.chain(approvals).chain(workers).flatten();
            let about = about.filter(|word| !word.is_empty());
            parts.extend(about.map(|word| (word, MUTED)));
        }
        parts
    }

    /// The project and the worktree a question is about.
    fn question_place(&self, message: &RoomMessage) -> String {
        let state = self.rooms.state.as_ref();
        let worker = message.assignment_id.as_ref().and_then(|id| {
            let mut workers = state?.workers.iter();
            workers.find(|worker| worker.id == *id)
        });
        let worktree = worker
            .map(|worker| worker.workspace_name.clone())
            .or_else(|| {
                let (state, id) = (state?, message.workspace_id.as_ref()?);
                let mut workers = state.workers.iter().chain(self.rooms.page.workers.values());
                let known = workers.find(|worker| worker.workspace_id == *id);
                let free = || state.start.worktrees.iter().find(|one| one.id == *id);
                let known = known.map(|worker| worker.workspace_name.clone());
                known.or_else(|| free().map(|one| one.name.clone()))
            });
        let parts = [self.room_name(&message.project_id), worktree];
        let parts = parts.into_iter().flatten().filter(|part| !part.is_empty());
        parts.collect::<Vec<_>>().join(" › ")
    }

    /// Each of them is one child of the list, so that it can be scrolled to.
    pub(super) fn waiting_section(&self, cx: &mut Context<Self>) -> Vec<gpui::AnyElement> {
        let count = self.waiting_count();
        let Some(state) = self.rooms.state.as_ref().filter(|_| count > 0) else {
            return Vec::new();
        };
        let heading = self.tf(
            "Waiting for You ({count})",
            &[("count", &count.to_string())],
        );
        let mut rows = vec![self.list_heading(&heading).into_any_element()];
        for message in &state.questions {
            rows.push(self.question_row(message, cx).into_any_element());
        }
        for bot in state.waiting_for_approval() {
            rows.push(self.approval_row(bot, cx));
        }
        for (index, worker) in state.waiting_workers().into_iter().enumerate() {
            let one = self.busy_worker(worker);
            let copy = self.copy_line_menu(line_words(&one.name, &one.title, ""));
            let id = gpui::SharedString::from(format!("room-waiting-work-{index}"));
            let row = div().id(id).child(self.working_row(index, &one, cx));
            rows.push(row.context_menu(copy).into_any_element());
        }
        rows
    }

    /// Who waits and for what, with something below it.
    fn waiting_line(
        &self,
        key: String,
        name: &str,
        words: &str,
        below: String,
        glyph: UiIcon,
    ) -> gpui::Stateful<gpui::Div> {
        let known = [name, words].into_iter().filter(|part| !part.is_empty());
        let text = known.collect::<Vec<_>>().join(" · ");
        let mark = gpui::HighlightStyle {
            color: Some(rgb(AGENT_WAITING).into()),
            font_weight: Some(gpui::FontWeight::MEDIUM),
            ..Default::default()
        };
        let text = gpui::StyledText::new(text).with_highlights([(0..name.len(), mark)]);
        div()
            .id(gpui::SharedString::from(format!("room-waiting-{key}")))
            .relative()
            .children(spot(format!("list:row:{key}")))
            .flex_1()
            .min_w_0()
            .min_h(px(28.))
            .px(px(6.))
            .py(px(2.))
            .flex()
            .items_center()
            .gap(px(6.))
            .rounded_md()
            .text_xs()
            .child(icon(glyph, 14., AGENT_WAITING).flex_shrink_0())
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .child(div().min_w_0().truncate().child(text))
                    .when(!below.is_empty(), |text| {
                        text.child(
                            div()
                                .min_w_0()
                                .truncate()
                                .text_color(rgb(MUTED))
                                .child(below),
                        )
                    }),
            )
    }

    fn question_row(&self, message: &RoomMessage, cx: &mut Context<Self>) -> gpui::Div {
        let id = message.id.clone();
        let open = self.rooms.waiting_open.as_ref() == Some(&id);
        let hint = self.t("Show in Chat");
        let (name, words) = (&message.author_name, self.asked_line(message));
        let place = self.question_place(message);
        let copy = self.copy_line_menu(line_words(name, &words, &place));
        let to = id.clone();
        let line = self
            .waiting_line(id.clone(), name, &words, place, UiIcon::ShieldQuestion)
            .cursor_pointer()
            .hover(|row| row.bg(rgb(ELEVATED)))
            .tooltip(move |window, cx| {
                gpui_kit::component::tooltip::Tooltip::new(hint.clone()).build(window, cx)
            })
            .on_click(cx.listener(move |panel, _, _, cx| panel.go_to_message(to.clone(), cx)));
        let key = gpui::SharedString::from(format!("room-waiting-answer-{id}"));
        let label = self.t(if open { "Collapse" } else { "Answer" });
        let mark = spot(format!("list:open:{id}"));
        let answer = action(key, label, true)
            .xsmall()
            .on_click(cx.listener(move |panel, _, _, cx| panel.toggle_waiting(&id, cx)));
        let asked = message.question.as_ref().filter(|_| open);
        let card = asked.map(|asked| {
            let card = self.room_question(message, asked, true, false, cx);
            div().pr(px(6.)).pt(px(2.)).pb(px(8.)).child(card)
        });
        div()
            .min_w_0()
            .flex()
            .flex_col()
            .child(
                div()
                    .min_w_0()
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .child(div().flex_1().min_w_0().child(line.context_menu(copy)))
                    .child(
                        div()
                            .relative()
                            .flex_shrink_0()
                            .child(answer)
                            .children(mark),
                    ),
            )
            .children(card)
    }

    /// Its own chat shows the request in full and takes the answer.
    fn approval_row(&self, bot: RoomWaitingBot, cx: &mut Context<Self>) -> gpui::AnyElement {
        let words = self.t(match bot.proposal {
            true => "Proposes a Change",
            false => "Asks for Approval",
        });
        let hint = self.t("Open Chat");
        let copy = self.copy_line_menu(line_words(&bot.name, &words, &bot.title));
        let line = self.waiting_line(bot.id, &bot.name, &words, bot.title, UiIcon::ShieldQuestion);
        if bot.chat.is_empty() {
            return line.context_menu(copy).into_any_element();
        }
        let place = RoomPlace::Chat(bot.chat);
        line.cursor_pointer()
            .hover(|row| row.bg(rgb(ELEVATED)))
            .tooltip(move |window, cx| {
                gpui_kit::component::tooltip::Tooltip::new(hint.clone()).build(window, cx)
            })
            .child(icon(UiIcon::ChevronRight, 14., MUTED).flex_shrink_0())
            .on_click(cx.listener(move |panel, _, _, cx| {
                panel.open_room_place(place.clone(), cx);
            }))
            .context_menu(copy)
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::line_words;

    #[test]
    fn a_copied_line_keeps_who_asks_what_and_where() {
        assert_eq!(
            line_words("Lead", "Push main?", "sample-app › main"),
            "Lead · Push main?\nsample-app › main"
        );
        assert_eq!(line_words("", "Push main?", ""), "Push main?");
    }
}
