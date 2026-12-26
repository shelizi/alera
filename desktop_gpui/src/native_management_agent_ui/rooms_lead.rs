//! The settings of the one lead of the group chat.
use super::{
    agent_picker::{agent_icon, menu_row},
    rooms_lead_model::{LeadMenu, NOT_CHANGED},
    *,
};
use alera_gpui_desktop::{management_bot_chats::NO_AGENT, management_rooms::RoomLead};
use gpui_kit::component::switch::Switch;

const DEFAULT_INSTRUCTIONS: &str = "Answer short questions yourself. For work on a project, make a short plan first, hand each part to the Agent that suits it, check what comes back and report the result briefly.";
/// Tried from beginning to end with the group chat.
const RECOMMENDED: [&str; 2] = ["claude", "codex"];
const MAX_NAME: usize = 80;
const MAX_INSTRUCTIONS: usize = 500;

pub(super) struct LeadForm {
    pub name: Entity<QuickOpenInput>,
    pub instructions: Entity<QuickOpenInput>,
    pub provider: Option<String>,
    /// None keeps what the Agent uses anyway.
    pub model: Option<String>,
    pub asks_first: bool,
}

/// The Agent of a lead that has none yet.
fn first_choice(agents: &[String]) -> Option<String> {
    let recommended = RECOMMENDED
        .into_iter()
        .find(|id| agents.iter().any(|agent| agent == id));
    recommended
        .map(str::to_owned)
        .or_else(|| agents.first().cloned())
}

/// The Host counts the same way.
fn fits(name: &str, instructions: &str) -> bool {
    let count = |text: &str| text.trim().encode_utf16().count();
    (1..=MAX_NAME).contains(&count(name)) && count(instructions) <= MAX_INSTRUCTIONS
}

impl NativeManagementPanel {
    pub(super) fn lead_button(
        &self,
        cx: &mut Context<Self>,
    ) -> gpui_kit::component::button::Button {
        let can_set = self.can_set_lead();
        let label = match self.room_lead() {
            None if can_set => self.t("Set Up Lead"),
            name => {
                let nobody = self.t("Nobody");
                self.tf("Lead: {name}", &[("name", name.unwrap_or(&nobody))])
            }
        };
        action("management-room-lead", label, can_set && !self.rooms.busy)
            .xsmall()
            .selected(self.rooms.lead_form.is_some())
            .tooltip(self.t("Gets messages that name nobody"))
            .on_click(cx.listener(|panel, _, _, cx| panel.toggle_lead_form(cx)))
    }

    pub(super) fn toggle_lead_form(&mut self, cx: &mut Context<Self>) {
        if self.rooms.busy {
            return;
        }
        self.rooms.error = None;
        self.rooms.lead_menu = None;
        cx.notify();
        if self.rooms.lead_form.take().is_some() || !self.can_set_lead() {
            return;
        }
        let state = self.rooms.state.as_ref();
        let lead = state.and_then(|state| state.lead.clone());
        let lead = lead.unwrap_or_else(|| RoomLead {
            name: self.t("Lead"),
            instructions: self.t(DEFAULT_INSTRUCTIONS),
            ..Default::default()
        });
        let mut field = |hint: String, multiline: bool, value: &str| {
            let input = cx.new(|cx| {
                let mut field = QuickOpenInput::automation_input(hint, multiline, cx);
                field.set_query(value, cx);
                field
            });
            cx.observe(&input, |_, _, cx| cx.notify()).detach();
            input
        };
        self.rooms.lead_form = Some(LeadForm {
            name: field(self.t("Name"), false, &lead.name),
            instructions: field(self.t("Instructions"), true, &lead.instructions),
            provider: lead.provider,
            model: None,
            asks_first: lead.asks_first,
        });
        self.load_lead_agents(cx);
        self.load_form_options(cx);
    }

    fn load_form_options(&mut self, cx: &mut Context<Self>) {
        let form = self.rooms.lead_form.as_ref();
        if let Some(provider) = form.and_then(|form| form.provider.clone()) {
            self.load_lead_options(Some(provider), cx);
        }
    }

