//! Finished work. A button that stands out asks the lead to check it while
//! nobody does. Without a lead the user ends work of the user with it.
use super::{chat_list::at_end, rooms_peer, *};
use alera_gpui_desktop::{
    management_bot_work::{Assignment, MARKED_DONE},
    management_room_accepted::AcceptedOnCards,
    management_rooms::{RoomMessage, RoomPage},
};
use gpui_kit::component::button::{Button, ButtonCustomVariant};

const NOT_ASKED: &str = "The lead could not be asked. Try again.";
const NOT_ACCEPTED: &str = "The work could not be marked as done. Its state may have changed.";
/// Dark words are easier to read on the bright colors of a state.
const ON_BRIGHT: u32 = 0x101010;

pub(super) fn evidence(words: impl IntoElement) -> gpui::Div {
    div()
        .min_w_0()
        .text_xs()
        .text_color(rgb(AGENT_DONE))
        .child(words)
}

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
        .color(if enabled {
            ground
        } else {
            ground.opacity(0.16)
        })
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

/// With a lead nothing is accepted by the button.
fn finish_request(item: &Assignment) -> (&'static str, Value, &'static str) {
    let id = &item.id;
    if item.lead_check.is_some() {
        return ("askLeadToCheck", json!({"assignmentId":id}), NOT_ASKED);
    }
    let done = json!({"assignmentId":id,"evidence":MARKED_DONE});
    ("acceptAssignment", done, NOT_ACCEPTED)
}

/// Only what waits for the user, or is checked right now, stands out.
pub(super) fn report_tint(item: &Assignment) -> u32 {
    if item.is_being_checked() {
        return AGENT_WORKING;
    }
    if item.waits_for_user() {
        AGENT_DONE
    } else {
        MUTED
    }
}

impl NativeManagementPanel {
    pub(super) fn accept_button(
        &self,
        message: &RoomMessage,
        item: &Assignment,
        cx: &mut Context<Self>,
    ) -> Button {
        let sent = self.rooms.accepting.contains(&item.id);
        let (label, glyph) = match (item.lead_check.is_some(), sent) {
            (false, false) if item.remote.is_some() => ("Accept Work", UiIcon::Check),
            (false, true) if item.remote.is_some() => ("Accepting…", UiIcon::Check),
            (true, false) => ("Ask the Lead to Check", UiIcon::Checks),
            (true, true) => ("Asking the Lead…", UiIcon::Checks),
            (false, false) => ("Mark as Done", UiIcon::Check),
            (false, true) => ("Marking as Done…", UiIcon::Check),
        };
        let label = self.t(label);
        let id = gpui::SharedString::from(format!("room-Done-{}", message.id));
        let worker = item.clone();
        // Not while the other computer is being asked about this work.
        let free = !sent && !item.remote.as_ref().is_some_and(|remote| remote.checking);
        main_button(id, label, glyph, AGENT_DONE, free, cx)
            .on_click(cx.listener(move |panel, _, _, cx| panel.accept_in_room(&worker, cx)))
    }

    /// Does not wait for other requests of the room, or a press would be lost.
    pub(super) fn accept_in_room(&mut self, item: &Assignment, cx: &mut Context<Self>) {
        self.finish_in_room(item, false, cx);
    }

