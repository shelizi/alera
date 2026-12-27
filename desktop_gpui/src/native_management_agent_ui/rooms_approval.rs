//! An Agent that asks to be allowed something, above the composer. Only the
//! user in person answers, and never by accident.
use super::{
    permission_view::{option_name, selectable},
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
    pub place: String,
    /// What the Agent works on.
    pub work: String,
    pub title: String,
    pub detail: String,
    pub method: &'static str,
    pub answers: Vec<AskAnswer>,
    pub open: Option<RoomPlace>,
}

/// The request of the lead, only when it is known completely.
fn lead_ask(locale: UiLocale, name: &str, approval: &Value) -> Option<RoomAsk> {
    let asked = WorkerApproval::read(approval)?;
    let review = &approval["permission"]["review"];
    if review["reason"] != "ready" {
        return None;
    }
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
        place: String::new(),
        work: String::new(),
        title: asked.title,
        detail: asked.detail,
        method: "permission",
        answers,
        open: Some(RoomPlace::Chat(chat)),
    })
}

impl NativeManagementPanel {
    /// Everyone who asks. The one on screen stays until it is answered.
    pub(super) fn room_asks(&self) -> Vec<RoomAsk> {
        let lead = self.known_lead();
        let lead = lead.and_then(|lead| lead_ask(self.locale, &lead.name, &lead.approval));
        let state = self.rooms.state.iter();
        let state = state.filter(|state| state.can("approvals"));
        let workers = state.flat_map(|state| &state.workers).filter_map(|item| {
            let asked = item.approval.clone()?;
            let answer = |label: &str, allows: bool| AskAnswer {
                label: self.t(label),
                allows,
                payload: json!({"assignmentId":item.id,"approvalId":asked.id,"allow":allows}),
            };
            Some(RoomAsk {
                key: format!("{}:{}", item.id, asked.id),
                who: item.profile_name.clone(),
                place: item.workspace_name.clone(),
                work: item.title.clone(),
                answers: vec![answer("Deny", false), answer("Allow", true)],
                title: asked.title,
                detail: asked.detail,
                method: "answerWorkerApproval",
                open: rooms_working::RoomBusy::worker(item).place,
            })
        });
        let mut asks = lead.into_iter().chain(workers).collect::<Vec<_>>();
        let shown = self.rooms.asked.as_ref().map(|(key, _)| key);
        asks.sort_by_key(|ask| Some(&ask.key) != shown);
        asks
    }

    /// Runs with every look, so a new request starts its own wait.
    pub(super) fn note_ask(&mut self, cx: &mut Context<Self>) {
        let first = self.room_asks().into_iter().next().map(|ask| ask.key);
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
        let asks = self.room_asks();
        let Some(ask) = asks.iter().find(|ask| ask.key == key) else {
            return;
        };
        let Some(answer) = ask.answers.get(index) else {
            return;
        };
        if answer.allows && !self.ask_settled() {
            return;
        }
        let payload = answer.payload.clone();
        self.change_room(ask.method, payload, NOT_ANSWERED, |_, _, _| {}, cx);
    }

    pub(super) fn room_approval(&self, cx: &mut Context<Self>) -> Option<gpui::Div> {
        let asks = self.room_asks();
        let ask = asks.first()?;
        let settled = self.ask_settled() && !self.rooms.busy;
        let muted = || div().min_w_0().text_xs().text_color(rgb(MUTED));
        let count = asks.len().to_string();
        let place = Some(ask.place.clone()).filter(|place| !place.is_empty());
        let more = (asks.len() > 1).then(|| self.tf("{count} are waiting", &[("count", &count)]));
        let who = self.tf("{name} asks for your permission", &[("name", &ask.who)]);
        let head = std::iter::once(who).chain(place).chain(more);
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
            action("management-room-ask-open", self.t("Open Agent"), true)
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
                    .child(div().min_w_0().child(head.collect::<Vec<_>>().join(" · "))),
            )
            .child(
                div()
                    .id("management-room-ask-title")
                    .max_h(px(80.))
                    .overflow_y_scroll()
                    .font_weight(gpui::FontWeight::MEDIUM)
                    .child(ask.title.clone()),
            )
            .when(!ask.work.is_empty(), |card| {
                card.child(muted().truncate().child(ask.work.clone()))
            })
            .when(!ask.detail.is_empty(), |card| {
                card.child(
                    div()
                        .id("management-room-ask-detail")
                        .max_h(px(160.))
                        .overflow_y_scroll()
                        .p_2()
                        .rounded_md()
                        .bg(rgb(TOOLBAR))
                        .font_family("JetBrains Mono")
                        .text_xs()
                        .child(ask.detail.clone()),
                )
            })
            .child(div().flex().flex_wrap().gap_2().children(answers).children(open));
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
        assert_eq!((ask.method, ask.detail.as_str()), ("permission", "cargo test"));
    }

    #[test]
    fn management_room_approval_that_is_not_complete_is_not_offered() {
        let mut changed = approval();
        changed["permission"]["review"]["reason"] = json!("changed");
        assert!(lead_ask(UiLocale::English, "Scout", &changed).is_none());
        assert!(lead_ask(UiLocale::English, "Scout", &Value::Null).is_none());
        // Without an answer that denies, the request itself is cancelled.
        let mut only = approval();
        only["permission"]["review"]["selectableOptionIds"] = json!(["once"]);
        let ask = lead_ask(UiLocale::English, "Scout", &only).unwrap();
        assert_eq!(ask.answers[0].label, "Deny");
        assert!(ask.answers[0].payload["optionId"].is_null());
    }
}
