//! A new conversation for the lead: the reminder in the group chat and the
//! choices in the lead's settings. The Host decides and does everything.
use super::{model_menu_parts::menu_caption, *};
use alera_gpui_desktop::management_fresh_chat::FreshChat;

const NOT_RENEWED: &str = "The conversation of the lead could not be renewed. Try again.";

const MODES: [(&str, &str); 3] = [
    ("remind", "Ask First"),
    ("auto", "Renew Automatically"),
    ("off", "Never Renew"),
];

fn wait_words(wait: &str) -> Option<&'static str> {
    Some(match wait {
        "busy" => "the lead to finish its work",
        "reports" => "unchecked reports",
        "messages" => "messages that are on their way",
        "approval" => "an approval",
        "recentUser" => "ten quiet minutes after your message",
        "notFull" => "a nearly full context",
        "dailyLimit" => "the next day",
        _ => return None,
    })
}

impl NativeManagementPanel {
    fn fresh_chat(&self) -> Option<FreshChat> {
        self.rooms.state.as_ref()?.lead.as_ref()?.fresh_chat.clone()
    }

    fn set_fresh_chat(&mut self, what: &str, value: String, cx: &mut Context<Self>) {
        let payload = json!({"configId":format!("freshChat.{what}"),"value":value});
        self.change_room("setRoomLeadOption", payload, NOT_RENEWED, |_, _, _| {}, cx);
    }

    fn why_due(&self, fresh: &FreshChat) -> Option<String> {
        let (kind, value) = fresh.due.as_ref()?;
        let value = value.to_string();
        Some(if kind == "growth" {
            self.tf(
                "After compaction it still holds {percent}% of what it began with.",
                &[("percent", &value)],
            )
        } else {
            self.tf(
                "This conversation was compacted {count} times.",
                &[("count", &value)],
            )
        })
    }

    fn waiting_for(&self, waits: &[String]) -> Option<String> {
        let reasons: Vec<_> = waits
            .iter()
            .filter_map(|wait| wait_words(wait))
            .map(|words| self.t(words))
            .collect();
        (!reasons.is_empty()).then(|| {
            self.tf(
                "It waits for: {reasons}",
                &[("reasons", &reasons.join(", "))],
            )
        })
    }

    fn renew_button(
        &self,
        id: &'static str,
        fresh: &FreshChat,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let free = fresh.blocked_now.is_empty() && !self.rooms.busy;
        div().child(action(id, self.t("Renew Now"), free).xsmall().on_click(
            cx.listener(|panel, _, _, cx| panel.set_fresh_chat("renew", "now".to_owned(), cx)),
        ))
    }

    /// Shown in the group chat from the time a new conversation is due.
    pub(super) fn fresh_chat_card(&self, cx: &mut Context<Self>) -> Option<gpui::Div> {
        let fresh = self.fresh_chat()?;
        let why = self.why_due(&fresh)?;
        let waits = if fresh.approved || fresh.mode == "auto" {
            &fresh.waits_for
        } else {
            &fresh.blocked_now
        };
        let approved = fresh.approved;
        let agree = (fresh.mode == "remind").then(|| {
            let title = if approved {
                "Withdraw Agreement"
            } else {
                "Agree"
            };
            action(
                "management-fresh-chat-agree",
                self.t(title),
                !self.rooms.busy,
            )
            .xsmall()
            .on_click(cx.listener(move |panel, _, _, cx| {
                let choice = if approved { "no" } else { "yes" };
                panel.set_fresh_chat("approve", choice.to_owned(), cx)
            }))
        });
        let buttons = div()
            .flex()
            .flex_wrap()
            .gap_2()
            .children(agree)
            .child(self.renew_button("management-fresh-chat-now", &fresh, cx));
        Some(
            div()
                .mx_3()
                .my_1()
                .p_2()
                .flex()
                .flex_col()
                .gap_1()
                .rounded_md()
                .border_1()
                .border_color(rgb(MUTED))
                .text_xs()
                .child(self.t("Renew the Lead's Conversation"))
                .child(why)
                .children(
                    approved.then(|| {
                        self.t("Agreed. Alera renews it once the context is nearly full.")
                    }),
                )
                .children(self.waiting_for(waits).map(menu_caption))
                .child(buttons),
        )
    }

    /// Part of the lead's settings. Each choice is saved at once.
    pub(super) fn fresh_chat_settings(&self, cx: &mut Context<Self>) -> Option<gpui::Div> {
        let fresh = self.fresh_chat()?;
        let busy = self.rooms.busy;
        let row = |label: &str, choices: gpui::Div| {
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .justify_between()
                .gap_2()
                .child(
                    div()
                        .font_weight(gpui::FontWeight::MEDIUM)
                        .child(self.t(label)),
                )
                .child(choices)
        };
        let modes = MODES.into_iter().map(|(mode, title)| {
            let id = gpui::SharedString::from(format!("management-fresh-chat-{mode}"));
            action(id, self.t(title), !busy)
                .xsmall()
                .selected(fresh.mode == mode)
                .on_click(cx.listener(move |panel, _, _, cx| {
                    panel.set_fresh_chat("mode", mode.to_owned(), cx)
                }))
        });
        let modes = div().flex().flex_wrap().gap_1().children(modes);
        let mut numbers = Vec::new();
        for (what, label, chosen, offered) in [
            (
                "compactions",
                "Compactions Before It Is Due",
                fresh.compactions,
                [5, 10, 20, 30, 50].as_slice(),
            ),
            (
                "growthPercent",
                "Growth After Compaction (%)",
                fresh.growth_percent,
                [125, 150, 200, 300].as_slice(),
            ),
            (
                "fillPercent",
                "Nearly Full at (%)",
                fresh.fill_percent,
                [70, 80, 85, 90, 95].as_slice(),
            ),
        ] {
            let choices = offered.iter().map(|&number| {
                let id = gpui::SharedString::from(format!("management-fresh-chat-{what}-{number}"));
                action(id, number.to_string(), !busy)
                    .xsmall()
                    .selected(chosen == number)
                    .on_click(cx.listener(move |panel, _, _, cx| {
                        panel.set_fresh_chat(what, number.to_string(), cx)
                    }))
            });
            numbers.push(row(label, div().flex().gap_1().children(choices)));
        }
        let count = fresh.count.to_string();
        Some(
            div()
                .flex()
                .flex_col()
                .gap_2()
                .child(row("Renew the Lead's Conversation", modes))
                .child(menu_caption(self.t(
                    "The lead goes on in a new conversation of its Agent in the same chat. Your rules and the open work are passed on.",
                )))
                .children(numbers)
                .child(menu_caption(
                    self.tf("Compactions so far: {count}", &[("count", &count)]),
                ))
                .children(self.why_due(&fresh).map(menu_caption))
                .children(self.waiting_for(&fresh.blocked_now).map(menu_caption))
                .child(self.renew_button("management-fresh-chat-renew", &fresh, cx)),
        )
    }
}
