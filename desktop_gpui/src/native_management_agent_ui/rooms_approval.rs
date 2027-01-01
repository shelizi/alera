//! The lead asks to be allowed something, above the composer. Only the
//! user in person answers, and never by accident.
use super::{
    permission_view::{exact_text, option_name, problem, selectable},
    rooms_folded,
    rooms_working::RoomPlace,
    *,
};
use alera_gpui_desktop::management_bot_work::WorkerApproval;

/// A click meant for what was here before must not allow anything.
const SETTLE: Duration = Duration::from_millis(600);
const NOT_ANSWERED: &str =
    "The answer was not given. The Agent may ask for something else now.";

#[derive(Clone, Debug, PartialEq)]
pub(super) struct AskAnswer {
    pub label: String,
    pub allows: bool,
    pub payload: Value,
}

#[derive(Clone, Debug, PartialEq)]
pub(super) struct RoomAsk {
    /// Exactly this request.
    pub key: String,
    pub who: String,
    pub title: String,
    pub detail: String,
    /// Why an answer is missing.
    pub note: Option<String>,
    pub answers: Vec<AskAnswer>,
    pub open: Option<RoomPlace>,
}

/// The request of the lead. The review says which answers can be given, and
/// denying is always one of them.
fn lead_ask(locale: UiLocale, name: &str, approval: &Value) -> Option<RoomAsk> {
    let asked = WorkerApproval::read(approval)?;
    let review = &approval["permission"]["review"];
    let options = approval["permission"]["params"]["options"].as_array()?;
    let answer = |option: Option<&Value>| {
        let mut payload = json!({"permissionKey":asked.id,"optionId":null});
        for key in ["managementSessionId", "generation", "turnId"] {
            payload[key] = approval[key].clone();
        }
        if let Some(option) = option {
            payload["optionId"] = option["optionId"].clone();
        }
        payload
    };
    let known = options.iter().filter(|option| selectable(review, option));
    let mut answers = known
        .map(|option| AskAnswer {
            label: option_name(locale, option),
            allows: !field(option, "kind").starts_with("reject"),
            payload: answer(Some(option)),
        })
        .collect::<Vec<_>>();
    if answers.iter().all(|answer| answer.allows) {
        answers.push(AskAnswer {
            label: management_tr(locale, "Deny"),
            allows: false,
            payload: answer(None),
        });
    }
    // Denying comes first.
    answers.sort_by_key(|answer| answer.allows);
    let chat = approval["managementSessionId"].as_str()?.to_owned();
    Some(RoomAsk {
        key: format!("{chat}:{}:{}", field(approval, "turnId"), asked.id),
        who: name.to_owned(),
        title: asked.title,
        detail: asked.detail,
        note: problem(review, options).map(|line| management_tr(locale, line)),
        answers,
        open: Some(RoomPlace::Chat(chat)),
    })
}

impl NativeManagementPanel {
    /// Agents in a Terminal answer there, so only the lead asks here.
    pub(super) fn room_ask(&self) -> Option<RoomAsk> {
        let lead = self.known_lead()?;
        lead_ask(self.locale, &lead.name, &lead.approval)
    }

    /// Runs with every look, so a new request starts its own wait.
    pub(super) fn note_ask(&mut self, cx: &mut Context<Self>) {
        let first = self.room_ask().map(|ask| ask.key);
        if first.as_ref() == self.rooms.asked.as_ref().map(|(key, _)| key) {
            return;
        }
        self.rooms.asked = first.map(|key| (key, Instant::now()));
        cx.notify();
        if self.rooms.asked.is_some() {
            cx.spawn(async move |owner, cx| {
                cx.background_executor().timer(SETTLE).await;
                let _ = owner.update(cx, |_, cx| cx.notify());
            })
            .detach();
        }
    }

    pub(super) fn ask_settled(&self) -> bool {
        let since = self.rooms.asked.as_ref().map(|(_, since)| since);
        since.is_some_and(|since| since.elapsed() >= SETTLE)
    }

    pub(super) fn answer_ask(&mut self, key: &str, index: usize, cx: &mut Context<Self>) {
        let Some(ask) = self.room_ask().filter(|ask| ask.key == key) else {
            return;
        };
        let Some(answer) = ask.answers.get(index) else {
            return;
        };
        if answer.allows && !self.ask_settled() {
            return;
        }
        let payload = answer.payload.clone();
        self.change_room("permission", payload, NOT_ANSWERED, |_, _, _| {}, cx);
    }

