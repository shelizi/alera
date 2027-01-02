//! Actions an Agent proposes. Open ones wait above the composer, which stays;
//! decided ones are receipts at the end of the transcript.
use super::*;

use super::transcript_line::{opened, TranscriptLine};

fn action_title(kind: &str) -> &'static str {
    match kind {
        "settings" => "Review settings changes",
        "openTerminal" => "Open Terminal",
        "resumeSession" => "Resume Agent session",
        "agentMessage" => "Review Agent instruction",
        "startWorker" => "Start an Agent for a task",
        "terminalInput" => "Review Terminal input",
        _ => "Management action",
    }
}

impl NativeManagementPanel {
    pub(super) fn pending_actions(&self, cx: &mut Context<Self>) -> Option<gpui::AnyElement> {
        let cards = self.action_cards(&|item| item["status"] == "pendingApproval", cx);
        (!cards.is_empty()).then(|| {
            div()
                .id("management-pending-actions")
                .max_h(self.half_height)
                .overflow_y_scroll()
                .flex()
                .flex_col()
                .gap_2()
                .children(cards)
                .into_any_element()
        })
    }

    /// Whether an action has no place in the conversation, so it is told below
    /// the newest message. One whose line is just not loaded is not told.
    pub(super) fn untold(&self, item: &Value) -> bool {
        let action = item["actionId"].as_str();
        let mut lines = self.messages.iter();
        if self.has_worker_card(item)
            || action.is_some() && lines.any(|line| line.action_id.as_deref() == action)
        {
            return false;
        }
        let cache = self.selected.as_ref().and_then(|id| self.caches.get(id));
        let turn = &self.view["live"]["turnId"];
        cache.is_some_and(|cache| !cache.has_older && !cache.gap && !cache.pruned)
            || turn.is_string() && item["turnId"] == *turn
    }

    /// An action where it happened. The line opens to what was asked for and
    /// what became of it.
    pub(super) fn action_line(
        &self,
        action: &str,
        message: &ManagementMessage,
        local: &LocalSession,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let named = |rows: &Value| {
            let mut rows = rows.as_array()?.iter();
            rows.find(|row| row["actionId"] == action).cloned()
        };
        let live = named(&self.view["live"]["actions"]);
        let saved = named(&self.view["recentActionReceipts"]);
        let kind = live
            .as_ref()
            .and_then(|live| live["action"]["kind"].as_str())
            .or(saved
                .as_ref()
                .and_then(|saved| saved["actionKind"].as_str()));
        let status = self.status_text(&message.text);
        let known = live.is_some() || saved.is_some();
        let open = local.chat.open_actions.contains(action);
        let line = TranscriptLine {
            id: format!("management-action-{action}"),
            icon: Some((UiIcon::Shield, MUTED)),
            label: match kind {
                Some(kind) => format!("{} · {status}", self.t(action_title(kind))),
                None => status,
            },
            open: known.then_some(open),
            ..Default::default()
        }
        .render();
        let (target, row) = (action.to_owned(), format!("message:{}", message.key));
        let line = line.when(known, |line| {
            line.on_click(cx.listener(move |panel, _, _, cx| {
                if let Some(local) = panel.selected_local() {
                    if !local.chat.open_actions.remove(&target) {
                        local.chat.open_actions.insert(target.clone());
                    }
                    local.history_list.pause_following_tail();
                    local.dirty_row(&row);
                }
                cx.notify();
            }))
        });
        let body = div()
            .w_full()
            .min_w_0()
            .flex()
            .flex_col()
            .items_start()
            .child(line);
        if !known || !open {
            return body.into_any_element();
        }
        let cards = self.action_cards(
            &|item| item["actionId"] == action && item["status"] != "pendingApproval",
            cx,
        );
        let receipt = saved.map(|saved| self.receipt_text(&saved).into_any_element());
        body.child(
            opened(cards.into_iter().chain(receipt))
                .w_full()
                .py_1()
                .gap_2(),
        )
        .into_any_element()
    }

