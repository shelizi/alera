//! Durable pause records for dispatched or followed Agents that stopped due to
//! quota exhaustion or rate limiting.
use super::{
    bot_wake_store::{from_column, to_column},
    store::{format_timestamp, parse_timestamp},
    RuntimeStore,
};
use anyhow::Result;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use sqlx::{sqlite::SqliteRow, Row, SqliteConnection};
use std::collections::HashMap;

const MAX_REASON_CHARS: usize = 400;
const MAX_RESET_TEXT_CHARS: usize = 120;

pub(super) const BOT_QUOTA_PAUSE_SCHEMA: &[&str] = &[
    "CREATE TABLE IF NOT EXISTS botQuotaPauses (
        assignmentId TEXT PRIMARY KEY REFERENCES botAssignments(id) ON DELETE CASCADE,
        botId TEXT NOT NULL,
        chatId TEXT NOT NULL,
        kind TEXT NOT NULL,
        reason TEXT NOT NULL,
        resetsAt TEXT,
        resetText TEXT,
        menuOpen INTEGER NOT NULL DEFAULT 0,
        pauseEpoch INTEGER NOT NULL DEFAULT 1,
        menuNotifiedAt TEXT,
        resumedAt TEXT,
        resumeMessageId TEXT,
        sessionId TEXT,
        sessionInstance INTEGER,
        stoppedAt TEXT NOT NULL,
        updatedAt TEXT NOT NULL
    );",
    "CREATE INDEX IF NOT EXISTS botQuotaPauseDueIdx ON botQuotaPauses(resumedAt,resetsAt);",
];

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum BotQuotaPauseKind {
    QuotaExhausted,
    RateLimited,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BotQuotaPause {
    pub assignment_id: String,
    pub bot_id: String,
    pub chat_id: String,
    pub kind: BotQuotaPauseKind,
    pub reason: String,
    pub resets_at: Option<DateTime<Utc>>,
    pub reset_text: Option<String>,
    pub menu_open: bool,
    pub pause_epoch: i64,
    pub menu_notified_at: Option<DateTime<Utc>>,
    pub resumed_at: Option<DateTime<Utc>>,
    pub resume_message_id: Option<String>,
    pub session_id: Option<String>,
    pub session_instance: Option<u64>,
    pub stopped_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Clone, Debug)]
pub struct NewBotQuotaPause {
    pub assignment_id: String,
    pub bot_id: String,
    pub chat_id: String,
    pub kind: BotQuotaPauseKind,
    pub reason: String,
    pub resets_at: Option<DateTime<Utc>>,
    pub reset_text: Option<String>,
    pub menu_open: bool,
    pub session_id: Option<String>,
    pub session_instance: Option<u64>,
}

fn short(text: &str, max: usize) -> String {
    text.chars()
        .filter(|c| !c.is_control())
        .take(max)
        .collect::<String>()
        .trim()
        .to_owned()
}

fn pause_from_row(row: &SqliteRow) -> Result<BotQuotaPause> {
    let time = |name: &str| -> Result<Option<DateTime<Utc>>> {
        Ok(row
            .try_get::<Option<String>, _>(name)?
            .map(|value| parse_timestamp(&value)))
    };
    Ok(BotQuotaPause {
        assignment_id: row.try_get("assignmentId")?,
        bot_id: row.try_get("botId")?,
        chat_id: row.try_get("chatId")?,
        kind: from_column(row.try_get("kind")?)?,
        reason: row.try_get("reason")?,
        resets_at: time("resetsAt")?,
        reset_text: row.try_get("resetText")?,
        menu_open: row.try_get::<i64, _>("menuOpen")? != 0,
        pause_epoch: row.try_get("pauseEpoch")?,
        menu_notified_at: time("menuNotifiedAt")?,
        resumed_at: time("resumedAt")?,
        resume_message_id: row.try_get("resumeMessageId")?,
        session_id: row.try_get("sessionId")?,
        session_instance: row
            .try_get::<Option<i64>, _>("sessionInstance")?
            .map(|value| value as u64),
        stopped_at: parse_timestamp(&row.try_get::<String, _>("stoppedAt")?),
        updated_at: parse_timestamp(&row.try_get::<String, _>("updatedAt")?),
    })
}

pub(super) async fn has_open_quota_pause(
    connection: &mut SqliteConnection,
    assignment_id: &str,
) -> Result<bool> {
    Ok(sqlx::query_scalar::<_, i64>(
        "SELECT EXISTS(SELECT 1 FROM botQuotaPauses WHERE assignmentId=? AND resumedAt IS NULL)",
    )
    .bind(assignment_id)
    .fetch_one(connection)
    .await?
        != 0)
}

