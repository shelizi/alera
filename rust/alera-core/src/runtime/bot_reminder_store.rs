//! Non-assignment reminders (scheduled group-chat timers and ordered todos)
//! delivered through the same `BotWakeQueue` as worker notices.
use super::{
    bot_wake_store::{from_column, to_column, BotWakeState},
    store::{format_timestamp, parse_timestamp},
    RuntimeStore,
};
use anyhow::{bail, Result};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use sqlx::{sqlite::SqliteRow, Row, SqliteConnection};
use std::collections::BTreeMap;
use uuid::Uuid;

/// Runtime metadata key storing per-drive disk space reminder thresholds (GB).
pub const DISK_SPACE_THRESHOLDS_KEY: &str = "dispatch.diskSpaceThresholdsGb";
/// Upper bound for a configured disk space threshold in GB.
pub const MAX_DISK_SPACE_THRESHOLD_GB: u32 = 100_000;

/// Normalizes drive keys (`c`, `c:`, `C:\`) to uppercase `X:`, drops zero
/// entries, and rejects invalid drive names or oversized thresholds.
pub fn normalize_disk_space_thresholds(
    raw: &BTreeMap<String, u32>,
) -> Result<BTreeMap<String, u32>> {
    let mut normalized = BTreeMap::new();
    for (drive, &limit) in raw {
        let trimmed = drive.trim();
        let bytes = trimmed.as_bytes();
        let letter = match bytes {
            [letter] if letter.is_ascii_alphabetic() => *letter,
            [letter, b':'] if letter.is_ascii_alphabetic() => *letter,
            [letter, b':', b'\\' | b'/'] if letter.is_ascii_alphabetic() => *letter,
            _ => bail!("Invalid drive name: {trimmed}"),
        };
        if limit > MAX_DISK_SPACE_THRESHOLD_GB {
            bail!("Disk space threshold must be at most {MAX_DISK_SPACE_THRESHOLD_GB} GB.");
        }
        if limit == 0 {
            continue;
        }
        let key = format!("{}:", char::from(letter.to_ascii_uppercase()));
        if normalized.insert(key.clone(), limit).is_some() {
            bail!("Duplicate drive entry: {key}");
        }
    }
    Ok(normalized)
}

