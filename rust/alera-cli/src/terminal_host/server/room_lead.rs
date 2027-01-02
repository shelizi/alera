//! The one lead of the group chat. It is a Bot that stays the same while the
//! Agent behind it may change, so its instructions, memory and work go on.
use super::room_requests::stored;
use super::ServerActor;
use crate::login_shell_environment::{login_shell_is_asked, reload_login_shell_environment};
use crate::management_agent::{handoff::known_models, known_options};
use crate::management_bot_instructions::{conversation_folder, BotInstructions};
use crate::management_native::{find_launch, Patience};
use crate::terminal_host::host_error::{HostError, HostResult};
use alera_core::management_acp::ManagementProvider;
use alera_core::runtime::ManagementBot;
use chrono::Utc;
use serde::Deserialize;
use serde_json::{json, Value};

/// What a Bot may hold as its purpose.
const MAX_INSTRUCTIONS: usize = 500;

/// An app calls the lead and what it is told by the words of its language.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct EnsureLead {
    name: String,
    instructions: String,
    /// The user installed or repaired something and wants to know now.
    #[serde(default)]
    recheck: bool,
}

/// How long the server waits for the shell of the user. A slower one goes on,
/// and the answer says that an Agent may still be found.
const WAIT_FOR_SHELL: std::time::Duration = std::time::Duration::from_millis(500);

/// Claude Code may be found a moment later than the others.
const WAIT_FOR_CLAUDE: std::time::Duration = std::time::Duration::from_secs(20);

/// The first of these that is installed.
fn first_lead(installed: &[ManagementProvider]) -> Option<ManagementProvider> {
    let known = [ManagementProvider::Claude, ManagementProvider::Codex];
    let mut known = known.iter().chain(installed);
    known.find(|agent| installed.contains(agent)).copied()
}

/// Asks the shell and the programs again, whatever they said before.
async fn look_again(adapters: &std::collections::BTreeMap<ManagementProvider, String>) {
    let _ = tokio::time::timeout(WAIT_FOR_SHELL, reload_login_shell_environment()).await;
    let looks = [ManagementProvider::Claude, ManagementProvider::Codex].map(|provider| {
        let adapter = adapters.get(&provider).map(std::path::PathBuf::from);
        tokio::task::spawn_blocking(move || {
            find_launch(provider, adapter, None, Patience::Again);
        })
    });
    for look in looks {
        let _ = look.await;
    }
}

/// Why nobody can lead yet. `looking` while an Agent may still be found, and
/// what is wrong with the programs that are tried first.
async fn missing_lead(
    looking: bool,
    adapters: std::collections::BTreeMap<ManagementProvider, String>,
) -> Value {
    let problems = tokio::task::spawn_blocking(move || {
        let tried = [ManagementProvider::Claude, ManagementProvider::Codex];
        let problems = tried.into_iter().filter_map(|provider| {
            let adapter = adapters.get(&provider).map(std::path::PathBuf::from);
            let found = find_launch(provider, adapter, None, Patience::Look);
            let mut problem = found.problem?.details();
            problem["provider"] = json!(provider);
            Some(problem)
        });
        problems.collect::<Vec<_>>()
    })
    .await
    .unwrap_or_default();
    json!({"looking":looking,"problems":problems})
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct SaveLead {
    name: String,
    instructions: String,
    provider: ManagementProvider,
    asks_first: bool,
    /// A value of the model option this Agent offers.
    model: Option<String>,
}

pub(super) fn agent_name(provider: ManagementProvider) -> &'static str {
    match provider {
        ManagementProvider::Claude => "Claude Code",
        ManagementProvider::Codex => "Codex",
        ManagementProvider::Antigravity => "Antigravity",
        ManagementProvider::Devin => "Devin",
        ManagementProvider::Grok => "Grok",
        ManagementProvider::Pi => "Pi Agent",
        ManagementProvider::Vibe => "Mistral Vibe",
    }
}

impl ServerActor {
    /// The chat in which the Bot answers the group, and its Agent.
    pub(super) async fn lead_chat(
        &self,
        bot: &str,
    ) -> HostResult<Option<(String, i64, ManagementProvider)>> {
        let store = &self.runtime_store;
        let chats = store.room_chats().await.map_err(stored)?;
        let Some(chat) = chats
            .into_iter()
            .find(|chat| chat.project_id.is_none() && chat.bot_id == bot)
        else {
            return Ok(None);
        };
        let record = store
            .management_session(&chat.chat_id)
            .await
            .map_err(stored)?;
        Ok(record
            .filter(|record| !record.archived)
            .map(|record| (record.id, record.revision, record.provider)))
    }