impl RuntimeStore {
    /// Stores a quota pause for `assignment_id`. Returns `(pause, is_new_episode)`.
    /// An already-open pause keeps its episode and does not re-notify when the
    /// same stop is seen again.
    pub async fn record_bot_quota_pause(
        &self,
        new: NewBotQuotaPause,
        now: DateTime<Utc>,
    ) -> Result<(BotQuotaPause, bool)> {
        let mut tx = self.pool().begin_with("BEGIN IMMEDIATE").await?;
        let existing = sqlx::query("SELECT * FROM botQuotaPauses WHERE assignmentId=?")
            .bind(&new.assignment_id)
            .fetch_optional(&mut *tx)
            .await?
            .as_ref()
            .map(pause_from_row)
            .transpose()?;
        let kind = to_column(new.kind)?;
        let reason = short(&new.reason, MAX_REASON_CHARS);
        let reset_text = new
            .reset_text
            .as_deref()
            .map(|t| short(t, MAX_RESET_TEXT_CHARS));
        let resets_at = new.resets_at.map(format_timestamp);
        let at = format_timestamp(now);
        let is_new_episode = match &existing {
            None => true,
            Some(old) => old.resumed_at.is_some(),
        };
        if let Some(old) = existing {
            if is_new_episode {
                let next_epoch = old.pause_epoch + 1;
                sqlx::query(
                    "UPDATE botQuotaPauses SET botId=?,chatId=?,kind=?,reason=?,resetsAt=?,resetText=?,menuOpen=?,pauseEpoch=?,menuNotifiedAt=NULL,resumedAt=NULL,resumeMessageId=NULL,sessionId=?,sessionInstance=?,stoppedAt=?,updatedAt=? WHERE assignmentId=?",
                )
                .bind(&new.bot_id)
                .bind(&new.chat_id)
                .bind(&kind)
                .bind(&reason)
                .bind(&resets_at)
                .bind(&reset_text)
                .bind(i64::from(new.menu_open))
                .bind(next_epoch)
                .bind(&new.session_id)
                .bind(new.session_instance.map(|v| v as i64))
                .bind(&at)
                .bind(&at)
                .bind(&new.assignment_id)
                .execute(&mut *tx)
                .await?;
            } else {
                // Keep any earlier explicit reset time when a follow-up signal lacks one.
                sqlx::query(
                    "UPDATE botQuotaPauses SET kind=?,reason=?,resetsAt=COALESCE(?,resetsAt),resetText=COALESCE(?,resetText),menuOpen=?,sessionId=?,sessionInstance=?,updatedAt=? WHERE assignmentId=?",
                )
                .bind(&kind)
                .bind(&reason)
                .bind(&resets_at)
                .bind(&reset_text)
                .bind(i64::from(new.menu_open || old.menu_open))
                .bind(&new.session_id)
                .bind(new.session_instance.map(|v| v as i64))
                .bind(&at)
                .bind(&new.assignment_id)
                .execute(&mut *tx)
                .await?;
            }
        } else {
            sqlx::query(
                "INSERT INTO botQuotaPauses(assignmentId,botId,chatId,kind,reason,resetsAt,resetText,menuOpen,pauseEpoch,sessionId,sessionInstance,stoppedAt,updatedAt) VALUES(?,?,?,?,?,?,?,?,1,?,?,?,?)",
            )
            .bind(&new.assignment_id)
            .bind(&new.bot_id)
            .bind(&new.chat_id)
            .bind(&kind)
            .bind(&reason)
            .bind(&resets_at)
            .bind(&reset_text)
            .bind(i64::from(new.menu_open))
            .bind(&new.session_id)
            .bind(new.session_instance.map(|v| v as i64))
            .bind(&at)
            .bind(&at)
            .execute(&mut *tx)
            .await?;
        }
        let saved = sqlx::query("SELECT * FROM botQuotaPauses WHERE assignmentId=?")
            .bind(&new.assignment_id)
            .fetch_one(&mut *tx)
            .await?;
        let saved = pause_from_row(&saved)?;
        tx.commit().await?;
        Ok((saved, is_new_episode))
    }

    pub async fn bot_quota_pause(&self, assignment_id: &str) -> Result<Option<BotQuotaPause>> {
        sqlx::query("SELECT * FROM botQuotaPauses WHERE assignmentId=?")
            .bind(assignment_id)
            .fetch_optional(self.pool())
            .await?
            .as_ref()
            .map(pause_from_row)
            .transpose()
    }

    pub async fn bot_quota_pauses(&self, bot_id: &str) -> Result<HashMap<String, BotQuotaPause>> {
        let rows = sqlx::query("SELECT * FROM botQuotaPauses WHERE botId=?")
            .bind(bot_id)
            .fetch_all(self.pool())
            .await?;
        let mut out = HashMap::with_capacity(rows.len());
        for row in &rows {
            let pause = pause_from_row(row)?;
            out.insert(pause.assignment_id.clone(), pause);
        }
        Ok(out)
    }

