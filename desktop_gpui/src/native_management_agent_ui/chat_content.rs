//! The end of the transcript and the Agent and model selectors.

use super::*;

impl NativeManagementPanel {
    /// What follows the transcript: the message being sent, everything that
    /// needs a decision, saved receipts, and what the Agent is doing.
    pub(super) fn history_footer(&self, cx: &mut Context<Self>) -> gpui::Div {
        let mut messages = div().w_full().min_w_0().flex().flex_col().gap_2().pb_2();
        let scope = self.scope();
        let live = &self.view["live"];
        if let Some((id, outgoing)) = self
            .selected
            .as_ref()
            .and_then(|id| Some((id, self.local.get(id)?.chat.outgoing.as_ref()?)))
        {
            messages = messages.child(self.sending_bubble(id, &outgoing.prompt));
        }
        if let Some(scope) = scope.as_ref() {
            messages = messages.children(self.reviews(scope, cx));
        }
        if let Some(saved) = self.view["recentActionReceipts"].as_array() {
            let recent = saved
                .iter()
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
                    let task_note = match receipt["taskStatus"].as_str() {
                        Some("startObserved") => "Matching native turn started; end not confirmed.",
                        Some("turnEnded") => {
                            "Matching native turn ended; work success is not verified."
                        }
                        Some("interrupted") => "Matching native turn was interrupted.",
                        Some("notObserved") => "Agent turn not verified.",
                        _ => "",
                    };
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
                            .child(div().text_xs().child(format!(
                                "{}\n{}\n{}\n{}",
                                field(receipt, "updatedAt"),
                                field(receipt, "actionId"),
                                field(receipt, "note"),
                                self.t(task_note)
                            ))),
                    );
                }
            }
        }
        messages.children(self.activity_line())
    }

    pub(super) fn config_selector(
        &self,
        scope: Option<ManagementScope>,
        archived: bool,
        cx: &Context<Self>,
    ) -> (gpui::Div, gpui::Div) {
        let live = &self.view["live"];
        let pending = live["configChangePending"] == true;
        let enabled = self.fresh
            && !self.busy
            && !pending
            && !archived
            && live["phase"] == "ready"
            && scope.is_some();
        let mut rows = div().flex().flex_col().gap_1();
        let in_place = self.keeps_chat_with_agent();
        let mut controls = div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap_1()
            .child(self.agent_menu(in_place, cx));
        let options = live["configOptions"]
            .as_array()
            .map(Vec::as_slice)
            .unwrap_or(&[]);
        if !options
            .iter()
            .any(|o| o["category"] == "model" || o["id"] == "model")
        {
            let label =
                if self.fresh && matches!(live["phase"].as_str(), Some("stopped" | "failed")) {
                    "Model: loads when you write"
                } else if self.fresh && live["phase"] == "ready" {
                    "Model: no options reported"
                } else {
                    "Model: waiting for Agent"
                };
            controls = controls.child(localized_action(
                self.locale,
                "management-model-unavailable",
                label,
                false,
            ));
        }
        if let Some(primary) = options
            .iter()
            .find(|o| o["category"] == "model" || o["id"] == "model")
            .or_else(|| options.first())
        {
            let current = primary["options"]
                .as_array()
                .into_iter()
                .flatten()
                .find(|choice| choice["value"] == primary["currentValue"])
                .map(|choice| field(choice, "name"))
                .unwrap_or_else(|| field(primary, "currentValue"));
            controls = controls.child(self.model_menu(
                current,
                field(primary, "name"),
                options,
                scope,
                enabled,
                cx,
            ));
        }
        if pending {
            rows = rows.child(div().text_xs().child(self.t("Changing model settings…")));
        }
        if let Some(error) = live["configChangeError"].as_str() {
            rows = rows.child(div().text_xs().child(self.t(error)));
        }
        (rows, controls)
    }
}
