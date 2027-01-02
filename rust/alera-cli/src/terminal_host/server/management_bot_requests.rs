//! Bots for every app and paired phone, and the runner for their schedules.
//! A scheduled run is an ordinary message in one of the Bot's own chats.
use super::bot_chat_delivery::{ChatDelivery, DeliveryProgress};
use super::{ServerActor, ServerCommand};
use crate::management_agent::keeping::Heard;
use crate::management_bot_instructions::conversation_folder;
use crate::management_native::resolve_launch;
use crate::terminal_host::host_error::{HostError, HostResult};
use alera_core::management_acp::ManagementProvider;
use alera_core::runtime::{
    validate_schedule, AutomationSchedule, BotScheduleResult, ManagementBot, ManagementBotSchedule,
    ManagementBots, ManagementSessionRecord, RoomAsk, RoomBotCreationProposal, RoomConfirm,
    RoomOption, RoomQuestion, BOTS_REVISION_CONFLICT, MAX_COUNTDOWN_SECONDS, MAX_MANAGEMENT_BOTS,
};
use chrono::{DateTime, Utc};
use serde::Deserialize;
use serde_json::{json, Value};
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    time::Duration,
};

/// Files each app kept before the Host owned Bots. They are never changed.
const FILES: [(&str, &str); 2] = [
    ("classic", "management-bots-v1.json"),
    ("gpui", "management-bots-gpui-v1.json"),
];
const MAX_FILE: u64 = 262_144;
/// A run that was missed while the Host was off still helps shortly after.
const CATCH_UP: chrono::Duration = chrono::Duration::hours(12);
const WATCH_EVERY: Duration = Duration::from_secs(1);
const MAX_SLEEP: Duration = Duration::from_secs(15 * 60);

struct Run {
    schedule: String,
    delivery: ChatDelivery,
}

#[derive(Default)]
pub(super) struct BotScheduler {
    runs: Vec<Run>,
    timer: Option<tokio::task::JoinHandle<()>>,
    /// Enabled schedules keep the Host alive, as active Automations do.
    pub(super) keeps_host: bool,
}

impl BotScheduler {
    /// Whether a scheduled run is on its way to this chat.
    pub(super) fn uses(&self, session: &str) -> bool {
        self.runs.iter().any(|run| run.delivery.session == session)
    }

    pub(super) fn forget(&mut self, schedule_id: &str) {
        self.runs.retain(|run| run.schedule != schedule_id);
    }
}

impl Drop for BotScheduler {
    fn drop(&mut self) {
        if let Some(timer) = self.timer.take() {
            timer.abort();
        }
    }
}

pub(super) fn is_bot_request(method: &str) -> bool {
    matches!(
        method,
        "managementAgent.bots"
            | "managementAgent.saveBots"
            | "managementAgent.forkBotSession"
            | "managementAgent.createBotSession"
            | "managementAgent.saveBotSchedule"
            | "managementAgent.deleteBotSchedule"
            | "managementAgent.runBotSchedule"
    )
}

