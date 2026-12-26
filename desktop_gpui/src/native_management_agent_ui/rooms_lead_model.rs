//! Agent and model of the lead: the pill below the group chat, and the two
//! choices in its settings.
use super::{agent_picker::agent_icon, model_menu_parts::*, *};
use alera_gpui_desktop::{management_bot_chats::agent_choices, management_rooms::RoomLead};
use gpui_kit::component::{button::Button, popover::Popover};

pub(super) const NOT_CHANGED: &str =
    "The lead could not be changed. Wait until it has answered, then try again.";
const MODEL_NOT_CHANGED: &str =
    "The model could not be changed. Wait until the lead has answered, then try again.";
const POLL_INTERVAL: Duration = Duration::from_secs(1);

/// Only one of them is open.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum LeadMenu {
    Pill,
    FormAgent,
    FormModel,
}

/// What an Agent offers to the lead, as far as the Host knows.
#[derive(Default)]
pub(super) struct LeadOptions {
    pub provider: Option<String>,
    pub options: Vec<Value>,
    /// Only the Agent the lead has now can be started to ask it.
    pub current: bool,
    pub loading: bool,
    pub failed: bool,
    pub answered: bool,
    changing: bool,
    /// The Agent was started for its options, which happens once.
    started: bool,
    /// Grows with every question, so an older answer is dropped.
    turn: u64,
}

#[derive(Debug, PartialEq, Eq)]
enum Next {
    Done,
    Start,
    AskAgain,
}

impl LeadOptions {
    fn take(&mut self, answer: Option<&Value>) -> Next {
        self.answered = true;
        self.loading = false;
        let Some(answer) = answer else {
            self.failed = true;
            return Next::Done;
        };
        let options = answer["configOptions"].as_array();
        self.options = options.cloned().unwrap_or_default();
        self.current = answer["current"] == true;
        self.changing = answer["changePending"] == true;
        self.failed = false;
        if answer["loading"] == true || self.changing {
            self.loading = self.options.is_empty();
            return Next::AskAgain;
        }
        if !self.options.is_empty() || !self.current {
            return Next::Done;
        }
        if !self.started {
            self.started = true;
            self.loading = true;
            return Next::Start;
        }
        // An Agent that runs and offers nothing is no failure.
        self.failed = answer["phase"] != "ready";
        Next::Done
    }

    pub(super) fn model(&self) -> Option<&Value> {
        self.options.iter().find(|option| is_kind(option, "model"))
    }
}

/// The Agent and its models as buttons that fill the form.
struct FormChoice {
    menu: LeadMenu,
    icon: Option<gpui::AnyElement>,
    label: String,
    enabled: bool,
}

impl NativeManagementPanel {
    pub(super) fn known_lead(&self) -> Option<&RoomLead> {
        self.rooms.state.as_ref()?.lead.as_ref()
    }

    /// Whether the message being written goes to the lead.
    pub(super) fn shows_lead_pill(&self) -> bool {
        self.offers_note() && !self.writes_note() && self.rooms.lead_form.is_none()
    }

    /// An older Host only switches the Agent. Without a lead there is nothing
    /// to tell it apart, except that it answers.
    fn lead_chooses_model(&self) -> bool {
        let options = &self.rooms.lead_options;
        self.known_lead().map_or_else(
            || options.answered && !options.failed,
            |lead| lead.chooses_model,
        )
    }

    pub(super) fn set_lead_menu(&mut self, menu: LeadMenu, open: bool, cx: &mut Context<Self>) {
        if !open {
            if self.rooms.lead_menu == Some(menu) {
                self.rooms.lead_menu = None;
                self.rooms.focus = menu == LeadMenu::Pill;
                cx.notify();
            }
            return;
        }
        if self.rooms.busy {
            return;
        }
        self.rooms.lead_menu = Some(menu);
        self.model_search
            .update(cx, |input, cx| input.set_query("", cx));
        if menu == LeadMenu::Pill {
            self.load_lead_agents(cx);
            self.load_current_lead_options(cx);
        }
        cx.notify();
    }

