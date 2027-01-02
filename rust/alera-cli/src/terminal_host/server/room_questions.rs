//! Questions with choices: what a Bot or a worker asks, and what the user
//! chose. A Bot never waits for the answer, which starts its next turn.
use super::management_action_requests::action_error;
use super::management_bot_requests::CreateSession;
use super::room_requests::{check_text, stored};
use super::ServerActor;
use crate::management_bot_instructions::conversation_folder;
use crate::management_room_mcp::message_link;
use crate::terminal_host::host_error::{HostError, HostResult};
use alera_core::management_acp::ManagementProvider;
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
    pub(super) message_id: String,
    pub(super) question_id: String,
    /// The chosen positions of each question.
    pub(super) choices: Vec<Vec<usize>>,
    /// What the user wrote for a question. An older app sends none.
    #[serde(default)]
    pub(super) own: Vec<Option<String>>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct BotCreationDecision {
    question_id: String,
    message_id: String,
    approved: bool,
}

impl ServerActor {
    pub(super) async fn ask_user(
        &mut self,
        generation: &str,
        mut ask: RoomAsk,
    ) -> HostResult<Value> {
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
        self.fill_question_agent(&mut ask).await?;
        let bots = self.bots().await?;
        let bot = bots
            .bot(&room.bot_id)
            .ok_or_else(|| HostError::state("Bot not found"))?;
        if let Some(work) = &ask.waits_for {
            self.own_assignment(generation, work).await?;
        }
        let id = self
            .runtime_store
            .ask_the_user(room, &bot.name, &ask, Utc::now())
            .await
            .map_err(stored)?;
        if let Some(work) = &ask.waits_for {
            let set = self.runtime_store.set_question_waits_for(&id, work);
            set.await.map_err(stored)?;
        }
        self.announce_question(&id).await;
        self.notice_room(None);
        Ok(
            json!({"kind":"questionAsked","questionId":id,"link":message_link(&id),
            "note":"The user sees the question with its details now, and it answers the message of the user it came from. Do not repeat or explain it in words. When this turn has nothing else that is new, answer only with ALERA_OK, which is not shown. When the user asked something else as well, answer only that. The answer to the question arrives as the next message. What follows 'Other (typed by the user):' is in the user's own words."}),
        )
    }

