//! The model and the thinking level of an Agent that starts with a message.
//! They count for this one start, so they are not part of any setting.
use super::{model_menu_parts::*, *};
use alera_gpui_desktop::management_rooms::{AgentModels, StartAgent, WorkerChoice};

/// What the profile says, or else the Agent itself. No model is named so.
const USUAL: &str = " ";

#[derive(Default)]
pub(super) struct WorkerModel {
    pub choice: WorkerChoice,
    pub menu: bool,
    /// The profile the models belong to.
    of: String,
    pub known: Option<AgentModels>,
    failed: bool,
    /// Grows with every question, so an older answer is dropped.
    turn: u64,
}

/// Agents name their levels in English, also in their own programs.
pub(super) fn effort_name(level: &str) -> String {
    if level == "xhigh" {
        return "Extra High".into();
    }
    let mut letters = level.chars();
    let first = letters.next().map(|letter| letter.to_ascii_uppercase());
    first.into_iter().chain(letters).collect()
}

const NO_MODELS: &str = "The other computer lists no model. The work starts as it is set there.";

/// What is written in the search field, when it can only be another model.
fn other_model<'a>(known: &AgentModels, query: &'a str) -> Option<&'a str> {
    let query = query.trim();
    let new = !query.is_empty()
        && !query.contains(char::is_whitespace)
        && known.models.iter().all(|model| model.id != query);
    (new && !known.complete).then_some(query)
}

impl WorkerModel {
    /// A model may take fewer levels than its Agent.
    fn efforts<'a>(&'a self, agent: &'a StartAgent) -> &'a [String] {
        let models = self.known.iter().flat_map(|known| &known.models);
        let mut own = models.filter(|model| Some(&model.id) == self.choice.model.as_ref());
        let own = own.next().and_then(|model| model.efforts.as_ref());
        own.unwrap_or(&agent.efforts)
    }

    fn choose(&mut self, agent: &StartAgent, option: &str, value: String) {
        let value = Some(value).filter(|value| value != USUAL);
        if option == "model" {
            self.choice.model = value;
        } else {
            self.choice.effort = value;
        }
        let taken = self.efforts(agent);
        if !self
            .choice
            .effort
            .as_ref()
            .is_some_and(|effort| taken.contains(effort))
        {
            self.choice.effort = None;
        }
    }

    /// Another computer that could not read its list, or has an empty one, is
    /// not offered as if only its own setting existed.
    fn listed(known: &AgentModels, elsewhere: bool) -> bool {
        !elsewhere || known.chooses_model && (!known.models.is_empty() || !known.complete)
    }

    fn options(&self, agent: &StartAgent, usual: &str, elsewhere: bool) -> Vec<Value> {
        let usual = json!({"value":USUAL,"name":usual});
        let current = |value: &Option<String>| value.clone().unwrap_or_else(|| USUAL.into());
        let mut options = Vec::new();
        let known = self.known.as_ref();
        if let Some(known) = known.filter(|known| Self::listed(known, elsewhere)) {
            let mut models = vec![usual.clone()];
            let chosen = self.choice.model.iter();
            let other = chosen.filter(|id| known.models.iter().all(|model| model.id != **id));
            models.extend(other.map(|id| json!({"value":id,"name":id})));
            let listed = known.models.iter();
            models.extend(listed.map(|model| json!({"value":model.id,"name":model.name})));
            options.push(json!({"id":"model","name":"Model","category":"model",
                "currentValue":current(&self.choice.model),"options":models}));
        }
        let efforts = self.efforts(agent);
        if !efforts.is_empty() {
            let mut levels = vec![usual];
            let named = efforts.iter();
            levels.extend(named.map(|level| json!({"value":level,"name":effort_name(level)})));
            options.push(
                json!({"id":"effort","name":"Thinking Level","category":"thought_level",
                "currentValue":current(&self.choice.effort),"options":levels}),
            );
        }
        options
    }
}

impl NativeManagementPanel {
    /// The Agent that starts, when something can be chosen for it.
    pub(super) fn choosable_worker(&self) -> Option<StartAgent> {
        if let Some((_, agent)) = self.remote_worker() {
            return Some(agent);
        }
        let target = self.rooms.target.as_ref().filter(|_| self.rooms.starts)?;
        let start = &self.rooms.state.as_ref()?.start;
        let mut agents = start.agents.iter();
        let agent = agents.find(|agent| agent.id == target.id)?;
        (agent.chooses_model || !agent.efforts.is_empty()).then(|| agent.clone())
    }

