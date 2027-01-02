//! What the apps read and write in the group chat. A message may be about a
//! project, which an app can show alone. An empty project means none.
use super::remote_files::{prepare_outgoing_manifest, PreparedFiles};
use super::remote_lead_work::{By, RemotePost};
use super::room_attachments::{check_message, check_worker_text, with_files};
use super::step_times::StepTimes;
use super::{ClientKind, ServerActor, ServerCommand};
use crate::terminal_host::host_error::{HostError, HostResult};
use crate::terminal_host::protocol::event;
use alera_core::runtime::{
    BotAssignment, BotAssignmentState, NewRoomMessage, PeerOwner, RoomAuthor, RoomDeliveryEvent,
    RoomMessage, RoomPage, RoomTarget, RoomTargetKind, MAX_ROOM_TEXT_BYTES,
};
use chrono::Utc;
use serde::Deserialize;
use serde_json::{json, Value};

pub(super) const MAX_PAGE: i64 = 60;
/// What an app may offer. An older Host sends none of it.
const FEATURES: &[&str] = &[
    "attachments",
    "attachmentContent",
    "close",
    "reopen",
    "board",
    "commands",
    "stopAnswer",
    "remoteModelChoice",
    "remoteResults",
    "changes",
    "search",
    "fuzzySearch",
    "pins",
    "undo",
    "recall",
    "wakesADay",
    "reportDelay",
    "reminder",
    "workerLimit",
    "dispatchOrder",
    "leadOrder",
    "reportFormat",
    "quotaAutoResume",
    "quotaHandover",
    "dispatchOrderMode",
    "diskSpaceThresholds",
    "keepWarm",
    "ensureLead",
    "recheckLead",
    "accept",
    "stopWork",
    "updates",
    "followAgents",
    "ownAnswers",
    "severalBots",
    "review",
    "waiting",
    "botCreationPreview",
    "todos",
];
/// Decided at the computer only, so a phone is not told about it.
pub(super) const DESKTOP_FEATURES: &[&str] = &["close", "reopen", "approvals"];
/// What one verified instruction to an Agent may hold.
pub(super) const MAX_WORKER_TEXT_BYTES: usize = 4096;
/// Each Bot begins a turn of its own, so one message cannot start many.
const MAX_OTHER_BOTS: usize = 9;

