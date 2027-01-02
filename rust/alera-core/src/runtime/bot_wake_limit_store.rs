//! How many turns a Bot may take by itself each day, and what the user was
//! told about it.
use super::{
    desktop_shared_settings::DesktopSettingChange,
    store::{format_timestamp, parse_timestamp},
    RuntimeStore,
};
use crate::desktop_settings_contract::{
    COMBINE_REPORTS_PATH, MERGE_MINUTES_PATH, REPORT_COUNT_PATH, TODO_REPORTS_NOW_PATH,
};
use anyhow::{ensure, Result};
use chrono::{DateTime, Duration, Utc};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, HashMap};

pub const BOT_WAKES_A_DAY: i64 = 200;
pub(super) const ALLOWED: std::ops::RangeInclusive<i64> = 10..=1000;
pub(super) const LIMIT_KEY: &str = "bots.wakesADay";

const LOG_KEPT_DAYS: i64 = 30;

/// One message that told the lead something.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LeadWake {
    pub sent_at: DateTime<Utc>,
    /// What made it leave, `userTurn` when it rode on a message of the user.
    pub reason: String,
    pub notices: i64,
    /// How many of each kind it held.
    pub causes: BTreeMap<String, i64>,
}

/// When the lead is told about reports and other notices that can wait.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LeadReportDelay {
    pub combine_reports: bool,
    /// How long the first of them waits for company.
    pub merge_minutes: i64,
    /// So many reports leave at once.
    pub report_count: i64,
    /// A report that an open todo waits for leaves at once.
    pub todo_now: bool,
}

impl Default for LeadReportDelay {
    fn default() -> Self {
        Self {
            combine_reports: true,
            merge_minutes: 5,
            report_count: 3,
            todo_now: true,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct LeadReportDelayChange {
    pub combine_reports: Option<bool>,
    pub merge_minutes: Option<u64>,
    pub report_count: Option<u64>,
    pub todo_now: Option<bool>,
}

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

    /// The settings share their place with the other `agents.*` ones, so the
    /// lead reads and proposes them with its settings tools.
    pub async fn lead_report_delay(&self) -> Result<LeadReportDelay> {
        let snapshot = self.desktop_shared_settings_snapshot().await?;
        let value = |path: &str| &snapshot["values"][path];
        let defaults = LeadReportDelay::default();
        Ok(LeadReportDelay {
            combine_reports: value(COMBINE_REPORTS_PATH)
                .as_bool()
                .unwrap_or(defaults.combine_reports),
            merge_minutes: value(MERGE_MINUTES_PATH)
                .as_i64()
                .unwrap_or(defaults.merge_minutes),
            report_count: value(REPORT_COUNT_PATH)
                .as_i64()
                .unwrap_or(defaults.report_count),
            todo_now: value(TODO_REPORTS_NOW_PATH)
                .as_bool()
                .unwrap_or(defaults.todo_now),
        })
    }

    /// Only what is Some changes.
    pub async fn set_lead_report_delay(&self, change: LeadReportDelayChange) -> Result<()> {
        let snapshot = self.desktop_shared_settings_snapshot().await?;
        let edits: Vec<_> = [
            (
                COMBINE_REPORTS_PATH,
                change.combine_reports.map(Value::from),
            ),
            (MERGE_MINUTES_PATH, change.merge_minutes.map(Value::from)),
            (REPORT_COUNT_PATH, change.report_count.map(Value::from)),
            (TODO_REPORTS_NOW_PATH, change.todo_now.map(Value::from)),
        ]
        .into_iter()
        .filter_map(|(path, value)| {
            Some(DesktopSettingChange {
                path: path.to_owned(),
                expected_value: snapshot["values"][path].clone(),
                value: value?,
            })
        })
        .collect();
        if !edits.is_empty() {
            self.desktop_shared_compare_and_set_batch(&edits).await?;
        }
        Ok(())
    }

    /// Written with the claim of the notices, under the ID of their batch.
    pub async fn record_lead_wake(&self, batch: &str, bot: &str, wake: &LeadWake) -> Result<()> {
        let mut tx = self.begin_write().await?;
        sqlx::query("INSERT OR IGNORE INTO leadWakeLog(batchId,botId,sentAt,reason,notices,causes) VALUES(?,?,?,?,?,?)")
            .bind(batch)
            .bind(bot)
            .bind(format_timestamp(wake.sent_at))
            .bind(&wake.reason)
            .bind(wake.notices)
            .bind(serde_json::to_string(&wake.causes)?)
            .execute(&mut *tx)
            .await?;
        sqlx::query("DELETE FROM leadWakeLog WHERE sentAt<?")
            .bind(format_timestamp(
                wake.sent_at - Duration::days(LOG_KEPT_DAYS),
            ))
            .execute(&mut *tx)
            .await?;
        tx.commit().await?;
        Ok(())
    }

    /// The message was refused, so nobody was woken.
    pub async fn drop_lead_wake(&self, batch: &str) -> Result<()> {
        sqlx::query("DELETE FROM leadWakeLog WHERE batchId=?")
            .bind(batch)
            .execute(self.pool())
            .await?;
        Ok(())
    }

    /// Newest first.
    pub async fn lead_wakes_since(&self, bot: &str, since: DateTime<Utc>) -> Result<Vec<LeadWake>> {
        let rows: Vec<(String, String, i64, String)> = sqlx::query_as(
            "SELECT sentAt,reason,notices,causes FROM leadWakeLog WHERE botId=? AND sentAt>=? ORDER BY sentAt DESC",
        )
        .bind(bot)
        .bind(format_timestamp(since))
        .fetch_all(self.pool())
        .await?;
        Ok(rows
            .into_iter()
            .map(|(at, reason, notices, causes)| LeadWake {
                sent_at: parse_timestamp(&at),
                reason,
                notices,
                causes: serde_json::from_str(&causes).unwrap_or_default(),
            })
            .collect())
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

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn the_merge_time_and_the_log_of_wakes_are_kept() {
        let dir = tempfile::tempdir().unwrap();
        let store = RuntimeStore::open_for_test(dir.path()).await.unwrap();
        assert_eq!(
            store.lead_report_delay().await.unwrap(),
            LeadReportDelay::default()
        );
        let change = LeadReportDelayChange {
            merge_minutes: Some(0),
            combine_reports: Some(false),
            ..Default::default()
        };
        store.set_lead_report_delay(change).await.unwrap();
        let saved = store.lead_report_delay().await.unwrap();
        assert_eq!((saved.combine_reports, saved.merge_minutes), (false, 0));
        assert_eq!(saved.report_count, 3);
        let too_long = LeadReportDelayChange {
            merge_minutes: Some(61),
            ..Default::default()
        };
        assert!(store.set_lead_report_delay(too_long).await.is_err());

        let now = Utc::now();
        let wake = LeadWake {
            sent_at: now,
            reason: "report".into(),
            notices: 2,
            causes: BTreeMap::from([("report".to_owned(), 2)]),
        };
        let old = LeadWake {
            sent_at: now - Duration::days(40),
            ..wake.clone()
        };
        store.record_lead_wake("old", "bot", &old).await.unwrap();
        store.record_lead_wake("a", "bot", &wake).await.unwrap();
        store.record_lead_wake("b", "bot", &wake).await.unwrap();
        store.drop_lead_wake("b").await.unwrap();
        let kept = store
            .lead_wakes_since("bot", now - Duration::days(60))
            .await
            .unwrap();
        assert_eq!(kept.len(), 1);
        assert_eq!(kept[0].notices, 2);
        assert_eq!(kept[0].causes, wake.causes);
    }
}