    /// The Agent chosen on another computer, where both take a choice, and
    /// that computer. Its levels are known once it was asked.
    pub(super) fn remote_worker(&self) -> Option<(String, StartAgent)> {
        let selected = self.rooms.remote.selected.as_ref()?;
        let state = self.rooms.state.as_ref()?;
        if !state.offers("remoteModelChoice") {
            return None;
        }
        let host = self.rooms.remote.host(&selected.runtime_id)?;
        if !host.supports_model_choice {
            return None;
        }
        let profile_id = selected.profile_id.as_ref()?;
        let profile = host.profiles.iter().find(|it| it.id == *profile_id)?;
        let asked = self.rooms.worker.of == format!("{}/{}", host.runtime_id, profile.id);
        let known = self.rooms.worker.known.as_ref().filter(|_| asked);
        let agent = StartAgent {
            id: profile.id.clone(),
            agent_type: profile.agent_type.clone(),
            chooses_model: known.is_none_or(|known| known.chooses_model),
            efforts: known.map_or_else(Vec::new, |known| known.efforts.clone()),
            ..Default::default()
        };
        Some((host.runtime_id.clone(), agent))
    }

    pub(super) fn set_worker_menu(&mut self, open: bool, cx: &mut Context<Self>) {
        cx.notify();
        if !open {
            if std::mem::take(&mut self.rooms.worker.menu) {
                self.rooms.focus = true;
            }
            return;
        }
        let Some(agent) = self.choosable_worker() else {
            return;
        };
        let elsewhere = self.remote_worker().map(|(runtime, _)| runtime);
        self.model_search
            .update(cx, |input, cx| input.set_query("", cx));
        let of = match &elsewhere {
            Some(runtime) => format!("{runtime}/{}", agent.id),
            None => agent.id.clone(),
        };
        let worker = &mut self.rooms.worker;
        worker.menu = true;
        if worker.of != of {
            worker.known = None;
        }
        worker.of = of;
        worker.failed = false;
        worker.turn = worker.turn.wrapping_add(1);
        // Another computer is always asked, because nothing is known before.
        if !agent.chooses_model && elsewhere.is_none() {
            return;
        }
        let (turn, relay) = (worker.turn, self.relay.clone());
        cx.spawn(async move |owner, cx| {
            let (method, payload) = match elsewhere {
                Some(runtime) => (
                    "remoteAgentModels",
                    json!({"runtimeId":runtime,"profileId":agent.id}),
                ),
                None => ("roomAgentModels", json!({"profileId":agent.id})),
            };
            let answer = cx
                .background_spawn(async move { relay.request(method, payload).ok() })
                .await;
            let _ = owner.update(cx, |panel, cx| {
                if panel.rooms.worker.turn == turn {
                    panel.take_worker_models(answer.as_ref(), cx);
                }
            });
        })
        .detach();
    }

    pub(super) fn take_worker_models(&mut self, answer: Option<&Value>, cx: &mut Context<Self>) {
        let worker = &mut self.rooms.worker;
        match answer.and_then(AgentModels::read) {
            Some(models) => worker.known = Some(models),
            // What was known stays.
            None => worker.failed = worker.known.is_none(),
        }
        cx.notify();
    }

    pub(super) fn choose_worker_option(
        &mut self,
        option: String,
        value: String,
        cx: &mut Context<Self>,
    ) {
        let Some(agent) = self.choosable_worker() else {
            return;
        };
        self.rooms.worker.choose(&agent, &option, value);
        if option == "model" {
            self.set_worker_menu(false, cx);
        }
        cx.notify();
    }

    pub(super) fn worker_pill(&self, cx: &mut Context<Self>) -> Option<gpui::Div> {
        let agent = self.choosable_worker()?;
        let worker = &self.rooms.worker;
        let usual = if self.remote_worker().is_some() {
            "As Set There"
        } else if agent.chooses_model {
            "Default Model"
        } else {
            "Default"
        };
        let model = worker.choice.model.clone();
        let effort = worker.choice.effort.as_deref();
        let pill = ModelPill {
            prefix: "management-worker",
            provider: &agent.agent_type,
            label: model.unwrap_or_else(|| self.t(usual)),
            effort: effort.map(effort_name),
            open: worker.menu,
            disabled: self.rooms.busy,
        };
        let menu = worker.menu.then(|| self.worker_menu(&agent, cx));
        let on_open = cx.listener(|panel, open: &bool, _, cx| panel.set_worker_menu(*open, cx));
        let pill = self.pill_with_menu(pill, menu, on_open);
        Some(div().min_w_0().flex().justify_end().child(pill))
    }

