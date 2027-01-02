//! A new conversation for the Agents of the lead: the advanced choices in the
//! dispatch settings and the lines of a worker's card.
use super::{model_menu_parts::menu_caption, *};
use alera_gpui_desktop::management_agent_renewal::{reason_words, Renewal};

const NOT_CHANGED: &str =
    "The lead could not be changed. Wait until it has answered, then try again.";

const MODES: [(&str, &str); 3] = [
    ("auto", "Renew Automatically"),
    ("remind", "Only Mark"),
    ("off", "Never Renew"),
];

impl NativeManagementPanel {
    fn set_agent_renewal(&mut self, what: &str, value: String, cx: &mut Context<Self>) {
        let payload = json!({"configId":format!("agentRenewal.{what}"),"value":value});
        self.change_room("setRoomLeadOption", payload, NOT_CHANGED, |_, _, _| {}, cx);
    }

    pub(super) fn renewal_notes(&self, renewal: Option<&Renewal>) -> Vec<String> {
        let Some(renewal) = renewal else {
            return Vec::new();
        };
        let words = |reason: Option<&str>| self.t(reason_words(reason));
        let mut notes = Vec::new();
        if let Some(reason) = renewal.renewed_reason.as_deref() {
            notes.push(self.tf(
                "Continued in a new conversation ({reason})",
                &[("reason", &words(Some(reason)))],
            ));
        }
        match renewal.state.as_str() {
            "afterDone" => notes
                .push(self.t("Cache expired. It gets a new conversation after this work is done.")),
            "due" => notes.push(self.tf(
                "New conversation before the next work ({reason})",
                &[("reason", &words(renewal.reason.as_deref()))],
            )),
            "expiring" => notes.push(self.t("Cache ends soon")),
            _ => {}
        }
        notes
    }

    /// Part of the dispatch settings. Each choice is saved at once.
    pub(super) fn agent_renewal_settings(&self, cx: &mut Context<Self>) -> Option<gpui::Div> {
        let renewal = self
            .rooms
            .state
            .as_ref()?
            .lead
            .as_ref()?
            .agent_renewal
            .clone()?;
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
        let modes = div()
            .flex()
            .flex_wrap()
            .gap_1()
            .children(MODES.map(|(mode, label)| {
                let id = gpui::SharedString::from(format!("management-agent-renewal-{mode}"));
                action(id, self.t(label), !busy)
                    .xsmall()
                    .selected(renewal.mode == mode)
                    .on_click(cx.listener(move |panel, _, _, cx| {
                        panel.set_agent_renewal("mode", mode.to_owned(), cx)
                    }))
            }));
        let mut numbers = Vec::new();
        for (what, label, chosen, offered) in [
            (
                "contentTokens",
                "Expired Conversation Limit (Tokens)",
                renewal.content_tokens,
                [0, 50_000, 100_000, 150_000, 200_000],
            ),
            (
                "compactions",
                "Compaction Limit",
                renewal.compactions,
                [0, 3, 6, 10, 20],
            ),
            ("jobs", "Job Limit", renewal.jobs, [0, 4, 8, 12, 20]),
            ("hours", "Hour Limit", renewal.hours, [0, 12, 24, 48, 72]),
        ] {
            // A value set elsewhere is shown as well.
            let mut offered = offered.to_vec();
            if !offered.contains(&chosen) {
                offered.push(chosen);
                offered.sort_unstable();
            }
            let choices = offered.into_iter().map(|number| {
                let id =
                    gpui::SharedString::from(format!("management-agent-renewal-{what}-{number}"));
                let text = match number {
                    0 => self.t("No Limit"),
                    _ => number.to_string(),
                };
                action(id, text, !busy)
                    .xsmall()
                    .selected(chosen == number)
                    .on_click(cx.listener(move |panel, _, _, cx| {
                        panel.set_agent_renewal(what, number.to_string(), cx)
                    }))
            });
            numbers.push(row(
                label,
                div().flex().flex_wrap().gap_1().children(choices),
            ));
        }
        Some(
            div()
                .flex()
                .flex_col()
                .gap_2()
                .child(menu_caption(self.t("Advanced")))
                .child(row("Renew Long Agent Conversations", modes))
                .child(menu_caption(self.t(
                    "Before new work, an Agent goes on in a new conversation in the same tab. Unfinished work always keeps its conversation.",
                )))
                .children(numbers),
        )
    }
}
