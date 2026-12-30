//! Reviews and applies the lead and group chat settings of the account, and
//! uses the shared Agent for the next new conversation of the lead.
use super::account_push_state::account_error;
use super::account_requests::{AccountCommand, AccountOperation};
use super::deferred_admission::DeferredRequestClass;
use super::{ServerActor, ServerCommand};
use crate::lead_settings_sync::merge::Readiness;
use crate::management_agent::known_options;
use crate::management_bot_instructions::conversation_folder;
use crate::terminal_host::alera_account::cloud_base_url::is_private_cloud_origin;
use crate::terminal_host::alera_account::LeadAgents;
use crate::terminal_host::host_error::{HostError, HostResult};
use crate::terminal_host::protocol::event;
use alera_core::management_acp::ManagementProvider;
use alera_core::runtime::LeadAgent;
use serde_json::{json, Value};
use std::time::Duration;
use tokio::time::Instant;

/// The user synchronizes by hand, so this is only a hint.
const LOOK_FOR_NEWS_EVERY: Duration = Duration::from_secs(60 * 60);

#[derive(Default)]
pub(super) struct LeadSettingsNews {
    looked: Option<Instant>,
    /// The shared version that this computer has not reviewed, or null.
    pub(super) found: Value,
}

pub(super) fn provider_of(agent: &LeadAgent) -> Option<ManagementProvider> {
    serde_json::from_value(json!(agent.provider)).ok()
}

impl ServerActor {
    async fn installed_agents(&mut self) -> HostResult<Vec<ManagementProvider>> {
        let stored = self.runtime_store.management_preferences().await;
        let stored = stored.map_err(super::room_requests::stored)?;
        Ok(self
            .installed_providers(stored.revision, &stored.preferences)
            .await)
    }

    async fn lead_agent_in_use(&self) -> HostResult<Option<(String, LeadAgent)>> {
        let state = self.runtime_store.room_state().await;
        let Some(bot) = state.map_err(super::room_requests::stored)?.lead_bot_id else {
            return Ok(None);
        };
        let Some((chat, _, provider)) = self.lead_chat(&bot).await? else {
            return Ok(None);
        };
        let folder = conversation_folder(&self.runtime_dir, &chat);
        let chosen =
            tokio::task::spawn_blocking(move || known_options::explicit(&folder, &chat, provider));
        let (model, effort) = chosen.await.unwrap_or_default();
        let provider = json!(provider).as_str().unwrap_or_default().to_owned();
        let agent = LeadAgent {
            provider,
            model,
            effort,
        };
        Ok(Some((bot, agent)))
    }

    async fn lead_agents(&mut self) -> HostResult<LeadAgents> {
        let in_use = self.lead_agent_in_use().await?.map(|(_, agent)| agent);
        let installed = self.installed_agents().await?;
        let folder = conversation_folder(&self.runtime_dir, "");
        let models = tokio::task::spawn_blocking(move || known_options::models(&folder)).await;
        let name = |provider: &ManagementProvider| json!(provider).as_str().map(str::to_owned);
        Ok(LeadAgents {
            in_use,
            installed: installed.iter().filter_map(name).collect(),
            models: models.unwrap_or_default(),
        })
    }

    /// The caller checked the client, the server and the running jobs.
    pub(super) async fn start_lead_settings_request(
        &mut self,
        client_id: u64,
        request_id: i64,
        account: String,
        action: String,
        body: Value,
    ) -> HostResult<()> {
        let agents = self.lead_agents().await?;
        let service = self.account_push.service.clone();
        let operation = match action.as_str() {
            "botsApply" => AccountOperation::LeadSettingsApply,
            "botsRetry" => AccountOperation::LeadSettingsUpload,
            _ => AccountOperation::Configuration,
        };
        self.start_account_operation(client_id, request_id, operation, async move {
            match action.as_str() {
                "botsReview" => service.review_lead_settings(&account, body, &agents).await,
                "botsHistory" => service.lead_settings_history(&account).await,
                "botsApply" => service.apply_lead_settings(&account, body, &agents).await,
                "botsRetry" => service.retry_lead_settings(&account).await,
                _ => Err(anyhow::anyhow!("Unknown configuration request.")),
            }
            .map_err(|error| HostError::state(error.to_string()))
        });
        Ok(())
    }