    /// `confirmed` only after the Host refused and the user agreed.
    fn finish_in_room(&mut self, item: &Assignment, confirmed: bool, cx: &mut Context<Self>) {
        let worker = item.id.clone();
        if !self.rooms.accepting.insert(worker.clone()) {
            return;
        }
        self.rooms.not_accepted.remove(&worker);
        let relay = self.relay.clone();
        let (method, mut payload, failure) = finish_request(item);
        if confirmed {
            payload["confirmed"] = json!(true);
        }
        let item = item.clone();
        cx.spawn(async move |owner, cx| {
            let done = cx
                .background_spawn(async move { relay.request(method, payload) })
                .await;
            let _ = owner.update(cx, |panel, cx| {
                panel.rooms.accepting.remove(&worker);
                let taken = done.as_ref().err().and_then(rooms_peer::taken_over);
                if let Some(computer) = taken.filter(|_| !confirmed) {
                    let then: rooms_peer::Then = std::rc::Rc::new(move |panel, cx| {
                        panel.finish_in_room(&item, true, cx);
                    });
                    panel.ask_again(computer, rooms_peer::PeerOrder::Accept, then, None, cx);
                } else if let Err(error) = &done {
                    let reason = host_reason(error).unwrap_or(failure).to_owned();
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

    /// Why it was not marked as done or cannot be checked, on the card it is
    /// about.
    pub(super) fn not_accepted(&self, message: &RoomMessage) -> Option<&String> {
        let worker = message.assignment_id.as_ref()?;
        let page = self.rooms.page_with(&message.id);
        let held = || page.workers.get(worker)?.lead_check_problem.as_ref();
        let reason = self.rooms.not_accepted.get(worker).or_else(held)?;
        page.is_last_report(message).then_some(reason)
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
    pub(super) fn evidence_line(&self, item: &Assignment, words: Option<&str>) -> Option<String> {
        let words = words.unwrap_or(item.checked()?);
        Some(self.tf("What was checked: {evidence}", &[("evidence", words)]))
    }

    /// The acceptance that shows only in this card.
    pub(super) fn accepted_words(&self, card: &str) -> Option<&RoomMessage> {
        let mut hidden = self.rooms.accepted.iter();
        let (id, _) = hidden.find(|(_, place)| *place == card)?;
        self.rooms.page.message(id)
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

    /// The same as the button of the card, which may be far away.
    fn ask_from_list(&self, item: &Assignment, cx: &mut Context<Self>) -> Option<Button> {
        item.lead_check.filter(|_| item.waits_for_user())?;
        let sent = self.rooms.accepting.contains(&item.id);
        let label = self.t(if sent {
            "Asking the Lead…"
        } else {
            "Ask the Lead to Check"
        });
        let id = gpui::SharedString::from(format!("room-ask-{}", item.id));
        let item = item.clone();
        let button = Button::new(id).ghost().xsmall().disabled(sent);
        let words = div().text_color(rgb(AGENT_DONE)).child(label);
        Some(
            button
                .child(words)
                .on_click(cx.listener(move |panel, _, _, cx| {
                    // The line below leads to the card.
                    cx.stop_propagation();
                    panel.accept_in_room(&item, cx);
                })),
        )
    }

    pub(super) fn list_heading(&self, label: &str) -> gpui::Div {
        div()
            .px(px(6.))
            .pt(px(4.))
            .text_xs()
            .text_color(rgb(MUTED))
            .child(label.to_owned())
    }

    /// One finished work. The whole line leads to its card.
    pub(super) fn report_row(
        &self,
        (item, message): &(Assignment, String),
        cx: &mut Context<Self>,
    ) -> gpui::Stateful<gpui::Div> {
        let one = self.busy_worker(item);
        let mut text = one.name.clone();
        if !one.title.is_empty() {
            text.push_str(" · ");
            text.push_str(&one.title);
        }
        let narrow = self.rooms.narrow.get();
        let place = self.work_place(Some(item)).map(|place| {
            let place = div()
                .min_w_0()
                .truncate()
                .text_color(rgb(MUTED))
                .child(place);
            if narrow {
                place
            } else {
                place.flex_1()
            }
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
            .child(match item.is_being_checked() {
                true => self.busy_sign(false),
                false => icon(UiIcon::Checks, 14., report_tint(item))
                    .flex_shrink_0()
                    .into_any_element(),
            })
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
            .children(self.merge_wait(item, false, false, cx))
            .children(self.ask_from_list(item, cx))
            .child(icon(UiIcon::ChevronRight, 14., MUTED).flex_shrink_0())
            .on_click(cx.listener(move |panel, _, _, cx| {
                panel.go_to_message(message.clone(), cx);
            }))
    }

    /// The room and the chat of the Bot read their work in different ways.
    fn hand_report_now(&mut self, id: &str, in_chat: bool, cx: &mut Context<Self>) {
        let request = json!({"assignmentId":id});
        if !in_chat {
            return self.change_checks("handLeadReportNow", request, cx);
        }
        // The Host tells that the work changed, which reads the card again.
        self.request(
            "handLeadReportNow",
            request,
            |panel, result, _| {
                if result.is_err() {
                    panel.error = Some("The report could not be handed to the lead.".into());
                }
            },
            cx,
        );
    }

    /// That a report waits for others, and the button that ends the wait.
    /// When the lead gets a waiting report at the latest.
    pub(super) fn merge_note(&self, item: &Assignment) -> Option<String> {
        let until = chrono::DateTime::parse_from_rfc3339(item.merge_until.as_deref()?).ok()?;
        let time = until
            .with_timezone(&chrono::Local)
            .format("%H:%M")
            .to_string();
        Some(self.tf(
            "Waiting to be merged. The lead gets it by {time} at the latest.",
            &[("time", &time)],
        ))
    }

    /// Ends the wait from the buttons of a card of the group chat.
    pub(super) fn hand_now_button(&self, item: &Assignment, cx: &mut Context<Self>) -> Button {
        let id = item.id.clone();
        let element = gpui::SharedString::from(format!("room-card-report-now-{id}"));
        localized_action(self.locale, element, "Handle Now", !self.rooms.busy)
            .xsmall()
            .on_click(cx.listener(move |panel, _, _, cx| panel.hand_report_now(&id, false, cx)))
    }

    /// `on_card` lets the time wrap, and `false` keeps the list to one line.
    pub(super) fn merge_wait(
        &self,
        item: &Assignment,
        on_card: bool,
        in_chat: bool,
        cx: &mut Context<Self>,
    ) -> Option<gpui::Div> {
        let note = self.merge_note(item)?;
        let id = item.id.clone();
        let now = div()
            .id(gpui::SharedString::from(format!("room-report-now-{id}")))
            .px(px(6.))
            .rounded_md()
            .cursor_pointer()
            .hover(|button| button.bg(rgb(ELEVATED)))
            .child(self.t("Handle Now"))
            .on_click(cx.listener(move |panel, _, _, cx| {
                cx.stop_propagation();
                panel.hand_report_now(&id, in_chat, cx);
            }));
        Some(
            div()
                .flex()
                .items_center()
                .gap(px(6.))
                .min_w_0()
                .when(on_card, |line| line.flex_wrap())
                .child(
                    div()
                        .min_w_0()
                        .when(!on_card, |note| note.truncate())
                        .text_color(rgb(MUTED))
                        .child(note),
                )
                .child(now.flex_shrink_0()),
        )
    }
}
