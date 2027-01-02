//! The rules the user gave the lead, on a screen of their own above the lead's
//! settings, which keep what was typed into them.
use super::{model_menu_parts::menu_caption, selectable_text::selectable, *};
use alera_gpui_desktop::management_fresh_chat::LeadRule;

pub(super) struct StandingRules {
    pub search: Entity<QuickOpenInput>,
    /// The one rule shown in full.
    open: Option<String>,
    /// The rule the user is asked about before it is removed.
    asking: Option<String>,
    /// The name of the rule that was removed last.
    disabled: Option<String>,
}

fn one_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn name(rule: &LeadRule) -> String {
    let topic = one_line(&rule.topic);
    if topic.is_empty() {
        one_line(&rule.text)
    } else {
        topic
    }
}

fn matches(rule: &LeadRule, wanted: &str) -> bool {
    format!("{}\n{}", rule.topic, rule.text)
        .to_lowercase()
        .contains(&wanted.trim().to_lowercase())
}

impl NativeManagementPanel {
    /// The one line in the lead's settings that leads to the rules.
    pub(super) fn standing_rules_row(&self, count: usize, cx: &mut Context<Self>) -> gpui::Div {
        let count = self.tf("{count} in Force", &[("count", &count.to_string())]);
        let open = action(
            "management-lead-rules",
            format!("{} · {count} ›", self.t("Standing Rules")),
            true,
        )
        .on_click(cx.listener(|panel, _, _, cx| panel.open_standing_rules(cx)));
        div().flex().child(open)
    }

    fn open_standing_rules(&mut self, cx: &mut Context<Self>) {
        let hint = self.t("Search Rules");
        let search = cx.new(|cx| QuickOpenInput::automation_input(hint, false, cx));
        cx.observe(&search, |_, _, cx| cx.notify()).detach();
        self.rooms.error = None;
        self.rooms.standing_rules = Some(StandingRules {
            search,
            open: None,
            asking: None,
            disabled: None,
        });
        cx.notify();
    }

    pub(super) fn close_standing_rules(&mut self, cx: &mut Context<Self>) {
        self.rooms.standing_rules = None;
        self.rooms.error = None;
        cx.notify();
    }

    fn disable_rule(&mut self, id: String, named: String, cx: &mut Context<Self>) {
        let payload = json!({"configId":"freshChat.retireRule","value":id});
        self.change_room(
            "setRoomLeadOption",
            payload,
            "The rule could not be removed. Try again.",
            move |panel, _, cx| {
                if let Some(view) = panel.rooms.standing_rules.as_mut() {
                    view.open = None;
                    view.asking = None;
                    view.disabled = Some(named);
                }
                cx.notify();
            },
            cx,
        );
    }

    pub(super) fn standing_rules_view(
        &self,
        view: &StandingRules,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let lead = self
            .rooms
            .state
            .as_ref()
            .and_then(|room| room.lead.as_ref());
        let rules = lead
            .and_then(|lead| lead.fresh_chat.as_ref())
            .map(|fresh| fresh.rules.as_slice())
            .unwrap_or_default();
        let wanted = view.search.read(cx).query().to_owned();
        let mut list = div()
            .w_full()
            .min_w_0()
            .flex()
            .flex_col()
            .gap_1()
            .child(view.search.clone())
            .child(menu_caption(self.t(
                "Removing takes effect at once. Saving or cancelling the settings does not change it.",
            )))
            .children(view.disabled.as_ref().map(|named| {
                div()
                    .text_xs()
                    .child(self.tf("Removed \"{name}\".", &[("name", named)]))
            }));
        let mut shown = 0;
        for (index, rule) in rules.iter().enumerate() {
            if !matches(rule, &wanted) {
                continue;
            }
            shown += 1;
            list = list.child(self.standing_rule(index, rule, view, cx));
        }
        if shown == 0 {
            let none = if rules.is_empty() {
                "The lead has recorded no rules yet."
            } else {
                "No rule matches your search."
            };
            list = list.child(menu_caption(self.t(none)));
        }
        list
    }