    /// Null without a lead. An archived one can be brought back.
    pub(super) async fn room_lead(&self) -> HostResult<Value> {
        let state = self.runtime_store.room_state().await.map_err(stored)?;
        let all = self.bots().await?;
        let Some(bot) = state.lead_bot_id.as_deref().and_then(|id| all.bot(id)) else {
            return Ok(Value::Null);
        };
        let mut lead = json!({"id":bot.id,"name":bot.name,"instructions":bot.purpose,
            "provider":bot.provider,"asksFirst":state.asks_first,"archived":bot.archived,
            "choosesModel":true});
        if let Some((chat, _, provider)) = self.lead_chat(&bot.id).await? {
            let folder = conversation_folder(&self.runtime_dir, &chat);
            let session = chat.clone();
            let options = self.lead_choices(&chat, provider, true).await;
            let signed_out = self.lead_signed_out(&chat);
            let options = if signed_out { Vec::new() } else { options };
            lead["signedOut"] = json!(signed_out);
            let models =
                tokio::task::spawn_blocking(move || known_models(&folder, &session, provider))
                    .await
                    .unwrap_or_default();
            lead["modelName"] = json!(known_options::chosen_name(
                &options,
                known_options::is_model
            ));
            lead["effortName"] = json!(known_options::chosen_name(&options, |option| {
                option.category == "thought_level"
            }));
            let live = self.management_agent.named_status(&chat);
            // Few Agents offer it. An app without it ignores the field.
            lead["suggestion"] = live
                .as_ref()
                .map_or(Value::Null, |live| live["suggestion"].clone());
            // How full its context is, once its Agent said so.
            lead["usage"] = live
                .as_ref()
                .map_or(Value::Null, |live| live["usage"].clone());
            lead["cache"] = self.rooms.warm.cache(&chat);
            lead["approval"] = json!(self.management_agent.approval(&chat));
            lead["phase"] = json!(live.and_then(|live| live["phase"].as_str().map(str::to_owned)));
            lead["chatId"] = json!(chat);
            lead["provider"] = json!(provider);
            lead["models"] = json!(models);
            // An app shows the settings only when a Host sends this.
            // Only a Host that renews the Agents sends this.
            lead["agentRenewal"] = match self.renewals().await {
                Ok(all) => json!(all.settings),
                Err(error) => {
                    tracing::warn!("the renewal of Agents could not be read: {error}");
                    Value::Null
                }
            };
            lead["freshChat"] = self.cached_fresh_view().await.unwrap_or_else(|error| {
                tracing::warn!("the new conversation of the lead could not be read: {error}");
                Value::Null
            });
        }
        Ok(lead)
    }

    /// Every app asks for this when it starts. The requests come one after the
    /// other, so there is never a second lead, and a known one stays as it is.
    pub(super) async fn ensure_room_lead(&mut self, request: EnsureLead) -> HostResult<Value> {
        let lead = self.room_lead().await?;
        if !lead.is_null() {
            return Ok(json!({"lead":lead}));
        }
        let stored = self.runtime_store.management_preferences().await;
        let stored = stored.map_err(super::room_requests::stored)?;
        if request.recheck {
            look_again(&stored.preferences.adapter_paths).await;
            self.access_desk.forget_agents();
        }
        let installed = self
            .installed_providers(stored.revision, &stored.preferences)
            .await;
        let agent = first_lead(&installed);
        let early = agent != Some(ManagementProvider::Claude) && {
            let since = self.rooms.lead.without_claude;
            let since = since.unwrap_or_else(tokio::time::Instant::now);
            self.rooms.lead.without_claude = Some(since);
            since.elapsed() < WAIT_FOR_CLAUDE || login_shell_is_asked()
        };
        let Some(provider) = agent.filter(|_| !early) else {
            // It is looked for again with the next request.
            self.access_desk.forget_agents();
            let missing = missing_lead(early, stored.preferences.adapter_paths).await;
            if self.rooms.lead.missing != missing {
                tracing::warn!("the group chat has no lead yet: {missing}");
                self.rooms.lead.missing = missing;
                self.notice_room(None);
            }
            return Ok(json!({"lead":null,"missing":self.rooms.lead.missing}));
        };
        // Boxed: a debug build overflows a 2 MiB stack without it.
        let save = self.save_room_lead(SaveLead {
            name: request.name,
            instructions: request.instructions,
            provider,
            asks_first: false,
            model: None,
        });
        let lead = Box::pin(save).await?;
        Ok(json!({"lead":lead}))
    }

