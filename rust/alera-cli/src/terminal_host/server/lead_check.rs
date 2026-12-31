//! The user asks for a report to be checked: always possible, because a Bot
//! may forget it, and work the user gave out has nobody else who does it.
use super::bot_wake_queue::paused;
use super::room_prompt::ABOUT;
use super::room_requests::stored;
use super::ServerActor;
use crate::terminal_host::host_error::{HostError, HostResult};
use alera_core::runtime::{
    BotAssignment, BotAssignmentState, CheckOnItsWay, ManagementBot, ManagementBots,
};
use chrono::Utc;
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::HashMap;

const NOTHING_TO_CHECK: &str =
    "The state of this work has changed, so there is no report to check right now.";
const NO_LEAD: &str = "There is no lead who could check this. Set up a lead first.";

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct AskForCheck {
    assignment_id: String,
}

/// The Bot that is responsible for the work, or the lead when it has none any
/// more.
fn checker<'a>(
    bots: &'a ManagementBots,
    lead: Option<&str>,
    item: &BotAssignment,
) -> Option<&'a ManagementBot> {
    let active = |id: &str| bots.bot(id).filter(|bot| !bot.archived);
    active(&item.bot_id).or_else(|| lead.and_then(active))
}

impl ServerActor {
    /// Whether a notice about this work began the running turn of the Bot. It
    /// goes on with the check when the user writes something in between.
    fn checks_now(&self, bot: &ManagementBot, id: &str) -> bool {
        bot.own_session_ids.iter().any(|chat| {
            self.management_agent.began(chat).is_some_and(|read| {
                let text = read["text"].as_str().unwrap_or_default();
                read["origin"] == "wake"
                    && text
                        .lines()
                        .any(|line| line.strip_prefix(ABOUT) == Some(id))
            })
        })
    }

    /// By report, how far its check is: `open` when the user can ask for it,
    /// `asked` and `checking`, and why a notice cannot leave. Nothing for work
    /// that nobody can check.
    pub(super) async fn checks_of(
        &self,
        found: impl Iterator<Item = &BotAssignment>,
    ) -> HostResult<HashMap<String, (&'static str, Option<String>)>> {
        let found: Vec<_> = found
            .filter(|item| item.state == BotAssignmentState::Reported)
            .collect();
        if found.is_empty() {
            return Ok(HashMap::new());
        }
        let ids: Vec<&str> = found.iter().map(|item| &*item.id).collect();
        let store = &self.runtime_store;
        let mut ways = store.checks_on_their_way(&ids).await.map_err(stored)?;
        let lead = store.room_state().await.map_err(stored)?.lead_bot_id;
        let bots = self.bots().await?;
        let mut checks = HashMap::new();
        for item in found {
            let Some(bot) = checker(&bots, lead.as_deref(), item) else {
                continue;
            };
            // One that is gone or archived never hears of it.
            let way = ways.remove(&item.id).filter(|_| item.bot_id == bot.id);
            let check = match way {
                Some(CheckOnItsWay {
                    asked: true,
                    blocked,
                }) => ("asked", blocked),
                Some(CheckOnItsWay { blocked: None, .. }) => ("asked", None),
                _ if self.checks_now(bot, &item.id) => ("checking", None),
                _ => ("open", None),
            };
            checks.insert(item.id.clone(), check);
        }
        Ok(checks)
    }

    /// A Bot that is told already, or checks it now, is not told again.
    pub(super) async fn ask_lead_to_check(&mut self, request: AskForCheck) -> HostResult<Value> {
        let store = self.runtime_store.clone();
        let item = store
            .bot_assignment(&request.assignment_id)
            .await
            .map_err(stored)?
            .filter(|item| item.state == BotAssignmentState::Reported)
            .ok_or_else(|| HostError::state(NOTHING_TO_CHECK))?;
        let lead = store.room_state().await.map_err(stored)?.lead_bot_id;
        let bots = self.bots().await?;
        let bot = checker(&bots, lead.as_deref(), &item)
            .cloned()
            .ok_or_else(|| HostError::state(NO_LEAD))?;
        let state = store.bot_dispatch_state(&bot.id).await.map_err(stored)?;
        if state.paused_reason.is_some() {
            return Err(HostError::state(paused(state.paused_reason.as_deref())));
        }
        let ways = store
            .checks_on_their_way(&[&item.id])
            .await
            .map_err(stored)?;
        let told = ways
            .get(&item.id)
            .filter(|_| item.bot_id == bot.id)
            .is_some_and(|way| way.asked || way.blocked.is_none());
        if !told && !self.checks_now(&bot, &item.id) {
            let chat = match item.bot_id == bot.id {
                true => item.chat_id.clone(),
                false => self.room_chat(&bot.id, &bot.name).await.map_err(stored)?,
            };
            store
                .ask_for_check(&item.id, &bot.id, &chat, Utc::now())
                .await
                .map_err(stored)?;
            self.notice_bot_work(&bot.id);
            self.notice_room_agents();
        }
        Ok(json!({"asked":true}))
    }
}

#[cfg(test)]
#[path = "lead_check_tests.rs"]
mod lead_check_tests;
