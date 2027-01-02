//! The card of the list of what waits for the user. Several open questions are
//! gone through one after another there.
use super::*;
use alera_gpui_desktop::{management_room_question_chain::CHAIN_HOLD, native_i18n::tr};
use gpui_kit::component::button::Button;

impl NativeManagementPanel {
    /// Every question that still waits, in the order of the list.
    fn waiting_ids(&self) -> Vec<String> {
        let asked = self.rooms.state.iter().flat_map(|state| &state.questions);
        asked.map(|message| message.id.clone()).collect()
    }

    /// The card below all lines. The heading is above them.
    fn reveal_card(&self) {
        let lines = self.waiting_ids().len();
        self.rooms.waiting_scroll.scroll_to_item(lines + 1);
    }

    pub(super) fn toggle_waiting(&mut self, id: &str, cx: &mut Context<Self>) {
        self.remeasure_listed();
        let waiting = self.waiting_ids();
        let rooms = &mut self.rooms;
        rooms
            .waiting_chain
            .toggle(&mut rooms.waiting_open, id, &waiting);
        rooms.waiting_held = None;
        self.remeasure_listed();
        if self.rooms.waiting_open.is_some() {
            self.reveal_card();
        }
        cx.notify();
    }

    /// Looks back or ahead in the chain. A press on an arrow needs no hold.
    pub(super) fn show_chained(&mut self, id: &str, cx: &mut Context<Self>) {
        self.remeasure_listed();
        let waiting = self.waiting_ids();
        let rooms = &mut self.rooms;
        rooms
            .waiting_chain
            .show(&mut rooms.waiting_open, id, &waiting);
        rooms.waiting_held = None;
        self.remeasure_listed();
        cx.notify();
    }

    /// Goes on when the shown question waits no longer, whoever settled it.
    fn go_on(&mut self, waiting: Vec<String>, cx: &mut Context<Self>) {
        let open = self.rooms.waiting_open.clone();
        self.remeasure_listed();
        let rooms = &mut self.rooms;
        let next = rooms
            .waiting_chain
            .update(&mut rooms.waiting_open, &waiting);
        self.remeasure_listed();
        if open == self.rooms.waiting_open {
            return;
        }
        self.rooms.waiting_held = self.rooms.waiting_open.clone().filter(|_| next);
        let Some(held) = self.rooms.waiting_held.clone() else {
            return;
        };
        self.reveal_card();
        cx.spawn(async move |owner, cx| {
            cx.background_executor().timer(CHAIN_HOLD).await;
            let _ = owner.update(cx, |panel, cx| {
                if panel.rooms.waiting_held.as_ref() == Some(&held) {
                    panel.rooms.waiting_held = None;
                    cx.notify();
                }
            });
        })
        .detach();
    }

    pub(super) fn forget_answered(&mut self, cx: &mut Context<Self>) {
        let waiting = self.waiting_ids();
        self.go_on(waiting, cx);
    }

    /// The Host has the answer, or knows that none is needed. Its row goes with
    /// the next look, together with what its Agent does then.
    pub(super) fn question_is_done(&mut self, id: &str, cx: &mut Context<Self>) {
        self.rooms.choices.remove(id);
        self.rooms.question_pages.remove(id);
        self.rooms
            .own_answers
            .retain(|(message, _), _| message != id);
        let mut waiting = self.waiting_ids();
        waiting.retain(|one| one != id);
        self.go_on(waiting, cx);
    }

    /// The open card, with which of how many it is.
    pub(super) fn chain_card(&self, cx: &mut Context<Self>) -> Option<gpui::AnyElement> {
        let current = self.rooms.waiting_open.as_deref()?;
        let message = self.asked_message(current)?;
        let asked = message.question.as_ref()?;
        // A settled one that is not loaded any more is left out.
        let chain = self.rooms.waiting_chain.ids().iter();
        let chain = chain.filter(|id| self.asked_message(id).is_some());
        let chain: Vec<&String> = chain.collect();
        let at = chain.iter().position(|id| *id == current);
        let heading = at.filter(|_| chain.len() > 1).map(|at| {
            let arrow = |key: &'static str, label, glyph, to: Option<usize>| {
                let to = to.and_then(|to| chain.get(to)).map(|id| (*id).clone());
                let button = Button::new(key)
                    .ghost()
                    .xsmall()
                    .child(icon(glyph, 14., MUTED))
                    .tooltip(tr(self.locale, label))
                    .disabled(to.is_none());
                button.on_click(cx.listener(move |panel, _, _, cx| {
                    if let Some(to) = &to {
                        panel.show_chained(to, cx);
                    }
                }))
            };
            let words = tr(self.locale, "Question {number} of {total}")
                .replace("{number}", &(at + 1).to_string())
                .replace("{total}", &chain.len().to_string());
            div()
                .flex()
                .items_center()
                .justify_center()
                .gap_2()
                .text_xs()
                .child(arrow(
                    "room-chain-previous",
                    "Previous Question",
                    UiIcon::ChevronLeft,
                    at.checked_sub(1),
                ))
                .child(words)
                .child(arrow(
                    "room-chain-next",
                    "Next Question",
                    UiIcon::ChevronRight,
                    Some(at + 1),
                ))
        });
        let held = self.rooms.waiting_held.as_deref() == Some(current);
        let card = self.room_question(message, asked, true, false, cx);
        let card = div().relative().child(card).when(held, |card| {
            card.child(div().absolute().inset_0().occlude())
        });
        let shown = div().min_w_0().pr(px(6.)).pt(px(2.)).pb(px(8.));
        Some(shown.children(heading).child(card).into_any_element())
    }
}
