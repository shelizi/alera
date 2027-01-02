//! The model and other choices of the lead, also while its Agent is not
//! running.
use super::room_requests::stored;
use super::ServerActor;
use crate::management_agent::known_options;
use crate::management_bot_instructions::conversation_folder;
use crate::terminal_host::host_error::{HostError, HostResult};
use alera_core::management_acp::{
    management_config_allows, ManagementConfigOption, ManagementProvider,
};
use serde::Deserialize;
use serde_json::{json, Value};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct LeadOptions {
    provider: Option<ManagementProvider>,
    /// Starts the Agent, without a message, when it never said what it offers.
    #[serde(default)]
    load: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct LeadOption {
    config_id: String,
    value: String,
}

fn busy() -> HostError {
    HostError::state("Wait for the current response, or cancel it, before changing the model.")
}

fn not_offered() -> HostError {
    HostError::format("The Agent does not offer this choice.")
}

impl ServerActor {
    fn live_text(&self, chat: &str, key: &str) -> Option<String> {
        let live = self.management_agent.named_status(chat)?;
        live[key].as_str().map(str::to_owned)
    }

    pub(super) fn lead_signed_out(&self, chat: &str) -> bool {
        let live = self.management_agent.named_status(chat);
        live.is_some_and(|live| live["signedOut"] == true)
    }

    /// What it uses now, or would use when it starts.
    pub(super) async fn lead_choices(
        &self,
        chat: &str,
        provider: ManagementProvider,
        current: bool,
    ) -> Vec<ManagementConfigOption> {
        if current {
            let live = self.management_agent.named_status(chat).unwrap_or_default();
            let live: Vec<ManagementConfigOption> =
                serde_json::from_value(live["configOptions"].clone()).unwrap_or_default();
            if !live.is_empty() {
                return live;
            }
        }
        let folder = conversation_folder(&self.runtime_dir, chat);
        let chat = chat.to_owned();
        tokio::task::spawn_blocking(move || {
            known_options::of_chat(&folder, &chat, provider, current)
        })
        .await
        .unwrap_or_default()
    }

    async fn current_lead(&self) -> HostResult<Option<(String, String, ManagementProvider)>> {
        let state = self.runtime_store.room_state().await.map_err(stored)?;
        let Some(bot) = state.lead_bot_id else {
            return Ok(None);
        };
        let chat = self.lead_chat(&bot).await?;
        Ok(chat.map(|(chat, _, provider)| (bot, chat, provider)))
    }

    pub(super) async fn room_lead_options(&mut self, request: LeadOptions) -> HostResult<Value> {
        let lead = self.current_lead().await?;
        let provider = request
            .provider
            .or(lead.as_ref().map(|(_, _, provider)| *provider))
            .ok_or_else(|| HostError::state("There is no lead."))?;
        let Some((_, chat, own)) = lead else {
            // It has no chat yet, so nothing was chosen for it.
            let options = self.lead_choices("", provider, false).await;
            return Ok(
                json!({"provider":provider,"current":false,"phase":null,"loading":false,
                "changePending":false,"configOptions":options}),
            );
        };
        let current = own == provider;
        if request.load && current {
            if self.lead_signed_out(&chat) {
                self.rooms.lead.look_for_account_now();
                self.look_at_lead_in(std::time::Duration::ZERO);
            } else if self.lead_choices(&chat, provider, true).await.is_empty() {
                self.open_lead(&chat).await?;
            }
        }
        Ok(self.lead_options_view(&chat, provider, current).await)
    }

    async fn lead_options_view(
        &self,
        chat: &str,
        provider: ManagementProvider,
        current: bool,
    ) -> Value {
        let options = self.lead_choices(chat, provider, current).await;
        let live = self.management_agent.named_status(chat).unwrap_or_default();
        let live = if current { live } else { Value::Null };
        // What it lists without an account is not what the user will get.
        let signed_out = live["signedOut"] == true;
        let options = if signed_out { Vec::new() } else { options };
        json!({"provider":provider,"current":current,"phase":live["phase"],
            "loading":options.is_empty() && live["phase"] == "starting",
            "changePending":live["configChangePending"] == true,"signedOut":signed_out,
            "configOptions":options})
    }

    /// Starts the Agent of the lead if it does not run. Nothing is sent to it.
    pub(super) async fn open_lead(&mut self, chat: &str) -> HostResult<()> {
        if self.management_agent.named_is_active(chat) {
            return Ok(());
        }
        let bots = self.bots().await?;
        let state = self.runtime_store.room_state().await.map_err(stored)?;
        let bot = state.lead_bot_id.as_deref().and_then(|id| bots.bot(id));
        let bot = bot.filter(|bot| !bot.archived);
        let bot = bot.ok_or_else(|| HostError::state("There is no lead."))?;
        self.instruct(bot, chat).await?;
        // What only the lead gets is decided when its Agent starts.
        self.management_agent.keep_online(Some(chat));
        let start = json!({"managementSessionId":chat});
        Box::pin(self.dispatch_management_agent("managementAgent.startSession", &start)).await?;
        Ok(())
    }

    pub(super) async fn set_room_lead_option(&mut self, request: LeadOption) -> HostResult<Value> {
        let (_, chat, provider) = self
            .current_lead()
            .await?
            .ok_or_else(|| HostError::state("There is no lead."))?;
        if request.config_id.starts_with("freshChat.") {
            // A renewal starts the Agent again, which is not awaited here.
            Box::pin(self.set_fresh_chat(&request.config_id, &request.value)).await?;
            return Ok(self.lead_options_view(&chat, provider, true).await);
        }
        if request
            .config_id
            .starts_with(super::agent_renewal::OPTION_PREFIX)
        {
            self.set_agent_renewal(&request.config_id, &request.value)
                .await?;
            return Ok(self.lead_options_view(&chat, provider, true).await);
        }
        self.choose_lead_option(&chat, provider, &request.config_id, &request.value)
            .await?;
        self.notice_room(None);
        self.manual_lead_choice(&chat)
            .await
            .map_err(super::room_requests::stored)?;
        self.follow_lead_change();
        Ok(self.lead_options_view(&chat, provider, true).await)
    }

    async fn choose_lead_option(
        &mut self,
        chat: &str,
        provider: ManagementProvider,
        id: &str,
        value: &str,
    ) -> HostResult<()> {
        let options = self.lead_choices(chat, provider, true).await;
        if !management_config_allows(&options, id, value) {
            return Err(not_offered());
        }
        if self.management_agent.named_is_active(chat) {
            let same =
                |option: &ManagementConfigOption| option.id == id && option.current_value == value;
            if options.iter().any(same) {
                return Ok(());
            }
            let generation = self.live_text(chat, "generation").unwrap_or_default();
            return self
                .management_agent
                .set_config_option(&generation, id, value)
                .map(drop)
                .map_err(|_| busy());
        }
        let folder = conversation_folder(&self.runtime_dir, chat);
        let (chat, id, value) = (chat.to_owned(), id.to_owned(), value.to_owned());
        let saved =
            tokio::task::spawn_blocking(move || known_options::choose(&folder, &chat, &id, &value))
                .await;
        match saved {
            Ok(Ok(())) => Ok(()),
            _ => Err(HostError::state("The choice could not be saved.")),
        }
    }

    /// Whether `model` can be chosen for the lead `bot` right now.
    pub(super) async fn check_lead_model(
        &self,
        bot: &str,
        provider: ManagementProvider,
        model: &str,
    ) -> HostResult<()> {
        let lead = self.lead_chat(bot).await?;
        let own = lead
            .as_ref()
            .filter(|(_, _, current)| *current == provider)
            .map(|(chat, _, _)| chat.as_str());
        let options = self
            .lead_choices(own.unwrap_or_default(), provider, own.is_some())
            .await;
        let option = options.iter().find(|o| known_options::is_model(o));
        let option = option.ok_or_else(not_offered)?;
        if !option.options.iter().any(|choice| choice.value == model) {
            return Err(not_offered());
        }
        let free = own.is_none_or(|chat| {
            !self.management_agent.named_is_active(chat)
                || self.live_text(chat, "phase").as_deref() == Some("ready")
        });
        if !free && option.current_value != model {
            return Err(busy());
        }
        Ok(())
    }

    pub(super) async fn choose_lead_model(
        &mut self,
        chat: &str,
        provider: ManagementProvider,
        model: &str,
    ) -> HostResult<()> {
        let options = self.lead_choices(chat, provider, true).await;
        let option = options.iter().find(|o| known_options::is_model(o));
        let id = option.ok_or_else(not_offered)?.id.clone();
        self.choose_lead_option(chat, provider, &id, model).await
    }
}
