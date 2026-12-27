//! The end of the transcript.

use super::*;

impl NativeManagementPanel {
    /// What follows the transcript: the message being sent, decided actions,
    /// saved receipts, and what the Agent is doing.
    pub(super) fn history_footer(&self, cx: &mut Context<Self>) -> gpui::Div {
        let mut messages = div()
            .w_full()
            .min_w_0()
            .flex()
            .flex_col()
            .gap_2()
            .pb(px(32.));
        let live = &self.view["live"];
        if let Some((id, outgoing)) = self
            .selected
            .as_ref()
            .and_then(|id| Some((id, self.local.get(id)?.chat.outgoing.as_ref()?)))
        {
            messages = messages.child(self.sending_bubble(id, &outgoing.prompt, cx));
        }
        messages = messages.children(self.paused_work_line(cx));
        let decided = |item: &Value| item["status"] != "pendingApproval" && self.untold(item);
        messages = messages.children(self.action_cards(&decided, cx));
        if let Some(saved) = self.view["recentActionReceipts"].as_array() {
            let recent = saved
                .iter()
                .filter(|receipt| self.untold(receipt))
                .filter(|receipt| {
                    receipt["taskStatus"].is_string()
                        || !live["actions"].as_array().is_some_and(|rows| {
                            rows.iter().any(|row| {
                                row["actionId"] == receipt["actionId"]
                                    && row["status"] == receipt["status"]
                            })
                        })
                })
                .take(16)
                .collect::<Vec<_>>();
            if !recent.is_empty() {
                messages = messages.child(
                    div()
                        .text_xs()
                        .text_color(rgb(MUTED))
                        .child(self.t("Saved action receipts")),
                );
                for receipt in recent {
                    messages = messages.child(
                        div()
                            .rounded_md()
                            .bg(rgb(ELEVATED))
                            .p_2()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .child(format!(
                                "{} - {}",
                                self.t(&field(receipt, "actionKind")),
                                self.t(&field(receipt, "status"))
                            ))
                            .child(self.receipt_text(receipt)),
                    );
                }
            }
        }
        messages.children(self.activity_line(cx))
    }
}
