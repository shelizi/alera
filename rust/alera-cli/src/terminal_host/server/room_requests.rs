//! What the apps read and write in the group chat. A message may be about a
//! project, which an app can show alone. An empty project means none.
use super::ServerActor;
use crate::terminal_host::host_error::{HostError, HostResult};
use crate::terminal_host::protocol::event;
use alera_core::runtime::{
    BotAssignment, BotAssignmentState, NewRoomMessage, RoomAuthor, RoomDelivery, RoomMessage,
    RoomPage, RoomTarget, RoomTargetKind, MAX_ROOM_TEXT_BYTES,
};
use chrono::Utc;
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::HashSet;

const MAX_PAGE: i64 = 60;
/// What one verified instruction to an Agent may hold.
const MAX_WORKER_TEXT_BYTES: usize = 4096;

pub(super) fn is_room_request(method: &str) -> bool {
    matches!(
        method,
        "managementAgent.rooms"
            | "managementAgent.roomMessages"
            | "managementAgent.roomRelations"
            | "managementAgent.postRoomMessage"
            | "managementAgent.answerRoomQuestion"
            | "managementAgent.cancelRoomMessage"
            | "managementAgent.retryRoomMessage"
            | "managementAgent.startRoomWorker"
            | "managementAgent.sendRoomMessageNow"
            | "managementAgent.markRoomRead"
            | "managementAgent.setRoomLiveReplies"
            | "managementAgent.setRoomLead"
            | "managementAgent.saveRoomLead"
            | "managementAgent.roomLeadOptions"
            | "managementAgent.setRoomLeadOption"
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
    /// Only written down, even when there is a lead.
    #[serde(default)]
    note: bool,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct OfMessage {
    message_id: String,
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
struct Lead {
    /// Sent by apps from when each project had its own group.
    #[serde(rename = "projectId")]
    _project_id: Option<String>,
    bot_id: Option<String>,
}

/// An app sends an empty name when no project is meant.
fn named(project: &str) -> Option<&str> {
    Some(project).filter(|project| !project.is_empty())
}

fn parse<T: serde::de::DeserializeOwned>(payload: &Value) -> HostResult<T> {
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

/// Whether the worker can still be given another instruction.
pub(super) fn can_be_told(item: &BotAssignment) -> bool {
    use BotAssignmentState as State;
    item.session_id.is_some()
        && matches!(
            item.state,
            State::Running | State::NeedsInput | State::Reported | State::Stopped
        )
}

impl ServerActor {
    pub(super) fn notice_room(&self, project: Option<&str>) {
        self.notice_rooms(json!({"projectId":project}));
    }

    /// Without a project, anything may have changed.
    pub(super) fn notice_rooms(&self, payload: Value) {
        let changed = event("roomsChanged", payload);
        self.broadcast_authenticated_local(changed.clone());
        self.broadcast_authenticated_mobile(changed);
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
                let mut rooms = json!(store.room_summaries().await.map_err(stored)?);
                // A list shows one line of each room.
                for room in rooms.as_array_mut().into_iter().flatten() {
                    if let Some(text) = room["lastMessage"]["text"].as_str() {
                        room["lastMessage"]["text"] =
                            json!(text.chars().take(200).collect::<String>());
                    }
                }
                let mut room = json!(store.room_state().await.map_err(stored)?);
                room["workers"] = json!(self.work_in_room(&[], None).await?);
                room["start"] = self.room_start_choices(None).await?;
                room["lead"] = self.room_lead().await?;
                room["showsRelations"] = json!(true);
                if room["liveReplies"] == true {
                    room["live"] = json!(self.live_replies().await?);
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
                let work = self
                    .work_in_room(&messages, request.project_id.as_deref())
                    .await?;
                // Where each Bot answers, for a person who has to step in.
                let chats: Vec<Value> = store
                    .room_chats()
                    .await
                    .map_err(stored)?
                    .iter()
                    .filter(|chat| chat.project_id.is_none())
                    .map(|chat| {
                        json!({"projectId":request.project_id.as_deref().unwrap_or_default(),"botId":chat.bot_id,
                            "chatId":chat.chat_id})
                    })
                    .collect();
                let messages = self.with_quotes(&messages).await?;
                let mut page = json!({"messages":messages,"hasMore":more,"assignments":work,
                    "chats":chats});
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
                Ok(json!({"message":message}))
            }
            "managementAgent.answerRoomQuestion" => {
                let message = self.answer_room_question(parse(payload)?).await?;
                Ok(json!({"message":message}))
            }
            "managementAgent.startRoomWorker" => {
                let message = self.start_room_worker(parse(payload)?).await?;
                Ok(json!({"message":message}))
            }
            "managementAgent.sendRoomMessageNow" => {
                let request: OfMessage = parse(payload)?;
                let message = self.send_room_message_now(&request.message_id, false).await?;
                Ok(json!({"message":message}))
            }
            "managementAgent.cancelRoomMessage" => {
                self.change_room_message(payload, RoomDelivery::Queued, RoomDelivery::Cancelled)
                    .await
            }
            "managementAgent.retryRoomMessage" => {
                self.change_room_message(payload, RoomDelivery::Failed, RoomDelivery::Queued)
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
                self.notice_room(None);
                Ok(json!({"saved":true}))
            }
            "managementAgent.saveRoomLead" => self.save_room_lead(parse(payload)?).await,
            "managementAgent.roomLeadOptions" => self.room_lead_options(parse(payload)?).await,
            "managementAgent.setRoomLeadOption" => {
                self.set_room_lead_option(parse(payload)?).await
            }
            _ => Err(HostError::format("Unknown room request.")),
        }
    }

    /// The start of the message each one answers, which may be on another page.
    async fn with_quotes(&self, messages: &[RoomMessage]) -> HostResult<Vec<Value>> {
        let mut found = Vec::new();
        for message in messages {
            let mut value = json!(message);
            if let Some(answered) = &message.reply_to {
                let known = messages.iter().find(|other| other.id == *answered).cloned();
                let quoted = match known {
                    Some(known) => Some(known),
                    None => self
                        .runtime_store
                        .room_message(answered)
                        .await
                        .map_err(stored)?,
                };
                if let Some(quoted) = quoted {
                    let mut text = quoted.text;
                    // Not every event of a worker comes with words.
                    if let (true, Some(work)) = (text.trim().is_empty(), &quoted.assignment_id) {
                        let work = self.runtime_store.bot_assignment(work).await;
                        text = work.map_err(stored)?.map_or(text, |work| work.title);
                    }
                    value["quote"] = json!({"authorName":quoted.author_name,
                        "text":text.chars().take(200).collect::<String>()});
                }
            }
            let question = self.runtime_store.room_questions(&message.id).await;
            if let Some(question) = question.map_err(stored)? {
                value["question"] = json!(question);
            }
            found.push(value);
        }
        Ok(found)
    }

    /// The current state of the work these messages speak of, and of the
    /// workers that can be written to.
    async fn work_in_room(
        &self,
        messages: &[RoomMessage],
        project: Option<&str>,
    ) -> HostResult<Vec<Value>> {
        let named: HashSet<&str> = messages
            .iter()
            .flat_map(|message| {
                let told = message.target.as_ref();
                let told = told.filter(|target| target.kind == RoomTargetKind::Assignment);
                [
                    message.assignment_id.as_deref(),
                    told.map(|target| target.id.as_str()),
                ]
            })
            .flatten()
            .collect();
        let mut found = Vec::new();
        for id in &named {
            found.extend(
                self.runtime_store
                    .bot_assignment(id)
                    .await
                    .map_err(stored)?,
            );
        }
        let open = self
            .runtime_store
            .open_bot_assignments()
            .await
            .map_err(stored)?;
        found.extend(open.into_iter().filter(|item| {
            !named.contains(item.id.as_str())
                && project.is_none_or(|project| item.project_id == project)
                && can_be_told(item)
        }));
        found.sort_by_key(|item| std::cmp::Reverse(item.created_at));
        Ok(found
            .iter()
            .map(|item| {
                let reachable = self.can_reach(item);
                json!({"id":item.id,"botId":item.bot_id,"chatId":item.chat_id,"title":item.title,
                    "state":item.state,"projectId":item.project_id,"workspaceId":item.workspace_id,
                    "workspaceInstanceId":item.workspace_instance_id,"createdAt":item.created_at,
                    "workspaceName":item.workspace_name,"profileName":item.profile_name,
                    "agentType":item.agent_type,"tabId":item.tab_id,"sessionId":item.session_id,
                    "canBeTold":reachable,"activity":self.worker_activity(item)})
            })
            .collect())
    }

    /// What the Agent does right now, as its own status says. An Agent without
    /// status has none.
    fn worker_activity(&self, item: &BotAssignment) -> Value {
        let seen = item
            .session_id
            .as_deref()
            .filter(|_| self.can_reach(item))
            .and_then(|session| self.agent_presence.get(session));
        seen.map_or(Value::Null, |seen| {
            json!({"state":seen.state.as_str(),"since":seen.state_started_at})
        })
    }

    async fn post_room_message(&mut self, request: Post) -> HostResult<RoomMessage> {
        let text = check_text(&request.message_id, &request.text)?;
        let store = self.runtime_store.clone();
        let mut project = named(&request.project_id).map(str::to_owned);
        let mut workspace = request.workspace_id;
        if let Some(project) = &project {
            if store.find_project(project).await.map_err(stored)?.is_none() {
                return Err(HostError::state("Project not found."));
            }
        }
        if let Some(workspace) = &workspace {
            let known = store.find_workspace(workspace).await.map_err(stored)?;
            if !known.is_some_and(|known| Some(known.project_id) == project) {
                return Err(HostError::state("Workspace not found in this project."));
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
                let (target, work) = self.room_target(kind, id, &text).await?;
                // What a worker is told belongs to its work.
                if let Some(work) = work {
                    project = Some(work.project_id);
                    workspace = Some(work.workspace_id);
                }
                Some(target)
            }
            None => None,
        };
        let message = store
            .post_room_message(
                NewRoomMessage {
                    id: request.message_id,
                    project_id: project,
                    workspace_id: workspace,
                    text,
                    reply_to: request.reply_to,
                    target,
                },
                Utc::now(),
            )
            .await
            .map_err(stored)?;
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
            let author = answered.and_then(|message| Some((message.author, message.author_id?)));
            match author {
                Some((RoomAuthor::Bot, id)) => return Ok(Some((RoomTargetKind::Bot, id))),
                Some((RoomAuthor::Worker, id)) => {
                    return Ok(Some((RoomTargetKind::Assignment, id)))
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
                let item = self
                    .runtime_store
                    .bot_assignment(&id)
                    .await
                    .map_err(stored)?
                    .filter(can_be_told)
                    .ok_or_else(|| {
                        HostError::state("This worker has finished. Ask a Bot to start a new one.")
                    })?;
                if text.len() > MAX_WORKER_TEXT_BYTES {
                    return Err(HostError::format(
                        "A message to a worker can have 4096 bytes.",
                    ));
                }
                work.insert(item).profile_name.clone()
            }
        };
        Ok((RoomTarget { kind, id, name }, work))
    }

    async fn change_room_message(
        &mut self,
        payload: &Value,
        from: RoomDelivery,
        to: RoomDelivery,
    ) -> HostResult<Value> {
        let request: OfMessage = parse(payload)?;
        let store = self.runtime_store.clone();
        let changed = store
            .move_room_message(&request.message_id, from, to, None)
            .await
            .map_err(stored)?;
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
        Ok(json!({"message":message}))
    }
}
