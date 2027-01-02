//! A question of the group chat that points to an Agent in a Terminal. The Host
//! names that Agent when it is asked, marks it while the question is open, and
//! writes the words of the card only when the user presses its button in an
//! app. No tool of a Bot or an Agent reaches that press.
use alera_core::runtime::{
    BotAssignmentState, FollowedActivity, NewRoomMessage, RoomAsk, RoomAuthor, RoomSendState,
    RoomTargetKind, USER_ASSIGNMENTS,
};
use chrono::Utc;
use serde::Deserialize;
use serde_json::{json, Value};

use super::agent_title_state::AgentTitleState;
use super::client_delivery::LocalClientRole;
use super::room_requests::{check_text, stored};
use super::terminal_startup_commands::terminal_session_id;
use super::workspace_tab_requests::WorkspaceTabStoreHandler;
use super::ClientKind;
use super::ServerActor;
use crate::terminal_host::host_error::{HostError, HostResult};

pub(super) const METHOD: &str = "sendQuestionToAgent";
/// Marks the completion of a write as one of a question card.
pub(super) const QUESTION_GENERATION: &str = "question-send";

const NOT_RUNNING: &str = "Its Terminal is not running. Open it, then press again.";
const NOT_KNOWN: &str =
    "Alera cannot tell that an Agent waits for words in this Terminal. Open it to look.";
const SHOWS_SCREEN: &str = "The Agent shows a question, permission, trust or sign-in screen, where nothing is typed for you. Open its Terminal.";
const BUSY: &str = "Something else is being typed into this Terminal. Press again in a moment.";

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Press {
    message_id: String,
    question_id: String,
    /// What the card showed. Only exactly this is sent.
    tab_id: String,
    text: String,
}

impl ServerActor {
    /// Names the Agent of a new question from what the Host knows.
    pub(super) async fn fill_question_agent(&mut self, ask: &mut RoomAsk) -> HostResult<()> {
        let Some(agent) = ask.agent.as_mut() else {
            return Ok(());
        };
        self.management_workspace_target(&agent.workspace_id)
            .await?;
        let workspace = self.runtime_store.find_workspace(&agent.workspace_id).await;
        let workspace = workspace
            .map_err(stored)?
            .ok_or_else(|| HostError::state("Registered workspace not found."))?;
        let tab = WorkspaceTabStoreHandler::new(&self.runtime_store)
            .find(&agent.tab_id)
            .await?
            .filter(|tab| tab.kind == "terminal" && tab.workspace_id == workspace.id)
            .ok_or_else(|| {
                HostError::state(
                    "This Terminal does not exist. Use the exact values from alera.list_tabs or alera.list_agents.",
                )
            })?;
        let projects = self.runtime_store.list_projects().await.map_err(stored)?;
        agent.project_name = projects
            .into_iter()
            .find(|project| project.id == workspace.project_id)
            .map(|project| project.name)
            .unwrap_or_default();
        agent.project_id = workspace.project_id;
        agent.workspace_name = workspace.name;
        agent.title = tab.title.clone();
        agent.agent_type = self
            .agent_presence
            .agent_type(&terminal_session_id(&tab))
            .map(str::to_owned);
        agent.sent = None;
        Ok(())
    }

    /// Reads which Agents an open question points to, and tells the apps when
    /// that changed.
    pub(super) async fn look_at_question_tabs(&mut self) {
        match self.runtime_store.open_question_tabs().await {
            Ok(tabs) => {
                let tabs = tabs.into_iter().collect();
                if self.rooms.question_tabs != tabs {
                    self.rooms.question_tabs = tabs;
                    self.broadcast_agent_presence_changed();
                }
            }
            Err(error) => tracing::warn!("Agents with open questions were not read: {error}"),
        }
    }

    /// A paired phone or browser, or a desktop app. A program that only holds
    /// the local token, such as one an Agent started, is neither. Whether a
    /// local program is a desktop app can be told on Windows alone.
    fn may_press(&self, client_id: u64) -> HostResult<String> {
        self.require_auth(client_id)?;
        let client = self.clients.get(&client_id);
        match client {
            Some(client) if client.kind == ClientKind::Mobile => Ok(client
                .mobile_device_name
                .clone()
                .unwrap_or_else(|| "A paired device".to_owned())),
            Some(client)
                if client.local_role == LocalClientRole::App
                    && (cfg!(not(windows)) || self.rooms.typed.desktops.contains(&client_id)) =>
            {
                Ok("This computer".to_owned())
            }
            _ => Err(HostError::unauthorized(
                "Only the user can send this, in an Alera app.",
            )),
        }
    }

    /// The Terminal of that tab, while words typed there reach its Agent.
    async fn agent_takes_words(&self, tab_id: &str, workspace_id: &str) -> HostResult<String> {
        let tab = WorkspaceTabStoreHandler::new(&self.runtime_store)
            .find(tab_id)
            .await?
            .filter(|tab| tab.kind == "terminal" && tab.workspace_id == workspace_id)
            .ok_or_else(|| HostError::state("This Terminal was closed."))?;
        let session = terminal_session_id(&tab);
        if !self
            .sessions
            .get(&session)
            .is_some_and(|live| live.running())
        {
            return Err(HostError::state(NOT_RUNNING));
        }
        if !self.is_ready_again(&session) || self.may_be_a_plain_shell(&session) {
            return Err(HostError::state(NOT_KNOWN));
        }
        self.verify_global_agent_control_target(
            &session,
            &json!({"expectedWorkspaceId":workspace_id,"expectedTabId":tab_id}),
        )
        .map_err(|_| HostError::state(NOT_KNOWN))?;
        if self.agent_presence.asks_the_user(&session)
            || !self.session_screen_safe_to_resume(&session)
            || self.agy_exit_confirm_showing(&session)
        {
            return Err(HostError::state(SHOWS_SCREEN));
        }
        if self.phone_is_writing(&session) || self.is_being_typed_into(&session) {
            return Err(HostError::state(BUSY));
        }
        Ok(session)
    }