pub(super) const BOT_REMINDER_SCHEMA: &[&str] = &[
    "CREATE TABLE IF NOT EXISTS botReminders (
        id TEXT PRIMARY KEY,
        kind TEXT NOT NULL,
        refId TEXT NOT NULL,
        dedupeKey TEXT NOT NULL,
        botId TEXT NOT NULL,
        chatId TEXT NOT NULL,
        title TEXT NOT NULL,
        body TEXT NOT NULL,
        state TEXT NOT NULL,
        batchId TEXT,
        blockedReason TEXT,
        createdAt TEXT NOT NULL,
        sentAt TEXT,
        UNIQUE(dedupeKey)
    );",
    "CREATE INDEX IF NOT EXISTS botReminderStateIdx ON botReminders(state,createdAt);",
    "CREATE INDEX IF NOT EXISTS botReminderBotIdx ON botReminders(botId,sentAt);",
];

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum BotReminderKind {
    Schedule,
    Todo,
    /// Open todos plus idle Agents. A new row each time, so the dedupe key
    /// changes; the once-only todo key must not be reused for this repeat.
    IdleDispatch,
    /// Work on another computer that this Bot gave out. One waits at a time,
    /// and it says how the work stands now.
    RemoteWork,
    /// Work of another computer that the user here gave to this Bot.
    PeerWork,
    /// The end of a merge that was still running when its tool answered.
    MergeBatch,
    DiskSpace,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BotReminder {
    pub id: String,
    pub kind: BotReminderKind,
    pub ref_id: String,
    pub dedupe_key: String,
    pub bot_id: String,
    pub chat_id: String,
    pub title: String,
    pub body: String,
    pub state: BotWakeState,
    pub batch_id: Option<String>,
    pub blocked_reason: Option<String>,
    pub created_at: DateTime<Utc>,
    pub sent_at: Option<DateTime<Utc>>,
}

fn reminder_from_row(row: &SqliteRow) -> Result<BotReminder> {
    Ok(BotReminder {
        id: row.try_get("id")?,
        kind: from_column(row.try_get("kind")?)?,
        ref_id: row.try_get("refId")?,
        dedupe_key: row.try_get("dedupeKey")?,
        bot_id: row.try_get("botId")?,
        chat_id: row.try_get("chatId")?,
        title: row.try_get("title")?,
        body: row.try_get("body")?,
        state: from_column(row.try_get("state")?)?,
        batch_id: row.try_get("batchId")?,
        blocked_reason: row.try_get("blockedReason")?,
        created_at: parse_timestamp(&row.try_get::<String, _>("createdAt")?),
        sent_at: row
            .try_get::<Option<String>, _>("sentAt")?
            .map(|value| parse_timestamp(&value)),
    })
}

#[allow(clippy::too_many_arguments)]
pub(super) async fn insert_reminder(
    connection: &mut SqliteConnection,
    kind: BotReminderKind,
    ref_id: &str,
    dedupe_key: &str,
    bot_id: &str,
    chat_id: &str,
    title: &str,
    body: &str,
    now: DateTime<Utc>,
) -> Result<bool> {
    let rows = sqlx::query(
        "INSERT INTO botReminders(id,kind,refId,dedupeKey,botId,chatId,title,body,state,createdAt) VALUES(?,?,?,?,?,?,?,?,'queued',?) ON CONFLICT(dedupeKey) DO NOTHING",
    )
    .bind(Uuid::new_v4().to_string())
    .bind(to_column(kind)?)
    .bind(ref_id)
    .bind(dedupe_key)
    .bind(bot_id)
    .bind(chat_id)
    .bind(title)
    .bind(body)
    .bind(format_timestamp(now))
    .execute(connection)
    .await?
    .rows_affected();
    Ok(rows == 1)
}

impl RuntimeStore {
    pub async fn disk_space_thresholds_gb(&self) -> Result<BTreeMap<String, u32>> {
        let Some(raw) = self.get_metadata(DISK_SPACE_THRESHOLDS_KEY).await? else {
            return Ok(BTreeMap::new());
        };
        let Ok(parsed) = serde_json::from_str::<BTreeMap<String, u32>>(&raw) else {
            return Ok(BTreeMap::new());
        };
        Ok(normalize_disk_space_thresholds(&parsed).unwrap_or_default())
    }

    pub async fn set_disk_space_thresholds_gb(
        &self,
        thresholds: &BTreeMap<String, u32>,
    ) -> Result<BTreeMap<String, u32>> {
        let normalized = normalize_disk_space_thresholds(thresholds)?;
        let encoded = serde_json::to_string(&normalized)?;
        self.set_metadata(DISK_SPACE_THRESHOLDS_KEY, &encoded)
            .await?;
        Ok(normalized)
    }

    /// Saves the threshold crossing and its wake together.
    pub async fn observe_dispatch_disk_space(
        &self,
        drive: &str,
        free_bytes: u64,
        threshold_gb: u32,
        bot: &str,
        chat: &str,
        now: DateTime<Utc>,
    ) -> Result<bool> {
        let key = format!("dispatch.diskSpaceLow.{drive}");
        let mut tx = self.begin_write().await?;
        if free_bytes >= u64::from(threshold_gb) * 1_000_000_000 {
            sqlx::query("DELETE FROM runtimeMetadata WHERE key=?")
                .bind(&key)
                .execute(&mut *tx)
                .await?;
            tx.commit().await?;
            return Ok(false);
        }
        let crossing = sqlx::query(
            "INSERT INTO runtimeMetadata (key,value,updatedAt) VALUES (?,'1',?) ON CONFLICT(key) DO NOTHING"
        ).bind(&key).bind(format_timestamp(now)).execute(&mut *tx).await?.rows_affected() == 1;
        if crossing {
            let dedupe = format!("{key}.{}", Uuid::new_v4());
            let title = format!("Low disk space on {drive}");
            let body = format!(
                "{drive} has {:.1} GB available, below the configured {threshold_gb} GB threshold. Work continues.",
                free_bytes as f64 / 1_000_000_000.0
            );
            insert_reminder(
                &mut tx,
                BotReminderKind::DiskSpace,
                drive,
                &dedupe,
                bot,
                chat,
                &title,
                &body,
                now,
            )
            .await?;
        }
        tx.commit().await?;
        Ok(crossing)
    }

    #[allow(clippy::too_many_arguments)]
    pub async fn enqueue_bot_reminder(
        &self,
        kind: BotReminderKind,
        ref_id: &str,
        dedupe_key: &str,
        bot_id: &str,
        chat_id: &str,
        title: &str,
        body: &str,
        now: DateTime<Utc>,
    ) -> Result<bool> {
        // The insert checks this again, under the lock.
        let known: bool =
            sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM botReminders WHERE dedupeKey=?)")
                .bind(dedupe_key)
                .fetch_one(self.pool())
                .await?;
        if known {
            return Ok(false);
        }
        let mut tx = self.begin_write().await?;
        let inserted = insert_reminder(
            &mut tx, kind, ref_id, dedupe_key, bot_id, chat_id, title, body, now,
        )
        .await?;
        tx.commit().await?;
        Ok(inserted)
    }

    /// A kind this version does not know, written by a newer one, stays in the
    /// queue for it and holds up nothing else.
    pub async fn queued_bot_reminders(&self) -> Result<Vec<BotReminder>> {
        let rows =
            sqlx::query("SELECT * FROM botReminders WHERE state='queued' ORDER BY createdAt,rowid")
                .fetch_all(self.pool())
                .await?;
        let mut reminders = Vec::with_capacity(rows.len());
        for row in &rows {
            if from_column::<BotReminderKind>(row.try_get("kind")?).is_ok() {
                reminders.push(reminder_from_row(row)?);
            }
        }
        Ok(reminders)
    }

    pub async fn has_queued_schedule_reminder(&self, schedule_id: &str) -> Result<bool> {
        let count: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM botReminders WHERE kind='schedule' AND refId=? AND state='queued'",
        )
        .bind(schedule_id)
        .fetch_one(self.pool())
        .await?;
        Ok(count > 0)
    }

    pub async fn claim_bot_reminders(
        &self,
        ids: &[String],
        batch: &str,
        now: DateTime<Utc>,
    ) -> Result<()> {
        if ids.is_empty() {
            return Ok(());
        }
        let mut tx = self.begin_write().await?;
        for id in ids {
            let changed = sqlx::query(
                "UPDATE botReminders SET state='sending',batchId=?,sentAt=?,blockedReason=NULL WHERE id=? AND state='queued'",
            )
            .bind(batch)
            .bind(format_timestamp(now))
            .bind(id)
            .execute(&mut *tx)
            .await?
            .rows_affected();
            if changed != 1 {
                bail!("A reminder was already handled");
            }
        }
        tx.commit().await?;
        Ok(())
    }

    pub async fn finish_bot_reminders(&self, batch: &str, delivered: bool) -> Result<()> {
        let change = if delivered {
            "state='delivered'"
        } else {
            "state='queued',batchId=NULL,sentAt=NULL"
        };
        sqlx::query(sqlx::AssertSqlSafe(format!(
            "UPDATE botReminders SET {change} WHERE batchId=? AND state='sending'"
        )))
        .bind(batch)
        .execute(self.pool())
        .await?;
        Ok(())
    }

    pub async fn settle_interrupted_bot_reminders(&self) -> Result<()> {
        sqlx::query("UPDATE botReminders SET state='uncertain' WHERE state='sending'")
            .execute(self.pool())
            .await?;
        Ok(())
    }

    pub async fn consume_bot_reminder(&self, id: &str) -> Result<()> {
        sqlx::query("UPDATE botReminders SET state='consumed' WHERE id=? AND state='queued'")
            .bind(id)
            .execute(self.pool())
            .await?;
        Ok(())
    }

    pub async fn consume_schedule_reminders(&self, schedule_id: &str) -> Result<()> {
        sqlx::query(
            "UPDATE botReminders SET state='consumed' WHERE kind='schedule' AND refId=? AND state='queued'",
        )
        .bind(schedule_id)
        .execute(self.pool())
        .await?;
        Ok(())
    }

    /// Queued or sending. A later reminder waits until this one has left.
    pub async fn has_inflight_bot_reminder(
        &self,
        kind: BotReminderKind,
        ref_id: &str,
    ) -> Result<bool> {
        let count: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM botReminders WHERE kind=? AND refId=? AND state IN ('queued','sending')",
        )
        .bind(to_column(kind)?)
        .bind(ref_id)
        .fetch_one(self.pool())
        .await?;
        Ok(count > 0)
    }

    /// Drops queued reminders of this kind. `ref_id` none clears every bot.
    pub async fn consume_queued_bot_reminders(
        &self,
        kind: BotReminderKind,
        ref_id: Option<&str>,
    ) -> Result<()> {
        // Even an update that matches nothing takes the write lock.
        let queued: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM botReminders WHERE kind=?1 AND state='queued' AND (?2 IS NULL OR refId=?2))",
        )
        .bind(to_column(kind)?)
        .bind(ref_id)
        .fetch_one(self.pool())
        .await?;
        if !queued {
            return Ok(());
        }
        sqlx::query(
            "UPDATE botReminders SET state='consumed' WHERE kind=?1 AND state='queued' AND (?2 IS NULL OR refId=?2)",
        )
        .bind(to_column(kind)?)
        .bind(ref_id)
        .execute(self.pool())
        .await?;
        Ok(())
    }

    pub async fn block_bot_reminders(&self, chat_id: &str, reason: &str) -> Result<()> {
        // As for the wakes: read first, and count the wait for a change.
        let news: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM botReminders WHERE chatId=?1 AND state='queued' AND blockedReason IS NOT ?2)",
        )
        .bind(chat_id)
        .bind(reason)
        .fetch_one(self.pool())
        .await?;
        if !news {
            return Ok(());
        }
        let mut tx = self.begin_write().await?;
        sqlx::query("UPDATE botReminders SET blockedReason=?1 WHERE chatId=?2 AND state='queued' AND blockedReason IS NOT ?1")
            .bind(reason)
            .bind(chat_id)
            .execute(&mut *tx)
            .await?;
        tx.commit().await?;
        Ok(())
    }

    /// Counts wake and reminder batches together so a coalesced message counts once.
    pub async fn bot_wake_and_reminder_batches_since(
        &self,
        bot_id: &str,
        since: DateTime<Utc>,
    ) -> Result<i64> {
        let since = format_timestamp(since);
        Ok(sqlx::query_scalar(
            "SELECT COUNT(DISTINCT batchId) FROM (
                SELECT batchId FROM botWakes WHERE botId=?1 AND sentAt>=?2 AND batchId IS NOT NULL
                UNION
                SELECT batchId FROM botReminders WHERE botId=?1 AND sentAt>=?2 AND batchId IS NOT NULL
            )",
        )
        .bind(bot_id)
        .bind(since)
        .fetch_one(self.pool())
        .await?)
    }
}

