//! What waits for the user in the group chat: questions with choices, and
//! Bots that ask for an approval. A question can end without an answer. An
//! approval cannot, because only the user decides about it.
use super::room_outline::one_line;
use super::room_requests::{check_text, stored};
use super::ServerActor;
use crate::management_room_mcp::{message_link, MESSAGE_LINK};
use crate::terminal_host::host_error::{HostError, HostResult};
use alera_core::runtime::{
    BotAssignment, NewRoomMessage, RoomAuthor, RoomMessage, RoomQuestionEnd, RoomQuestionEnded,
    RoomTargetKind, MAX_WITHDRAW_REASON_CHARS,
};
use anyhow::Result;
use chrono::Utc;
use serde::Deserialize;
use serde_json::{json, Value};

const MAX_WAITING: i64 = 50;
const MAX_TOLD: i64 = 10;
const MAX_QUESTION_CHARS: usize = 160;
const MAX_TITLE_CHARS: usize = 300;
const GONE: &str = "Question not found";
const CLOSED: &str = "The question is no longer open";

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct NotNeeded {
    /// Of the message that tells a Bot at work to go on.
    message_id: String,
    question_id: String,
    /// Its words, in the language of the user.
    text: String,
}

/// What a Bot reads about its questions before a message.
#[derive(Default)]
pub(super) struct QuestionNote {
    pub text: String,
    /// The ended ones, to remember once the Bot has it.
    pub told: Vec<String>,
}

impl ServerActor {
    /// The questions with their choices, so they can be answered in a list.
    pub(super) async fn waiting_questions(&self) -> HostResult<Vec<Value>> {
        let open = self.runtime_store.waiting_room_questions(MAX_WAITING).await;
        let open = open.map_err(stored)?;
        if open.is_empty() {
            return Ok(Vec::new());
        }
        let mut shown = self.with_quotes(&open).await?;
        // Its questions hold the same words.
        for (value, message) in shown.iter_mut().zip(&open) {
            let said = alera_core::chat_card::words(&message.text);
            value["text"] = json!(one_line(&said, MAX_TITLE_CHARS));
        }
        Ok(shown)
    }

    /// Bots that cannot go on until the user approves something. Their own
    /// chats show it in full and take the answer.
    pub(super) async fn waiting_bots(&self) -> HostResult<Vec<Value>> {
        let chats = self.runtime_store.room_chats().await.map_err(stored)?;
        let mut waiting = Vec::new();
        let mut names = None;
        for chat in chats {
            let Some(live) = self.management_agent.named_status(&chat.chat_id) else {
                continue;
            };
            let rows = |key: &str| live[key].as_array().cloned().unwrap_or_default();
            let approvals = rows("permissions").into_iter();
            let approvals = approvals.filter(|row| row["submitted"] != true).map(|row| {
                let call = &row["review"]["toolCall"];
                let title = call["title"].as_str().or_else(|| call["kind"].as_str());
                let title = title.map(|title| one_line(title, MAX_TITLE_CHARS));
                (row["key"].clone(), "approval", title)
            });
            let proposals = rows("actions").into_iter();
            let proposals = proposals.filter(|row| row["status"] == "pendingApproval");
            let proposals = proposals.map(|row| (row["actionId"].clone(), "proposal", None));
            let found: Vec<_> = approvals.chain(proposals).collect();
            if found.is_empty() {
                continue;
            }
            let bots = match names.take() {
                Some(known) => known,
                None => self.bots().await?,
            };
            let name = bots.bot(&chat.bot_id).map(|bot| bot.name.clone());
            names = Some(bots);
            for (id, kind, title) in found {
                let id = id.as_str().unwrap_or_default();
                waiting.push(json!({"id":format!("{}:{id}", chat.chat_id),"kind":kind,
                    "botId":chat.bot_id,"botName":name,"chatId":chat.chat_id,"title":title}));
            }
        }
        Ok(waiting)
    }