    /// Sends the words of a card, once. Nothing is stored while the Agent cannot
    /// take them, so the card stays and can be pressed again.
    pub(super) async fn send_question_to_agent(
        &mut self,
        client_id: u64,
        payload: &Value,
    ) -> HostResult<Value> {
        let by = self.may_press(client_id)?;
        let press: Press = serde_json::from_value(payload.clone())
            .map_err(|_| HostError::format("Invalid room request field."))?;
        let store = self.runtime_store.clone();
        let gone = || HostError::state("Question not found");
        let asked = store.room_questions(&press.question_id).await;
        let asked = asked.map_err(stored)?.ok_or_else(gone)?;
        let agent = asked.agent.as_ref().ok_or_else(gone)?;
        let words = agent.send.clone().ok_or_else(gone)?;
        if press.tab_id != agent.tab_id || press.text != words {
            return Err(HostError::state(
                "This card does not send those words there. Read it again.",
            ));
        }
        let session = match asked.open {
            true => Some(
                self.agent_takes_words(&agent.tab_id, &agent.workspace_id)
                    .await?,
            ),
            false => None,
        };
        let question = store.room_message(&press.question_id).await;
        let question = question.map_err(stored)?.ok_or_else(gone)?;
        if question.author != RoomAuthor::Bot {
            return Err(gone());
        }
        let choices = [vec![0]];
        let text = store
            .room_answer_text(&press.question_id, &choices, &[])
            .await
            .map_err(stored)?;
        let text = check_text(&press.message_id, &text)?;
        let author = question.author_id.clone().unwrap_or_default();
        let asker = author.clone();
        let (target, _) = self.room_target(RoomTargetKind::Bot, author, &text).await?;
        let (message, first) = store
            .agree_to_send(
                NewRoomMessage {
                    id: press.message_id,
                    project_id: question.project_id,
                    workspace_id: question.workspace_id,
                    text,
                    reply_to: Some(press.question_id.clone()),
                    target: Some(target),
                    ..Default::default()
                },
                &by,
                Utc::now(),
            )
            .await
            .map_err(stored)?;
        if let Some(session) = session.filter(|_| first) {
            let queued =
                self.queue_agent_text(QUESTION_GENERATION, &session, &press.question_id, &words);
            match queued {
                // Before the Agent can say anything about them.
                Ok(()) => {
                    let followed = self
                        .hear_of_next_turn(&asker, &agent.workspace_id, &agent.tab_id, &session)
                        .await;
                    if let Err(error) = followed {
                        tracing::warn!("the Bot will not hear what the Agent answers: {error}");
                    }
                }
                Err(error) => {
                    self.finish_question_write(&press.question_id, Some(error.to_string()))
                        .await;
                }
            }
        }
        self.notice_room(message.project_id.as_deref());
        self.look_at_rooms();
        self.show_message(&message).await
    }

    /// The next turn of the Agent is news for the Bot that asked, as after
    /// alera.message_worker. Work that runs, waits to be checked or was
    /// accepted already tells its Bot. Any other Agent is followed from now on.
    async fn hear_of_next_turn(
        &self,
        bot: &str,
        workspace_id: &str,
        tab_id: &str,
        session: &str,
    ) -> HostResult<()> {
        let tab = self.runtime_store.find_workspace_tab(tab_id).await;
        let conversation = tab
            .map_err(stored)?
            .and_then(|tab| AgentTitleState::read(&tab))
            .map(|state| state.conversation_id);
        let item = self.bot_worker(session).await.map_err(stored)?;
        let told = item.is_some_and(|item| {
            let ended = matches!(
                item.state,
                BotAssignmentState::Failed | BotAssignmentState::Lost
            );
            // Another conversation in the same Terminal is other work.
            let other = item
                .conversation_id
                .zip(conversation)
                .is_some_and(|(known, now)| known != now);
            item.bot_id != USER_ASSIGNMENTS && !ended && !other
        });
        if told {
            return Ok(());
        }
        let chats = self.runtime_store.room_chats().await.map_err(stored)?;
        let chat = chats
            .into_iter()
            .find(|chat| chat.project_id.is_none() && chat.bot_id == bot)
            .ok_or_else(|| HostError::state("Bot not found"))?;
        self.follow_terminal_with_activity(
            (chat.bot_id, chat.chat_id),
            workspace_id,
            tab_id,
            session,
            None,
            Some(FollowedActivity::Working),
        )
        .await?;
        Ok(())
    }

    pub(super) async fn finish_question_write(&mut self, question: &str, error: Option<String>) {
        let state = match error {
            Some(_) => RoomSendState::Failed,
            None => RoomSendState::Sent,
        };
        match self
            .runtime_store
            .finish_question_send(question, state, error.as_deref())
            .await
        {
            Ok(true) => self.notice_room(None),
            Ok(false) => {}
            Err(error) => tracing::warn!("what became of sent words was not stored: {error}"),
        }
    }
}

#[cfg(test)]
#[path = "question_agents_tests.rs"]
mod question_agents_tests;
