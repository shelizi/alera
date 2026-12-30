//! Questions with choices: what a Bot or a worker asks, and what the user
//! chose. A Bot never waits for the answer, which starts its next turn.
use super::management_action_requests::action_error;
use super::room_requests::{check_text, stored};
use super::ServerActor;
use crate::management_room_mcp::message_link;
use crate::terminal_host::host_error::{HostError, HostResult};
use alera_core::runtime::{
    BotAssignment, NewRoomMessage, RoomAsk, RoomAuthor, RoomMessage, RoomQuestion, RoomTargetKind,
};
use anyhow::Result;
use chrono::{DateTime, Utc};
use serde::Deserialize;
use serde_json::{json, Value};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Answer {
    message_id: String,
    question_id: String,
    /// The chosen positions of each question.
    choices: Vec<Vec<usize>>,
    /// What the user wrote for a question. An older app sends none.
    #[serde(default)]
    own: Vec<Option<String>>,
}

impl ServerActor {
    pub(super) async fn ask_user(&self, generation: &str, ask: RoomAsk) -> HostResult<Value> {
        let chat = self
            .management_agent
            .mcp_session_owner(generation)
            .map_err(action_error)?;
        let rooms = self.runtime_store.room_chats().await.map_err(stored)?;
        let room = rooms
            .iter()
            .find(|room| Some(&room.chat_id) == chat.as_ref());
        let room = room.ok_or_else(|| {
            HostError::state(
                "Only a chat of the group chat can show choices. Ask in your answer instead.",
            )
        })?;
        let bots = self.bots().await?;
        let bot = bots
            .bot(&room.bot_id)
            .ok_or_else(|| HostError::state("Bot not found"))?;
        let id = self
            .runtime_store
            .ask_the_user(room, &bot.name, &ask, Utc::now())
            .await
            .map_err(stored)?;
        self.announce_question(&id).await;
        self.notice_room(None);
        Ok(
            json!({"kind":"questionAsked","questionId":id,"link":message_link(&id),
            "note":"The user sees the choices now. End your turn without repeating them. The answer arrives as the next message. What follows 'Other (typed by the user):' is in the user's own words."}),
        )
    }

    pub(super) async fn answer_room_question(
        &mut self,
        request: Answer,
    ) -> HostResult<RoomMessage> {
        let store = self.runtime_store.clone();
        let closing = store.closing_agent(&request.question_id).await;
        if let Some(agent) = closing.map_err(stored)? {
            if !request.own.is_empty() {
                return Err(HostError::format("This question has fixed choices."));
            }
            let question = store.room_message(&request.question_id).await;
            let question = question
                .map_err(stored)?
                .ok_or_else(|| HostError::state("Question not found"))?;
            return self
                .answer_close_question(request.message_id, question, request.choices, agent)
                .await;
        }
        let peer_stop = store.peer_stop_question(&request.question_id).await;
        if let Some(peer_stop) = peer_stop.map_err(stored)? {
            if !request.own.is_empty() {
                return Err(HostError::format("This question has fixed choices."));
            }
            let question = store
                .room_message(&request.question_id)
                .await
                .map_err(stored)?
                .ok_or_else(|| HostError::state("Question not found"))?;
            return self
                .answer_peer_stop_question(request.message_id, question, request.choices, peer_stop)
                .await;
        }
        let text = store
            .room_answer_text(&request.question_id, &request.choices, &request.own)
            .await
            .map_err(stored)?;
        let text = check_text(&request.message_id, &text)?;
        let question = store
            .room_message(&request.question_id)
            .await
            .map_err(stored)?
            .ok_or_else(|| HostError::state("Question not found"))?;
        let kind = match question.author {
            RoomAuthor::Bot => RoomTargetKind::Bot,
            RoomAuthor::Worker => RoomTargetKind::Assignment,
            RoomAuthor::User => return Err(HostError::state("Question not found")),
        };
        let author = question.author_id.clone().unwrap_or_default();
        let (target, work) = self.room_target(kind, author, &text).await?;
        let in_terminal = work.is_some_and(|work| !work.is_of_a_bot());
        let (message, new) = store
            .answer_room_question(
                NewRoomMessage {
                    id: request.message_id,
                    project_id: question.project_id,
                    workspace_id: question.workspace_id,
                    text,
                    reply_to: Some(request.question_id),
                    target: Some(target),
                    ..Default::default()
                },
                &request.choices,
                &request.own,
                Utc::now(),
            )
            .await
            .map_err(stored)?;
        self.notice_room(message.project_id.as_deref());
        if in_terminal && new {
            // The question fills the Terminal, so it is closed before the
            // answer is written. If that fails the message stays and says so.
            match self.send_room_message_now(&message.id, true).await {
                Ok(sent) => return Ok(sent),
                Err(error) => tracing::warn!("an answer waits for its worker: {error}"),
            }
        }
        self.look_at_rooms();
        Ok(message)
    }

    async fn answer_peer_stop_question(
        &mut self,
        message_id: String,
        question: RoomMessage,
        choices: Vec<Vec<usize>>,
        peer_stop: alera_core::runtime::PeerStopQuestion,
    ) -> HostResult<RoomMessage> {
        let store = self.runtime_store.clone();
        let text = store
            .room_answer_text(&question.id, &choices, &[])
            .await
            .map_err(stored)?;
        let text = check_text(&message_id, &text)?;
        let stop_now = choices[0] == [0];
        let (message, new) = store
            .answer_room_question(
                NewRoomMessage {
                    id: message_id,
                    project_id: question.project_id,
                    workspace_id: question.workspace_id,
                    text,
                    reply_to: Some(question.id),
                    target: None,
                    ..Default::default()
                },
                &choices,
                &[],
                Utc::now(),
            )
            .await
            .map_err(stored)?;
        self.notice_room(None);
        if new && stop_now {
            self.stop_peer_work_ids(
                &peer_stop.assignment_ids,
                &peer_stop.runtime_id,
                &peer_stop.source_name,
            )
            .await;
        }
        Ok(message)
    }

    /// Also for a worker the user follows from its Terminal at the same time:
    /// whoever answers first closes the question.
    pub(super) async fn show_worker_question(
        &self,
        item: &BotAssignment,
        items: &[RoomQuestion],
        now: DateTime<Utc>,
    ) -> Result<()> {
        if self
            .runtime_store
            .post_worker_question(item, items, now)
            .await?
        {
            self.notice_room(Some(&item.project_id));
        }
        Ok(())
    }

    pub(super) async fn hide_worker_question(
        &self,
        item: &BotAssignment,
        now: DateTime<Utc>,
    ) -> Result<()> {
        if self
            .runtime_store
            .close_worker_question(&item.id, now)
            .await?
        {
            self.notice_room(Some(&item.project_id));
        }
        Ok(())
    }
}