    pub async fn open_bot_quota_pauses(&self) -> Result<Vec<BotQuotaPause>> {
        sqlx::query("SELECT * FROM botQuotaPauses WHERE resumedAt IS NULL ORDER BY COALESCE(resetsAt,stoppedAt),rowid")
            .fetch_all(self.pool())
            .await?
            .iter()
            .map(pause_from_row)
            .collect()
    }

    pub async fn set_quota_pause_menu_open(
        &self,
        assignment_id: &str,
        open: bool,
        now: DateTime<Utc>,
    ) -> Result<bool> {
        let changed = sqlx::query(
            "UPDATE botQuotaPauses SET menuOpen=?,updatedAt=? WHERE assignmentId=? AND menuOpen<>?",
        )
        .bind(i64::from(open))
        .bind(format_timestamp(now))
        .bind(assignment_id)
        .bind(i64::from(open))
        .execute(self.pool())
        .await?
        .rows_affected();
        Ok(changed == 1)
    }

    pub async fn mark_quota_menu_notified(
        &self,
        assignment_id: &str,
        pause_epoch: i64,
        now: DateTime<Utc>,
    ) -> Result<bool> {
        let at = format_timestamp(now);
        let changed = sqlx::query(
            "UPDATE botQuotaPauses SET menuNotifiedAt=?,updatedAt=? WHERE assignmentId=? AND pauseEpoch=? AND resumedAt IS NULL AND menuNotifiedAt IS NULL",
        )
        .bind(&at)
        .bind(&at)
        .bind(assignment_id)
        .bind(pause_epoch)
        .execute(self.pool())
        .await?
        .rows_affected();
        Ok(changed == 1)
    }

    /// Atomically claims the single automatic resume allowed for this pause episode.
    pub async fn claim_quota_resume(
        &self,
        assignment_id: &str,
        pause_epoch: i64,
        now: DateTime<Utc>,
    ) -> Result<bool> {
        let at = format_timestamp(now);
        let changed = sqlx::query(
            "UPDATE botQuotaPauses SET resumedAt=?,updatedAt=? WHERE assignmentId=? AND pauseEpoch=? AND resumedAt IS NULL",
        )
        .bind(&at)
        .bind(&at)
        .bind(assignment_id)
        .bind(pause_epoch)
        .execute(self.pool())
        .await?
        .rows_affected();
        Ok(changed == 1)
    }

    pub async fn set_quota_resume_message_id(
        &self,
        assignment_id: &str,
        pause_epoch: i64,
        message_id: &str,
        now: DateTime<Utc>,
    ) -> Result<()> {
        sqlx::query(
            "UPDATE botQuotaPauses SET resumeMessageId=?,updatedAt=? WHERE assignmentId=? AND pauseEpoch=?",
        )
        .bind(message_id)
        .bind(format_timestamp(now))
        .bind(assignment_id)
        .bind(pause_epoch)
        .execute(self.pool())
        .await?;
        Ok(())
    }

    pub async fn clear_bot_quota_pause(&self, assignment_id: &str) -> Result<bool> {
        let changed = sqlx::query("DELETE FROM botQuotaPauses WHERE assignmentId=?")
            .bind(assignment_id)
            .execute(self.pool())
            .await?
            .rows_affected();
        Ok(changed > 0)
    }

    pub async fn set_bot_assignment_last_error(
        &self,
        assignment_id: &str,
        error: Option<&str>,
    ) -> Result<()> {
        let value = error.map(|text| short(text, 1000));
        sqlx::query("UPDATE botAssignments SET lastError=? WHERE id=?")
            .bind(value)
            .bind(assignment_id)
            .execute(self.pool())
            .await?;
        Ok(())
    }

    pub async fn rebind_bot_quota_pause(
        &self,
        assignment_id: &str,
        session_instance: u64,
        now: DateTime<Utc>,
    ) -> Result<()> {
        sqlx::query("UPDATE botQuotaPauses SET sessionInstance=?,updatedAt=? WHERE assignmentId=?")
            .bind(session_instance as i64)
            .bind(format_timestamp(now))
            .bind(assignment_id)
            .execute(self.pool())
            .await?;
        Ok(())
    }

    /// True if another non-failed assignment for this Bot took over the same
    /// worktree after the pause started.
    pub async fn has_newer_bot_assignment_in_workspace(
        &self,
        bot_id: &str,
        workspace_id: &str,
        excluding_id: &str,
        since: DateTime<Utc>,
    ) -> Result<bool> {
        if workspace_id.is_empty() {
            return Ok(false);
        }
        let found: i64 = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM botAssignments WHERE botId=? AND workspaceId=? AND id<>? AND state<>'failed' AND createdAt>=?)",
        )
        .bind(bot_id)
        .bind(workspace_id)
        .bind(excluding_id)
        .bind(format_timestamp(since))
        .fetch_one(self.pool())
        .await?;
        Ok(found != 0)
    }
}
