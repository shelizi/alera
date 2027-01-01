//! What waits for the user in the group chat, and how a question can end
//! without an answer.
use crate::{
    management_bot_work::Assignment,
    management_rooms::{RoomAuthor, RoomMessage, RoomQuestions, RoomState},
};
use serde_json::Value;
use std::collections::HashSet;

/// Why nobody has to answer a question any more.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum RoomQuestionEnd {
    /// By a Bot, which an older entry may not name.
    Withdrawn {
        by: Option<String>,
        reason: String,
    },
    NotNeeded,
    Replaced,
    Terminal {
        words: String,
    },
}

fn text(value: &Value, key: &str) -> Option<String> {
    let text = value[key].as_str().map(str::trim);
    text.filter(|text| !text.is_empty()).map(str::to_owned)
}

impl RoomQuestionEnd {
    /// None also for a reason that only a newer Host knows.
    pub fn read(value: &Value) -> Option<Self> {
        Some(match value["how"].as_str()? {
            "withdrawn" => Self::Withdrawn {
                by: text(value, "by"),
                reason: text(value, "reason").unwrap_or_default(),
            },
            "notNeeded" => Self::NotNeeded,
            "replaced" => Self::Replaced,
            "terminal" => Self::Terminal {
                words: text(value, "reason").unwrap_or_default(),
            },
            _ => return None,
        })
    }
}

/// A Bot that cannot go on until the user approves something in its chat.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RoomWaitingBot {
    pub id: String,
    /// Whether it proposes a change of Alera itself.
    pub proposal: bool,
    pub bot: String,
    pub name: String,
    pub chat: String,
    pub title: String,
}

impl RoomWaitingBot {
    pub fn read(value: &Value) -> Option<Self> {
        Some(Self {
            id: text(value, "id")?,
            proposal: value["kind"] == "proposal",
            bot: text(value, "botId")?,
            name: text(value, "botName").unwrap_or_default(),
            chat: text(value, "chatId")?,
            title: text(value, "title").unwrap_or_default(),
        })
    }
}

impl RoomState {
    /// Bots that wait for an approval. An older Host only tells of the lead.
    pub fn waiting_for_approval(&self) -> Vec<RoomWaitingBot> {
        let mut waiting = self.waiting.clone();
        let lead = self.lead.iter().filter(|lead| !lead.approval.is_null());
        for lead in lead {
            if waiting.iter().any(|one| one.bot == lead.id) {
                continue;
            }
            let chat = text(&lead.approval, "managementSessionId").or(lead.chat.clone());
            waiting.push(RoomWaitingBot {
                id: format!("lead:{}", lead.id),
                proposal: false,
                bot: lead.id.clone(),
                name: lead.name.clone(),
                chat: chat.unwrap_or_default(),
                title: text(&lead.approval, "title").unwrap_or_default(),
            });
        }
        waiting
    }

    /// Workers that show an approval or a question. One whose question is
    /// listed is not listed twice.
    pub fn waiting_workers(&self) -> Vec<&Assignment> {
        let asked = self.questions.iter();
        let asked: HashSet<&str> = asked
            .filter_map(|one| one.assignment_id.as_deref())
            .collect();
        let workers = self.workers.iter().filter(|worker| worker.waits());
        workers
            .filter(|worker| !asked.contains(worker.id.as_str()))
            .collect()
    }

    /// Everything that waits for the user.
    pub fn waits_for_user(&self) -> usize {
        self.questions.len() + self.waiting_for_approval().len() + self.waiting_workers().len()
    }
}

/// Whether a question can be closed without an answer. An Agent still shows
/// its question in its Terminal, so only an answer lets it go on.
pub fn can_be_dismissed(message: &RoomMessage, worker: Option<&Assignment>) -> bool {
    let open = message.question.as_ref().is_some_and(RoomQuestions::waits);
    let of_worker = message.author == RoomAuthor::Worker && message.assignment_id.is_some();
    open && (!of_worker || worker.is_some_and(|worker| worker.worker_bot_id.is_some()))
}

#[cfg(test)]
#[path = "management_room_waiting_tests.rs"]
mod tests;
