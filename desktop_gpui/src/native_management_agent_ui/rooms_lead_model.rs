//! Agent and model of the lead: the pill below the group chat.
use super::{model_menu_parts::*, *};
use alera_gpui_desktop::{management_bot_chats::agent_choices, management_rooms::RoomLead};

pub(super) const NOT_CHANGED: &str =
    "The lead could not be changed. Wait until it has answered, then try again.";
const MODEL_NOT_CHANGED: &str =
    "The model could not be changed. Wait until the lead has answered, then try again.";
const POLL_INTERVAL: Duration = Duration::from_secs(1);
/// Only asks the Host, which starts the Agent again more and more rarely.
const RETRY_INTERVAL: Duration = Duration::from_secs(10);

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
    pub signed_out: bool,
    changing: bool,
    /// The Agent was started for its options, which happens once.
    started: bool,
    /// Model and effort of the lead when the options were asked for.
    seen: Seen,
    /// Grows with every question, so an older answer is dropped.
    turn: u64,
}

type Seen = (Option<String>, Option<String>, bool);

fn seen(lead: Option<&RoomLead>) -> Seen {
    lead.map(|lead| (lead.model_name.clone(), lead.effort_name.clone(), lead.signed_out))
        .unwrap_or_default()
}

#[derive(Debug, PartialEq, Eq)]
enum Next {
    Done,
    Start,
    AskAgain,
    /// It may work later, so the menu need not be opened again.
    Later,
}

impl LeadOptions {
    fn take(&mut self, answer: Option<&Value>) -> Next {
        self.answered = true;
        self.loading = false;
        let Some(answer) = answer else {
            self.failed = true;
            return Next::Later;
        };
        let options = answer["configOptions"].as_array();
        self.options = options.cloned().unwrap_or_default();
        self.current = answer["current"] == true;
        self.changing = answer["changePending"] == true;
        self.failed = false;
        self.signed_out = answer["signedOut"] == true;
        if answer["loading"] == true || self.changing {
            self.loading = self.options.is_empty();
            return Next::AskAgain;
        }
        if (!self.options.is_empty() && !self.signed_out) || !self.current {
            return Next::Done;
        }
        if !self.started {
            self.started = true;
            self.loading = true;
            return Next::Start;
        }
        // An Agent that runs and offers nothing is no failure.
        self.failed = !self.signed_out && answer["phase"] != "ready";
        if self.failed || self.signed_out {
            Next::Later
        } else {
            Next::Done
        }
    }

    pub(super) fn model(&self) -> Option<&Value> {
        self.options.iter().find(|option| is_kind(option, "model"))
    }
}

impl NativeManagementPanel {
    pub(super) fn known_lead(&self) -> Option<&RoomLead> {
        self.rooms.state.as_ref()?.lead.as_ref()
    }

    /// The lead that gets messages. An archived one comes back when its Agent is
    /// chosen.
    pub(super) fn active_lead(&self) -> Option<&RoomLead> {
        self.known_lead().filter(|lead| !lead.archived)
    }

    /// An older Host only switches the Agent.
    fn lead_chooses_model(&self) -> bool {
        self.active_lead().is_some_and(|lead| lead.chooses_model)
    }

