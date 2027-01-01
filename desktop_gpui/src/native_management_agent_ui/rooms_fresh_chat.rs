//! A new conversation for the lead: the reminder in the group chat and the
//! choices in the lead's settings. The Host decides and does everything.
use super::{model_menu_parts::menu_caption, *};
use alera_gpui_desktop::management_fresh_chat::FreshChat;

const NOT_RENEWED: &str = "The conversation of the lead could not be renewed. Try again.";
const NOT_DISABLED: &str = "The rule could not be disabled. Try again.";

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
        "retryLater" => "a while after the failed attempt",
        "stopped" => "you, after repeated failures",
        _ => return None,
    })
}

impl NativeManagementPanel {
    fn fresh_chat(&self) -> Option<FreshChat> {
        self.rooms.state.as_ref()?.lead.as_ref()?.fresh_chat.clone()
    }

    fn set_fresh_chat(&mut self, what: &str, value: String, cx: &mut Context<Self>) {
        let payload = json!({"configId":format!("freshChat.{what}"),"value":value});
        let failure = if what == "retireRule" {
            NOT_DISABLED
        } else {
            NOT_RENEWED
        };
        self.change_room("setRoomLeadOption", payload, failure, |_, _, _| {}, cx);
    }

    fn why_due(&self, fresh: &FreshChat) -> Option<String> {
        let (kind, value) = fresh.due.as_ref()?;
        Some(if kind == "growth" {
            let more = value.saturating_sub(100).to_string();
            self.tf(
                "After compaction it is still {percent}% larger than at the start.",
                &[("percent", &more)],
            )
        } else {
            self.tf(
                "This conversation was compacted {count} times.",
                &[("count", &value.to_string())],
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

    fn failure_lines(&self, fresh: &FreshChat) -> Option<gpui::Div> {
        if fresh.failure.is_none() && !fresh.stopped {
            return None;
        }
        let failed = fresh.failure.as_deref().map(|why| {
            let head = self.t("The last attempt failed.");
            div().child(head).child(self.t(why))
        });
        let stopped = fresh
            .stopped
            .then(|| self.t("Alera stopped trying. Press Renew Now to try again."));
        Some(
            div()
                .flex()
                .flex_col()
                .text_xs()
                .text_color(rgb(AGENT_BLOCKED))
                .children(failed)
                .children(stopped),
        )
    }

    /// Shown in the group chat from the time a new conversation is due. It can
    /// be folded to one line.
    pub(super) fn fresh_chat_card(&self, cx: &mut Context<Self>) -> Option<gpui::Div> {
        let fresh = self.fresh_chat()?;
        let why = self.why_due(&fresh);
        if why.is_none() && fresh.failure.is_none() {
            return None;
        }
        let open = self.rooms.fresh_card_open.unwrap_or(true);
        let fold = action(
            "management-fresh-chat-fold",
            self.t(if open { "Fold" } else { "Unfold" }),
            true,
        )
        .xsmall()
        .on_click(cx.listener(move |panel, _, _, cx| {
            panel.rooms.fresh_card_open = Some(!open);
            cx.notify();
        }));
        let title = div()
            .flex()
            .items_center()
            .gap_2()
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(self.t("Renew the Lead's Conversation")),
            )
            .child(fold);
        let card = div()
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
            .child(title);
        if !open {
            return Some(card);
        }
        let waits = if fresh.approved || fresh.mode == "auto" {
            &fresh.waits_for
        } else {
            &fresh.blocked_now
        };
        let approved = fresh.approved;
        let consent = if approved {
            Some("Agreed. Alera renews it once the context is nearly full.")
        } else {
            (fresh.mode == "remind").then_some(
                "If you agree, it is renewed once the context is nearly full, not right away.",
            )
        };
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
            card.children(why)
                .children(consent.map(|text| self.t(text)))
                .children(self.waiting_for(waits).map(menu_caption))
                .children(self.failure_lines(&fresh))
                .child(buttons),
        )
    }

    /// A source message covers the settings, so typed changes are not dropped.
    fn open_rule_source(&mut self, message: &str, cx: &mut Context<Self>) {
        let typed = self.rooms.lead_form.as_ref().is_some_and(|form| {
            let saved = self.known_lead().map(|lead| lead.instructions.as_str());
            saved != Some(form.instructions.read(cx).query())
        });
        if typed {
            self.rooms.error = Some("Save or cancel your changes before you open the message.");
            cx.notify();
            return;
        }
        self.rooms.lead_form = None;
        self.open_message_link(message, cx);
        cx.notify();
    }

    fn rule_rows(&self, fresh: &FreshChat, cx: &mut Context<Self>) -> gpui::Div {
        let mut rows = div().flex().flex_col().gap_2().child(
            div()
                .font_weight(gpui::FontWeight::MEDIUM)
                .child(self.t("Standing Rules")),
        );
        if fresh.rules.is_empty() {
            rows = rows.child(menu_caption(self.t("The lead has recorded no rules yet.")));
        }
        for (index, rule) in fresh.rules.iter().enumerate() {
            let date = rule.created_at.get(..10).unwrap_or_default();
            let about = format!("{} · {date}", rule.topic);
            let (source, id) = (rule.source_message_id.clone(), rule.id.clone());
            let buttons = div()
                .flex()
                .gap_2()
                .child(
                    action(
                        gpui::SharedString::from(format!("management-lead-rule-source-{index}")),
                        self.t("Source Message"),
                        true,
                    )
                    .xsmall()
                    .on_click(
                        cx.listener(move |panel, _, _, cx| panel.open_rule_source(&source, cx)),
                    ),
                )
                .child(
                    action(
                        gpui::SharedString::from(format!("management-lead-rule-off-{index}")),
                        self.t("Disable"),
                        !self.rooms.busy,
                    )
                    .xsmall()
                    .on_click(cx.listener(move |panel, _, _, cx| {
                        panel.set_fresh_chat("retireRule", id.clone(), cx)
                    })),
                );
            rows = rows.child(
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(div().child(rule.text.clone()))
                    .child(menu_caption(about))
                    .child(buttons),
            );
        }
        rows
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
        // `shift` is what the Host counts on top of the number shown.
        for (what, label, chosen, offered, shift) in [
            (
                "compactions",
                "Compactions Before It Is Due",
                fresh.compactions,
                [5, 10, 20, 30, 50].as_slice(),
                0,
            ),
            (
                "growthPercent",
                "Renew When This Much Larger After Compaction (%)",
                fresh.growth_percent,
                [25, 50, 100, 200].as_slice(),
                100,
            ),
            (
                "fillPercent",
                "Nearly Full at (%)",
                fresh.fill_percent,
                [70, 80, 85, 90, 95].as_slice(),
                0,
            ),
        ] {
            let chosen = chosen.saturating_sub(shift);
            // A value set elsewhere is shown as well.
            let mut offered = offered.to_vec();
            if !offered.contains(&chosen) {
                offered.push(chosen);
                offered.sort_unstable();
            }
            let choices = offered.into_iter().map(|number| {
                let id = gpui::SharedString::from(format!("management-fresh-chat-{what}-{number}"));
                action(id, number.to_string(), !busy)
                    .xsmall()
                    .selected(chosen == number)
                    .on_click(cx.listener(move |panel, _, _, cx| {
                        panel.set_fresh_chat(what, (number + shift).to_string(), cx)
                    }))
            });
            numbers.push(row(
                label,
                div().flex().flex_wrap().gap_1().children(choices),
            ));
        }
        let count = fresh.count.to_string();
        let problem = self.rooms.error.map(|error| {
            let text = match &self.rooms.reason {
                Some((of, reason)) if *of == error => self.t(reason),
                _ => self.t(error),
            };
            div().text_xs().text_color(rgb(AGENT_BLOCKED)).child(text)
        });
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
                .children(self.failure_lines(&fresh))
                .children(problem)
                .child(self.renew_button("management-fresh-chat-renew", &fresh, cx))
                .child(self.rule_rows(&fresh, cx)),
        )
    }
}
