//! Finished work. Its Bot checks it, so the user only sees that. Work without a
//! Bot has a button that stands out, with which the user ends it.
use super::{chat_list::at_end, rooms_working::RoomBusy, *};
use alera_gpui_desktop::{
    management_bot_work::{Assignment, MARKED_DONE},
    management_room_accepted::AcceptedOnCards,
    management_rooms::{RoomMessage, RoomPage},
};
use gpui_kit::component::button::{Button, ButtonCustomVariant};

const NOT_ACCEPTED: &str = "The work could not be marked as done. Its state may have changed.";
/// Dark words are easier to read on the bright colors of a state.
const ON_BRIGHT: u32 = 0x101010;

/// The one thing a card waits for, so it stands out from its other buttons.
pub(super) fn main_button(
    id: impl Into<gpui::ElementId>,
    label: String,
    glyph: UiIcon,
    color: u32,
    enabled: bool,
    cx: &gpui::App,
) -> Button {
    let ground = gpui::Hsla::from(rgb(color));
    let words = if enabled { ON_BRIGHT } else { color };
    let look = ButtonCustomVariant::new(cx)
        .color(if enabled { ground } else { ground.opacity(0.16) })
        .foreground(rgb(words).into())
        .hover(ground.opacity(0.85))
        .active(ground.opacity(0.7));
    Button::new(id)
        .custom(look)
        .disabled(!enabled)
        // The kit mixes the color of a custom button with the ground below it,
        // which looks as if it could not be pressed.
        .when(enabled, |button| button.bg(ground))
        .h(px(28.))
        .px(px(12.))
        .text_sm()
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(6.))
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .text_color(rgb(words))
                .child(icon(glyph, 14., words))
                .child(label),
        )
}

fn accept_request(id: &str) -> Value {
    json!({"assignmentId":id,"evidence":MARKED_DONE})
}

/// Only what the user has to end stands out.
pub(super) fn report_tint(item: &Assignment) -> u32 {
    if item.of_user() { AGENT_DONE } else { MUTED }
}

impl NativeManagementPanel {
    pub(super) fn accept_button(
        &self,
        message: &RoomMessage,
        item: &Assignment,
        cx: &mut Context<Self>,
    ) -> Button {
        let sent = self.rooms.accepting.contains(&item.id);
        let label = self.t(if sent { "Marking as Done…" } else { "Mark as Done" });
        let id = gpui::SharedString::from(format!("room-Done-{}", message.id));
        let worker = item.id.clone();
        main_button(id, label, UiIcon::Check, AGENT_DONE, !sent, cx)
            .on_click(cx.listener(move |panel, _, _, cx| panel.accept_in_room(&worker, cx)))
    }