fn parse<T: serde::de::DeserializeOwned>(payload: &Value) -> HostResult<T> {
    serde_json::from_value(payload.clone())
        .map_err(|_| HostError::format("Invalid Bot request field."))
}
fn store_error(error: anyhow::Error) -> HostError {
    let text = error.to_string();
    if text.contains(BOTS_REVISION_CONFLICT) {
        return HostError::conflict(
            BOTS_REVISION_CONFLICT,
            "Bots changed elsewhere. Refresh before retrying.",
            json!({}),
        );
    }
    HostError::state(text)
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct SaveBots {
    expected_revision: u64,
    bots: Vec<ManagementBot>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct CreateSession {
    pub(super) bot_id: String,
    pub(super) management_session_id: String,
    /// The Agent the user sees for this chat, when the Bot has no choice.
    pub(super) provider: Option<ManagementProvider>,
    pub(super) title: Option<String>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct SaveSchedule {
    id: String,
    bot_id: String,
    name: String,
    prompt: String,
    schedule: AutomationSchedule,
    enabled: bool,
    #[serde(default)]
    deliver_to_group_chat: Option<bool>,
    #[serde(default)]
    countdown_seconds: Option<u64>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ScheduleId {
    id: String,
}

#[derive(Deserialize)]
struct File {
    version: u32,
    bots: Vec<ManagementBot>,
}

/// None when there is nothing to take over, or it cannot be read yet.
fn read_file(directory: &Path, source: &str, name: &str) -> Option<Vec<ManagementBot>> {
    let path = directory.join(name);
    if !std::fs::metadata(&path).is_ok_and(|meta| meta.len() <= MAX_FILE) {
        return None;
    }
    let file = std::fs::read(&path)
        .ok()
        .and_then(|raw| serde_json::from_slice::<File>(&raw).ok())
        .filter(|file| file.version == 1);
    if file.is_none() {
        tracing::warn!(source, "saved Bots could not be taken over");
    }
    file.map(|file| file.bots)
}

/// An empty time zone means the one of this computer.
pub(super) fn local_zone(schedule: &mut AutomationSchedule) {
    let (AutomationSchedule::OneTime { timezone, .. }
    | AutomationSchedule::Recurring { timezone, .. }) = schedule;
    if timezone.trim().is_empty() {
        *timezone = iana_time_zone::get_timezone().unwrap_or_else(|_| "UTC".into());
    }
}

/// Whether a chat can take another message, now or after a restart.
pub(super) fn can_continue(record: &ManagementSessionRecord) -> bool {
    let fresh = !record.launch_attempted && record.native_session_id.is_none();
    let resumes = record.native_session_id.is_some() && record.load_session;
    !record.archived && (fresh || resumes)
}

impl ServerActor {
    pub(super) async fn propose_bot_creation(
        &self,
        generation: &str,
        draft: crate::management_work_mcp::BotCreationDraft,
    ) -> HostResult<Value> {
        let session = self
            .management_agent
            .mcp_session_owner(generation)
            .map_err(crate::terminal_host::server::management_action_requests::action_error)?
            .ok_or_else(|| HostError::state("Only the group-chat lead can propose a Bot."))?;
        let rooms = self.runtime_store.room_chats().await.map_err(store_error)?;
        let room = rooms
            .iter()
            .find(|room| room.chat_id == session)
            .ok_or_else(|| HostError::state("Only the group-chat lead can propose a Bot."))?;
        let state = self.runtime_store.room_state().await.map_err(store_error)?;
        if state.lead_bot_id.as_deref() != Some(room.bot_id.as_str()) {
            return Err(HostError::unauthorized(
                "Only the current group-chat lead can propose a Bot.",
            ));
        }

        let all = self.bots().await?;
        let normalized = draft.name.trim().to_lowercase();
        if all
            .bots
            .iter()
            .any(|bot| bot.name.trim().to_lowercase() == normalized)
        {
            return Err(HostError::state("A Bot with this name already exists."));
        }
        if all.bots.len() >= MAX_MANAGEMENT_BOTS {
            return Err(HostError::state("The Bot limit has been reached."));
        }
        let lead_name = all
            .bot(&room.bot_id)
            .map(|bot| bot.name.clone())
            .ok_or_else(|| HostError::state("The group-chat lead Bot was removed."))?;

        let bot_id = uuid::Uuid::new_v4().to_string();
        let home_session_id = uuid::Uuid::new_v4().to_string();
        let provisional = ManagementBot {
            id: bot_id.clone(),
            name: draft.name.trim().to_owned(),
            purpose: draft.purpose.trim().to_owned(),
            avatar: Some(draft.avatar.clone()),
            provider: draft
                .provider
                .and_then(|provider| serde_json::to_value(provider).ok())
                .and_then(|provider| provider.as_str().map(str::to_owned)),
            ..Default::default()
        };
        let provider = self.agent_for(&provisional, &home_session_id).await?;
        let preferences = self
            .runtime_store
            .management_preferences()
            .await
            .map_err(store_error)?
            .preferences;
        let configured = preferences.adapter_paths.get(&provider).map(PathBuf::from);
        let ready = tokio::task::spawn_blocking(move || {
            resolve_launch(provider, configured, None).is_some()
        })
        .await
        .map_err(|_| HostError::state("Agent availability could not be checked."))?;
        if !ready {
            return Err(HostError::state(
                "The selected Agent is not available on this computer.",
            ));
        }

        let option_folder = conversation_folder(&self.runtime_dir, &home_session_id);
        let options = crate::management_agent::known_options::read(&option_folder, provider);
        let model_option = options
            .iter()
            .find(|option| crate::management_agent::known_options::is_model(option));
        let effort_option = options
            .iter()
            .find(|option| option.category == "thought_level");
        let model_was_requested = draft.model.is_some();
        let model = match draft.model {
            Some(model) => {
                let offered = model_option.is_some_and(|option| {
                    option.options.iter().any(|choice| choice.value == model)
                });
                if !offered {
                    return Err(HostError::state(
                        "The Agent's model choices are not available or no longer include this model.",
                    ));
                }
                Some(model)
            }
            None => model_option.and_then(|option| {
                option
                    .options
                    .iter()
                    .any(|choice| choice.value == option.current_value)
                    .then(|| option.current_value.clone())
            }),
        };
        let effort = match draft.effort {
            Some(effort) => {
                let offered = effort_option.is_some_and(|option| {
                    option.options.iter().any(|choice| choice.value == effort)
                });
                if !offered {
                    return Err(HostError::state(
                        "The Agent's thinking levels are not available or no longer include this level.",
                    ));
                }
                Some(effort)
            }
            None if !model_was_requested => effort_option.and_then(|option| {
                option
                    .options
                    .iter()
                    .any(|choice| choice.value == option.current_value)
                    .then(|| option.current_value.clone())
            }),
            None => None,
        };
        let provider_name = serde_json::to_value(provider)
            .ok()
            .and_then(|value| value.as_str().map(str::to_owned))
            .ok_or_else(|| HostError::state("The selected Agent is invalid."))?;
        let proposal = RoomBotCreationProposal {
            bot_id,
            home_session_id,
            name: draft.name.trim().to_owned(),
            purpose: draft.purpose.trim().to_owned(),
            avatar: draft.avatar,
            provider: provider_name.clone(),
            model: model.clone(),
            effort: effort.clone(),
        };
        let detail =
            |value: Option<&String>| value.map_or_else(|| "Agent default".to_owned(), Clone::clone);
        let purpose = if proposal.purpose.is_empty() {
            "No purpose or instructions.".to_owned()
        } else {
            proposal.purpose.clone()
        };
        let question = format!(
            "Create Bot \"{}\"?\nPurpose / instructions: {}\nAgent: {}",
            proposal.name, purpose, provider_name
        );
        let affects = format!(
            "Model: {}; Thinking level: {}; Avatar: {}. The Bot's purpose is shared with its Agent.",
            detail(proposal.model.as_ref()),
            detail(proposal.effort.as_ref()),
            proposal.avatar
        );
        let ask = RoomAsk {
            items: vec![RoomQuestion {
                question,
                multiple: false,
                options: vec![
                    RoomOption {
                        label: "Agree".into(),
                        description: String::new(),
                    },
                    RoomOption {
                        label: "Don't".into(),
                        description: String::new(),
                    },
                ],
            }],
            confirm: Some(RoomConfirm {
                affects,
                bot_creation: Some(proposal.clone()),
            }),
            replaces: None,
            details: None,
            waits_for: None,
            agent: None,
        };
        let id = self
            .runtime_store
            .ask_the_user(room, &lead_name, &ask, Utc::now())
            .await
            .map_err(store_error)?;
        self.announce_question(&id).await;
        self.notice_room(None);
        Ok(json!({"kind":"botCreationQuestionAsked","questionId":id,
            "note":"The Bot is not created yet. It will be created only after the user confirms in the room card."}))
    }

    pub(super) async fn bots(&self) -> HostResult<ManagementBots> {
        let all = self
            .runtime_store
            .management_bots()
            .await
            .map_err(store_error)?;
        let directory = self.runtime_dir.clone();
        let pending: Vec<_> = FILES
            .into_iter()
            .filter(|(source, _)| !all.imported.contains(*source))
            .collect();
        if pending.is_empty() {
            return Ok(all);
        }
        let found = tokio::task::spawn_blocking(move || {
            pending
                .into_iter()
                .filter_map(|(source, name)| Some((source, read_file(&directory, source, name)?)))
                .collect::<Vec<_>>()
        })
        .await
        .unwrap_or_default();
        let mut latest = all;
        // Separately, so one unusable file cannot block the other.
        for (source, bots) in found {
            match self
                .runtime_store
                .edit_management_bots(None, |all| {
                    all.import(source, bots);
                    Ok(())
                })
                .await
            {
                Ok(saved) => {
                    Box::pin(self.notice_bots(saved.revision)).await;
                    latest = saved;
                }
                Err(error) => tracing::warn!(source, "saved Bots were not taken over: {error}"),
            }
        }
        Ok(latest)
    }

    pub(super) async fn edit_bots(
        &mut self,
        expected: Option<u64>,
        edit: impl FnOnce(&mut ManagementBots) -> anyhow::Result<()> + Send,
    ) -> HostResult<ManagementBots> {
        let before = self.runtime_store.management_bots().await.ok();
        let saved = self
            .runtime_store
            .edit_management_bots(expected, edit)
            .await
            .map_err(store_error)?;
        self.notice_bots(saved.revision).await;
        // The chats of a Bot take over its name and pin.
        for bot in &saved.bots {
            let old = before.as_ref().and_then(|all| all.bot(&bot.id));
            if old.is_some_and(|old| (&old.name, old.pinned) != (&bot.name, bot.pinned)) {
                self.notice_chats_of(bot).await;
            }
        }
        Ok(saved)
    }

    pub(super) async fn notice_chats_of(&self, bot: &ManagementBot) {
        for chat in &bot.session_ids {
            self.notice_management_session(chat).await;
        }
    }

    /// Reaches every chat of the Bot. An idle Agent reloads on its own.
    pub(super) async fn instruct(&mut self, bot: &ManagementBot, session: &str) -> HostResult<()> {
        let mut payload = json!({"managementSessionId":session,"botId":bot.id,"name":bot.name,
            "purpose":bot.shared_purpose()});
        let room = self.runtime_store.room_state().await.map_err(store_error)?;
        if room.lead_bot_id.as_ref() == Some(&bot.id) {
            payload["leadAsksFirst"] = json!(room.asks_first);
        }
        Box::pin(self.dispatch_management_agent("managementAgent.setSessionInstructions", &payload))
            .await
            .map(|_| ())
    }

    /// Every chat that already exists. One that cannot be told is no reason to
    /// undo a saved edit.
    pub(super) async fn instruct_chats(&mut self, bot: &ManagementBot) {
        for session in &bot.session_ids {
            let record = self.runtime_store.management_session(session).await;
            if !matches!(record, Ok(Some(record)) if !record.archived) {
                continue;
            }
            if let Err(error) = self.instruct(bot, session).await {
                tracing::warn!("Bot instructions were not updated: {error}");
            }
        }
    }

    /// Creates a chat that belongs to the Bot from the start.
    /// The choice for the Bot or of the user comes first. Without one, the
    /// Bot keeps the Agent of its latest chat, or gets any that is installed,
    /// because a schedule or a phone has nobody to ask.
    async fn agent_for(
        &self,
        bot: &ManagementBot,
        session: &str,
    ) -> HostResult<ManagementProvider> {
        if let Ok(Some(existing)) = self.runtime_store.management_session(session).await {
            return Ok(existing.provider);
        }
        if let Some(chosen) = bot
            .provider
            .as_ref()
            .and_then(|provider| serde_json::from_value(json!(provider)).ok())
        {
            return Ok(chosen);
        }
        let preferences = self
            .runtime_store
            .management_preferences()
            .await
            .map_err(|_| HostError::state("Management preferences unavailable."))?
            .preferences;
        if let Some(chosen) = preferences.default_provider {
            return Ok(chosen);
        }
        for chat in bot.session_ids.iter().rev() {
            if let Ok(Some(chat)) = self.runtime_store.management_session(chat).await {
                return Ok(chat.provider);
            }
        }
        // Searching PATH can be slow on Windows.
        tokio::task::spawn_blocking(move || {
            ManagementProvider::ALL.into_iter().find(|provider| {
                let configured = preferences.adapter_paths.get(provider).map(PathBuf::from);
                resolve_launch(*provider, configured, None).is_some()
            })
        })
        .await
        .map_err(|_| HostError::state("ACP adapter discovery failed."))?
        .ok_or_else(|| {
            HostError::state("No Agent is ready to use. Install and sign in to one first.")
        })
    }

    pub(super) async fn create_bot_session(
        &mut self,
        request: &CreateSession,
    ) -> HostResult<Value> {
        let (bot_id, session) = (&request.bot_id, &request.management_session_id);
        let all = self.bots().await?;
        let bot = all
            .bot(bot_id)
            .filter(|bot| !bot.archived)
            .cloned()
            .ok_or_else(|| HostError::state("Bot not found."))?;
        let title = request.title.as_ref().unwrap_or(&bot.name);
        let provider = match request.provider {
            Some(provider) => provider,
            None => self.agent_for(&bot, session).await?,
        };
        let create = json!({"managementSessionId":session,"title":title,"provider":provider});
        let owned = bot.own_session_ids.iter().any(|id| id == session);
        if !owned
            && all
                .bots
                .iter()
                .any(|bot| bot.session_ids.iter().any(|id| id == session))
        {
            return Err(HostError::state("The conversation belongs to another Bot."));
        }
        let created =
            Box::pin(self.dispatch_management_agent("managementAgent.createSession", &create))
                .await?;
        if !owned {
            self.edit_bots(None, |all| all.link(bot_id, session))
                .await?;
        }
        self.instruct(&bot, session).await?;
        Ok(created)
    }

    /// The chat in which a Bot answers a group.
    pub(super) async fn create_room_chat(
        &mut self,
        bot: &str,
        chat: &str,
        title: String,
        provider: Option<ManagementProvider>,
    ) -> HostResult<()> {
        let request = CreateSession {
            bot_id: bot.into(),
            management_session_id: chat.into(),
            provider,
            title: Some(title),
        };
        self.create_bot_session(&request).await.map(|_| ())
    }

    /// The list for an app, with the Bot that can neither be archived nor
    /// deleted.
    async fn with_lead(&self, all: ManagementBots) -> HostResult<Value> {
        let state = self.runtime_store.room_state().await;
        let mut all = json!(all);
        all["leadBotId"] = json!(state.map_err(store_error)?.lead_bot_id);
        // Promises `managementBotsChanged` for everything shown here.
        all["changesAnnounced"] = json!(true);
        Ok(all)
    }

    pub(super) async fn handle_management_bot_request(
        &mut self,
        method: &str,
        payload: &Value,
    ) -> HostResult<Value> {
        match method {
            "managementAgent.bots" => {
                if payload.as_object().is_none_or(|fields| !fields.is_empty()) {
                    return Err(HostError::format("Invalid Bot request field."));
                }
                let all = self.bots().await?;
                self.with_lead(all).await
            }
            "managementAgent.saveBots" => {
                let request: SaveBots = parse(payload)?;
                let before = self.bots().await?;
                let saved = self
                    .edit_bots(Some(request.expected_revision), move |all| {
                        all.bots = request.bots;
                        Ok(())
                    })
                    .await?;
                for bot in &saved.bots {
                    let known = before.bot(&bot.id);
                    let same_text = known.is_some_and(|known| {
                        known.name == bot.name && known.shared_purpose() == bot.shared_purpose()
                    });
                    for session in &bot.session_ids {
                        if same_text
                            && known.is_some_and(|known| known.session_ids.contains(session))
                        {
                            continue;
                        }
                        // A reserved chat gets them when it is created.
                        if !matches!(
                            self.runtime_store.management_session(session).await,
                            Ok(Some(_))
                        ) {
                            continue;
                        }
                        // One unavailable chat must not undo a saved edit.
                        if let Err(error) = self.instruct(bot, session).await {
                            tracing::warn!("Bot instructions were not updated: {error}");
                        }
                    }
                }
                self.wake_bot_schedules();
                self.with_lead(saved).await
            }
            "managementAgent.createBotSession" => {
                let request: CreateSession = parse(payload)?;
                self.create_bot_session(&request).await
            }
            "managementAgent.forkBotSession" => self.fork_bot_session(payload).await,
            "managementAgent.saveBotSchedule" => {
                let mut request: SaveSchedule = parse(payload)?;
                local_zone(&mut request.schedule);
                validate_schedule(&request.schedule).map_err(HostError::format)?;
                if request
                    .countdown_seconds
                    .is_some_and(|seconds| !(1..=MAX_COUNTDOWN_SECONDS).contains(&seconds))
                {
                    return Err(HostError::format(
                        "Choose a countdown between 1 second and 30 days.",
                    ));
                }
                let mut item = ManagementBotSchedule {
                    id: request.id,
                    bot_id: request.bot_id,
                    name: request.name.trim().into(),
                    prompt: request.prompt.trim().into(),
                    schedule: request.schedule,
                    enabled: request.enabled,
                    session_id: None,
                    next_run_at: None,
                    last_run_at: None,
                    last_result: None,
                    last_error: None,
                    deliver_to_group_chat: request.deliver_to_group_chat.unwrap_or(false),
                    countdown_seconds: request.countdown_seconds,
                };
                if item.enabled {
                    // A date that never comes scans years ahead.
                    item =
                        tokio::task::spawn_blocking(move || item.plan(Utc::now()).map(|()| item))
                            .await
                            .map_err(|_| HostError::state("Schedule could not be planned."))?
                            .map_err(|error| HostError::format(error.to_string()))?;
                    if !item.enabled {
                        return Err(HostError::format("Choose a time in the future."));
                    }
                }
                let deliver_override = request.deliver_to_group_chat;
                let countdown_override = request.countdown_seconds;
                let saved_id = item.id.clone();
                let cancel_queued = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
                let cancel_flag = cancel_queued.clone();
                let saved = self
                    .edit_bots(None, move |all| {
                        match all.schedules.iter_mut().find(|known| known.id == item.id) {
                            Some(known) if known.bot_id == item.bot_id => {
                                item.deliver_to_group_chat =
                                    deliver_override.unwrap_or(known.deliver_to_group_chat);
                                item.countdown_seconds = countdown_override.or_else(|| {
                                    (known.schedule == item.schedule)
                                        .then_some(known.countdown_seconds)
                                        .flatten()
                                });
                                let changed = (known.enabled && !item.enabled)
                                    || known.schedule != item.schedule
                                    || known.deliver_to_group_chat != item.deliver_to_group_chat;
                                if changed {
                                    cancel_flag.store(true, std::sync::atomic::Ordering::Relaxed);
                                }
                                item.session_id = known.session_id.take();
                                item.last_run_at = known.last_run_at;
                                item.last_result = known.last_result;
                                item.last_error = known.last_error.take();
                                *known = item;
                            }
                            Some(_) => anyhow::bail!("The schedule belongs to another Bot"),
                            None => all.schedules.push(item),
                        }
                        Ok(())
                    })
                    .await?;
                if cancel_queued.load(std::sync::atomic::Ordering::Relaxed) {
                    let _ = self
                        .runtime_store
                        .consume_schedule_reminders(&saved_id)
                        .await;
                }
                self.wake_bot_schedules();
                self.with_lead(saved).await
            }
            "managementAgent.deleteBotSchedule" => {
                let request: ScheduleId = parse(payload)?;
                self.bot_schedules
                    .runs
                    .retain(|run| run.schedule != request.id);
                let _ = self
                    .runtime_store
                    .consume_schedule_reminders(&request.id)
                    .await;
                let saved = self
                    .edit_bots(None, |all| {
                        all.schedules.retain(|item| item.id != request.id);
                        Ok(())
                    })
                    .await?;
                self.wake_bot_schedules();
                self.with_lead(saved).await
            }
            "managementAgent.runBotSchedule" => {
                let request: ScheduleId = parse(payload)?;
                if self
                    .bot_schedules
                    .runs
                    .iter()
                    .any(|run| run.schedule == request.id)
                {
                    return Err(HostError::state("This schedule is already running."));
                }
                let all = self.bots().await?;
                let item = all
                    .schedules
                    .iter()
                    .find(|item| item.id == request.id)
                    .cloned()
                    .ok_or_else(|| HostError::state("Schedule not found."))?;
                if item.deliver_to_group_chat {
                    let now = Utc::now();
                    let key = format!("schedule:{}:manual:{}", item.id, now.timestamp_millis());
                    match self.enqueue_schedule_group_reminder(&item, &key, now).await {
                        Ok(true) => {
                            self.finish_bot_run(
                                &item.id,
                                Some(now),
                                BotScheduleResult::Running,
                                None,
                            )
                            .await;
                        }
                        Ok(false) => {
                            self.finish_bot_run(
                                &item.id,
                                None,
                                BotScheduleResult::Failed,
                                Some("The Bot is archived.".into()),
                            )
                            .await;
                        }
                        Err(error) => {
                            self.finish_bot_run(
                                &item.id,
                                None,
                                BotScheduleResult::Failed,
                                Some(error.to_string()),
                            )
                            .await;
                        }
                    }
                } else {
                    self.begin_bot_run(item).await;
                }
                self.wake_bot_schedules();
                let all = self.bots().await?;
                self.with_lead(all).await
            }
            _ => Err(HostError::format("Unknown Bot request.")),
        }
    }

    /// A run that was under way when the Host ended is never repeated. It goes
    /// on when its Bot did.
    pub(super) async fn start_bot_schedules(&mut self, heard: &HashMap<String, Heard>) {
        let mut runs = Vec::new();
        let mut still_queued = std::collections::HashSet::new();
        if let Ok(all) = self.bots().await {
            for item in &all.schedules {
                if item.deliver_to_group_chat
                    && self
                        .runtime_store
                        .has_queued_schedule_reminder(&item.id)
                        .await
                        .unwrap_or(false)
                {
                    still_queued.insert(item.id.clone());
                }
            }
        }
        let settled = self
            .runtime_store
            .edit_management_bots(None, |all| {
                for item in &mut all.schedules {
                    if matches!(
                        item.last_result,
                        Some(BotScheduleResult::Running | BotScheduleResult::NeedsYou)
                    ) {
                        if item.deliver_to_group_chat && still_queued.contains(&item.id) {
                            continue;
                        }
                        let chat = item.session_id.as_ref();
                        let turn = chat.and_then(|chat| heard.get(chat)?.turn.as_ref());
                        let turn = turn.filter(|turn| {
                            turn.read["origin"].is_null() && turn.read["text"] == item.prompt
                        });
                        if let (Some(chat), Some(turn)) = (chat, turn) {
                            let turn = (turn.generation.clone(), turn.id.clone());
                            runs.push(Run {
                                schedule: item.id.clone(),
                                delivery: ChatDelivery::under_way(
                                    item.bot_id.clone(),
                                    chat.clone(),
                                    turn,
                                    item.last_result == Some(BotScheduleResult::NeedsYou),
                                ),
                            });
                            continue;
                        }
                        item.last_result = Some(BotScheduleResult::Failed);
                        item.last_error = Some("Alera closed before the run finished.".into());
                    }
                }
                Ok(())
            })
            .await;
        match settled {
            Ok(all) => {
                self.notice_bots(all.revision).await;
                self.bot_schedules.keeps_host = all
                    .schedules
                    .iter()
                    .any(|item| item.enabled && item.next_run_at.is_some());
            }
            Err(error) => tracing::warn!("Bot schedules are unavailable: {error}"),
        }
        self.bot_schedules.runs.extend(runs);
        self.wake_bot_schedules();
    }

    pub(super) fn wake_bot_schedules(&mut self) {
        self.arm_bot_schedules(Duration::ZERO);
    }

    fn arm_bot_schedules(&mut self, wait: Duration) {
        if let Some(timer) = self.bot_schedules.timer.take() {
            timer.abort();
        }
        let inbox = self.inbox.clone();
        self.bot_schedules.timer = Some(tokio::spawn(async move {
            tokio::time::sleep(wait).await;
            let _ = inbox.send(ServerCommand::BotScheduleTick);
        }));
    }

    pub(super) async fn handle_bot_schedule_tick(&mut self) {
        if self.disposed {
            return;
        }
        let now = Utc::now();
        self.continue_bot_runs(now).await;
        let wait = match self.start_due_bot_runs(now).await {
            Ok(wait) => wait,
            Err(error) => {
                tracing::warn!("Bot schedules are unavailable: {error}");
                Some(Duration::from_secs(60))
            }
        };
        let running = !self.bot_schedules.runs.is_empty();
        self.bot_schedules.keeps_host = running || wait.is_some();
        self.schedule_shutdown_if_idle();
        // Nothing planned: saving a schedule wakes the runner again.
        if let Some(wait) = if running { Some(WATCH_EVERY) } else { wait } {
            self.arm_bot_schedules(wait.min(MAX_SLEEP));
        }
    }

    async fn start_due_bot_runs(&mut self, now: DateTime<Utc>) -> HostResult<Option<Duration>> {
        let all = self.bots().await?;
        let due: Vec<_> = all
            .schedules
            .iter()
            .filter(|item| item.enabled && item.next_run_at.is_some_and(|at| at <= now))
            .filter(|item| all.bot(&item.bot_id).is_some_and(|bot| !bot.archived))
            .cloned()
            .collect();
        for item in due {
            let missed = item.next_run_at.is_some_and(|at| now - at > CATCH_UP);
            let busy = self
                .bot_schedules
                .runs
                .iter()
                .any(|run| run.schedule == item.id);
            let id = item.id.clone();
            // Planned before it starts, so a crash can never repeat a run.
            self.edit_bots(None, move |all| {
                if let Some(item) = all.schedules.iter_mut().find(|item| item.id == id) {
                    if item.plan(now).is_err() {
                        item.enabled = false;
                    }
                    if missed && !busy {
                        item.last_result = Some(BotScheduleResult::Missed);
                        item.last_error = None;
                    }
                }
                Ok(())
            })
            .await?;
            if !missed && !busy {
                if item.deliver_to_group_chat {
                    let due_at = item.next_run_at.unwrap_or(now);
                    let key = format!("schedule:{}:{}", item.id, due_at.to_rfc3339());
                    match self.enqueue_schedule_group_reminder(&item, &key, now).await {
                        Ok(true) => {
                            self.finish_bot_run(
                                &item.id,
                                Some(now),
                                BotScheduleResult::Running,
                                None,
                            )
                            .await;
                        }
                        Ok(false) => {}
                        Err(error) => {
                            self.finish_bot_run(
                                &item.id,
                                None,
                                BotScheduleResult::Failed,
                                Some(error.to_string()),
                            )
                            .await;
                        }
                    }
                } else {
                    self.begin_bot_run(item).await;
                }
            }
        }
        let all = self.bots().await?;
        Ok(all
            .schedules
            .iter()
            .filter(|item| item.enabled && all.bot(&item.bot_id).is_some_and(|bot| !bot.archived))
            .filter_map(|item| item.next_run_at)
            .min()
            .map(|at| (at - now).to_std().unwrap_or(Duration::from_secs(1))))
    }

    async fn begin_bot_run(&mut self, item: ManagementBotSchedule) {
        let now = Utc::now();
        let session = match self.bot_run_session(&item).await {
            Ok(session) => session,
            Err(error) => {
                self.finish_bot_run_in(&item.id, None, BotScheduleResult::Failed, Some(error))
                    .await;
                return;
            }
        };
        self.finish_bot_run_in(
            &item.id,
            Some((session.clone(), now)),
            BotScheduleResult::Running,
            None,
        )
        .await;
        self.bot_schedules.runs.push(Run {
            schedule: item.id,
            delivery: ChatDelivery::new(item.bot_id, session, item.prompt, now),
        });
    }

    /// The chat of the previous run, or a new one when it cannot continue.
    async fn bot_run_session(&mut self, item: &ManagementBotSchedule) -> Result<String, String> {
        let all = self.bots().await.map_err(|error| error.to_string())?;
        let bot = all
            .bot(&item.bot_id)
            .filter(|bot| !bot.archived)
            .cloned()
            .ok_or("The Bot is archived.")?;
        if let Some(id) = item
            .session_id
            .as_ref()
            .filter(|id| bot.own_session_ids.contains(id))
        {
            let record = self.runtime_store.management_session(id).await;
            if let Ok(Some(record)) = record {
                if can_continue(&record) {
                    self.instruct(&bot, id)
                        .await
                        .map_err(|error| error.to_string())?;
                    return Ok(id.clone());
                }
            }
        }
        let id = uuid::Uuid::new_v4().to_string();
        self.create_bot_session(&CreateSession {
            bot_id: bot.id,
            management_session_id: id.clone(),
            provider: None,
            // The chat list shows which schedule a chat belongs to.
            title: Some(item.name.clone()),
        })
        .await
        .map_err(|error| error.to_string())?;
        Ok(id)
    }

    pub(super) async fn finish_bot_run(
        &mut self,
        schedule: &str,
        run_at: Option<DateTime<Utc>>,
        result: BotScheduleResult,
        error: Option<String>,
    ) {
        let saved = self
            .edit_bots(None, |all| {
                if let Some(item) = all.schedules.iter_mut().find(|item| item.id == schedule) {
                    if let Some(at) = run_at {
                        item.last_run_at = Some(at);
                    }
                    item.last_result = Some(result);
                    item.last_error = error.map(|text| text.chars().take(300).collect());
                }
                Ok(())
            })
            .await;
        if let Err(error) = saved {
            tracing::warn!("Bot schedule result was not saved: {error}");
        }
    }

    async fn finish_bot_run_in(
        &mut self,
        schedule: &str,
        started: Option<(String, DateTime<Utc>)>,
        result: BotScheduleResult,
        error: Option<String>,
    ) {
        let saved = self
            .edit_bots(None, |all| {
                if let Some(item) = all.schedules.iter_mut().find(|item| item.id == schedule) {
                    if let Some((session, at)) = started {
                        item.session_id = Some(session);
                        item.last_run_at = Some(at);
                    }
                    item.last_result = Some(result);
                    item.last_error = error.map(|text| text.chars().take(300).collect());
                }
                Ok(())
            })
            .await;
        if let Err(error) = saved {
            tracing::warn!("Bot schedule result was not saved: {error}");
        }
    }

    async fn continue_bot_runs(&mut self, now: DateTime<Utc>) {
        for mut run in std::mem::take(&mut self.bot_schedules.runs) {
            let progress = self.continue_chat_delivery(&mut run.delivery, now).await;
            let (result, error) = match progress {
                DeliveryProgress::Unchanged | DeliveryProgress::Ready { .. } => (None, None),
                DeliveryProgress::NeedsYou(true) => (Some(BotScheduleResult::NeedsYou), None),
                DeliveryProgress::NeedsYou(false) => (Some(BotScheduleResult::Running), None),
                DeliveryProgress::Done => (Some(BotScheduleResult::Done), None),
                DeliveryProgress::NotSent(error) | DeliveryProgress::Broken(error) => {
                    (Some(BotScheduleResult::Failed), Some(error))
                }
            };
            let goes_on = !matches!(
                result,
                Some(BotScheduleResult::Done | BotScheduleResult::Failed)
            );
            if let Some(result) = result {
                self.finish_bot_run_in(&run.schedule, None, result, error)
                    .await;
            }
            if goes_on {
                self.bot_schedules.runs.push(run);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::terminal_host::{
        client::ClientHandle,
        server::{
            actor_test_harness::{mobile_client, test_actor},
            ClientState,
        },
    };

    fn id(n: u32) -> String {
        format!("{n:08}-0000-4000-8000-000000000001")
    }

    async fn actor(dir: &tempfile::TempDir) -> ServerActor {
        let (app, _) = ClientHandle::test_channels();
        let (phone, _) = ClientHandle::test_channels();
        test_actor(
            dir,
            HashMap::from([
                (1, ClientState::local(app, true)),
                (2, mobile_client(phone, "phone")),
            ]),
            HashMap::new(),
        )
        .await
    }
    async fn call(actor: &mut ServerActor, method: &str, payload: Value) -> HostResult<Value> {
        actor
            .handle_management_agent_request(1, &format!("managementAgent.{method}"), &payload)
            .await
    }
    fn hourly(enabled: bool) -> Value {
        json!({"id":id(50),"botId":id(1),"name":"Check CI","prompt":"Look at CI","enabled":enabled,
            "schedule":{"recurring":{"cron":"0 * * * *","timezone":""}}})
    }
    async fn with_bot(actor: &mut ServerActor) {
        let bots = json!([{"id":id(1),"name":"Scout","purpose":"Watch CI","sharesPurpose":true,
            "archived":false,"sessionIds":[],"provider":"claude"}]);
        call(actor, "saveBots", json!({"expectedRevision":0,"bots":bots}))
            .await
            .unwrap();
    }

    #[tokio::test]
    async fn both_saved_files_are_taken_over_once_and_stay_untouched() {
        let dir = tempfile::tempdir().unwrap();
        let mut actor = actor(&dir).await;
        let runtime = actor.runtime_dir.clone();
        let raw = json!({"version":1,"bots":[{"id":id(1),"name":"Scout","purpose":"note",
            "archived":false,"sessionIds":[id(9)]}]})
        .to_string();
        std::fs::write(runtime.join(FILES[0].1), &raw).unwrap();
        std::fs::write(runtime.join(FILES[1].1), "damaged").unwrap();
        let all = call(&mut actor, "bots", json!({})).await.unwrap();
        assert_eq!(all["bots"][0]["name"], "Scout");
        assert_eq!(all["imported"], json!(["classic"]));
        // A repaired file is still welcome later.
        std::fs::write(
            runtime.join(FILES[1].1),
            raw.replace(&id(1), &id(2)).replace(&id(9), &id(8)),
        )
        .unwrap();
        let all = call(&mut actor, "bots", json!({})).await.unwrap();
        assert_eq!(all["bots"].as_array().unwrap().len(), 2);
        call(
            &mut actor,
            "saveBots",
            json!({"expectedRevision":all["revision"],"bots":[]}),
        )
        .await
        .unwrap();
        let all = call(&mut actor, "bots", json!({})).await.unwrap();
        assert_eq!(all["bots"], json!([]));
        assert_eq!(
            std::fs::read_to_string(runtime.join(FILES[0].1)).unwrap(),
            raw
        );
        let stale = json!({"expectedRevision":0,"bots":[]});
        assert!(call(&mut actor, "saveBots", stale).await.is_err());
    }

    #[tokio::test]
    async fn a_due_run_writes_to_one_own_chat_and_reports_its_result() {
        let dir = tempfile::tempdir().unwrap();
        let mut actor = actor(&dir).await;
        with_bot(&mut actor).await;
        let saved = call(&mut actor, "saveBotSchedule", hourly(true))
            .await
            .unwrap();
        let zone = &saved["schedules"][0]["schedule"]["recurring"]["timezone"];
        assert!(zone.as_str().is_some_and(|zone| !zone.is_empty()));
        let due = |ago: i64| {
            move |all: &mut ManagementBots| {
                all.schedules[0].next_run_at = Some(Utc::now() - chrono::Duration::minutes(ago));
                Ok(())
            }
        };
        actor.edit_bots(None, due(1)).await.unwrap();
        actor.start_due_bot_runs(Utc::now()).await.unwrap();
        let all = actor.bots().await.unwrap();
        let chat = all.schedules[0].session_id.clone().unwrap();
        assert_eq!(all.bots[0].own_session_ids, [chat.clone()]);
        assert!(all.schedules[0].next_run_at.unwrap() > Utc::now());
        assert_eq!(
            all.schedules[0].last_result,
            Some(BotScheduleResult::Running)
        );
        let home = actor.runtime_dir.join("bots").join(id(1)).join("AGENTS.md");
        assert!(std::fs::read_to_string(home).unwrap().contains("Watch CI"));

        let mut adapter = actor.management_agent.test_idle(&chat);
        actor.continue_bot_runs(Utc::now()).await;
        assert_eq!(adapter.prompt().as_deref(), Some("Look at CI"));
        actor.continue_bot_runs(Utc::now()).await;
        assert_eq!(actor.bot_schedules.runs.len(), 1);
        assert!(call(&mut actor, "runBotSchedule", json!({"id":id(50)}))
            .await
            .is_err());
        adapter.finish();
        actor.continue_bot_runs(Utc::now()).await;
        let all = actor.bots().await.unwrap();
        assert_eq!(all.schedules[0].last_result, Some(BotScheduleResult::Done));

        // The next run continues in the same chat; a stopped Agent is reported.
        call(&mut actor, "runBotSchedule", json!({"id":id(50)}))
            .await
            .unwrap();
        actor.continue_bot_runs(Utc::now()).await;
        assert!(adapter.prompt().is_some());
        adapter.stop();
        actor.continue_bot_runs(Utc::now()).await;
        let all = actor.bots().await.unwrap();
        assert_eq!(all.schedules[0].session_id, Some(chat));
        assert_eq!(
            all.schedules[0].last_result,
            Some(BotScheduleResult::Failed)
        );

        // Too late to be useful: reported, not run.
        actor.edit_bots(None, due(13 * 60)).await.unwrap();
        actor.start_due_bot_runs(Utc::now()).await.unwrap();
        assert!(actor.bot_schedules.runs.is_empty());
        let all = actor.bots().await.unwrap();
        assert_eq!(
            all.schedules[0].last_result,
            Some(BotScheduleResult::Missed)
        );
    }

    #[tokio::test]
    async fn a_bot_without_a_chosen_agent_keeps_the_one_of_its_chat() {
        let dir = tempfile::tempdir().unwrap();
        let mut actor = actor(&dir).await;
        let bots = json!([{"id":id(1),"name":"Scout","purpose":"","sharesPurpose":true,
            "archived":false,"sessionIds":[]}]);
        call(
            &mut actor,
            "saveBots",
            json!({"expectedRevision":0,"bots":bots}),
        )
        .await
        .unwrap();
        let create = |session: u32, provider: Option<&str>| {
            let mut request = json!({"botId":id(1),"managementSessionId":id(session)});
            if let Some(provider) = provider {
                request["provider"] = json!(provider);
            }
            request
        };
        call(&mut actor, "createBotSession", create(10, Some("grok")))
            .await
            .unwrap();
        for _ in 0..2 {
            let created = call(&mut actor, "createBotSession", create(11, None))
                .await
                .unwrap();
            assert_eq!(created["record"]["provider"], "grok");
        }
    }

    #[tokio::test]
    async fn restarts_never_repeat_a_run_and_phones_follow_the_access_mode() {
        let dir = tempfile::tempdir().unwrap();
        let mut actor = actor(&dir).await;
        with_bot(&mut actor).await;
        call(&mut actor, "saveBotSchedule", hourly(true))
            .await
            .unwrap();
        actor
            .finish_bot_run_in(&id(50), None, BotScheduleResult::Running, None)
            .await;
        // The Bot went on with this run, or with something else.
        for (prompt, result) in [
            ("Look at CI", BotScheduleResult::Running),
            ("Something else", BotScheduleResult::Failed),
        ] {
            let started = Some((id(9), Utc::now()));
            actor
                .finish_bot_run_in(&id(50), started, BotScheduleResult::Running, None)
                .await;
            let turn = crate::management_agent::keeping::HeardTurn {
                generation: id(60),
                id: id(61),
                began: 1,
                read: json!({"kind":"userPrompt","text":prompt}),
            };
            let heard = Heard {
                messages: Default::default(),
                unsent: Default::default(),
                stopped: Default::default(),
                turn: Some(turn),
            };
            actor
                .start_bot_schedules(&HashMap::from([(id(9), heard)]))
                .await;
            let all = actor.bots().await.unwrap();
            assert_eq!(all.schedules[0].last_result, Some(result));
            let runs = std::mem::take(&mut actor.bot_schedules.runs);
            assert_eq!(
                runs.len(),
                usize::from(result == BotScheduleResult::Running)
            );
        }
        actor
            .finish_bot_run_in(&id(50), None, BotScheduleResult::Running, None)
            .await;
        actor.start_bot_schedules(&HashMap::new()).await;
        assert!(actor.bot_schedules.keeps_host);
        let all = actor.bots().await.unwrap();
        assert_eq!(
            all.schedules[0].last_result,
            Some(BotScheduleResult::Failed)
        );
        assert!(actor.bot_schedules.runs.is_empty());
        call(&mut actor, "saveBotSchedule", hourly(false))
            .await
            .unwrap();
        actor.handle_bot_schedule_tick().await;
        assert!(!actor.bot_schedules.keeps_host);
        let past = json!({"id":id(51),"botId":id(1),"name":"Once","prompt":"Hi","enabled":true,
            "schedule":{"oneTime":{"at":"2020-01-01T00:00:00Z","timezone":"UTC"}}});
        assert!(call(&mut actor, "saveBotSchedule", past).await.is_err());
        // Paired phones have no access until the owner allows it.
        for method in ["bots", "saveBots", "createBotSession", "runBotSchedule"] {
            let request = format!("mobile.management.{method}");
            assert!(actor
                .handle_mobile_management_request(2, &request, &json!({}))
                .await
                .is_err());
        }
    }

    #[tokio::test]
    async fn another_agent_continues_a_chat_with_its_history() {
        let dir = tempfile::tempdir().unwrap();
        let mut actor = actor(&dir).await;
        with_bot(&mut actor).await;
        let create = json!({"botId":id(1),"managementSessionId":id(7)});
        call(&mut actor, "createBotSession", create).await.unwrap();
        let generation = uuid::Uuid::new_v4().to_string();
        let store = actor.runtime_store.clone();
        store
            .begin_management_native_open(&id(7), &generation, None)
            .await
            .unwrap();
        store
            .bind_management_native_session(&id(7), &generation, "native", true)
            .await
            .unwrap();
        let event = alera_core::runtime::ManagementStoredEvent {
            cursor: 1,
            event: json!({"kind":"userPrompt","text":"Remember blue"}),
        };
        store
            .append_management_history(&id(7), &generation, &[event])
            .await
            .unwrap();
        let switch = |revision: i64| json!({"managementSessionId":id(7),"expectedRevision":revision,"provider":"codex"});
        assert!(call(&mut actor, "switchAgent", switch(9)).await.is_err());
        // A reply in progress is never cut off.
        let mut adapter = actor.management_agent.test_idle(&id(7));
        let live = actor.management_agent.named_status(&id(7)).unwrap();
        let generation = live["generation"].as_str().unwrap().to_owned();
        actor
            .management_agent
            .prompt(&generation, "busy".into())
            .unwrap();
        assert!(call(&mut actor, "switchAgent", switch(0)).await.is_err());
        assert!(adapter.prompt().is_some());
        actor.management_agent = Default::default();
        let done = call(&mut actor, "switchAgent", switch(0)).await.unwrap();
        assert_eq!(done["record"]["provider"], "codex");
        assert!(done["record"]["nativeSessionId"].is_null());
        assert_eq!(done["recoveryRequired"], false);
        let home = actor.runtime_dir.join("bots").join(id(1));
        let text =
            std::fs::read_to_string(home.join(format!("earlier-chat-{}.md", id(7)))).unwrap();
        assert!(text.contains("Remember blue"));
        let kept = call(
            &mut actor,
            "sessionHistory",
            json!({"managementSessionId":id(7),"limit":8}),
        )
        .await
        .unwrap();
        assert_eq!(kept["items"][0]["event"]["text"], "Remember blue");
    }
}