    /// Everything is saved already. A running answer ends first: an Agent
    /// reads its instructions again with the next message.
    pub(super) async fn lead_settings_applied(&mut self) {
        self.rooms.settings_news = LeadSettingsNews::default();
        if let Ok(all) = self.bots().await {
            self.broadcast_authenticated(event(
                "managementBotsChanged",
                json!({"revision":all.revision}),
            ));
            let state = self.runtime_store.room_state().await;
            let lead = state.ok().and_then(|state| state.lead_bot_id);
            if let Some(bot) = lead.and_then(|id| all.bot(&id).cloned()) {
                self.instruct_chats(&bot).await;
                // It may have another name now.
                self.notice_chats_of(&bot).await;
            }
        }
        self.notice_room(None);
        self.look_at_rooms();
        // A higher limit frees the reports that wait.
        let _ = self.inbox.send(ServerCommand::BotWakeTick);
    }

    /// Another choice of the user on this computer replaces the shared one,
    /// unless the shared Agent is missing here: then it only stands in.
    pub(super) async fn follow_lead_agent(&mut self) -> HostResult<()> {
        let Some((bot, in_use)) = self.lead_agent_in_use().await? else {
            return Ok(());
        };
        let store = self.runtime_store.clone();
        let known = store.lead_agent_preference(&bot).await;
        let known = known.map_err(super::room_requests::stored)?;
        let Some(known) = known.filter(|known| known.seen.as_ref() != Some(&in_use)) else {
            return Ok(());
        };
        let ready = self.lead_agents().await?.readiness(&known.wanted) == Readiness::Ready;
        let saved = if ready {
            store.forget_lead_agent(&bot).await
        } else {
            store.lead_agent_seen(&bot, &in_use).await
        };
        saved.map_err(super::room_requests::stored)
    }

    /// The Agent a new conversation of the lead starts with, when an account
    /// shared one and it is installed here.
    pub(super) async fn shared_lead_agent(&mut self, bot: &str) -> Option<LeadAgent> {
        let known = self.runtime_store.lead_agent_preference(bot).await;
        let wanted = known.ok()??.wanted;
        let ready = self.lead_agents().await.ok()?.readiness(&wanted);
        (ready != Readiness::AgentMissing).then_some(wanted)
    }

    /// A model that is not offered here is left out, so the Agent uses its own.
    pub(super) async fn choose_shared_lead_agent(
        &mut self,
        bot: &str,
        chat: &str,
        wanted: LeadAgent,
    ) {
        let Some(provider) = provider_of(&wanted) else {
            return;
        };
        let folder = conversation_folder(&self.runtime_dir, chat);
        let chat = chat.to_owned();
        let chosen = tokio::task::spawn_blocking(move || {
            known_options::prefer(&folder, &chat, provider, wanted.model, wanted.effort)
        })
        .await;
        if !matches!(chosen, Ok(Ok(()))) {
            tracing::warn!("the shared model of the lead was not used");
        }
        if let Ok(Some((_, in_use))) = self.lead_agent_in_use().await {
            if let Err(error) = self.runtime_store.lead_agent_seen(bot, &in_use).await {
                tracing::warn!("the Agent of the lead was not saved: {error}");
            }
        }
    }

    /// Asks the server now and then, and only while an app shows the chat.
    pub(super) fn look_for_lead_settings(&mut self) {
        let news = &self.rooms.settings_news;
        let service = &self.account_push.service;
        if news
            .looked
            .is_some_and(|last| last.elapsed() < LOOK_FOR_NEWS_EVERY)
            || !self.account_push.private_cloud_enabled
            || !is_private_cloud_origin(service.base_url())
        {
            return;
        }
        self.rooms.settings_news.looked = Some(Instant::now());
        let service = service.clone();
        let inbox = self.inbox.clone();
        let job = async move {
            let result = service.lead_settings_news().await.map_err(account_error);
            let _ = inbox.send(ServerCommand::Account(AccountCommand::LeadSettingsNews {
                result,
            }));
        };
        let class = DeferredRequestClass::Bulk;
        // When too much runs already, the next hour is soon enough.
        let _ = self
            .deferred_admission
            .schedule(class, "configuration.cloud", None, job);
    }

    /// An older server, or one that is away, is no news.
    pub(super) fn lead_settings_news_found(&mut self, result: HostResult<Value>) {
        let found = result.unwrap_or_default();
        if self.rooms.settings_news.looked.is_some() && self.rooms.settings_news.found != found {
            self.rooms.settings_news.found = found;
            self.notice_room(None);
        }
    }
}

#[cfg(test)]
impl LeadSettingsNews {
    pub(super) fn never_looked(&self) -> bool {
        self.looked.is_none()
    }

    pub(super) fn pretend_to_look(&mut self) {
        self.looked = Some(Instant::now());
    }
}
