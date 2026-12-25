//! What the apps read and write in the group chats of projects.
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
            | "managementAgent.postRoomMessage"
            | "managementAgent.cancelRoomMessage"
            | "managementAgent.retryRoomMessage"
            | "managementAgent.startRoomWorker"
            | "managementAgent.sendRoomMessageNow"
            | "managementAgent.markRoomRead"
            | "managementAgent.setRoomLead"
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
struct Lead {
    project_id: String,
    bot_id: Option<String>,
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
    pub(super) fn notice_room(&self, project: &str) {
        self.notice_rooms(json!({"projectId":project}));
    }

    /// Without a project, any room may have changed.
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
                Ok(json!({"rooms":rooms}))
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
                    .filter(|chat| {
                        request
                            .project_id
                            .as_ref()
                            .is_none_or(|project| *project == chat.project_id)
                    })
                    .map(|chat| {
                        json!({"projectId":chat.project_id,"botId":chat.bot_id,
                            "chatId":chat.chat_id})
                    })
                    .collect();
                let mut page = json!({"messages":messages,"hasMore":more,"assignments":work,
                    "chats":chats});
                if let (Some(project), None) = (&request.project_id, request.before_sequence) {
                    page["start"] = self.room_start_choices(project).await?;
                }
                Ok(page)
            }
            "managementAgent.postRoomMessage" => {
                let message = self.post_room_message(parse(payload)?).await?;
                Ok(json!({"message":message}))
            }
            "managementAgent.startRoomWorker" => {
                let message = self.start_room_worker(parse(payload)?).await?;
                Ok(json!({"message":message}))
            }
            "managementAgent.sendRoomMessageNow" => {
                let request: OfMessage = parse(payload)?;
                let message = self.send_room_message_now(&request.message_id).await?;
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
                store
                    .mark_room_read(&request.project_id, request.sequence)
                    .await
                    .map_err(stored)?;
                self.notice_room(&request.project_id);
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
                    .set_room_lead(&request.project_id, request.bot_id.as_deref())
                    .await
                    .map_err(stored)?;
                self.notice_room(&request.project_id);
                Ok(json!({"saved":true}))
            }
            _ => Err(HostError::format("Unknown room request.")),
        }
    }

    /// The current state of the work these messages speak of, and of the
    /// workers of the room that can be written to.
    async fn work_in_room(
        &self,
        messages: &[RoomMessage],
        project: Option<&str>,
    ) -> HostResult<Vec<Value>> {
        let named: HashSet<&str> = messages
            .iter()
            .filter_map(|message| message.assignment_id.as_deref())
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
                let live = item
                    .session_id
                    .as_deref()
                    .and_then(|id| self.sessions.get(id));
                let reachable = can_be_told(item)
                    && live.is_some_and(|live| {
                        live.running() && Some(live.instance_id()) == item.session_instance
                    });
                json!({"id":item.id,"botId":item.bot_id,"chatId":item.chat_id,"title":item.title,
                    "state":item.state,"projectId":item.project_id,"workspaceId":item.workspace_id,
                    "workspaceInstanceId":item.workspace_instance_id,"createdAt":item.created_at,
                    "workspaceName":item.workspace_name,"profileName":item.profile_name,
                    "agentType":item.agent_type,"tabId":item.tab_id,"sessionId":item.session_id,
                    "canBeTold":reachable})
            })
            .collect())
    }

    async fn post_room_message(&mut self, request: Post) -> HostResult<RoomMessage> {
        let text = check_text(&request.message_id, &request.text)?;
        let store = self.runtime_store.clone();
        if store
            .find_project(&request.project_id)
            .await
            .map_err(stored)?
            .is_none()
        {
            return Err(HostError::state("Project not found."));
        }
        if let Some(workspace) = &request.workspace_id {
            let known = store.find_workspace(workspace).await.map_err(stored)?;
            if !known.is_some_and(|known| known.project_id == request.project_id) {
                return Err(HostError::state("Workspace not found in this project."));
            }
        }
        let target = match request.target {
            Some(target) => Some((target.kind, target.id)),
            None => {
                self.implied_target(&request.project_id, request.reply_to.as_deref())
                    .await?
            }
        };
        let target = match target {
            Some((kind, id)) => Some(
                self.room_target(kind, id, &request.project_id, &text)
                    .await?,
            ),
            None => None,
        };
        let message = store
            .post_room_message(
                NewRoomMessage {
                    id: request.message_id,
                    project_id: request.project_id,
                    workspace_id: request.workspace_id,
                    text,
                    reply_to: request.reply_to,
                    target,
                },
                Utc::now(),
            )
            .await
            .map_err(stored)?;
        self.notice_room(&message.project_id);
        self.look_at_rooms();
        Ok(message)
    }

    /// An answer goes to whoever is answered. Anything else that names nobody
    /// goes to the lead, or is only a note.
    async fn implied_target(
        &self,
        project: &str,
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
        let Some(lead) = self
            .runtime_store
            .room_lead(project)
            .await
            .map_err(stored)?
        else {
            return Ok(None);
        };
        let active = self
            .bots()
            .await?
            .bot(&lead)
            .is_some_and(|bot| !bot.archived);
        Ok(active.then_some((RoomTargetKind::Bot, lead)))
    }

    async fn room_target(
        &self,
        kind: RoomTargetKind,
        id: String,
        project: &str,
        text: &str,
    ) -> HostResult<RoomTarget> {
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
                    .filter(|item| item.project_id == project && can_be_told(item))
                    .ok_or_else(|| {
                        HostError::state("This worker has finished. Ask a Bot to start a new one.")
                    })?;
                if text.len() > MAX_WORKER_TEXT_BYTES {
                    return Err(HostError::format(
                        "A message to a worker can have 4096 bytes.",
                    ));
                }
                item.profile_name
            }
        };
        Ok(RoomTarget { kind, id, name })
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
        self.notice_room(&message.project_id);
        self.look_at_rooms();
        Ok(json!({"message":message}))
    }
}