#[cfg(test)]
mod tests {
    use super::super::bot_assignment_store_tests::{id, store};
    use super::*;

    #[tokio::test]
    async fn reminders_dedupe_coalesce_with_batches_and_settle_after_restart() {
        let (_dir, store) = store().await;
        let bot = id(1);
        let now = Utc::now();
        assert!(store
            .enqueue_bot_reminder(
                BotReminderKind::Schedule,
                "sched-1",
                "schedule:sched-1:t1",
                &bot,
                "chat-1",
                "Check build",
                "Look at CI",
                now,
            )
            .await
            .unwrap());
        assert!(!store
            .enqueue_bot_reminder(
                BotReminderKind::Schedule,
                "sched-1",
                "schedule:sched-1:t1",
                &bot,
                "chat-1",
                "Check build",
                "Look at CI",
                now,
            )
            .await
            .unwrap());
        let queued = store.queued_bot_reminders().await.unwrap();
        assert_eq!(queued.len(), 1);
        assert!(store.has_queued_schedule_reminder("sched-1").await.unwrap());
        store
            .claim_bot_reminders(&[queued[0].id.clone()], "batch-1", now)
            .await
            .unwrap();
        store.finish_bot_reminders("batch-1", false).await.unwrap();
        assert_eq!(store.queued_bot_reminders().await.unwrap().len(), 1);
        store
            .claim_bot_reminders(&[queued[0].id.clone()], "batch-1", now)
            .await
            .unwrap();
        store.settle_interrupted_bot_reminders().await.unwrap();
        assert!(store.queued_bot_reminders().await.unwrap().is_empty());
        assert_eq!(
            store
                .bot_wake_and_reminder_batches_since(&bot, now - chrono::Duration::minutes(1))
                .await
                .unwrap(),
            1
        );
    }