    pub(super) fn take_lead_agents(&mut self, agents: Vec<String>, cx: &mut Context<Self>) {
        let first = first_choice(&agents);
        self.rooms.lead_agents = Some(agents);
        if let Some(form) = self.rooms.lead_form.as_mut() {
            if form.provider.is_none() {
                form.provider = first;
                self.load_form_options(cx);
            }
        }
    }

    pub(super) fn choose_form_agent(&mut self, id: String, cx: &mut Context<Self>) {
        let Some(form) = self.rooms.lead_form.as_mut().filter(|_| !self.rooms.busy) else {
            return;
        };
        if form.provider.as_ref() != Some(&id) {
            form.provider = Some(id);
            form.model = None;
            self.load_form_options(cx);
        }
        self.set_lead_menu(LeadMenu::FormAgent, false, cx);
    }

    /// None while something is missing or still being composed.
    pub(super) fn lead_request(&self, cx: &gpui::App) -> Option<Value> {
        let form = self.rooms.lead_form.as_ref()?;
        let (name, instructions) = (form.name.read(cx), form.instructions.read(cx));
        let ready = !name.composing()
            && !instructions.composing()
            && fits(name.query(), instructions.query());
        let provider = form.provider.as_ref().filter(|_| ready)?;
        let mut request = json!({"name":name.query().trim(),
            "instructions":instructions.query().trim(),
            "provider":provider,"asksFirst":form.asks_first});
        if let Some(model) = &form.model {
            request["model"] = json!(model);
        }
        Some(request)
    }

    pub(super) fn save_lead(&mut self, cx: &mut Context<Self>) {
        let Some(request) = self.lead_request(cx) else {
            return;
        };
        let saved = self.lead_form_id();
        self.change_room(
            "saveRoomLead",
            request,
            NOT_CHANGED,
            move |panel, answer, _| {
                let Some(answer) = answer else {
                    return;
                };
                panel.take_lead(&answer);
                // The room may have been left and the form opened again.
                if panel.lead_form_id() == saved {
                    panel.rooms.lead_form = None;
                    panel.rooms.lead_menu = None;
                }
            },
            cx,
        );
    }

    fn lead_form_id(&self) -> Option<gpui::EntityId> {
        let form = self.rooms.lead_form.as_ref()?;
        Some(form.name.entity_id())
    }

    pub(super) fn lead_agent_list(&self, cx: &mut Context<Self>) -> gpui::Div {
        let form = self.rooms.lead_form.as_ref();
        let chosen = form.and_then(|form| form.provider.as_ref());
        let mut agents = self.rooms.lead_agents.clone().unwrap_or_default();
        if let Some(chosen) = chosen.filter(|id| !agents.contains(id)) {
            agents.push(chosen.clone());
        }
        let rows = agents.into_iter().map(|id| {
            let tested = RECOMMENDED.contains(&id.as_str());
            let mut note = self.t(if tested {
                "Recommended"
            } else {
                "Not Fully Tested"
            });
            if let Some(model) = self.known_lead().and_then(|lead| lead.models.get(&id)) {
                let model = self.tf("Last model: {model}", &[("model", model)]);
                note = format!("{note} · {model}");
            }
            let selected = chosen == Some(&id);
            menu_row(
                gpui::SharedString::from(format!("management-lead-agent-{id}")),
                Some(agent_icon(&id, selected)),
                provider_label(&id).to_owned(),
                Some(note),
                selected,
                !self.rooms.busy,
            )
            .on_click(cx.listener(move |panel, _, _, cx| panel.choose_form_agent(id.clone(), cx)))
        });
        let list = div()
            .id("management-lead-agents")
            .max_h(px(280.))
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .gap(px(2.))
            .children(rows);
        div()
            .flex()
            .flex_col()
            .child(list)
            .children(self.missing_agents(cx))
    }

