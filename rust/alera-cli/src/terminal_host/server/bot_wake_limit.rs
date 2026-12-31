//! The daily limit of turns that Bots take by themselves. The user hears in
//! the group chat when a Bot gets close to it and when it is used up.
use super::bot_wake_queue::today;
use super::room_requests::parse;
use super::{ServerActor, ServerCommand};
use crate::terminal_host::host_error::{HostError, HostResult};
use crate::terminal_host::protocol::event;
use alera_core::runtime::{BotWakeNotice, ManagementBot};
use anyhow::Result;
use chrono::{DateTime, Utc};
use serde::Deserialize;
use serde_json::{json, Value};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Limit {
    limit: i64,
}

impl ServerActor {
    pub(super) async fn set_bot_wakes_a_day(&self, payload: &Value) -> HostResult<Value> {
        let request: Limit = parse(payload)?;
        self.runtime_store
            .set_bot_wakes_a_day(request.limit)
            .await
            .map_err(|error| HostError::state(error.to_string()))?;
        self.notice_room(None);
        for bot in self.bots().await?.bots {
            self.broadcast_authenticated_local(event("botWorkChanged", json!({"botId":bot.id})));
        }
        // A higher limit frees the reports that wait.
        let _ = self.inbox.send(ServerCommand::BotWakeTick);
        Ok(json!({"saved":true}))
    }

    /// A failure must not hold the reports back.
    pub(super) async fn tell_wake_limit(&self, bot: &ManagementBot, now: DateTime<Utc>) {
        if let Err(error) = self.post_wake_limit(bot, now).await {
            tracing::warn!("the limit of automatic turns was not announced: {error}");
        }
    }

    async fn post_wake_limit(&self, bot: &ManagementBot, now: DateTime<Utc>) -> Result<()> {
        let store = &self.runtime_store;
        let day = today(now);
        let limit = store.bot_wakes_a_day().await?;
        let used = store
            .bot_wake_and_reminder_batches_since(&bot.id, day)
            .await?;
        let name = &bot.name;
        let wait =
            "wait until tomorrow or until you raise the limit in the settings of the group chat.";
        let (kind, title, text) = if used >= limit {
            (
                "wakesUsedUp",
                format!("All {limit} automatic turns for today are used."),
                format!("{name} has used all {limit} automatic turns for today. New reports of its Agents {wait}"),
            )
        } else if used * 10 >= limit * 9 {
            (
                "wakesLow",
                format!("{used} of {limit} automatic turns for today are used."),
                format!("{name} has used {used} of {limit} automatic turns for today. When they are used up, reports of its Agents {wait}"),
            )
        } else {
            return Ok(());
        };
        let notice = BotWakeNotice {
            event: kind.into(),
            used,
            limit,
        };
        let posted = store
            .post_bot_wake_notice((&bot.id, name), &notice, &text, day, now)
            .await?;
        if let Some(id) = posted {
            self.notice_room(None);
            self.announce_wake_limit(kind, id, &title, name);
        }
        Ok(())
    }
}

#[cfg(test)]
#[path = "bot_wake_limit_tests.rs"]
mod bot_wake_limit_tests;