    pub(super) fn load_lead_agents(&mut self, cx: &mut Context<Self>) {
        // An empty list may only mean that the Host did not answer.
        self.rooms.lead_agents = self.rooms.lead_agents.take().filter(|a| !a.is_empty());
        let relay = self.relay.clone();
        cx.spawn(async move |owner, cx| {
            let choices = cx
                .background_spawn(async move {
                    agent_choices(&|method, payload| relay.request(method, payload))
                })
                .await;
            let _ = owner.update(cx, |panel, cx| {
                let (agents, missing) = choices.unwrap_or_default();
                panel.take_lead_agents(agents, cx);
                panel.remember_missing(missing);
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn load_current_lead_options(&mut self, cx: &mut Context<Self>) {
        let provider = self.known_lead().and_then(|lead| lead.provider.clone());
        self.load_lead_options(provider, cx);
    }

    /// Asks what an Agent offers. That of the lead is started when nobody
    /// knows it yet.
    pub(super) fn load_lead_options(&mut self, provider: Option<String>, cx: &mut Context<Self>) {
        if self.known_lead().is_some_and(|lead| !lead.chooses_model) {
            return;
        }
        let known = std::mem::take(&mut self.rooms.lead_options);
        self.rooms.lead_options = LeadOptions {
            turn: known.turn.wrapping_add(1),
            ..if known.provider == provider && !known.failed {
                LeadOptions {
                    started: false,
                    ..known
                }
            } else {
                LeadOptions {
                    provider,
                    ..Default::default()
                }
            }
        };
        self.rooms.lead_options.loading = self.rooms.lead_options.options.is_empty();
        self.ask_lead_options(Next::AskAgain, Duration::ZERO, cx);
        cx.notify();
    }

    fn ask_lead_options(&mut self, next: Next, wait: Duration, cx: &mut Context<Self>) {
        let mut payload = json!({});
        if let Some(provider) = &self.rooms.lead_options.provider {
            payload["provider"] = json!(provider);
        }
        if next == Next::Start {
            payload["load"] = json!(true);
        }
        let turn = self.rooms.lead_options.turn;
        let relay = self.relay.clone();
        cx.spawn(async move |owner, cx| {
            if !wait.is_zero() {
                cx.background_executor().timer(wait).await;
                let wanted = owner.update(cx, |panel, _| {
                    panel.rooms.lead_options.turn == turn && panel.follows_lead_options()
                });
                if !wanted.unwrap_or(false) {
                    return;
                }
            }
            let answer = cx
                .background_spawn(async move { relay.request("roomLeadOptions", payload).ok() })
                .await;
            let _ = owner.update(cx, |panel, cx| {
                if panel.rooms.lead_options.turn == turn {
                    panel.take_lead_options(answer.as_ref(), cx);
                }
            });
        })
        .detach();
    }

    /// Nobody looks at the options of a closed menu.
    fn follows_lead_options(&self) -> bool {
        self.rooms.lead_menu.is_some() || self.rooms.lead_form.is_some()
    }

    fn take_lead_options(&mut self, answer: Option<&Value>, cx: &mut Context<Self>) {
        let next = self.rooms.lead_options.take(answer);
        cx.notify();
        if next == Next::Done || !self.follows_lead_options() {
            return;
        }
        let wait = if next == Next::Start {
            Duration::ZERO
        } else {
            POLL_INTERVAL
        };
        self.ask_lead_options(next, wait, cx);
    }

    /// The next look at the Host comes later than another click.
    pub(super) fn take_lead(&mut self, answer: &Value) {
        if let (Some(lead), Some(state)) = (RoomLead::read(answer), self.rooms.state.as_mut()) {
            state.lead = Some(lead);
        }
    }

    /// Another client may have changed who leads while the menu is open.
    pub(super) fn follow_lead(&mut self, cx: &mut Context<Self>) {
        if self.rooms.lead_menu != Some(LeadMenu::Pill) {
            return;
        }
        if !self.shows_lead_pill() {
            self.rooms.lead_menu = None;
            return;
        }
        let provider = self.known_lead().and_then(|lead| lead.provider.as_ref());
        if self.rooms.lead_options.provider.as_ref() != provider {
            self.load_current_lead_options(cx);
        }
    }

    pub(super) fn switch_lead_agent(&mut self, provider: String, cx: &mut Context<Self>) {
        let Some(lead) = self.known_lead() else {
            return;
        };
        if self.rooms.busy || lead.provider.as_ref() == Some(&provider) {
            return;
        }
        let request = json!({"name":lead.name,"instructions":lead.instructions,
            "provider":provider,"asksFirst":lead.asks_first});
        self.set_lead_menu(LeadMenu::Pill, false, cx);
        self.change_room(
            "saveRoomLead",
            request,
            NOT_CHANGED,
            |panel, answer, _| {
                if let Some(answer) = answer {
                    panel.take_lead(&answer);
                }
            },
            cx,
        );
    }

    pub(super) fn set_lead_option(&mut self, id: String, value: String, cx: &mut Context<Self>) {
        if self.rooms.busy {
            return;
        }
        self.set_lead_menu(LeadMenu::Pill, false, cx);
        self.change_room(
            "setRoomLeadOption",
            json!({"configId":id,"value":value}),
            MODEL_NOT_CHANGED,
            |panel, answer, cx| {
                let Some(answer) = answer else {
                    return;
                };
                let options = &mut panel.rooms.lead_options;
                // A question asked before the change has an old answer.
                options.turn = options.turn.wrapping_add(1);
                panel.take_lead_options(Some(&answer), cx);
                let options = &panel.rooms.lead_options.options;
                let model = named_choice(options, "model");
                let effort = named_choice(options, "thought_level");
                let state = panel.rooms.state.as_mut();
                if let Some(lead) = state.and_then(|state| state.lead.as_mut()) {
                    lead.model_name = model.or(lead.model_name.take());
                    lead.effort_name = effort;
                }
            },
            cx,
        );
    }

    /// Why there are no models to choose from.
    pub(super) fn no_lead_models(&self, cx: &mut Context<Self>) -> Option<gpui::Div> {
        let options = &self.rooms.lead_options;
        if !self.lead_chooses_model() || options.model().is_some() {
            return None;
        }
        let text = if options.loading || !options.answered {
            "Loading models…"
        } else if options.failed {
            "The models could not be loaded. Try again."
        } else if !options.current {
            "The models of this Agent load after you save."
        } else {
            "Model: no options reported"
        };
        let again = options.failed && !options.loading;
        let row = div().flex().flex_wrap().items_center().gap_2();
        Some(row.child(menu_caption(self.t(text))).when(again, |row| {
            let provider = options.provider.clone();
            row.child(
                action("management-lead-models-retry", self.t("Retry"), true)
                    .xsmall()
                    .on_click(cx.listener(move |panel, _, _, cx| {
                        panel.load_lead_options(provider.clone(), cx)
                    })),
            )
        }))
    }

    pub(super) fn lead_pill(&self, cx: &mut Context<Self>) -> Option<gpui::Div> {
        let lead = self.known_lead().filter(|_| self.shows_lead_pill())?;
        let provider = lead.provider.as_deref().unwrap_or_default();
        let agent = if provider.is_empty() {
            self.t("Agent")
        } else {
            provider_label(provider).to_owned()
        };
        let open = self.rooms.lead_menu == Some(LeadMenu::Pill);
        let model = lead.model_name.clone().filter(|_| lead.chooses_model);
        let pill = ModelPill {
            prefix: "management-lead",
            provider,
            label: model.unwrap_or(agent),
            effort: lead.effort_name.clone().filter(|_| lead.chooses_model),
            open,
            disabled: self.rooms.busy,
        };
        let menu = open.then(|| self.lead_menu(lead, provider, cx));
        let on_open = cx.listener(|panel, open: &bool, _, cx| {
            panel.set_lead_menu(LeadMenu::Pill, *open, cx);
        });
        let pill = self.pill_with_menu(pill, menu, on_open);
        Some(div().min_w_0().flex().justify_end().child(pill))
    }

    fn lead_menu(&self, lead: &RoomLead, provider: &str, cx: &mut Context<Self>) -> gpui::Div {
        let agents = self.agent_buttons(
            AgentButtons {
                prefix: "management-lead",
                known: self.rooms.lead_agents.as_deref(),
                current: provider,
                enabled: !self.rooms.busy,
                hint: None,
                choose: Rc::new(|panel, provider, cx| panel.switch_lead_agent(provider, cx)),
            },
            cx,
        );
        let options = &self.rooms.lead_options;
        let own = lead.chooses_model && options.provider == lead.provider;
        let source = ConfigChoices {
            prefix: "management-lead",
            options: if own { &options.options } else { &[] },
            enabled: !self.rooms.busy && !options.changing,
            choose: Rc::new(Self::set_lead_option),
        };
        let no_model = self.no_lead_models(cx);
        self.config_menu_view(&source, agents, no_model, cx)
    }

    fn form_choice(
        &self,
        choice: FormChoice,
        menu: impl FnOnce(&Self, &mut Context<Self>) -> gpui::Div,
        cx: &mut Context<Self>,
    ) -> Popover {
        let which = choice.menu;
        let open = self.rooms.lead_menu == Some(which);
        let id = if which == LeadMenu::FormAgent {
            "management-lead-form-agent"
        } else {
            "management-lead-form-model"
        };
        let trigger = Button::new(id)
            .outline()
            .w_full()
            .h(px(32.))
            .px_2()
            .selected(open)
            .disabled(!choice.enabled)
            .child(
                div()
                    .w_full()
                    .min_w_0()
                    .flex()
                    .items_center()
                    .gap_2()
                    .text_sm()
                    .children(choice.icon)
                    .child(div().flex_1().min_w_0().truncate().child(choice.label))
                    .child(icon(UiIcon::ChevronDown, 14., MUTED).flex_shrink_0()),
            );
        let enabled = choice.enabled;
        Popover::new(gpui::SharedString::from(format!("{id}-popover")))
            .open(open)
            .trigger(trigger)
            .trigger_style(gpui::StyleRefinement::default().w_full())
            .w(px(320.))
            .p_1()
            .on_open_change(cx.listener(move |panel, open: &bool, _, cx| {
                // The button is only drawn as disabled.
                if enabled || !*open {
                    panel.set_lead_menu(which, *open, cx);
                }
            }))
            .children(open.then(|| menu(self, cx)))
    }

    pub(super) fn lead_agent_choice(&self, cx: &mut Context<Self>) -> Option<Popover> {
        let form = self.rooms.lead_form.as_ref()?;
        let chosen = form.provider.as_deref();
        let choice = FormChoice {
            menu: LeadMenu::FormAgent,
            icon: chosen.map(|id| agent_icon(id, true)),
            label: chosen.map_or_else(|| self.t("Agent"), |id| provider_label(id).to_owned()),
            enabled: !self.rooms.busy,
        };
        Some(self.form_choice(choice, |panel, cx| panel.lead_agent_list(cx), cx))
    }

    /// The model of the chosen Agent, and why there may be none to choose.
    pub(super) fn lead_model_choice(&self, cx: &mut Context<Self>) -> Option<gpui::Div> {
        let form = self.rooms.lead_form.as_ref()?;
        let provider = form.provider.as_ref()?;
        if !self.lead_chooses_model() {
            return None;
        }
        let options = &self.rooms.lead_options;
        let model = options
            .model()
            .filter(|_| options.provider.as_ref() == Some(provider))
            .map(|model| {
                let mut model = model.clone();
                if let Some(chosen) = &form.model {
                    model["currentValue"] = json!(chosen);
                }
                model
            });
        let last = self.known_lead().and_then(|lead| lead.models.get(provider));
        let label = model
            .as_ref()
            .map(current_name)
            .filter(|name| !name.is_empty())
            .or_else(|| last.cloned())
            .unwrap_or_else(|| self.t("Agent Default"));
        let choice = FormChoice {
            menu: LeadMenu::FormModel,
            icon: None,
            label,
            enabled: !self.rooms.busy && model.is_some(),
        };
        let list = |panel: &Self, cx: &mut Context<Self>| {
            let source = ConfigChoices {
                prefix: "management-lead-form",
                options: &[],
                enabled: !panel.rooms.busy,
                choose: Rc::new(|panel, _, value, cx| {
                    if let Some(form) = panel.rooms.lead_form.as_mut() {
                        form.model = Some(value);
                    }
                    panel.set_lead_menu(LeadMenu::FormModel, false, cx);
                }),
            };
            div()
                .flex()
                .flex_col()
                .gap_1()
                .children(model.as_ref().map(|model| {
                    div()
                        .flex()
                        .flex_col()
                        .gap_1()
                        .when(is_searchable(model), |list| {
                            list.child(panel.model_search.clone())
                        })
                        .child(panel.model_list(&source, model, cx))
                }))
        };
        let button = self.form_choice(choice, list, cx);
        Some(
            div()
                .flex()
                .flex_col()
                .gap_2()
                .child(button)
                .children(self.no_lead_models(cx)),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn answer(current: bool, phase: &str, loading: bool, models: &[&str]) -> Value {
        let options = models.iter().map(|id| {
            json!({"id":"model","name":"Model","currentValue":id,
            "options":[{"value":id,"name":id}]})
        });
        json!({"provider":"claude","current":current,"phase":phase,"loading":loading,
            "changePending":false,"configOptions":options.collect::<Vec<_>>()})
    }

    #[test]
    fn management_room_lead_starts_its_agent_once_for_the_models() {
        let mut options = LeadOptions::default();
        let empty = answer(true, "stopped", false, &[]);
        assert_eq!(options.take(Some(&empty)), Next::Start);
        assert!(options.loading && !options.failed);
        let starting = answer(true, "starting", true, &[]);
        assert_eq!(options.take(Some(&starting)), Next::AskAgain);
        assert!(options.loading);
        assert_eq!(
            options.take(Some(&answer(true, "ready", false, &["opus"]))),
            Next::Done
        );
        assert!(!options.loading && options.model().is_some());
        // Started and gone again.
        assert_eq!(options.take(Some(&empty)), Next::Done);
        assert!(options.failed && !options.loading);
        // It runs and has nothing to choose.
        let ready = answer(true, "ready", false, &[]);
        assert_eq!(options.take(Some(&ready)), Next::Done);
        assert!(!options.failed);
    }

    #[test]
    fn management_room_lead_never_starts_another_agent() {
        let mut options = LeadOptions::default();
        let other = answer(false, "ready", false, &[]);
        assert_eq!(options.take(Some(&other)), Next::Done);
        assert!(!options.loading && !options.failed && !options.current);
        assert_eq!(options.take(None), Next::Done);
        assert!(options.failed);
    }

    #[test]
    fn management_room_lead_follows_a_change_under_way() {
        let mut options = LeadOptions::default();
        let mut pending = answer(true, "ready", false, &["opus"]);
        pending["changePending"] = json!(true);
        assert_eq!(options.take(Some(&pending)), Next::AskAgain);
        assert!(!options.loading && options.changing);
    }
}