    /// Sets the lead up, or changes it. Another Agent takes over first, because
    /// that is the only step that can be refused.
    pub(super) async fn save_room_lead(&mut self, request: SaveLead) -> HostResult<Value> {
        let store = self.runtime_store.clone();
        let state = store.room_state().await.map_err(stored)?;
        let all = self.bots().await?;
        let known = state.lead_bot_id.as_deref().and_then(|id| all.bot(id));
        let id = known.map_or_else(|| uuid::Uuid::new_v4().to_string(), |bot| bot.id.clone());
        let name = request.name.trim().to_owned();
        let instructions = request.instructions.trim().to_owned();
        if instructions.encode_utf16().count() > MAX_INSTRUCTIONS
            || BotInstructions::new(&id, &name, &instructions).is_none()
        {
            return Err(HostError::format("Invalid lead."));
        }
        // Refused before anything is changed.
        if let Some(model) = &request.model {
            self.check_lead_model(&id, request.provider, model).await?;
        }
        // Without a conversation there is nothing that shows the choice later.
        if known.is_some_and(|bot| bot.provider.as_deref() != json!(request.provider).as_str())
            && self.lead_chat(&id).await?.is_none()
        {
            store.forget_lead_agent(&id).await.map_err(stored)?;
        }
        let mut changed = None;
        if let Some((chat, revision, previous)) = self.lead_chat(&id).await? {
            if previous != request.provider {
                let switch = json!({"managementSessionId":chat,"expectedRevision":revision,
                    "provider":request.provider});
                Box::pin(self.dispatch_management_agent("managementAgent.switchAgent", &switch))
                    .await?;
                self.rooms.opening.remove(&chat);
                changed = Some(previous);
            }
        }
        let bot = ManagementBot {
            id: id.clone(),
            name: name.clone(),
            purpose: instructions,
            provider: json!(request.provider).as_str().map(str::to_owned),
            shares_purpose: Some(true),
            ..ManagementBot::default()
        };
        let saved = self
            .edit_bots(None, move |all| {
                match all.bots.iter_mut().find(|known| known.id == bot.id) {
                    Some(known) => {
                        known.name = bot.name;
                        known.purpose = bot.purpose;
                        known.provider = bot.provider;
                        known.shares_purpose = bot.shares_purpose;
                        known.archived = false;
                    }
                    None => all.bots.push(bot),
                }
                Ok(())
            })
            .await?;
        store
            .save_room_lead(&id, request.asks_first)
            .await
            .map_err(stored)?;
        self.notice_bots(saved.revision).await;
        // Its chat exists from now on, so a model can be chosen there.
        let chat = self.room_chat(&id, &name).await.map_err(stored)?;
        if let Some(model) = &request.model {
            self.choose_lead_model(&chat, request.provider, model)
                .await?;
            self.manual_lead_choice(&chat).await.map_err(stored)?;
        }
        if let Some(bot) = saved.bot(&id) {
            self.instruct_chats(bot).await;
        }
        if let Some(previous) = changed {
            let text = format!(
                "{} → {}",
                agent_name(previous),
                agent_name(request.provider)
            );
            store
                .post_room_bot_note(&id, &name, &text, Utc::now())
                .await
                .map_err(stored)?;
        }
        self.rooms.lead.missing = Value::Null;
        self.rooms.lead.forget_failures();
        // Its models are known only after it ran once.
        if self
            .lead_choices(&chat, request.provider, true)
            .await
            .is_empty()
        {
            if let Err(error) = self.open_lead(&chat).await {
                tracing::warn!("the lead could not be started for its models: {error}");
            }
        }
        self.notice_room(None);
        self.look_at_rooms();
        self.room_lead().await
    }
}

#[cfg(test)]
#[path = "room_lead_tests.rs"]
mod room_lead_tests;