    /// Announces what differs from the last look. Whether somebody has to look
    /// again although nothing else goes on, because a proposal expires.
    pub(super) async fn show_waiting_bots(&mut self) -> bool {
        let Ok(waiting) = self.waiting_bots().await else {
            return false;
        };
        let any = !waiting.is_empty();
        if self.rooms.waiting != waiting {
            self.rooms.waiting = waiting;
            self.notice_room(None);
        }
        any
    }

    async fn question_message(&self, id: &str) -> HostResult<(RoomMessage, Option<BotAssignment>)> {
        let store = &self.runtime_store;
        let message = store.room_message(id).await.map_err(stored)?;
        let message = message.ok_or_else(|| HostError::state(GONE))?;
        let asked = store.room_questions(id).await.map_err(stored)?;
        if !asked.ok_or_else(|| HostError::state(GONE))?.open {
            return Err(HostError::state(CLOSED));
        }
        let work = match (&message.author, &message.assignment_id) {
            (RoomAuthor::Worker, Some(work)) => store.bot_assignment(work).await.map_err(stored)?,
            _ => None,
        };
        Ok((message, work.filter(super::room_requests::can_be_told)))
    }

    async fn end_question(
        &self,
        message: &RoomMessage,
        ended: RoomQuestionEnded,
    ) -> HostResult<()> {
        let store = &self.runtime_store;
        let done = store.end_room_question(&message.id, &ended, Utc::now());
        if !done.await.map_err(stored)? {
            return Err(HostError::state(CLOSED));
        }
        self.notice_room(message.project_id.as_deref());
        Ok(())
    }

    /// The user does not want to decide it. A Bot hears of it with its next
    /// message. One that stopped its work for the answer is told at once.
    pub(super) async fn dismiss_question(&mut self, request: NotNeeded) -> HostResult<Value> {
        let text = check_text(&request.message_id, &request.text)?;
        let (question, work) = self.question_message(&request.question_id).await?;
        if self
            .runtime_store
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
        let work = match work {
            Some(work) if !work.is_of_a_bot() => {
                return Err(HostError::state(
                    "The Agent still shows this question in its Terminal. Answer it there or here.",
                ));
            }
            work => work,
        };
        let target = match work {
            Some(work) => Some(
                self.room_target(RoomTargetKind::Assignment, work.id, &text)
                    .await?
                    .0,
            ),
            None => None,
        };
        let ended = RoomQuestionEnded {
            how: RoomQuestionEnd::NotNeeded,
            reason: None,
            by: None,
        };
        self.end_question(&question, ended).await?;
        if target.is_some() {
            let new = NewRoomMessage {
                id: request.message_id,
                project_id: question.project_id,
                workspace_id: question.workspace_id,
                text,
                reply_to: Some(question.id),
                target,
                ..Default::default()
            };
            let store = &self.runtime_store;
            let posted = store.post_room_message(new, Utc::now()).await;
            let posted = posted.map_err(stored)?;
            self.notice_room(posted.project_id.as_deref());
            self.look_at_rooms();
        }
        Ok(json!({"closed":true}))
    }