    /// Does not wait for other requests of the room, or a press would be lost.
    pub(super) fn accept_in_room(&mut self, worker: &str, cx: &mut Context<Self>) {
        if !self.rooms.accepting.insert(worker.to_owned()) {
            return;
        }
        self.rooms.not_accepted.remove(worker);
        let relay = self.relay.clone();
        let (worker, payload) = (worker.to_owned(), accept_request(worker));
        cx.spawn(async move |owner, cx| {
            let done = cx
                .background_spawn(async move { relay.request("acceptAssignment", payload) })
                .await;
            let _ = owner.update(cx, |panel, cx| {
                panel.rooms.accepting.remove(&worker);
                if let Err(error) = &done {
                    let reason = host_reason(error).unwrap_or(NOT_ACCEPTED).to_owned();
                    panel.rooms.not_accepted.insert(worker, reason);
                }
                // What the card showed may have been old, also when it worked.
                panel.show_page(panel.rooms.page.clone());
                panel.look_again(cx);
                panel.load_peek(cx);
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    /// Why it was not marked as done, on the card it is about.
    pub(super) fn not_accepted(&self, message: &RoomMessage) -> Option<&String> {
        let worker = message.assignment_id.as_ref()?;
        let reason = self.rooms.not_accepted.get(worker)?;
        self.rooms.page_with(&message.id).is_last_report(message).then_some(reason)
    }

    /// Finished work that is not checked yet with the message of its report, the
    /// oldest first.
    pub(super) fn room_reports(&self) -> Vec<(Assignment, String)> {
        let Some(state) = &self.rooms.state else {
            return Vec::new();
        };
        let page = &self.rooms.page;
        let place = self.rooms.worktree.as_ref();
        let waits = state.workers.iter().filter(|item| {
            item.state == AssignmentState::Reported
                && place.is_none_or(|place| item.workspace_id == *place)
        });
        let mut waits = waits
            .filter_map(|item| Some((item.clone(), page.report_of(item)?)))
            .collect::<Vec<_>>();
        waits.sort_by(|(a, _), (b, _)| a.reported_at.cmp(&b.reported_at));
        waits
    }

    /// What the lead checked before it accepted the work.
    /// `words` is all of it, where the work only has its beginning.
    pub(super) fn evidence_line(
        &self,
        item: &Assignment,
        words: Option<&str>,
    ) -> Option<gpui::Div> {
        let words = words.unwrap_or(item.checked()?);
        let words = self.tf("What was checked: {evidence}", &[("evidence", words)]);
        Some(div().min_w_0().text_xs().text_color(rgb(AGENT_DONE)).child(words))
    }

    /// All that was said with an acceptance that shows only in this card.
    pub(super) fn accepted_words(&self, card: &str) -> Option<&str> {
        let mut hidden = self.rooms.accepted.iter();
        let (id, _) = hidden.find(|(_, place)| *place == card)?;
        Some(self.rooms.page.message(id)?.text.trim())
    }

    /// What someone looks at further up must not shrink, so a message that is
    /// on screen stays until it is out of view.
    pub(super) fn accepted_to_hide(&self, page: &RoomPage) -> AcceptedOnCards {
        let mut accepted = page.accepted_on_cards();
        let rows = &self.rooms.rows;
        if self.rooms.reading.arriving || at_end(rows) {
            return accepted;
        }
        let view = rows.viewport_bounds();
        for (at, row) in self.rooms.shown.iter().enumerate() {
            let on_screen = || {
                let row = rows.bounds_for_item(at);
                row.is_some_and(|row| row.bottom() > view.top() && row.top() < view.bottom())
            };
            if accepted.contains_key(&row.key)
                && !self.rooms.accepted.contains_key(&row.key)
                && on_screen()
            {
                accepted.remove(&row.key);
            }
        }
        accepted
    }

    pub(super) fn list_heading(&self, label: &str) -> gpui::Div {
        div()
            .px(px(6.))
            .pt(px(4.))
            .text_xs()
            .text_color(rgb(MUTED))
            .child(self.t(label))
    }

    /// One finished work. The whole line leads to its card.
    pub(super) fn report_row(
        &self,
        (item, message): &(Assignment, String),
        cx: &mut Context<Self>,
    ) -> gpui::Stateful<gpui::Div> {
        let one = RoomBusy::worker(item);
        let mut text = one.name.clone();
        if !one.title.is_empty() {
            text.push_str(" · ");
            text.push_str(&one.title);
        }
        let narrow = self.rooms.narrow.get();
        let place = self.work_place(Some(item)).map(|place| {
            let place = div().min_w_0().truncate().text_color(rgb(MUTED)).child(place);
            if narrow { place } else { place.flex_1() }
        });
        let (hint, message) = (self.t("Show in Chat"), message.clone());
        div()
            .id(gpui::SharedString::from(format!("room-report-{}", item.id)))
            .min_w_0()
            .min_h(px(28.))
            .px(px(6.))
            .py(px(2.))
            .flex()
            .items_center()
            .gap(px(6.))
            .rounded_md()
            .text_xs()
            .cursor_pointer()
            .hover(|row| row.bg(rgb(ELEVATED)))
            .tooltip(move |window, cx| {
                gpui_kit::component::tooltip::Tooltip::new(hint.clone()).build(window, cx)
            })
            .child(icon(UiIcon::Checks, 14., report_tint(item)).flex_shrink_0())
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .when(narrow, |text| text.flex_col())
                    .when(!narrow, |text| text.gap(px(6.)))
                    .child(div().min_w_0().truncate().child(text))
                    .children(place),
            )
            .child(icon(UiIcon::ChevronRight, 14., MUTED).flex_shrink_0())
            .on_click(cx.listener(move |panel, _, _, cx| {
                panel.go_to_message(message.clone(), cx);
            }))
    }
}