    #[tokio::test]
    async fn a_kind_of_a_newer_version_is_passed_over() {
        let (_dir, store) = store().await;
        let now = Utc::now();
        for key in ["first", "new", "last"] {
            store
                .enqueue_bot_reminder(
                    BotReminderKind::Todo,
                    "ref",
                    key,
                    &id(1),
                    "chat-1",
                    key,
                    "body",
                    now,
                )
                .await
                .unwrap();
        }
        sqlx::query("UPDATE botReminders SET kind='somethingNewer' WHERE dedupeKey='new'")
            .execute(store.pool())
            .await
            .unwrap();
        let queued = store.queued_bot_reminders().await.unwrap();
        let titles: Vec<_> = queued.iter().map(|row| row.title.as_str()).collect();
        assert_eq!(titles, ["first", "last"]);

        let (kind, state): (String, String) =
            sqlx::query_as("SELECT kind,state FROM botReminders WHERE dedupeKey='new'")
                .fetch_one(store.pool())
                .await
                .unwrap();
        assert_eq!(kind, "somethingNewer");
        assert_eq!(state, "queued");
    }
}

#[cfg(test)]
#[tokio::test]
async fn disk_space_reminder_rearms_after_recovery_per_drive() {
    let dir = tempfile::tempdir().unwrap();
    let store = RuntimeStore::open_for_test(dir.path()).await.unwrap();
    let now = Utc::now();
    let observe =
        |drive, free| store.observe_dispatch_disk_space(drive, free, 2, "lead", "chat", now);
    assert!(observe("D:", 1_000_000_000).await.unwrap());
    assert!(!observe("D:", 1).await.unwrap());
    assert!(observe("E:", 1).await.unwrap());
    assert!(!observe("D:", 2_000_000_000).await.unwrap());
    assert!(observe("D:", 1).await.unwrap());
    assert!(!observe("E:", 1).await.unwrap());
    assert!(!observe("F:", 2_000_000_000).await.unwrap());
}