    pub(super) fn room_approval(&self, cx: &mut Context<Self>) -> Option<gpui::Div> {
        let ask = self.room_ask()?;
        let settled = self.ask_settled() && !self.rooms.busy;
        let muted = || div().min_w_0().text_xs().text_color(rgb(MUTED));
        let who = self.tf("{name} asks for your permission", &[("name", &ask.who)]);
        let answers = ask.answers.iter().enumerate().map(|(index, answer)| {
            let id = gpui::SharedString::from(format!("room-answer-{}-{index}", ask.key));
            let enabled = !self.rooms.busy && (settled || !answer.allows);
            let key = ask.key.clone();
            let button = gpui_kit::component::button::Button::new(id)
                .small()
                .outline()
                .label(answer.label.clone())
                .disabled(!enabled)
                .on_click(cx.listener(move |panel, _, _, cx| {
                    panel.answer_ask(&key, index, cx);
                }));
            let allows = answer.allows;
            // Enter is pressed for many reasons, so it never allows.
            let keep = move |key: &gpui::Keystroke, cx: &mut gpui::App| {
                if allows && matches!(key.key.as_str(), "enter" | "return") {
                    cx.stop_propagation();
                }
            };
            div()
                .capture_key_down(move |event, _, cx| keep(&event.keystroke, cx))
                .capture_key_up(move |event, _, cx| keep(&event.keystroke, cx))
                .child(button)
        });
        let answers = answers.collect::<Vec<_>>();
        let open = ask.open.clone().map(|place| {
            let label = self.t("Open Agent");
            rooms_folded::open_button("management-room-ask-open", label, false, true)
                .on_click(cx.listener(move |panel, _, _, cx| {
                    panel.open_room_place(place.clone(), cx);
                }))
        });
        let card = div()
            .w_full()
            .min_w_0()
            .p_3()
            .flex()
            .flex_col()
            .gap_2()
            .rounded(px(10.))
            .border_1()
            .border_color(rgb(AGENT_WAITING))
            .bg(rgb(ELEVATED))
            .child(
                muted()
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .child(icon(UiIcon::ShieldQuestion, 14., AGENT_WAITING).flex_shrink_0())
                    .child(div().min_w_0().child(who)),
            )
            .child(
                div()
                    .id("management-room-ask-title")
                    .max_h(px(80.))
                    .overflow_y_scroll()
                    .font_weight(gpui::FontWeight::MEDIUM)
                    .child(ask.title.clone()),
            )
            .when(!ask.detail.is_empty(), |card| {
                card.child(exact_text(
                    "management-room-ask-detail",
                    ask.detail.clone(),
                    160.,
                ))
            })
            .children(
                ask.note
                    .clone()
                    .map(|note| div().min_w_0().text_xs().child(note)),
            )
            .child(div().flex().flex_wrap().gap_2().children(open).children(answers));
        Some(transcript_view::column(card))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn approval() -> Value {
        json!({"id":"key","title":"Run tests","detail":"cargo test","since":"2026-12-27T10:00:00Z",
            "managementSessionId":"chat","generation":"g","turnId":"t","permission":{
                "params":{"options":[
                    {"optionId":"once","name":"Allow","kind":"allow_once"},
                    {"optionId":"ever","name":"Always","kind":"allow_always"},
                    {"optionId":"no","name":"Deny","kind":"reject_once"}]},
                "review":{"reason":"ready","selectableOptionIds":["once","no"]}}})
    }

    #[test]
    fn management_room_approval_of_the_lead_answers_exactly_one_request() {
        let ask = lead_ask(UiLocale::English, "Scout", &approval()).unwrap();
        let labels = ask.answers.iter().map(|answer| (answer.label.as_str(), answer.allows));
        assert_eq!(labels.collect::<Vec<_>>(), [("Deny", false), ("Allow", true)]);
        assert_eq!(
            ask.answers[1].payload,
            json!({"managementSessionId":"chat","generation":"g","turnId":"t",
                "permissionKey":"key","optionId":"once"})
        );
        assert_eq!(ask.detail, "cargo test");
    }

    #[test]
    fn management_room_approval_that_is_not_complete_can_still_be_denied() {
        let mut changed = approval();
        changed["permission"]["review"] =
            json!({"reason":"toolEvidenceChanged","selectableOptionIds":["no"]});
        let ask = lead_ask(UiLocale::English, "Scout", &changed).unwrap();
        assert!(ask.answers.iter().all(|answer| !answer.allows));
        assert!(ask.note.is_some());
        assert!(lead_ask(UiLocale::English, "Scout", &Value::Null).is_none());
        // Without an answer that denies, the request itself is cancelled.
        let mut only = approval();
        only["permission"]["review"]["selectableOptionIds"] = json!(["once"]);
        let ask = lead_ask(UiLocale::English, "Scout", &only).unwrap();
        assert_eq!(ask.answers[0].label, "Deny");
        assert!(ask.answers[0].payload["optionId"].is_null());
    }
}
