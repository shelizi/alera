//! The user has a conversation handed over to the lead of the group chat. What
//! the user wrote is taken from the conversation here and never from its
//! Agent, which only adds a summary that nobody checked.
use super::handed_over_chat::without_secrets;
use super::management_action_requests::action_error;
use super::room_lead::agent_name;
use super::room_requests::stored;
use super::ServerActor;
use crate::management_handoff_mcp::HandToLead;
use crate::management_room_mcp::message_link;
use crate::terminal_host::host_error::{HostError, HostResult};
use alera_core::runtime::{RoomAuthor, RoomHandoff, RoomTarget, RoomTargetKind};
use chrono::Utc;
use serde_json::{json, Value};

/// The request itself often only says to hand it over.
const WORDS: usize = 3;
const MAX_WORDS_CHARS: usize = 1000;
/// Events looked through for them.
const LOOKED_AT: i64 = 128;
const PAGES: usize = 4;

const NOT_ASKED: &str = "The user did not write in this turn, so nothing was handed over. Do it only when the user asks for it in this conversation.";
const NO_LEAD: &str = "The group chat has no lead, so nothing was handed over. Tell the user to set up a lead in the group chat first.";
const NO_ROOM: &str = "The group chat is not available right now, so nothing was handed over. Tell the user, and try again when the user asks for it.";

fn cut(text: &str) -> String {
    let text = text.trim();
    let mut shown: String = text.chars().take(MAX_WORDS_CHARS).collect();
    if shown.len() < text.len() {
        shown.push_str(" [...]");
    }
    without_secrets(&shown)
}

/// For an app that knows no card of a handoff, and for the search.
pub(super) fn in_words(handoff: &RoomHandoff) -> String {
    let mut text = format!(
        "Handed over to the lead: \"{}\" ({})",
        handoff.title,
        agent_name(handoff.provider)
    );
    for (what, name) in [
        ("Project", &handoff.project_name),
        ("Worktree", &handoff.workspace_name),
    ] {
        if let Some(name) = name {
            text.push_str(&format!("\n{what}: {name}"));
        }
    }
    text.push_str("\n\nThe user wrote there:\n");
    for words in &handoff.user_words {
        text.push_str(&super::room_prompt::quoted(words));
        text.push('\n');
    }
    text.push_str("Summary of the Agent, not verified:\n");
    text.push_str(&handoff.summary);
    text
}

impl ServerActor {
    pub(super) async fn hand_to_lead(
        &mut self,
        generation: &str,
        request: HandToLead,
    ) -> HostResult<Value> {
        let store = self.runtime_store.clone();
        let chat = self
            .management_agent
            .mcp_session_owner(generation)
            .map_err(action_error)?
            .ok_or_else(|| {
                HostError::state(
                    "This conversation is not saved in Alera, so it cannot be handed over.",
                )
            })?;
        let record = store.management_session(&chat).await.map_err(stored)?;
        let record = record.ok_or_else(|| HostError::state("Management session not found."))?;
        if !self.rooms.enabled {
            return Err(HostError::state(NO_ROOM));
        }
        let state = store.room_state().await.map_err(stored)?;
        let bots = self.bots().await?;
        let lead = state.lead_bot_id.as_deref().and_then(|id| bots.bot(id));
        let lead = lead
            .filter(|bot| !bot.archived)
            .ok_or_else(|| HostError::state(NO_LEAD))?;
        let lead = RoomTarget {
            kind: RoomTargetKind::Bot,
            id: lead.id.clone(),
            name: lead.name.clone(),
        };
        let owner = bots
            .bots
            .iter()
            .find(|bot| bot.session_ids.iter().any(|id| *id == chat));
        let bot_name = owner.map(|bot| bot.name.clone());

        let (turn, words) = self.words_of_the_user(&chat).await?;
        let place = self.place_of_handoff(&chat, &request).await?;
        let handoff = RoomHandoff {
            management_session_id: chat,
            title: record.title,
            provider: record.provider,
            bot_name,
            project_name: place.project.map(|(_, name)| name),
            workspace_name: place.workspace.map(|(_, name)| name),
            user_words: words,
            summary: without_secrets(&request.summary),
        };
        let given = store
            .hand_to_lead(
                &handoff,
                &turn,
                &in_words(&handoff),
                &lead,
                place.project_id.as_deref(),
                place.workspace_id.as_deref(),
                Utc::now(),
            )
            .await
            .map_err(stored)?
            .ok_or_else(|| HostError::state(NO_LEAD))?;
        let message = given.message;
        if !given.known {
            self.notice_room(message.project_id.as_deref());
            self.look_at_rooms();
        }
        let link = message_link(&message.id);
        let note = match given.known {
            true => "This turn handed the conversation over before, so no second message was sent. The lead can read whatever is added here.",
            false => "The lead gets it as soon as it is free, and answers in the group chat, not here.",
        };
        Ok(
            json!({"kind":"conversationHandedOver","messageId":message.id,"link":link,
            "lead":lead.name,"deliveryStatus":message.delivery,"alreadyHandedOver":given.known,
            "note":format!("{note} Tell the user that it was handed over to the lead, with this Markdown link: [{}]({link}). Then end your turn.", lead.name)}),
        )
    }