#[cfg(test)]
#[tokio::test]
async fn disk_space_thresholds_normalize_and_persist() {
    let dir = tempfile::tempdir().unwrap();
    let store = RuntimeStore::open_for_test(dir.path()).await.unwrap();
    assert!(store.disk_space_thresholds_gb().await.unwrap().is_empty());

    let mut input = BTreeMap::new();
    input.insert("c".into(), 10);
    input.insert("d:\\".into(), 25);
    input.insert("E:".into(), 0);
    let saved = store.set_disk_space_thresholds_gb(&input).await.unwrap();
    assert_eq!(
        saved,
        BTreeMap::from([("C:".to_owned(), 10), ("D:".to_owned(), 25)])
    );
    assert_eq!(store.disk_space_thresholds_gb().await.unwrap(), saved);

    let mut dup = BTreeMap::new();
    dup.insert("c".into(), 5);
    dup.insert("C:".into(), 10);
    assert!(normalize_disk_space_thresholds(&dup).is_err());

    let mut bad = BTreeMap::new();
    bad.insert("12:".into(), 5);
    assert!(normalize_disk_space_thresholds(&bad).is_err());

    let mut too_big = BTreeMap::new();
    too_big.insert("C:".into(), MAX_DISK_SPACE_THRESHOLD_GB + 1);
    assert!(normalize_disk_space_thresholds(&too_big).is_err());
}