    pub(super) fn receipt_text(&self, receipt: &Value) -> gpui::Div {
        let task_note = match receipt["taskStatus"].as_str() {
            Some("startObserved") => "Matching native turn started; end not confirmed.",
            Some("turnEnded") => "Matching native turn ended; work success is not verified.",
            Some("interrupted") => "Matching native turn was interrupted.",
            Some("notObserved") => "Agent turn not verified.",
            _ => "",
        };
        div().text_xs().child(format!(
            "{}\n{}\n{}\n{}",
            field(receipt, "updatedAt"),
            field(receipt, "actionId"),
            field(receipt, "note"),
            self.t(task_note)
        ))
    }

    pub(super) fn action_cards(
        &self,
        shown: &dyn Fn(&Value) -> bool,
        cx: &mut Context<Self>,
    ) -> Vec<gpui::AnyElement> {
        let mut cards = vec![];
        let Some(scope) = self.view_scope() else {
            return cards;
        };
        let enabled = !self.busy && self.scope().as_ref() == Some(&scope);
        if let Some(actions) = self.view["live"]["actions"].as_array() {
            for item in actions.iter().rev() {
                if !shown(item) {
                    continue;
                }
                let pending = item["status"] == "pendingApproval";
                let id = field(item, "actionId");
                let turn = field(item, "turnId");
                let status = field(item, "status");
                let known = matches!(
                    item["action"]["kind"].as_str(),
                    Some(
                        "settings"
                            | "openTerminal"
                            | "resumeSession"
                            | "agentMessage"
                            | "terminalInput"
                            | "startWorker"
                    )
                );
                let details = review_text(&item["action"]);
                let can_approve = known
                    && details.is_some()
                    && match item["action"]["kind"].as_str() {
                        Some("terminalInput") => terminal_input_review_complete(&item["action"]),
                        Some("startWorker") => start_worker_review_complete(&item["action"]),
                        _ => true,
                    };
                let mut card = div()
                    .w_full()
                    .min_w_0()
                    .rounded(px(10.))
                    .border_1()
                    .border_color(rgb(BORDER_ACTIVE))
                    .bg(rgb(ELEVATED))
                    .p_3()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(self.tf(
                        "Management action: {status}",
                        &[("status", &self.t(&status))],
                    ))
                    .child(
                        div()
                            .id(gpui::SharedString::from(format!("management-review-{id}")))
                            .text_xs()
                            // The buttons stay in sight below a long review.
                            .when(pending, |review| {
                                review
                                    .max_h((self.half_height - px(90.)).max(px(80.)))
                                    .overflow_y_scroll()
                            })
                            .child(
                                details.unwrap_or_else(|| {
                                    self.t("Incomplete review; do not approve.")
                                }),
                            ),
                    )
                    .children(
                        item["action"]["dispatchInstructions"]
                            .as_str()
                            .filter(|text| !text.trim().is_empty())
                            .map(|instructions| {
                                div()
                                    .flex()
                                    .flex_col()
                                    .gap(px(2.))
                                    .text_xs()
                                    .child(
                                        div()
                                            .font_weight(gpui::FontWeight::MEDIUM)
                                            .child(self.t("Project dispatch instructions:")),
                                    )
                                    .child(
                                        div().text_color(rgb(MUTED)).child(instructions.to_owned()),
                                    )
                            }),
                    );
                if !item["result"].is_null() {
                    card = card.child(
                        div().text_xs().child(
                            review_text(&item["result"])
                                .unwrap_or_else(|| self.t("Receipt exceeds display limit.")),
                        ),
                    );
                }
                if status == "pendingApproval" {
                    let mut buttons = div().flex().gap_1();
                    for approve in [false, true] {
                        let scope = scope.clone();
                        let id = id.clone();
                        let turn = turn.clone();
                        buttons = buttons.child(
                            localized_action(
                                self.locale,
                                gpui::SharedString::from(format!(
                                    "management-decision-{id}-{approve}"
                                )),
                                if approve { "Approve" } else { "Decline" },
                                enabled && (!approve || can_approve),
                            )
                            .on_click(cx.listener(
                                move |panel, _, _, cx| {
                                    panel.scoped(
                                        scope.clone(),
                                        "actionDecision",
                                        json!({"turnId":turn,"actionId":id,"approved":approve}),
                                        cx,
                                    )
                                },
                            )),
                        );
                    }
                    card = card.child(buttons);
                }
                cards.push(card.into_any_element());
            }
        }
        cards
    }
}
