//! What a message of the group chat refers to. A Bot refers to another message
//! with a link, and gets the link of each work and question it speaks of.
use super::room_page::start_of;
use super::room_requests::stored;
use super::ServerActor;
use crate::management_room_mcp::{linked_messages, message_link};
use crate::terminal_host::host_error::HostResult;
use alera_core::runtime::{
    without_question_details, BotAssignmentState, RoomAuthor, RoomMessage, USER_ASSIGNMENTS,
};
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};

const MAX_START: usize = 80;
const MAX_QUESTIONS: i64 = 20;

fn links(message: &RoomMessage) -> Vec<&str> {
    // The user writes plain text.
    match message.author {
        RoomAuthor::User => Vec::new(),
        _ => linked_messages(&message.text),
    }
}

impl ServerActor {
    /// By message, what the apps show at its links: who wrote the other
    /// message, how it begins and whether it waits for the user. One that is
    /// not stored any more is `gone`.
    pub(super) async fn citations_in(
        &self,
        messages: &[RoomMessage],
    ) -> HostResult<HashMap<String, Vec<Value>>> {
        let wanted: HashSet<&str> = messages.iter().flat_map(links).collect();
        if wanted.is_empty() {
            return Ok(HashMap::new());
        }
        let wanted: Vec<&str> = wanted.into_iter().collect();
        let store = &self.runtime_store;
        let found = store.room_messages_named(&wanted).await.map_err(stored)?;
        let questions = store.room_questions_of(&wanted).await.map_err(stored)?;
        let work: Vec<&str> = found
            .values()
            .filter_map(|message| message.assignment_id.as_deref())
            .collect();
        let reports = store.latest_room_reports(&work).await.map_err(stored)?;
        let work = store.bot_assignments_named(&work).await.map_err(stored)?;
        let checks = self.checks_of(work.values()).await?;
        let show = |id: &str| {
            let Some(message) = found.get(id) else {
                return json!({"messageId":id,"state":"gone"});
            };
            let item = message.assignment_id.as_deref().and_then(|id| work.get(id));
            let state = if questions.get(id).is_some_and(|question| question.open) {
                Some("asks")
            } else {
                item.filter(|item| {
                    item.state == BotAssignmentState::Reported
                        && reports.get(&item.id).is_some_and(|report| report == id)
                })
                // What waits for a button, see `lead_check`.
                .map(|item| {
                    match checks
                        .get(&item.id)
                        .map_or(item.bot_id == USER_ASSIGNMENTS, |check| check.0 == "open")
                    {
                        true => "reported",
                        false => "checking",
                    }
                })
            };
            // The title says more than how a report begins.
            let text = item
                .filter(|_| message.event.is_some())
                .map(|item| item.title.as_str());
            let details = questions.get(id).and_then(|asked| asked.details.as_deref());
            let text = text.unwrap_or_else(|| without_question_details(&message.text, details));
            json!({"messageId":id,"state":state,"authorName":message.author_name,
                "text":start_of(text.trim(), MAX_START)})
        };
        Ok(messages
            .iter()
            .map(|message| (message, links(message)))
            .filter(|(_, links)| !links.is_empty())
            .map(|(message, links)| (message.id.clone(), links.into_iter().map(show).collect()))
            .collect())
    }

    /// What a Bot refers to one work with. None when the group chat shows
    /// nothing of it.
    pub(super) async fn link_of_work(&self, id: &str) -> HostResult<Option<String>> {
        let mut links = self.links_of_work(&[id]).await?;
        Ok(links.remove(id))
    }

    pub(super) async fn links_of_work(&self, ids: &[&str]) -> HostResult<HashMap<String, String>> {
        let found = self.runtime_store.room_messages_of_work(ids).await;
        let found = found.map_err(stored)?.into_iter();
        Ok(found
            .map(|(id, message)| (id, message_link(&message)))
            .collect())
    }

    /// The questions of a Bot that still wait for the user, or of all Bots for
    /// the lead.
    pub(super) async fn asked_by(&self, bot: &str) -> HostResult<Vec<Value>> {
        let state = self.runtime_store.room_state().await.map_err(stored)?;
        let leads = state.lead_bot_id.as_deref() == Some(bot);
        let asked = self
            .runtime_store
            .open_room_questions((!leads).then_some(bot), MAX_QUESTIONS)
            .await
            .map_err(stored)?;
        Ok(asked
            .iter()
            .map(|message| {
                json!({"link":message_link(&message.id),"question":start_of(&message.text, 300),
                    "askedAt":message.created_at,"askedBy":message.author_name})
            })
            .collect())
    }
}

#[cfg(test)]
#[path = "room_citations_tests.rs"]
mod room_citations_tests;