    fn standing_rule(
        &self,
        index: usize,
        rule: &LeadRule,
        view: &StandingRules,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let open = view.open.as_deref() == Some(rule.id.as_str());
        let summary = (!open && !one_line(&rule.topic).is_empty()).then(|| {
            div()
                .w_full()
                .truncate()
                .text_xs()
                .text_color(rgb(MUTED))
                .child(one_line(&rule.text))
        });
        let id = rule.id.clone();
        let head = gpui_kit::component::button::Button::new(gpui::SharedString::from(format!(
            "management-lead-rule-{index}"
        )))
        .ghost()
        .w_full()
        .h_auto()
        .py_1()
        .child(
            div()
                .w_full()
                .min_w_0()
                .flex()
                .flex_col()
                .child(div().w_full().truncate().child(name(rule)))
                .children(summary),
        )
        .on_click(cx.listener(move |panel, _, _, cx| {
            if let Some(view) = panel.rooms.standing_rules.as_mut() {
                view.asking = None;
                view.open = (view.open.as_deref() != Some(id.as_str())).then(|| id.clone());
            }
            cx.notify();
        }));
        let row = div().w_full().min_w_0().flex().flex_col().child(head);
        if !open {
            return row;
        }
        row.child(
            div()
                .px_2()
                .pb_2()
                .flex()
                .flex_col()
                .gap_1()
                .child(div().w_full().child(selectable(
                    format!("management-lead-rule-text-{index}"),
                    rule.text.clone(),
                    std::iter::empty(),
                )))
                .child(self.standing_rule_actions(index, rule, view, cx)),
        )
    }

    fn standing_rule_actions(
        &self,
        index: usize,
        rule: &LeadRule,
        view: &StandingRules,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let row = div().flex().flex_wrap().items_center().gap_2();
        let key =
            |what: &str| gpui::SharedString::from(format!("management-lead-rule-{what}-{index}"));
        let (id, named) = (rule.id.clone(), name(rule));
        if view.asking.as_deref() == Some(rule.id.as_str()) {
            let question = self.tf(
                "The lead stops following \"{name}\" at once. Cancelling the settings does not bring it back. To bring it back, tell the lead again.",
                &[("name", &named)],
            );
            return row
                .child(div().w_full().text_xs().child(question))
                .child(
                    action(key("keep"), self.t("Cancel"), true)
                        .xsmall()
                        .on_click(cx.listener(|panel, _, _, cx| {
                            if let Some(view) = panel.rooms.standing_rules.as_mut() {
                                view.asking = None;
                            }
                            cx.notify();
                        })),
                )
                .child(
                    action(key("off-confirm"), self.t("Remove"), !self.rooms.busy)
                        .xsmall()
                        .danger()
                        .on_click(cx.listener(move |panel, _, _, cx| {
                            panel.disable_rule(id.clone(), named.clone(), cx)
                        })),
                );
        }
        let date = rule.created_at.get(..10).unwrap_or_default().to_owned();
        let source = rule.source_message_id.clone();
        row.child(menu_caption(date))
            .children((!source.is_empty()).then(|| {
                action(key("source"), self.t("Source Message"), true)
                    .xsmall()
                    .on_click(
                        cx.listener(move |panel, _, _, cx| panel.open_rule_source(&source, cx)),
                    )
            }))
            .child(
                action(key("off"), self.t("Remove"), !self.rooms.busy)
                    .xsmall()
                    .on_click(cx.listener(move |panel, _, _, cx| {
                        if let Some(view) = panel.rooms.standing_rules.as_mut() {
                            view.asking = Some(id.clone());
                        }
                        cx.notify();
                    })),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rules_are_found_by_name_or_content() {
        let rule = LeadRule {
            id: "r".to_owned(),
            topic: "Pushing".to_owned(),
            text: "Ask before\nthat.".to_owned(),
            source_message_id: String::new(),
            created_at: String::new(),
        };
        assert!(matches(&rule, " push "));
        assert!(matches(&rule, "ASK"));
        assert!(!matches(&rule, "merge"));
        assert_eq!(name(&rule), "Pushing");
        assert_eq!(one_line(&rule.text), "Ask before that.");
    }
}