    pub(super) async fn answer_room_question(
        &mut self,
        request: Answer,
    ) -> HostResult<RoomMessage> {
        let store = self.runtime_store.clone();
        if store
            .room_questions(&request.question_id)
            .await
            .map_err(stored)?
            .is_some_and(|asked| {
                asked
                    .confirm
                    .is_some_and(|confirm| confirm.bot_creation.is_some())
            })
        {
            return Err(HostError::state(
                "This Bot preview needs the confirmation control in a supported app.",
            ));
        }
        // An app that does not show the words must not agree to them.
        let sends = store
            .room_questions(&request.question_id)
            .await
            .map_err(stored)?
            .and_then(|asked| asked.agent)
            .is_some_and(|agent| agent.send.is_some());
        if sends && request.choices.iter().flatten().any(|choice| *choice == 0) {
            return Err(HostError::state(
                "This card sends words to an Agent. Use its send button in a current app.",
            ));
        }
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
        let elsewhere = store.remote_question(&request.question_id).await;
        if let Some((command, asked)) = elsewhere.map_err(stored)? {
            return self.answer_remote_question(&command, &asked, request).await;
        }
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

    pub(super) async fn resolve_bot_creation_question(
        &mut self,
        request: BotCreationDecision,
    ) -> HostResult<Value> {
        let store = self.runtime_store.clone();
        let asked = store
            .room_questions(&request.question_id)
            .await
            .map_err(stored)?
            .ok_or_else(|| HostError::state("Bot preview not found."))?;
        let proposal = asked
            .confirm
            .as_ref()
            .and_then(|confirm| confirm.bot_creation.as_ref())
            .cloned()
            .ok_or_else(|| HostError::state("Bot preview not found."))?;
        let question = store
            .room_message(&request.question_id)
            .await
            .map_err(stored)?
            .ok_or_else(|| HostError::state("Bot preview not found."))?;
        if question.author != RoomAuthor::Bot {
            return Err(HostError::unauthorized(
                "Only a Bot can own a Bot creation preview.",
            ));
        }
        let was_approved = asked
            .answers
            .as_ref()
            .and_then(|answers| answers.first())
            .is_some_and(|choices| choices.as_slice() == [0]);
        if request.approved && asked.open {
            let provider: ManagementProvider = serde_json::from_value(json!(&proposal.provider))
                .map_err(|_| HostError::state("The selected Agent is no longer valid."))?;
            self.validate_bot_creation_settings(
                provider,
                &proposal.home_session_id,
                proposal.model.as_deref(),
                proposal.effort.as_deref(),
            )
            .await?;
        }

        let text = if request.approved {
            format!("Bot \"{}\" was created.", proposal.name)
        } else {
            format!("Bot creation for \"{}\" was cancelled.", proposal.name)
        };
        let text = check_text(&request.message_id, &text)?;
        let project_id = question.project_id.clone();
        let kind = match question.author {
            RoomAuthor::Bot => RoomTargetKind::Bot,
            RoomAuthor::Worker => RoomTargetKind::Assignment,
            RoomAuthor::User => return Err(HostError::state("Bot preview not found.")),
        };
        let author = question.author_id.clone().unwrap_or_default();
        let (target, _) = self.room_target(kind, author, &text).await?;
        let (message, new) = store
            .answer_bot_creation_question(
                NewRoomMessage {
                    id: request.message_id,
                    project_id: question.project_id,
                    workspace_id: question.workspace_id,
                    text,
                    reply_to: Some(request.question_id),
                    target: Some(target),
                    ..Default::default()
                },
                request.approved,
                Utc::now(),
            )
            .await
            .map_err(stored)?;
        if new && request.approved {
            // The answer saved the Bot, whatever happens to its chat below.
            self.notice_lead().await;
        }

        let confirmed = store
            .room_questions(&question.id)
            .await
            .map_err(stored)?
            .and_then(|asked| asked.answers)
            .and_then(|answers| answers.first().cloned())
            .is_some_and(|choices| choices.as_slice() == [0]);
        let mut chat_ready = false;
        if confirmed && (asked.open || was_approved) {
            let provider: ManagementProvider = serde_json::from_value(json!(&proposal.provider))
                .map_err(|_| HostError::state("The selected Agent is no longer valid."))?;
            let create = CreateSession {
                bot_id: proposal.bot_id.clone(),
                management_session_id: proposal.home_session_id.clone(),
                provider: Some(provider),
                title: None,
            };
            chat_ready = true;
            if let Err(error) = self.create_bot_session(&create).await {
                tracing::warn!("confirmed Bot chat is not ready: {error}");
                chat_ready = false;
            }
        }
        self.notice_room(project_id.as_deref());
        if new {
            if let Err(error) = self.send_room_message_now(&message.id, true).await {
                tracing::warn!("Bot creation result waits for the lead: {error}");
            }
        }
        self.look_at_rooms();
        Ok(
            json!({"kind": if confirmed { "botCreated" } else { "botCreationCancelled" },
            "botId": proposal.bot_id, "questionId": question.id, "replayed": !new,
            "chatReady": chat_ready}),
        )
    }

    async fn validate_bot_creation_settings(
        &self,
        provider: ManagementProvider,
        session_id: &str,
        model: Option<&str>,
        effort: Option<&str>,
    ) -> HostResult<()> {
        let preferences = self
            .runtime_store
            .management_preferences()
            .await
            .map_err(stored)?
            .preferences;
        let configured = preferences
            .adapter_paths
            .get(&provider)
            .map(std::path::PathBuf::from);
        let ready = tokio::task::spawn_blocking(move || {
            crate::management_native::resolve_launch(provider, configured, None).is_some()
        })
        .await
        .map_err(|_| HostError::state("Agent availability could not be checked."))?;
        if !ready {
            return Err(HostError::state(
                "The selected Agent is no longer available on this computer.",
            ));
        }
        let option_folder = conversation_folder(&self.runtime_dir, session_id);
        let options = crate::management_agent::known_options::read(&option_folder, provider);
        if let Some(model) = model {
            let offered = options
                .iter()
                .find(|option| crate::management_agent::known_options::is_model(option))
                .is_some_and(|option| option.options.iter().any(|choice| choice.value == model));
            if !offered {
                return Err(HostError::state(
                    "The Agent's model is no longer available. Nothing was created.",
                ));
            }
        }
        if let Some(effort) = effort {
            let offered = options
                .iter()
                .find(|option| option.category == "thought_level")
                .is_some_and(|option| option.options.iter().any(|choice| choice.value == effort));
            if !offered {
                return Err(HostError::state(
                    "The Agent's thinking level is no longer available. Nothing was created.",
                ));
            }
        }
        Ok(())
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
