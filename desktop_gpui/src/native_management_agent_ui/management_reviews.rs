//! Actions an Agent proposes. Open ones wait above the composer, which stays;
//! decided ones are receipts at the end of the transcript.
use super::*;

impl NativeManagementPanel {
    pub(super) fn pending_actions(&self, cx: &mut Context<Self>) -> Option<gpui::AnyElement> {
        let cards = self.action_cards(true, cx);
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

    pub(super) fn action_cards(
        &self,
        pending: bool,
        cx: &mut Context<Self>,
    ) -> Vec<gpui::AnyElement> {
        let mut cards = vec![];
        let Some(scope) = self.view_scope() else {
            return cards;
        };
        let enabled = !self.busy && self.scope().as_ref() == Some(&scope);
        if let Some(actions) = self.view["live"]["actions"].as_array() {
            for item in actions.iter().rev() {
                if (item["status"] == "pendingApproval") != pending
                    || !pending && self.has_worker_card(item)
                {
                    continue;
                }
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
                let mut card =
                    div()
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
                                .child(details.unwrap_or_else(|| {
                                    self.t("Incomplete review; do not approve.")
                                })),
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