    fn worker_menu(&self, agent: &StartAgent, cx: &mut Context<Self>) -> gpui::Div {
        let worker = &self.rooms.worker;
        let elsewhere = self.remote_worker().is_some();
        let usual = if elsewhere { "As Set There" } else { "Default" };
        let options = worker.options(agent, &self.t(usual), elsewhere);
        let known = worker.known.as_ref().filter(|_| elsewhere);
        let problem = known.and_then(|known| known.problem.as_deref());
        let empty = known.is_some_and(|known| known.chooses_model && known.models.is_empty());
        let source = ConfigChoices {
            prefix: "management-worker",
            options: &options,
            enabled: !self.rooms.busy,
            choose: Rc::new(Self::choose_worker_option),
        };
        let note = self.t("Model and thinking level for this start only");
        let mut menu = div()
            .flex()
            .flex_col()
            .gap_2()
            .min_w_0()
            .child(menu_caption(note));
        // Why the list of another computer is short, above what there is.
        if options.iter().any(|option| is_kind(option, "model")) {
            let said = problem.or(empty.then_some(NO_MODELS));
            menu = menu.children(said.map(|said| menu_caption(self.problem_text(said))));
        }
        let find = |kind: &str| options.iter().find(|option| is_kind(option, kind));
        menu = match (find("model"), &worker.known) {
            (Some(model), Some(known)) => {
                let searches = is_searchable(model) || !known.complete;
                let query = self.model_search.read(cx).query().to_owned();
                let query = if searches { query } else { String::new() };
                let other = other_model(known, &query).map(str::to_owned);
                let menu = menu.when(searches, |menu| menu.child(self.model_search.clone()));
                let fits = other.is_none()
                    || known.models.iter().any(|model| {
                        let wanted = query.trim().to_lowercase();
                        model.id.to_lowercase().contains(&wanted)
                            || model.name.to_lowercase().contains(&wanted)
                    });
                menu.children(other.map(|other| {
                    let label = self.tf("Use {name}", &[("name", &other)]);
                    action("management-worker-other-model", label, true)
                        .xsmall()
                        .on_click(cx.listener(move |panel, _, _, cx| {
                            panel.choose_worker_option("model".into(), other.clone(), cx)
                        }))
                }))
                .when(fits, |menu| {
                    let list =
                        self.choice_list("management-worker-model", &source, model, &query, cx);
                    menu.child(list)
                })
            }
            _ => menu.child(menu_caption(self.problem_text(if worker.failed {
                "The models could not be loaded. Try again."
            } else if let Some(problem) = problem {
                problem
            } else if !agent.chooses_model {
                "This Agent starts with its own model."
            } else if empty {
                NO_MODELS
            } else {
                "Loading models…"
            }))),
        };
        menu.children(find("thought_level").map(|option| self.effort_slider(&source, option, cx)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn agent() -> StartAgent {
        StartAgent {
            id: "codex".into(),
            chooses_model: true,
            efforts: ["low", "high", "xhigh"].map(String::from).to_vec(),
            ..Default::default()
        }
    }

    #[test]
    fn management_worker_model_decides_which_levels_there_are() {
        let agent = agent();
        let models = json!({"complete":true,"models":[{"id":"big","name":"Big"},
            {"id":"mini","name":"Mini","efforts":["low"]}]});
        let mut worker = WorkerModel {
            known: AgentModels::read(&models),
            ..Default::default()
        };
        worker.choose(&agent, "effort", "xhigh".into());
        worker.choose(&agent, "model", "big".into());
        let options = worker.options(&agent, "Default", false);
        assert_eq!(named_choice(&options, "model").as_deref(), Some("Big"));
        assert_eq!(
            named_choice(&options, "thought_level").as_deref(),
            Some("Extra High")
        );
        // This model does not take the level.
        worker.choose(&agent, "model", "mini".into());
        assert_eq!(worker.choice.effort, None);
        assert_eq!(
            choices(&worker.options(&agent, "Default", false)[1]).len(),
            2
        );
        worker.choose(&agent, "model", USUAL.into());
        assert_eq!(worker.choice, WorkerChoice::default());
        let options = worker.options(&agent, "As set", false);
        assert_eq!(named_choice(&options, "model").as_deref(), Some("As set"));
    }

    #[test]
    fn a_list_another_computer_could_not_read_offers_no_model() {
        let failed = AgentModels::read(&json!({"models":[],"complete":false,
            "problem":"It could not be read."}))
        .unwrap();
        assert!(!WorkerModel::listed(&failed, true));
        assert!(WorkerModel::listed(&failed, false));
    }

    #[test]
    fn management_worker_model_can_be_written_only_when_the_list_may_miss_it() {
        let read = |complete: bool| {
            AgentModels::read(&json!({"complete":complete,"models":[{"id":"opus","name":"Opus"}]}))
                .unwrap()
        };
        assert_eq!(other_model(&read(false), " claude-x "), Some("claude-x"));
        for query in ["", "opus", "two words"] {
            assert_eq!(other_model(&read(false), query), None, "{query}");
        }
        assert_eq!(other_model(&read(true), "claude-x"), None);
    }
}