    pub(super) fn set_lead_menu(&mut self, open: bool, cx: &mut Context<Self>) {
        if !open {
            if std::mem::take(&mut self.rooms.lead_menu) {
                self.rooms.focus = true;
                cx.notify();
            }
            return;
        }
        if self.rooms.busy {
            return;
        }
        self.rooms.lead_menu = true;
        self.model_search
            .update(cx, |input, cx| input.set_query("", cx));
        self.load_lead_agents(cx);
        self.load_lead_options(cx);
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
                panel.remember_missing(missing, cx);
                cx.notify();
            });
        })
        .detach();
    }

    /// Asks what the Agent of the lead offers. It is started when nobody knows
    /// it yet.
    pub(super) fn load_lead_options(&mut self, cx: &mut Context<Self>) {
        if !self.lead_chooses_model() {
            return;
        }
        let provider = self.known_lead().and_then(|lead| lead.provider.clone());
        let known = std::mem::take(&mut self.rooms.lead_options);
        let seen = seen(self.known_lead());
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
        self.rooms.lead_options.seen = seen;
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
                    panel.rooms.lead_options.turn == turn && panel.rooms.lead_menu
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

    fn take_lead_options(&mut self, answer: Option<&Value>, cx: &mut Context<Self>) {
        let next = self.rooms.lead_options.take(answer);
        cx.notify();
        // Nobody looks at the options of a closed menu.
        if next == Next::Done || !self.rooms.lead_menu {
            return;
        }
        let wait = match next {
            Next::Start => Duration::ZERO,
            Next::Later => RETRY_INTERVAL,
            _ => POLL_INTERVAL,
        };
        self.ask_lead_options(next, wait, cx);
    }

    /// The next look at the Host comes later than another click.
    pub(super) fn take_lead(&mut self, answer: &Value) {
        if let (Some(lead), Some(state)) = (RoomLead::read(answer), self.rooms.state.as_mut()) {
            state.lead = Some(lead);
        }
    }

    /// Another client may have changed the Agent or the model while the menu is
    /// open.
    pub(super) fn follow_lead(&mut self, cx: &mut Context<Self>) {
        if !self.rooms.lead_menu {
            return;
        }
        if !self.can_set_lead() || !self.goes_to_lead() {
            self.rooms.lead_menu = false;
            return;
        }
        let lead = self.known_lead();
        let provider = lead.and_then(|lead| lead.provider.as_ref());
        let options = &self.rooms.lead_options;
        if options.provider.as_ref() != provider || options.seen != seen(lead) {
            self.load_lead_options(cx);
        }
    }

    /// Also sets up a lead that is missing, or brings an archived one back.
    pub(super) fn switch_lead_agent(&mut self, provider: String, cx: &mut Context<Self>) {
        let own = self.active_lead().and_then(|lead| lead.provider.as_ref());
        if self.rooms.busy || own == Some(&provider) {
            return;
        }
        let request = self.lead_with(&provider);
        self.set_lead_menu(false, cx);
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
        self.set_lead_menu(false, cx);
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
        if !self.lead_chooses_model() || options.model().is_some() && !options.signed_out {
            return None;
        }
        let agent = provider_label(options.provider.as_deref().unwrap_or_default());
        let text = if options.signed_out {
            "{agent} is not signed in on the computer. Its models appear here after you sign in."
        } else if options.loading || !options.answered {
            "Loading models…"
        } else if options.failed {
            "The models could not be loaded. Alera tries again by itself."
        } else {
            "Model: no options reported"
        };
        let again = (options.failed || options.signed_out) && !options.loading;
        let row = div().flex().flex_wrap().items_center().gap_2();
        Some(row.child(menu_caption(self.tf(text, &[("agent", agent)]))).when(again, |row| {
            row.child(
                action("management-lead-models-retry", self.t("Retry"), true)
                    .xsmall()
                    .on_click(cx.listener(|panel, _, _, cx| panel.load_lead_options(cx))),
            )
        }))
    }

    /// Always there while the lead gets the message, also before one exists.
    pub(super) fn lead_pill(&self, cx: &mut Context<Self>) -> Option<gpui::Div> {
        // The Host has not said yet whether it knows leads.
        let unknown = !self.rooms.loaded && self.rooms.state.is_none();
        if !unknown && !self.can_set_lead() || !self.goes_to_lead() {
            return None;
        }
        let lead = self.known_lead();
        let provider = lead.and_then(|lead| lead.provider.as_deref());
        let provider = provider.unwrap_or_default();
        let agent = if provider.is_empty() {
            self.t("Agent")
        } else {
            provider_label(provider).to_owned()
        };
        let open = self.rooms.lead_menu;
        let own = self.active_lead().filter(|lead| lead.chooses_model);
        let pill = ModelPill {
            prefix: "management-lead",
            provider,
            label: match own {
                Some(lead) if lead.signed_out => format!("{agent} · {}", self.t("Not Signed In")),
                Some(lead) => lead.model_name.clone().unwrap_or(agent),
                None => agent,
            },
            effort: own.and_then(|lead| lead.effort_name.clone()),
            open,
            disabled: self.rooms.busy || unknown,
        };
        let menu = open.then(|| self.lead_menu(cx));
        let on_open = cx.listener(|panel, open: &bool, _, cx| panel.set_lead_menu(*open, cx));
        let pill = self.pill_with_menu(pill, menu, on_open);
        Some(div().min_w_0().flex().justify_end().child(pill))
    }

    /// Beside the pill, so only while the lead gets the message.
    pub(super) fn lead_context_ring(&self) -> Option<gpui::AnyElement> {
        let lead = self.active_lead().filter(|_| self.goes_to_lead())?;
        self.context_ring_of(&lead.usage)
    }

    fn lead_menu(&self, cx: &mut Context<Self>) -> gpui::Div {
        let lead = self.active_lead();
        let provider = lead.and_then(|lead| lead.provider.as_deref());
        let agents = self.agent_buttons(
            AgentButtons {
                prefix: "management-lead",
                // Without a lead there is no current one to show meanwhile.
                known: match (&self.rooms.lead_agents, provider) {
                    (None, None) => Some(&[]),
                    (agents, _) => agents.as_deref(),
                },
                current: provider.unwrap_or_default(),
                enabled: !self.rooms.busy,
                hint: None,
                choose: Rc::new(|panel, provider, cx| panel.switch_lead_agent(provider, cx)),
            },
            cx,
        );
        let options = &self.rooms.lead_options;
        let own = lead.is_some_and(|lead| lead.chooses_model && options.provider == lead.provider);
        let source = ConfigChoices {
            prefix: "management-lead",
            options: if own { &options.options } else { &[] },
            enabled: !self.rooms.busy && !options.changing,
            choose: Rc::new(Self::set_lead_option),
        };
        let no_model = self.no_lead_models(cx);
        self.config_menu_view(&source, agents, no_model, cx)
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
        assert_eq!(options.take(Some(&empty)), Next::Later);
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
        assert_eq!(options.take(None), Next::Later);
        assert!(options.failed);
    }

    #[test]
    fn management_room_lead_waits_for_an_account() {
        let mut options = LeadOptions::default();
        let mut without = answer(true, "ready", false, &["default"]);
        without["signedOut"] = json!(true);
        assert_eq!(options.take(Some(&without)), Next::Start);
        assert_eq!(options.take(Some(&without)), Next::Later);
        assert!(options.signed_out && !options.failed && !options.loading);
        let signed_in = answer(true, "ready", false, &["opus"]);
        assert_eq!(options.take(Some(&signed_in)), Next::Done);
        assert!(!options.signed_out);
    }

    #[test]
    fn management_room_lead_notices_what_another_app_chose() {
        let lead = |model: &str, effort: &str| {
            RoomLead::read(&json!({"id":"b","name":"Boss","provider":"claude",
                "modelName":model,"effortName":effort}))
        };
        let first = lead("Opus", "Low");
        assert!(first.is_some());
        let looked = seen(first.as_ref());
        assert_eq!(looked, seen(lead("Opus", "Low").as_ref()));
        assert_ne!(looked, seen(lead("Haiku", "Low").as_ref()));
        assert_ne!(looked, seen(lead("Opus", "High").as_ref()));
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