pub(super) fn is_room_request(method: &str) -> bool {
    matches!(
        method,
        "managementAgent.rooms"
            | "managementAgent.roomMessages"
            | "managementAgent.roomRelations"
            | "managementAgent.postRoomMessage"
            | "managementAgent.answerRoomQuestion"
            | "managementAgent.resolveBotCreationQuestion"
            | "managementAgent.sendQuestionToAgent"
            | "managementAgent.dismissRoomQuestion"
            | "managementAgent.cancelRoomMessage"
            | "managementAgent.retryRoomMessage"
            | "managementAgent.startRoomWorker"
            | "managementAgent.startRemoteRoomWorker"
            | "managementAgent.remoteProjects"
            | "managementAgent.checkRemoteWork"
            | "managementAgent.sendRoomMessageNow"
            | "managementAgent.markRoomRead"
            | "managementAgent.setRoomLiveReplies"
            | "managementAgent.setRoomLead"
            | "managementAgent.ensureRoomLead"
            | "managementAgent.saveRoomLead"
            | "managementAgent.roomLeadOptions"
            | "managementAgent.setRoomLeadOption"
            | "managementAgent.closeRoomWorker"
            | "managementAgent.reopenRoomWorker"
            | "managementAgent.roomBoard"
            | "managementAgent.roomAgents"
            | "managementAgent.followRoomAgent"
            | "managementAgent.unfollowRoomAgent"
            | "managementAgent.askLeadToCheck"
            | "managementAgent.takeOverPeerWork"
            | "managementAgent.handBackPeerWork"
            | "managementAgent.askLeadForPeerWork"
            | "managementAgent.takeBackRemoteWork"
            | "managementAgent.roomCommands"
            | "managementAgent.roomChangeDiff"
            | "managementAgent.searchRoomMessages"
            | "managementAgent.setRoomSearchFuzzy"
            | "managementAgent.pinRoomMessage"
            | "managementAgent.stopRoomAnswer"
            | "managementAgent.setRoomUndo"
            | "managementAgent.setBotWakesADay"
            | "managementAgent.setLeadReportDelay"
            | "managementAgent.handLeadReportNow"
            | "managementAgent.setRoomReminder"
            | "managementAgent.setBotWorkerLimit"
            | "managementAgent.setBotDispatchOrder"
            | "managementAgent.setBotQuotaAutoResume"
            | "managementAgent.setBotQuotaHandover"
            | "managementAgent.setBotDiskSpaceThresholds"
            | "managementAgent.setBotReportFormat"
            | "managementAgent.setRoomKeepWarm"
            | "managementAgent.recallRoomMessage"
    )
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Page {
    project_id: Option<String>,
    workspace_id: Option<String>,
    before_sequence: Option<i64>,
    limit: Option<i64>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Target {
    kind: RoomTargetKind,
    id: String,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Post {
    message_id: String,
    project_id: String,
    workspace_id: Option<String>,
    text: String,
    reply_to: Option<String>,
    target: Option<Target>,
    /// More Bots that get it, beside the one in `target`.
    #[serde(default)]
    also_to: Vec<String>,
    /// Only written down, even when there is a lead.
    #[serde(default)]
    note: bool,
    attachments: Option<Value>,
    /// The app offers to undo it, so it may wait a moment.
    #[serde(default)]
    undo: bool,
    /// The user knows that someone else took the work over on the other
    /// computer.
    #[serde(default)]
    confirmed: bool,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct OfMessage {
    message_id: String,
    /// Only a retry asks: go on although someone on the other computer is in
    /// charge.
    #[serde(default)]
    confirmed: bool,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct OfRemoteWork {
    assignment_id: String,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Board {
    project_id: Option<String>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Read {
    project_id: String,
    sequence: i64,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Live {
    live: bool,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct RoomSearchFuzzy {
    enabled: bool,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Lead {
    /// Sent by apps from when each project had its own group.
    #[serde(rename = "projectId")]
    _project_id: Option<String>,
    bot_id: Option<String>,
}

/// An app sends an empty name when no project is meant.
pub(super) fn named(project: &str) -> Option<&str> {
    Some(project).filter(|project| !project.is_empty())
}

pub(super) fn parse<T: serde::de::DeserializeOwned>(payload: &Value) -> HostResult<T> {
    serde_json::from_value(payload.clone())
        .map_err(|_| HostError::format("Invalid room request field."))
}
pub(super) fn stored(error: anyhow::Error) -> HostError {
    HostError::state(error.to_string())
}

pub(super) fn check_text(id: &str, text: &str) -> HostResult<String> {
    let text = text.trim();
    if !uuid::Uuid::parse_str(id).is_ok_and(|known| known.to_string() == id)
        || text.is_empty()
        || text.len() > MAX_ROOM_TEXT_BYTES
        || text
            .chars()
            .any(|c| c.is_control() && !matches!(c, '\n' | '\r' | '\t'))
    {
        return Err(HostError::format("Invalid room message."));
    }
    Ok(text.to_owned())
}

/// Peer task text may contain controls. The paste path renders them inert.
/// Local room text stays on [`check_text`].
pub(super) fn check_peer_task_text(id: &str, text: &str) -> HostResult<String> {
    let text = text.trim();
    if !uuid::Uuid::parse_str(id).is_ok_and(|known| known.to_string() == id)
        || text.is_empty()
        || text.len() > MAX_ROOM_TEXT_BYTES
    {
        return Err(HostError::format("Invalid room message."));
    }
    Ok(text.to_owned())
}

/// Whether the worker can still be given another instruction.
pub(super) fn can_be_told(item: &BotAssignment) -> bool {
    use BotAssignmentState as State;
    let open = matches!(
        item.state,
        State::Running | State::NeedsInput | State::Reported | State::Stopped
    );
    // A Bot reads what comes before it began in the same order.
    item.is_of_a_bot() && (open || item.state == State::Preparing)
        || item.session_id.is_some() && open
}

impl ServerActor {
    pub(super) fn notice_room(&self, project: Option<&str>) {
        self.notice_rooms(json!({"projectId":project}));
    }

    /// Without a project, anything may have changed.
    pub(super) fn notice_rooms(&self, payload: Value) {
        self.rooms.fresh.changed();
        let _ = self.inbox.send(super::ServerCommand::QuestionsChanged);
        let changed = event("roomsChanged", payload);
        self.broadcast_authenticated_local(changed.clone());
        self.broadcast_authenticated_mobile(changed);
        self.look_for_notices();
    }

    async fn set_bot_disk_space_thresholds(&self, payload: &Value) -> HostResult<Value> {
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase", deny_unknown_fields)]
        struct Request {
            thresholds: std::collections::BTreeMap<String, u32>,
        }
        let request: Request = parse(payload)?;
        let saved = self
            .runtime_store
            .set_disk_space_thresholds_gb(&request.thresholds)
            .await
            .map_err(|error| HostError::format(error.to_string()))?;
        self.notice_room(None);
        Ok(json!({"saved": true, "thresholds": saved}))
    }

    pub(super) async fn handle_room_request(
        &mut self,
        method: &str,
        payload: &Value,
    ) -> HostResult<Value> {
        let store = self.runtime_store.clone();
        match method {
            "managementAgent.rooms" => {
                if payload.as_object().is_none_or(|fields| !fields.is_empty()) {
                    return Err(HostError::format("Invalid room request field."));
                }
                let mut times = StepTimes::new("managementAgent.rooms.steps");
                let summaries = times.time("summaries", store.room_summaries()).await;
                let mut rooms = json!(summaries.map_err(stored)?);
                // A list shows one line of each room.
                for room in rooms.as_array_mut().into_iter().flatten() {
                    if let Some(text) = room["lastMessage"]["text"].as_str() {
                        room["lastMessage"]["text"] =
                            json!(text.chars().take(200).collect::<String>());
                    }
                }
                let state = times.time("state", store.room_state()).await;
                let mut room = json!(state.map_err(stored)?);
                let workers = times.time("workers", self.work_in_room(&[], None)).await;
                room["workers"] = json!(workers?);
                room["start"] = times.time("start", self.room_start_choices(None)).await?;
                room["lead"] = times.time("lead", self.room_lead()).await?;
                if room["lead"].is_null() {
                    room["leadMissing"] = self.rooms.lead.missing.clone();
                }
                room["pins"] = json!(times.time("pins", self.room_pins()).await?);
                let questions = times.time("questions", self.waiting_questions()).await;
                room["questions"] = json!(questions?);
                room["waiting"] = json!(times.time("waiting", self.waiting_bots()).await?);
                room["todos"] = json!(times.time("todos", self.room_todos_json()).await?);
                room["keepWarm"] = times.time("keepWarm", self.show_keep_warm()).await?;
                times
                    .time("remoteWork", self.add_remote_work(&mut room))
                    .await?;
                self.look_at_caches(None);
                times.lap("caches");
                times
                    .time("settings", async {
                        room["wakesADay"] = json!(store.bot_wakes_a_day().await.map_err(stored)?);
                        room["reportDelay"] =
                            json!(store.lead_report_delay().await.map_err(stored)?);
                        if let Some(lead) = store.room_state().await.map_err(stored)?.lead_bot_id {
                            let woken = self.lead_wake_summary(&lead, 1).await.map_err(stored)?;
                            room["wakeLog"] = woken;
                        }
                        room["remindMinutes"] =
                            json!(store.remind_after_minutes().await.map_err(stored)?);
                        // Null is no limit.
                        room["workerLimit"] =
                            json!(store.bot_worker_limit().await.map_err(stored)?);
                        room["dispatchOrder"] =
                            json!(store.bot_dispatch_order().await.map_err(stored)?);
                        room["restrictDispatch"] = json!(self.restricts_dispatch().await?);
                        room["leadOrder"] =
                            json!(self.lead_rotation().await.map_err(stored)?.order);
                        room["reportFormat"] =
                            json!(store.bot_report_format().await.map_err(stored)?);
                        room["quotaAutoResume"] =
                            json!(store.bot_quota_auto_resume().await.map_err(stored)?);
                        room["quotaHandover"] = json!(store
                            .bot_quota_handover_mode()
                            .await
                            .map_err(stored)?
                            .as_str());
                        room["quotaHandoverAfterMinutes"] = json!(store
                            .bot_quota_handover_after_minutes()
                            .await
                            .map_err(stored)?);
                        room["dispatchOrderMode"] = json!(store
                            .bot_dispatch_order_mode()
                            .await
                            .map_err(stored)?
                            .as_str());
                        room["dispatchOrderPreview"] = json!(self.dispatch_order_preview().await?);
                        room["diskSpaceThresholds"] =
                            json!(store.disk_space_thresholds_gb().await.map_err(stored)?);
                        room["fuzzySearch"] =
                            json!(store.room_search_fuzzy().await.map_err(stored)?);
                        Ok::<_, HostError>(())
                    })
                    .await?;
                room["showsRelations"] = json!(true);
                // Promises `roomsChanged` for everything shown here.
                room["changesAnnounced"] = json!(true);
                room["features"] = json!(FEATURES);
                self.look_for_lead_settings();
                room["settingsNews"] = self.rooms.settings_news.found.clone();
                if room["liveReplies"] == true {
                    room["live"] = json!(times.time("live", self.live_replies()).await?);
                }
                Ok(json!({"rooms":rooms,"room":room}))
            }
            "managementAgent.roomMessages" => {
                let request: Page = parse(payload)?;
                let limit = request.limit.unwrap_or(MAX_PAGE);
                if !(1..=MAX_PAGE).contains(&limit)
                    || request.before_sequence.is_some_and(|before| before <= 0)
                {
                    return Err(HostError::format("Invalid room page."));
                }
                let mut messages = store
                    .room_messages(RoomPage {
                        project: request.project_id.as_deref(),
                        workspace: request.workspace_id.as_deref(),
                        before: request.before_sequence,
                        limit: limit + 1,
                    })
                    .await
                    .map_err(stored)?;
                let more = messages.len() as i64 > limit;
                if more {
                    messages.remove(0);
                }
                let project = request.project_id.as_deref();
                let mut page = self.room_page(&messages, more, project).await?;
                if let (Some(project), None) = (&request.project_id, request.before_sequence) {
                    page["start"] = self.room_start_choices(Some(project)).await?;
                }
                Ok(page)
            }
            "managementAgent.roomRelations" => {
                let request: OfMessage = parse(payload)?;
                let messages = store
                    .room_relations(&request.message_id, MAX_PAGE as usize)
                    .await
                    .map_err(stored)?;
                if messages.is_empty() {
                    return Err(HostError::state("Message not found."));
                }
                let work = self.work_in_room(&messages, None).await?;
                let messages = self.with_quotes(&messages).await?;
                Ok(json!({"messages":messages,"hasMore":false,"assignments":work}))
            }
            "managementAgent.postRoomMessage" => {
                let message = self.post_room_message(parse(payload)?).await?;
                self.show_message(&message).await
            }
            "managementAgent.answerRoomQuestion" => {
                let message = self.answer_room_question(parse(payload)?).await?;
                self.show_message(&message).await
            }
            "managementAgent.resolveBotCreationQuestion" => {
                self.resolve_bot_creation_question(parse(payload)?).await
            }
            "managementAgent.dismissRoomQuestion" => self.dismiss_question(parse(payload)?).await,
            "managementAgent.startRoomWorker" => {
                let message = self.start_room_worker(parse(payload)?).await?;
                self.show_message(&message).await
            }
            "managementAgent.startRemoteRoomWorker" => {
                let message = self.start_remote_room_worker(parse(payload)?).await?;
                self.show_message(&message).await
            }
            "managementAgent.checkRemoteWork" => self.check_remote_work(parse(payload)?).await,
            "managementAgent.remoteProjects" => self.remote_projects(parse(payload)?).await,
            "managementAgent.sendRoomMessageNow" => {
                let request: OfMessage = parse(payload)?;
                let elsewhere = store.is_remote_message(&request.message_id).await;
                if elsewhere.map_err(stored)? {
                    self.carry_remote_messages();
                    return self.show_stored_message(&request.message_id).await;
                }
                let message = self
                    .send_room_message_now(&request.message_id, false)
                    .await?;
                self.show_message(&message).await
            }
            "managementAgent.cancelRoomMessage" => {
                let request: OfMessage = parse(payload)?;
                let elsewhere = store.is_remote_message(&request.message_id).await;
                if elsewhere.map_err(stored)? {
                    return self.cancel_remote_message(&request.message_id).await;
                }
                // A task that surely did not arrive can be dropped too.
                if self.is_remote_work(&request.message_id).await? {
                    return self
                        .change_room_message(payload, RoomDeliveryEvent::Dropped)
                        .await;
                }
                self.change_room_message(payload, RoomDeliveryEvent::TakenBack)
                    .await
            }
            "managementAgent.retryRoomMessage" => {
                let request: OfMessage = parse(payload)?;
                self.check_retry_in_charge(&request.message_id, request.confirmed)
                    .await?;
                if self.is_remote_work(&request.message_id).await? {
                    let message = self.retry_remote_work(&request.message_id).await?;
                    return self.show_message(&message).await;
                }
                let elsewhere = store.is_remote_message(&request.message_id).await;
                if elsewhere.map_err(stored)? {
                    self.retry_remote_message(&request.message_id).await?;
                    return self.show_stored_message(&request.message_id).await;
                }
                // It names no Bot, so the lead would take it for a message of
                // the user of this computer.
                let theirs = store
                    .peer_pending_dispatch_by_message(&[request.message_id.as_str()])
                    .await
                    .map_err(stored)?;
                let later = store
                    .peer_message_here(&request.message_id)
                    .await
                    .map_err(stored)?;
                if !theirs.is_empty() || later.is_some() {
                    return Err(HostError::state(
                        "Only the other computer can send this again.",
                    ));
                }
                self.change_room_message(payload, RoomDeliveryEvent::Retried)
                    .await
            }
            "managementAgent.markRoomRead" => {
                let request: Read = parse(payload)?;
                let project = named(&request.project_id);
                store
                    .mark_room_read(project, request.sequence)
                    .await
                    .map_err(stored)?;
                self.notice_room(project);
                Ok(json!({"saved":true}))
            }
            "managementAgent.setRoomLiveReplies" => {
                let request: Live = parse(payload)?;
                store
                    .set_room_live_replies(request.live)
                    .await
                    .map_err(stored)?;
                self.notice_room(None);
                self.look_at_rooms();
                Ok(json!({"saved":true}))
            }
            "managementAgent.setRoomLead" => {
                let request: Lead = parse(payload)?;
                if let Some(bot) = &request.bot_id {
                    if !self.bots().await?.bot(bot).is_some_and(|bot| !bot.archived) {
                        return Err(HostError::state("Bot not found"));
                    }
                }
                store
                    .set_room_lead(request.bot_id.as_deref())
                    .await
                    .map_err(stored)?;
                self.notice_lead().await;
                Ok(json!({"saved":true}))
            }
            "managementAgent.ensureRoomLead" => {
                Box::pin(self.ensure_room_lead(parse(payload)?)).await
            }
            "managementAgent.saveRoomLead" => self.save_room_lead(parse(payload)?).await,
            "managementAgent.roomLeadOptions" => self.room_lead_options(parse(payload)?).await,
            "managementAgent.setRoomLeadOption" => self.set_room_lead_option(parse(payload)?).await,
            "managementAgent.closeRoomWorker" => self.close_confirmed(parse(payload)?).await,
            "managementAgent.reopenRoomWorker" => self.reopen_worker(parse(payload)?).await,
            "managementAgent.roomBoard" => {
                self.look_at_caches(None);
                let request: Board = parse(payload)?;
                self.room_board(request.project_id.as_deref().and_then(named))
                    .await
            }
            "managementAgent.roomCommands" => self.room_commands(payload).await,
            "managementAgent.setRoomKeepWarm" => self.set_keep_warm(payload).await,
            "managementAgent.setBotWakesADay" => self.set_bot_wakes_a_day(payload).await,
            "managementAgent.setLeadReportDelay" => self.set_lead_report_delay(payload).await,
            "managementAgent.handLeadReportNow" => self.hand_lead_report_now(payload).await,
            "managementAgent.setRoomReminder" => self.set_report_reminder(payload).await,
            "managementAgent.setBotWorkerLimit" => self.set_bot_worker_limit(payload).await,
            "managementAgent.setBotDispatchOrder" => self.set_bot_dispatch_order(payload).await,
            "managementAgent.setBotQuotaAutoResume" => {
                self.set_bot_quota_auto_resume(payload).await
            }
            "managementAgent.setBotQuotaHandover" => self.set_bot_quota_handover(payload).await,
            "managementAgent.setBotDiskSpaceThresholds" => {
                self.set_bot_disk_space_thresholds(payload).await
            }
            "managementAgent.setBotReportFormat" => self.set_bot_report_format(payload).await,
            "managementAgent.setRoomUndo" => self.set_room_undo(payload).await,
            "managementAgent.takeBackRemoteWork" => {
                let request: OfRemoteWork = parse(payload)?;
                self.take_back_remote_work(&request.assignment_id).await?;
                Ok(json!({"saved":true}))
            }
            "managementAgent.recallRoomMessage" => {
                let request: OfMessage = parse(payload)?;
                let elsewhere = store.is_remote_message(&request.message_id).await;
                if elsewhere.map_err(stored)? {
                    return Err(HostError::state(
                        "A message to another computer cannot be taken back once it left.",
                    ));
                }
                let message = self.recall_room_message(&request.message_id).await?;
                self.show_message(&message).await
            }
            "managementAgent.stopRoomAnswer" => self.stop_room_answer(payload).await,
            "managementAgent.roomAgents" => {
                if payload.as_object().is_none_or(|fields| !fields.is_empty()) {
                    return Err(HostError::format("Invalid room request field."));
                }
                self.room_agents().await
            }
            "managementAgent.followRoomAgent" => self.follow_room_agent(payload).await,
            "managementAgent.askLeadToCheck" => self.ask_lead_to_check(parse(payload)?).await,
            "managementAgent.takeOverPeerWork" => self.take_over_peer_work(parse(payload)?).await,
            "managementAgent.handBackPeerWork" => self.hand_back_peer_work(parse(payload)?).await,
            "managementAgent.askLeadForPeerWork" => {
                self.ask_lead_for_peer_work(parse(payload)?).await
            }
            "managementAgent.unfollowRoomAgent" => self.unfollow_room_agent(payload).await,
            "managementAgent.roomChangeDiff" => self.room_change_diff(payload).await,
            "managementAgent.searchRoomMessages" => self.search_room(payload).await,
            "managementAgent.setRoomSearchFuzzy" => {
                let request: RoomSearchFuzzy = parse(payload)?;
                self.runtime_store
                    .set_room_search_fuzzy(request.enabled)
                    .await
                    .map_err(stored)?;
                self.notice_room(None);
                Ok(json!({"enabled": request.enabled}))
            }
            "managementAgent.pinRoomMessage" => self.pin_room_message(payload).await,
            _ => Err(HostError::format("Unknown room request.")),
        }
    }

    async fn show_stored_message(&self, id: &str) -> HostResult<Value> {
        let message = self.runtime_store.room_message(id).await;
        let message = message
            .map_err(stored)?
            .ok_or_else(|| HostError::state("Message not found."))?;
        self.show_message(&message).await
    }

    async fn cancel_remote_message(&mut self, id: &str) -> HostResult<Value> {
        let store = self.runtime_store.clone();
        if !store.give_up_remote_message(id).await.map_err(stored)? {
            return Err(HostError::state(
                "It cannot be cancelled, because the other computer may have it.",
            ));
        }
        store.reopen_room_question(id).await.map_err(stored)?;
        self.notice_room(None);
        self.carry_remote_messages();
        self.show_stored_message(id).await
    }

    /// The work on another computer this message is for, if it is for one.
    async fn remote_work_asked(&self, request: &Post) -> HostResult<Option<String>> {
        let target = match &request.target {
            _ if request.note => None,
            Some(target) => Some((target.kind, target.id.clone())),
            None => self.implied_target(request.reply_to.as_deref()).await?,
        };
        match target {
            Some((RoomTargetKind::Assignment, id)) if self.is_remote_work(&id).await? => {
                Ok(Some(id))
            }
            _ => Ok(None),
        }
    }

    /// Large files are read beside the server actor, also for a later message.
    /// False when this message is not one for another computer.
    pub(super) async fn start_remote_message_files(
        &mut self,
        client_id: u64,
        request_id: i64,
        request_type: &str,
        payload: &Value,
    ) -> HostResult<bool> {
        // Before anything is looked up for a phone.
        let phone = request_type.starts_with("mobile.");
        if phone {
            self.admit_phone_files(client_id, "mobile.management.postRoomMessage", payload)
                .await?;
        }
        let request: Post = parse(payload)?;
        if self.remote_work_asked(&request).await?.is_none() {
            return Ok(false);
        }
        if !phone {
            self.require_desktop_app(client_id)?;
        }
        let files = self.room_files(request.attachments).await?;
        let runtime_dir = self.runtime_dir.clone();
        let inbox = self.inbox.clone();
        let payload = payload.clone();
        tokio::spawn(async move {
            let id = request.message_id;
            let prepared = prepare_outgoing_manifest(runtime_dir, id, files).await;
            let _ = inbox.send(ServerCommand::RemoteMessagePrepared {
                client_id,
                request_id,
                payload,
                prepared,
            });
        });
        Ok(true)
    }

    pub(super) async fn finish_remote_message_files(
        &mut self,
        client_id: u64,
        payload: &Value,
        prepared: HostResult<PreparedFiles>,
    ) -> HostResult<Value> {
        // Whoever asked has gone, and a phone may have been revoked meanwhile.
        self.require_auth(client_id)?;
        let phone = self
            .clients
            .get(&client_id)
            .is_some_and(|client| client.kind == ClientKind::Mobile);
        if phone {
            self.admit_phone_files(client_id, "mobile.management.postRoomMessage", payload)
                .await?;
        }
        let request: Post = parse(payload)?;
        let work = self.remote_work_asked(&request).await?;
        let work = work.ok_or_else(|| HostError::state("Assignment not found"))?;
        let message = self
            .post_to_remote_work(request, work, Some(prepared?))
            .await?;
        let mut shown = self.show_message(&message).await?;
        if phone {
            super::room_attachments::hide_paths(&mut shown);
        }
        Ok(shown)
    }

    async fn post_to_remote_work(
        &mut self,
        request: Post,
        work: String,
        prepared: Option<PreparedFiles>,
    ) -> HostResult<RoomMessage> {
        if !request.also_to.is_empty() {
            return Err(HostError::format("Only Bots can get a message together."));
        }
        let files = self.room_files(request.attachments).await?;
        let text = check_message(&request.message_id, &request.text, &files)?;
        let post = RemotePost {
            message_id: request.message_id,
            work,
            text,
            reply_to: request.reply_to,
            files,
            confirmed: request.confirmed,
        };
        self.post_remote_message(By(None), post, prepared).await
    }

    async fn post_room_message(&mut self, request: Post) -> HostResult<RoomMessage> {
        if let Some(work) = self.remote_work_asked(&request).await? {
            return self.post_to_remote_work(request, work, None).await;
        }
        let files = self.room_files(request.attachments).await?;
        let text = check_message(&request.message_id, &request.text, &files)?;
        let store = self.runtime_store.clone();
        let mut project = named(&request.project_id).map(str::to_owned);
        let mut workspace = request.workspace_id;
        if let Some(project) = &project {
            // A message about work elsewhere keeps the project it is shown in.
            let mut elsewhere = store.remote_room_projects().await.map_err(stored)?;
            elsewhere.retain(|known| known.project == *project);
            let known = !elsewhere.is_empty()
                || store.find_project(project).await.map_err(stored)?.is_some();
            if !known {
                return Err(HostError::state("Project not found."));
            }
        }
        if let Some(workspace) = &workspace {
            let known = store.find_workspace(workspace).await.map_err(stored)?;
            if !known.is_some_and(|known| Some(known.project_id) == project) {
                return Err(HostError::state("Workspace not found in this project."));
            }
        }
        let mut others: Vec<RoomTarget> = Vec::new();
        if !request.also_to.is_empty() {
            let first = request.target.as_ref();
            let Some(first) = first.filter(|target| target.kind == RoomTargetKind::Bot) else {
                return Err(HostError::format("Only Bots can get a message together."));
            };
            if request.also_to.len() > MAX_OTHER_BOTS {
                return Err(HostError::format("A message can go to 10 Bots at most."));
            }
            for id in &request.also_to {
                if *id != first.id && others.iter().all(|other| other.id != *id) {
                    let bot = self
                        .room_target(RoomTargetKind::Bot, id.clone(), &text)
                        .await?;
                    others.push(bot.0);
                }
            }
        }
        let target = match request.target {
            Some(_) if request.note => {
                return Err(HostError::format("A note is for nobody."));
            }
            Some(target) => Some((target.kind, target.id)),
            None if request.note => None,
            None => self.implied_target(request.reply_to.as_deref()).await?,
        };
        let target = match target {
            Some((kind, id)) => {
                let (target, work) = self
                    .room_target(kind, id, &with_files(&text, &files))
                    .await?;
                // What a worker is told belongs to its work.
                if let Some(work) = work {
                    let known = |id: String| Some(id).filter(|id| !id.is_empty());
                    project = known(work.project_id);
                    workspace = known(work.workspace_id);
                }
                Some(target)
            }
            None => None,
        };
        let new = NewRoomMessage {
            id: request.message_id,
            project_id: project,
            workspace_id: workspace,
            text,
            reply_to: request.reply_to,
            target,
            attachments: files,
        };
        let told = new
            .target
            .as_ref()
            .filter(|target| target.kind == RoomTargetKind::Assignment)
            .map(|target| target.id.clone());
        let now = Utc::now();
        let held = request.undo && self.can_be_undone(&new).await?;
        let message = store
            .post_room_message_to_all(new, &others, held, now)
            .await;
        let message = message.map_err(stored)?;
        if let Some(told) = told {
            self.note_peer_takeover(&told).await;
        }
        self.notice_room(message.project_id.as_deref());
        self.look_at_rooms();
        Ok(message)
    }

    /// An answer goes to whoever is answered. Anything else that names nobody
    /// goes to the lead, or is only a note.
    async fn implied_target(
        &self,
        reply_to: Option<&str>,
    ) -> HostResult<Option<(RoomTargetKind, String)>> {
        if let Some(reply) = reply_to {
            let answered = self
                .runtime_store
                .room_message(reply)
                .await
                .map_err(stored)?;
            let reported = answered
                .as_ref()
                .is_some_and(|message| message.event == Some(BotAssignmentState::Reported));
            let author = answered.and_then(|message| Some((message.author, message.author_id?)));
            match author {
                Some((RoomAuthor::Bot, id)) => return Ok(Some((RoomTargetKind::Bot, id))),
                Some((RoomAuthor::Worker, id)) => {
                    return Ok(Some(match reported {
                        true => self.checker_of(id).await?,
                        false => (RoomTargetKind::Assignment, id),
                    }))
                }
                _ => {}
            }
        }
        let state = self.runtime_store.room_state().await.map_err(stored)?;
        let Some(lead) = state.lead_bot_id else {
            return Ok(None);
        };
        let active = self
            .bots()
            .await?
            .bot(&lead)
            .is_some_and(|bot| !bot.archived);
        Ok(active.then_some((RoomTargetKind::Bot, lead)))
    }

    /// Who hears that a result is wrong: the Bot that checks it, or the Agent
    /// itself when the work has no Bot.
    async fn checker_of(&self, id: String) -> HostResult<(RoomTargetKind, String)> {
        let item = self.runtime_store.bot_assignment(&id).await;
        let elsewhere = self.runtime_store.remote_room_work(&id).await;
        let bots = self.bots().await?;
        let lead = elsewhere
            .map_err(stored)?
            .filter(|work| work.owner == Some(PeerOwner::RemoteLead))
            .and_then(|work| work.bot_id)
            .filter(|bot| bots.bot(bot).is_some_and(|bot| !bot.archived));
        if let Some(bot) = lead {
            return Ok((RoomTargetKind::Bot, bot));
        }
        Ok(match item.map_err(stored)? {
            Some(item) if bots.bot(&item.bot_id).is_some_and(|bot| !bot.archived) => {
                (RoomTargetKind::Bot, item.bot_id)
            }
            _ => (RoomTargetKind::Assignment, id),
        })
    }

    pub(super) async fn room_target(
        &self,
        kind: RoomTargetKind,
        id: String,
        text: &str,
    ) -> HostResult<(RoomTarget, Option<BotAssignment>)> {
        let mut work = None;
        let name = match kind {
            RoomTargetKind::Bot => self
                .bots()
                .await?
                .bot(&id)
                .filter(|bot| !bot.archived)
                .map(|bot| bot.name.clone())
                .ok_or_else(|| HostError::state("This Bot is no longer available."))?,
            RoomTargetKind::Assignment => {
                if self.is_remote_work(&id).await? {
                    return Err(HostError::state(
                        "This cannot be done for work on another computer.",
                    ));
                }
                let item = self
                    .runtime_store
                    .bot_assignment(&id)
                    .await
                    .map_err(stored)?;
                // It has no Terminal, which is not the same as having finished.
                let external = item.as_ref().is_some_and(|item| {
                    use BotAssignmentState as State;
                    item.is_external()
                        && matches!(
                            item.state,
                            State::Preparing | State::Running | State::NeedsInput | State::Reported
                        )
                });
                if external {
                    return Err(HostError::state(
                        super::bot_external_work::NOT_FROM_THE_CHAT,
                    ));
                }
                let item = item.filter(can_be_told).ok_or_else(|| {
                    HostError::state("This worker has finished. Ask a Bot to start a new one.")
                })?;
                check_worker_text(text)?;
                work.insert(item).profile_name.clone()
            }
        };
        Ok((RoomTarget { kind, id, name }, work))
    }

    /// What the user does to a message concerns every Bot that got it.
    pub(super) async fn room_message_and_copies(&self, id: &str) -> HostResult<Vec<String>> {
        let copies = self
            .runtime_store
            .room_copies(&[id])
            .await
            .map_err(stored)?;
        let copies = copies.into_values().flatten().map(|copy| copy.id);
        Ok(std::iter::once(id.to_owned()).chain(copies).collect())
    }

    async fn change_room_message(
        &mut self,
        payload: &Value,
        event: RoomDeliveryEvent,
    ) -> HostResult<Value> {
        let request: OfMessage = parse(payload)?;
        let store = self.runtime_store.clone();
        let mut changed = false;
        for id in self.room_message_and_copies(&request.message_id).await? {
            let moved = store
                .change_room_delivery(&id, event.change().problem(None))
                .await;
            changed |= moved.map_err(stored)?;
            store.reopen_room_question(&id).await.map_err(stored)?;
        }
        let message = store
            .room_message(&request.message_id)
            .await
            .map_err(stored)?
            .ok_or_else(|| HostError::state("Message not found."))?;
        if !changed {
            return Err(HostError::state("The message is no longer in that state."));
        }
        self.notice_room(message.project_id.as_deref());
        self.look_at_rooms();
        self.show_message(&message).await
    }
}