    /// A Bot takes back what it asked, and the lead also what other Bots did.
    pub(super) async fn withdraw_question(
        &self,
        generation: &str,
        question: &str,
        reason: &str,
    ) -> HostResult<Value> {
        let bot = self.calling_bot(generation).await?;
        let state = self.runtime_store.room_state().await.map_err(stored)?;
        let leads = state.lead_bot_id.as_deref() == Some(&bot);
        let id = question.strip_prefix(MESSAGE_LINK).unwrap_or(question);
        let reason = one_line(reason, MAX_WITHDRAW_REASON_CHARS);
        if reason.is_empty() {
            return Err(HostError::format("Say why the question is out of date."));
        }
        let (message, work) = self.question_message(id).await?;
        let own = match (&message.author, &work) {
            (RoomAuthor::Bot, _) => message.author_id.as_deref() == Some(&bot),
            (_, Some(work)) => work.worker_bot_id.as_deref() == Some(&bot),
            _ => false,
        };
        if !own && !leads {
            return Err(HostError::state(
                "Only the lead can withdraw what others asked.",
            ));
        }
        match &work {
            Some(work) if !work.is_of_a_bot() => {
                return Err(HostError::state("An Agent shows this question in its Terminal and waits for it, so it cannot be withdrawn. Only the user answers it."));
            }
            Some(_) if !own => {
                return Err(HostError::state("A Bot waits for this answer to go on with its work. Tell it what to do with alera.message_worker, which closes the question."));
            }
            _ => {}
        }
        let bots = self.bots().await?;
        let by = bots.bot(&bot).map(|bot| bot.name.clone());
        let ended = RoomQuestionEnded {
            how: RoomQuestionEnd::Withdrawn,
            reason: Some(reason),
            by,
        };
        self.end_question(&message, ended).await?;
        if own {
            let told = [message.id.clone()];
            let marked = self
                .runtime_store
                .mark_question_ends_told(&told, Utc::now());
            marked.await.map_err(stored)?;
        }
        Ok(
            json!({"kind":"questionWithdrawn","link":message_link(&message.id),
            "note":"The card stays in the group chat with your reason, and nobody can answer it any more."}),
        )
    }

    /// What the Bot asked and the user did not answer, and what was closed
    /// without an answer since it was last told. The lead sees what all asked.
    pub(super) async fn question_note(&self, bot: &str) -> Result<QuestionNote> {
        let store = &self.runtime_store;
        let leads = store.room_state().await?.lead_bot_id.as_deref() == Some(bot);
        let all = (!leads).then_some(bot);
        let open = store.open_room_questions(all, MAX_TOLD).await?;
        let mut note = QuestionNote::default();
        if !open.is_empty() {
            note.text.push_str("\nThese questions still wait for the user. When the message below settles one, or one is out of date, withdraw it with alera.withdraw_question:\n");
        }
        for message in open.iter().rev() {
            let by = match message.author_id.as_deref() == Some(bot) {
                true => String::new(),
                false => format!(" | asked by {}", one_line(&message.author_name, 80)),
            };
            note.text.push_str(&format!(
                "- \"{}\" | {}{by}\n",
                one_line(&message.text, MAX_QUESTION_CHARS),
                message_link(&message.id)
            ));
        }
        let ended = store.untold_question_ends(bot, MAX_TOLD).await?;
        if !ended.is_empty() {
            note.text.push_str(
                "\nThese questions of yours were closed without an answer. Do not ask them again:\n",
            );
        }
        for (message, ended) in ended {
            let why = match (ended.how, ended.reason) {
                (RoomQuestionEnd::NotNeeded, _) => {
                    "the user marked it as not needed, which is no agreement".to_owned()
                }
                (RoomQuestionEnd::Terminal, words) => format!(
                    "the user did it in the Terminal of that work, which agrees to nothing else{}",
                    words.map_or_else(String::new, |words| format!(
                        "; typed there: {}",
                        one_line(&words, MAX_WITHDRAW_REASON_CHARS)
                    ))
                ),
                (_, reason) => format!(
                    "withdrawn by {}: {}",
                    one_line(ended.by.as_deref().unwrap_or("the lead"), 80),
                    one_line(&reason.unwrap_or_default(), MAX_WITHDRAW_REASON_CHARS)
                ),
            };
            note.text.push_str(&format!(
                "- \"{}\" | {} | {why}\n",
                one_line(&message.text, MAX_QUESTION_CHARS),
                message_link(&message.id)
            ));
            note.told.push(message.id);
        }
        Ok(note)
    }
}

#[cfg(test)]
#[path = "room_waiting_tests.rs"]
mod tests;
