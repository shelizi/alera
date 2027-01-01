//! How many turns a Bot may take by itself each day, and what the user was
//! told about it.
use super::{store::format_timestamp, RuntimeStore};
use anyhow::{ensure, Result};
use chrono::{DateTime, Utc};
use serde::Serialize;
use std::collections::HashMap;

pub const BOT_WAKES_A_DAY: i64 = 200;
pub(super) const ALLOWED: std::ops::RangeInclusive<i64> = 10..=1000;
pub(super) const LIMIT_KEY: &str = "bots.wakesADay";

/// Outlives its message, so a removed message does not cause a second notice. A
/// new limit is news again.
pub(super) const BOT_WAKE_NOTICE_TABLE: &str = "CREATE TABLE IF NOT EXISTS botWakeNotices (
    botId TEXT NOT NULL,
    day TEXT NOT NULL,
    event TEXT NOT NULL,
    maxWakes INTEGER NOT NULL,
    used INTEGER NOT NULL,
    messageId TEXT NOT NULL,
    PRIMARY KEY(botId,day,event,maxWakes)
);";

/// What a notice in the group chat says.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct BotWakeNotice {
    #[serde(skip)]
    pub event: String,
    pub used: i64,
    pub limit: i64,
}

impl RuntimeStore {
    /// One limit for all Bots, counted for each of them.
    pub async fn bot_wakes_a_day(&self) -> Result<i64> {
        let saved = self.get_metadata(LIMIT_KEY).await?;
        let saved = saved.and_then(|limit| limit.parse().ok());
        Ok(saved
            .filter(|limit| ALLOWED.contains(limit))
            .unwrap_or(BOT_WAKES_A_DAY))
    }

    pub async fn set_bot_wakes_a_day(&self, limit: i64) -> Result<()> {
        ensure!(
            ALLOWED.contains(&limit),
            "Choose a limit from 10 to 1000 automatic turns a day."
        );
        sqlx::query("INSERT INTO runtimeMetadata(key,value,updatedAt) VALUES(?,?,strftime('%Y-%m-%dT%H:%M:%fZ','now')) ON CONFLICT(key) DO UPDATE SET value=excluded.value,updatedAt=excluded.updatedAt")
            .bind(LIMIT_KEY)
            .bind(limit.to_string())
            .execute(self.pool())
            .await?;
        Ok(())
    }

    /// The ID of the message, or None when the user was told before.
    pub async fn post_bot_wake_notice(
        &self,
        bot: (&str, &str),
        notice: &BotWakeNotice,
        text: &str,
        day: DateTime<Utc>,
        now: DateTime<Utc>,
    ) -> Result<Option<String>> {
        let id = uuid::Uuid::new_v4().to_string();
        let day = format_timestamp(day);
        // Asked again at every look while the limit is used up. The insert
        // checks the same under the lock.
        let told: bool = sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM botWakeNotices WHERE botId=? AND day=? AND event=? AND maxWakes=?)")
            .bind(bot.0)
            .bind(&day)
            .bind(&notice.event)
            .bind(notice.limit)
            .fetch_one(self.pool())
            .await?;
        if told {
            return Ok(None);
        }
        let mut tx = self.begin_write().await?;
        let new = sqlx::query("INSERT OR IGNORE INTO botWakeNotices(botId,day,event,maxWakes,used,messageId) VALUES(?,?,?,?,?,?)")
            .bind(bot.0)
            .bind(&day)
            .bind(&notice.event)
            .bind(notice.limit)
            .bind(notice.used)
            .bind(&id)
            .execute(&mut *tx)
            .await?
            .rows_affected();
        if new == 0 {
            return Ok(None);
        }
        sqlx::query("INSERT INTO roomMessages(id,author,authorId,authorName,text,createdAt) VALUES(?,'bot',?,?,?,?)")
            .bind(&id)
            .bind(bot.0)
            .bind(bot.1)
            .bind(text)
            .bind(format_timestamp(now))
            .execute(&mut *tx)
            .await?;
        sqlx::query("DELETE FROM botWakeNotices WHERE day<? AND messageId NOT IN (SELECT id FROM roomMessages)")
            .bind(&day)
            .execute(&mut *tx)
            .await?;
        tx.commit().await?;
        Ok(Some(id))
    }

    /// By the message that says it.
    pub async fn bot_wake_notices(&self) -> Result<HashMap<String, BotWakeNotice>> {
        let rows: Vec<(String, String, i64, i64)> =
            sqlx::query_as("SELECT messageId,event,used,maxWakes FROM botWakeNotices")
                .fetch_all(self.pool())
                .await?;
        let notice = |(id, event, used, limit)| (id, BotWakeNotice { event, used, limit });
        Ok(rows.into_iter().map(notice).collect())
    }
}