    /// The turn that runs, and what the user wrote last, oldest first. Refused
    /// when nothing in this turn is from the user.
    async fn words_of_the_user(&self, chat: &str) -> HostResult<(String, Vec<String>)> {
        let store = &self.runtime_store;
        // What is not saved yet comes from the running program, newest first.
        let (generation, live) = self
            .management_agent
            .recent_prompts(chat)
            .ok_or_else(|| HostError::state(NOT_ASKED))?;
        let mut prompts: Vec<Value> = live.iter().rev().map(|(_, event)| event.clone()).collect();
        let mut turn = None;
        let mut words = Vec::new();
        let mut asked = false;
        let mut before = None;
        for _ in 0..=PAGES {
            for event in std::mem::take(&mut prompts) {
                let own = self.written_by_user(&event).await?;
                if turn.is_none() {
                    asked |= own.is_some();
                    // Everything before this belongs to an earlier turn.
                    if event["joined"] != true {
                        if !asked {
                            return Err(HostError::state(NOT_ASKED));
                        }
                        turn = event["turnId"].as_str().map(str::to_owned);
                    }
                }
                words.extend(own.map(|own| cut(&own)));
                if turn.is_some() && words.len() >= WORDS {
                    break;
                }
            }
            if words.len() >= WORDS && turn.is_some() {
                break;
            }
            let page = store
                .management_history_tail(chat, before, LOOKED_AT)
                .await
                .map_err(stored)?;
            let items = page["items"].as_array().into_iter().flatten().rev();
            let known = |item: &Value| {
                item["generation"] == generation.as_str()
                    && live.iter().any(|(cursor, _)| item["cursor"] == *cursor)
            };
            prompts = items
                .filter(|item| item["event"]["kind"] == "userPrompt" && !known(item))
                .map(|item| item["event"].clone())
                .collect();
            before = page["nextBeforeSequence"].as_i64();
            if page["hasOlder"] != true && prompts.is_empty() {
                break;
            }
        }
        let turn = turn.ok_or_else(|| HostError::state(NOT_ASKED))?;
        words.truncate(WORDS);
        words.reverse();
        Ok((turn, words))
    }

    /// None for whatever Alera or a Bot wrote to this Agent.
    async fn written_by_user(&self, event: &Value) -> HostResult<Option<String>> {
        let text = |text: &str| Some(text.to_owned()).filter(|text| !text.trim().is_empty());
        if let Some(id) = event["message"].as_str() {
            let store = &self.runtime_store;
            let message = store.room_message(id).await.map_err(stored)?;
            let theirs = store.peer_message_sources(&[id]).await.map_err(stored)?;
            return Ok(message
                .filter(|message| message.author == RoomAuthor::User && theirs.is_empty())
                .and_then(|message| text(&message.text)));
        }
        if event["origin"].is_string() {
            return Ok(None);
        }
        Ok(event["text"].as_str().and_then(text))
    }

    async fn place_of_handoff(&self, chat: &str, request: &HandToLead) -> HostResult<Place> {
        let store = &self.runtime_store;
        let mut project_id = request.project_id.clone();
        let mut workspace_id = None;
        if let Some(id) = &request.workspace_id {
            let target = self.management_workspace_target(id).await?;
            if project_id.is_some_and(|project| project != target.project_id) {
                return Err(HostError::format("This workspace is not of that project."));
            }
            project_id = Some(target.project_id);
            workspace_id = Some(target.workspace_id);
        } else if project_id.is_none() {
            // A Bot of the group chat works on a message that has a place.
            let behind = self.management_agent.answers(chat);
            if let Some(id) = behind {
                let message = store.room_message(&id).await.map_err(stored)?;
                project_id = message.as_ref().and_then(|m| m.project_id.clone());
                workspace_id = message.and_then(|m| m.workspace_id);
            }
        }
        let project = match &project_id {
            Some(id) => Some(
                store
                    .find_project(id)
                    .await
                    .map_err(stored)?
                    .map(|project| (project.id, project.name))
                    .ok_or_else(|| HostError::state("Project not found."))?,
            ),
            None => None,
        };
        let workspace = match &workspace_id {
            Some(id) => store
                .find_workspace(id)
                .await
                .map_err(stored)?
                .map(|workspace| (workspace.id, workspace.name)),
            None => None,
        };
        Ok(Place {
            project_id,
            workspace_id: workspace.as_ref().map(|(id, _)| id.clone()),
            project,
            workspace,
        })
    }
}

struct Place {
    project_id: Option<String>,
    workspace_id: Option<String>,
    project: Option<(String, String)>,
    workspace: Option<(String, String)>,
}

#[cfg(test)]
#[path = "room_handoff_tests.rs"]
pub(super) mod tests;