    pub(super) fn lead_form_view(
        &self,
        form: &LeadForm,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let caption = |text: String| div().text_xs().text_color(rgb(MUTED)).child(text);
        let label = |text: &str| {
            div()
                .font_weight(gpui::FontWeight::MEDIUM)
                .child(self.t(text))
        };
        let busy = self.rooms.busy;
        let hint = match &self.rooms.lead_agents {
            None => Some("Checking available Agents…"),
            Some(agents) if agents.is_empty() => Some(NO_AGENT),
            Some(_) => None,
        };
        let state = self.rooms.state.as_ref();
        let chat = state.and_then(|state| state.lead.as_ref()?.chat.clone());
        let chat = chat.map(|chat| {
            div().flex().child(
                action("management-lead-chat", self.t("Open Lead Chat"), !busy)
                    .xsmall()
                    .on_click(cx.listener(move |panel, _, _, cx| {
                        panel.open_room_chat(chat.clone(), cx);
                    })),
            )
        });
        let instructions = div()
            .flex()
            .items_center()
            .justify_between()
            .gap_2()
            .child(label("Instructions"))
            .child(
                action("management-lead-default", self.t("Restore Default"), !busy)
                    .xsmall()
                    .on_click(cx.listener(|panel, _, _, cx| {
                        let text = panel.t(DEFAULT_INSTRUCTIONS);
                        if let Some(form) = &panel.rooms.lead_form {
                            form.instructions
                                .update(cx, |input, cx| input.set_query(&text, cx));
                        }
                    })),
            );
        let asks = div()
            .flex()
            .items_center()
            .justify_between()
            .gap_2()
            .child(label("Ask Before Starting Workers"))
            .child(
                Switch::new("management-lead-asks")
                    .checked(form.asks_first)
                    .disabled(busy)
                    .on_change(cx.listener(|panel, on: &bool, _, cx| {
                        if let Some(form) = panel.rooms.lead_form.as_mut() {
                            form.asks_first = *on;
                        }
                        cx.notify();
                    })),
            );
        let model = self.lead_model_choice(cx).map(|choice| {
            div()
                .flex()
                .flex_col()
                .gap_2()
                .child(label("Model"))
                .child(choice)
        });
        let can_save = !busy && self.lead_request(cx).is_some();
        let buttons = div()
            .flex()
            .gap_1()
            .child(
                action("management-lead-save", self.t("Save"), can_save)
                    .on_click(cx.listener(|panel, _, _, cx| panel.save_lead(cx))),
            )
            .child(
                action("management-lead-cancel", self.t("Cancel"), !busy)
                    .on_click(cx.listener(|panel, _, _, cx| panel.toggle_lead_form(cx))),
            );
        let content = div()
            .w_full()
            .min_w_0()
            .py_3()
            .flex()
            .flex_col()
            .gap_2()
            .child(
                div()
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .child(self.t("Lead Settings")),
            )
            .child(caption(self.t(
                "The lead gets every message that names nobody. You can still write to others with @.",
            )))
            .child(label("Name"))
            .child(form.name.clone())
            .child(instructions)
            .child(form.instructions.clone())
            .child(label("Agent"))
            .children(self.lead_agent_choice(cx))
            .children(hint.map(|hint| caption(bot_text(self.locale, hint))))
            .children(model)
            .child(caption(self.t(
                "Changing the Agent keeps the instructions, memory, conversation and running work. The model you last used with it comes back too.",
            )))
            .child(asks)
            .child(caption(self.t(
                "The lead asks in the group chat and waits for your answer. This is an instruction to it, not a lock.",
            )))
            .children(chat)
            .child(buttons);
        div()
            .id("management-lead-form")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .child(transcript_view::column(content))
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn management_room_lead_prefers_an_agent_that_was_tried() {
        let choose = |agents: &[&str]| {
            let agents = agents.iter().map(|id| (*id).to_owned());
            first_choice(&agents.collect::<Vec<_>>())
        };
        assert_eq!(
            choose(&["pi", "codex", "claude"]).as_deref(),
            Some("claude")
        );
        assert_eq!(choose(&["pi", "codex"]).as_deref(), Some("codex"));
        assert_eq!(choose(&["pi", "devin"]).as_deref(), Some("pi"));
        assert_eq!(choose(&[]), None);
    }

    #[test]
    fn management_room_lead_keeps_to_what_the_host_accepts() {
        assert!(fits("Lead", "") && fits(&"n".repeat(80), &"i".repeat(500)));
        assert!(!fits("  ", "") && !fits(&"n".repeat(81), ""));
        // Counted in UTF-16, like the Host does.
        assert!(!fits("Lead", &"🙂".repeat(251)));
        for locale in UiLocale::ALL {
            assert!(fits(
                &management_tr(locale, "Lead"),
                &management_tr(locale, DEFAULT_INSTRUCTIONS)
            ));
        }
    }
}
