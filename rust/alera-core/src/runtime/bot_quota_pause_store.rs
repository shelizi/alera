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

/// Setting key controlling whether quota-paused Agents auto-resume when quota
/// recovers or reset time passes. Defaults to `true`.
pub const QUOTA_AUTO_RESUME_KEY: &str = "bots.quotaAutoResume";
/// Stop auto-resuming after this many consecutive auto-resumes on one
/// assignment without user intervention or a completed non-quota report.
pub const MAX_CONSECUTIVE_AUTO_RESUMES: i64 = 3;
/// Setting key controlling handover when quota reset takes too long.
pub const QUOTA_HANDOVER_KEY: &str = "agents.quotaHandover";
/// Setting key for the wait threshold (in minutes) before handing over.
pub const QUOTA_HANDOVER_AFTER_MINUTES_KEY: &str = "agents.quotaHandoverAfterMinutes";
pub const DEFAULT_QUOTA_HANDOVER_AFTER_MINUTES: i64 = 60;
pub const UNKNOWN_RESET_HANDOVER_AFTER_MINUTES: i64 = 30;
pub const MAX_QUOTA_HANDOVERS: i64 = 2;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum QuotaHandoverMode {
    Off,
    AskLead,
    #[default]
    Auto,
}

impl QuotaHandoverMode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::AskLead => "askLead",
            Self::Auto => "auto",
        }
    }

    pub fn from_stored(value: &str) -> Option<Self> {
        match value.trim() {
            "off" => Some(Self::Off),
            "askLead" => Some(Self::AskLead),
            "auto" => Some(Self::Auto),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BotQuotaHandover {
    pub old_assignment_id: String,
    pub new_assignment_id: String,
    pub root_assignment_id: String,
    pub handover_number: i64,
    pub to_profile_name: String,
    pub to_agent_type: String,
    pub state: String,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Clone, Debug)]
pub struct NewQuotaHandover {
    pub old_assignment_id: String,
    pub new_assignment_id: String,
    pub new_task: String,
    pub profile_id: String,
    pub profile_name: String,
    pub agent_type: String,
    pub work_type: Option<String>,
}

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
        tabId TEXT,
        conversationId TEXT,
        accountKey TEXT,
        consecutiveAutoResumes INTEGER NOT NULL DEFAULT 0,
        limitReachedAt TEXT,
        menuDismissEpoch INTEGER,
        unverifiedNotifiedAt TEXT,
        handoverNotifiedAt TEXT,
        stoppedAt TEXT NOT NULL,
        updatedAt TEXT NOT NULL
    );",
    "CREATE INDEX IF NOT EXISTS botQuotaPauseDueIdx ON botQuotaPauses(resumedAt,resetsAt);",
    "CREATE TABLE IF NOT EXISTS botQuotaAccountResumes (
        agent TEXT NOT NULL,
        accountKey TEXT NOT NULL,
        lastResumedAt TEXT NOT NULL,
        lastAssignmentId TEXT NOT NULL,
        haltedAt TEXT,
        haltedByAssignmentId TEXT,
        PRIMARY KEY(agent,accountKey)
    );",
    "CREATE TABLE IF NOT EXISTS botQuotaHandovers (
        oldAssignmentId TEXT PRIMARY KEY REFERENCES botAssignments(id) ON DELETE CASCADE,
        newAssignmentId TEXT NOT NULL UNIQUE,
        rootAssignmentId TEXT NOT NULL,
        handoverNumber INTEGER NOT NULL,
        toProfileName TEXT NOT NULL,
        toAgentType TEXT NOT NULL,
        state TEXT NOT NULL CHECK(state IN ('starting','done','rolledBack')),
        createdAt TEXT NOT NULL,
        updatedAt TEXT NOT NULL
    );",
    "CREATE INDEX IF NOT EXISTS botQuotaHandoversRootIdx ON botQuotaHandovers(rootAssignmentId,state);",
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
    pub tab_id: Option<String>,
    pub conversation_id: Option<String>,
    pub account_key: Option<String>,
    pub consecutive_auto_resumes: i64,
    pub limit_reached_at: Option<DateTime<Utc>>,
    pub menu_dismiss_epoch: Option<i64>,
    pub unverified_notified_at: Option<DateTime<Utc>>,
    pub handover_notified_at: Option<DateTime<Utc>>,
    pub stopped_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BotQuotaAccountState {
    pub agent: String,
    pub account_key: String,
    pub last_resumed_at: DateTime<Utc>,
    pub last_assignment_id: String,
    pub halted_at: Option<DateTime<Utc>>,
    pub halted_by_assignment_id: Option<String>,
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
    pub tab_id: Option<String>,
    pub conversation_id: Option<String>,
    pub account_key: Option<String>,
}

fn short(text: &str, max: usize) -> String {
    text.chars()
        .filter(|c| !c.is_control())
        .take(max)
        .collect::<String>()
        .trim()
        .to_owned()
}

/// A kind written by a newer Host is left alone instead of failing the list.
fn known_kind(row: &SqliteRow) -> bool {
    row.try_get::<String, _>("kind")
        .is_ok_and(|name| from_column::<BotQuotaPauseKind>(name).is_ok())
}

pub(super) fn pause_from_row(row: &SqliteRow) -> Result<BotQuotaPause> {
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
        tab_id: row.try_get("tabId")?,
        conversation_id: row.try_get("conversationId")?,
        account_key: row.try_get("accountKey")?,
        consecutive_auto_resumes: row.try_get("consecutiveAutoResumes")?,
        limit_reached_at: time("limitReachedAt")?,
        menu_dismiss_epoch: row.try_get("menuDismissEpoch")?,
        unverified_notified_at: time("unverifiedNotifiedAt")?,
        handover_notified_at: time("handoverNotifiedAt")?,
        stopped_at: parse_timestamp(&row.try_get::<String, _>("stoppedAt")?),
        updated_at: parse_timestamp(&row.try_get::<String, _>("updatedAt")?),
    })
}

fn account_state_from_row(row: &SqliteRow) -> Result<BotQuotaAccountState> {
    Ok(BotQuotaAccountState {
        agent: row.try_get("agent")?,
        account_key: row.try_get("accountKey")?,
        last_resumed_at: parse_timestamp(&row.try_get::<String, _>("lastResumedAt")?),
        last_assignment_id: row.try_get("lastAssignmentId")?,
        halted_at: row
            .try_get::<Option<String>, _>("haltedAt")?
            .map(|value| parse_timestamp(&value)),
        halted_by_assignment_id: row.try_get("haltedByAssignmentId")?,
    })
}

pub(super) fn handover_from_row(row: &SqliteRow) -> Result<BotQuotaHandover> {
    Ok(BotQuotaHandover {
        old_assignment_id: row.try_get("oldAssignmentId")?,
        new_assignment_id: row.try_get("newAssignmentId")?,
        root_assignment_id: row.try_get("rootAssignmentId")?,
        handover_number: row.try_get("handoverNumber")?,
        to_profile_name: row.try_get("toProfileName")?,
        to_agent_type: row.try_get("toAgentType")?,
        state: row.try_get("state")?,
        created_at: parse_timestamp(&row.try_get::<String, _>("createdAt")?),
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
    pub async fn bot_quota_auto_resume(&self) -> Result<bool> {
        let saved = self.get_metadata(QUOTA_AUTO_RESUME_KEY).await?;
        Ok(match saved.as_deref().map(str::trim) {
            Some("false" | "0") => false,
            _ => true,
        })
    }

    pub async fn set_bot_quota_auto_resume(&self, enabled: bool) -> Result<()> {
        sqlx::query(
            "INSERT INTO runtimeMetadata(key,value,updatedAt) VALUES(?,?,strftime('%Y-%m-%dT%H:%M:%fZ','now')) ON CONFLICT(key) DO UPDATE SET value=excluded.value,updatedAt=excluded.updatedAt",
        )
        .bind(QUOTA_AUTO_RESUME_KEY)
        .bind(if enabled { "true" } else { "false" })
        .execute(self.pool())
        .await?;
        Ok(())
    }

    pub async fn bot_quota_handover_mode(&self) -> Result<QuotaHandoverMode> {
        let saved = self.get_metadata(QUOTA_HANDOVER_KEY).await?;
        Ok(saved
            .as_deref()
            .and_then(QuotaHandoverMode::from_stored)
            .unwrap_or_default())
    }

    pub async fn set_bot_quota_handover_mode(&self, mode: QuotaHandoverMode) -> Result<()> {
        self.set_metadata(QUOTA_HANDOVER_KEY, mode.as_str()).await
    }

    pub async fn bot_quota_handover_after_minutes(&self) -> Result<i64> {
        let saved = self.get_metadata(QUOTA_HANDOVER_AFTER_MINUTES_KEY).await?;
        Ok(saved
            .as_deref()
            .and_then(|v| v.trim().parse::<i64>().ok())
            .filter(|m| (1..=1440).contains(m))
            .unwrap_or(DEFAULT_QUOTA_HANDOVER_AFTER_MINUTES))
    }

    pub async fn set_bot_quota_handover_after_minutes(&self, minutes: i64) -> Result<()> {
        let clamped = minutes.clamp(1, 1440);
        self.set_metadata(QUOTA_HANDOVER_AFTER_MINUTES_KEY, &clamped.to_string())
            .await
    }

    pub async fn set_bot_assignment_dispatch_meta(
        &self,
        assignment_id: &str,
        user_named: bool,
        work_type: Option<&str>,
    ) -> Result<()> {
        sqlx::query("UPDATE botAssignments SET userNamed=?,workType=? WHERE id=?")
            .bind(i64::from(user_named))
            .bind(work_type.map(|t| short(t, 64)))
            .bind(assignment_id)
            .execute(self.pool())
            .await?;
        Ok(())
    }

    pub async fn bot_assignment_dispatch_meta(
        &self,
        assignment_id: &str,
    ) -> Result<(bool, Option<String>)> {
        let row = sqlx::query("SELECT userNamed,workType FROM botAssignments WHERE id=?")
            .bind(assignment_id)
            .fetch_optional(self.pool())
            .await?;
        let Some(row) = row else {
            return Ok((false, None));
        };
        let user_named = row.try_get::<Option<i64>, _>("userNamed")?.unwrap_or(0) != 0;
        let work_type = row.try_get::<Option<String>, _>("workType")?;
        Ok((user_named, work_type))
    }

    pub async fn mark_quota_handover_notified(
        &self,
        assignment_id: &str,
        pause_epoch: i64,
        now: DateTime<Utc>,
    ) -> Result<bool> {
        let at = format_timestamp(now);
        let changed = sqlx::query(
            "UPDATE botQuotaPauses SET handoverNotifiedAt=?,updatedAt=? WHERE assignmentId=? AND pauseEpoch=? AND resumedAt IS NULL AND handoverNotifiedAt IS NULL",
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

    /// Stores a quota pause for `assignment_id`. Returns `(pause, is_new_episode)`.
    /// An already-open pause keeps its episode and does not re-notify when the
    /// same stop is seen again. A new episode after an auto-resume preserves
    /// `consecutive_auto_resumes` and latches `limit_reached_at` after 3 tries.
    pub async fn record_bot_quota_pause(
        &self,
        new: NewBotQuotaPause,
        now: DateTime<Utc>,
    ) -> Result<(BotQuotaPause, bool)> {
        let mut tx = self.begin_write().await?;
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
                let limit_reached_at =
                    if old.consecutive_auto_resumes >= MAX_CONSECUTIVE_AUTO_RESUMES {
                        old.limit_reached_at
                            .map(format_timestamp)
                            .or_else(|| Some(at.clone()))
                    } else {
                        old.limit_reached_at.map(format_timestamp)
                    };
                sqlx::query(
                    "UPDATE botQuotaPauses SET botId=?,chatId=?,kind=?,reason=?,resetsAt=?,resetText=?,menuOpen=?,pauseEpoch=?,menuNotifiedAt=NULL,resumedAt=NULL,resumeMessageId=NULL,sessionId=?,sessionInstance=?,tabId=COALESCE(?,tabId),conversationId=COALESCE(?,conversationId),accountKey=COALESCE(?,accountKey),limitReachedAt=?,menuDismissEpoch=NULL,unverifiedNotifiedAt=NULL,handoverNotifiedAt=NULL,stoppedAt=?,updatedAt=? WHERE assignmentId=?",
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
                .bind(&new.tab_id)
                .bind(&new.conversation_id)
                .bind(&new.account_key)
                .bind(&limit_reached_at)
                .bind(&at)
                .bind(&at)
                .bind(&new.assignment_id)
                .execute(&mut *tx)
                .await?;
            } else {
                // Keep any earlier explicit reset time and identity hints when a follow-up signal lacks them.
                sqlx::query(
                    "UPDATE botQuotaPauses SET kind=?,reason=?,resetsAt=COALESCE(?,resetsAt),resetText=COALESCE(?,resetText),menuOpen=?,sessionId=?,sessionInstance=?,tabId=COALESCE(?,tabId),conversationId=COALESCE(?,conversationId),accountKey=COALESCE(?,accountKey),updatedAt=? WHERE assignmentId=?",
                )
                .bind(&kind)
                .bind(&reason)
                .bind(&resets_at)
                .bind(&reset_text)
                .bind(i64::from(new.menu_open || old.menu_open))
                .bind(&new.session_id)
                .bind(new.session_instance.map(|v| v as i64))
                .bind(&new.tab_id)
                .bind(&new.conversation_id)
                .bind(&new.account_key)
                .bind(&at)
                .bind(&new.assignment_id)
                .execute(&mut *tx)
                .await?;
            }
        } else {
            sqlx::query(
                "INSERT INTO botQuotaPauses(assignmentId,botId,chatId,kind,reason,resetsAt,resetText,menuOpen,pauseEpoch,sessionId,sessionInstance,tabId,conversationId,accountKey,consecutiveAutoResumes,stoppedAt,updatedAt) VALUES(?,?,?,?,?,?,?,?,1,?,?,?,?,?,0,?,?)",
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
            .bind(&new.tab_id)
            .bind(&new.conversation_id)
            .bind(&new.account_key)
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
        for row in rows.iter().filter(|row| known_kind(row)) {
            let pause = pause_from_row(row)?;
            out.insert(pause.assignment_id.clone(), pause);
        }
        Ok(out)
    }

    pub async fn open_bot_quota_pauses(&self) -> Result<Vec<BotQuotaPause>> {
        sqlx::query("SELECT * FROM botQuotaPauses WHERE resumedAt IS NULL ORDER BY stoppedAt,rowid")
            .fetch_all(self.pool())
            .await?
            .iter()
            .filter(|row| known_kind(row))
            .map(pause_from_row)
            .collect()
    }

    pub async fn open_bot_quota_pauses_map(&self) -> Result<HashMap<String, BotQuotaPause>> {
        let open = self.open_bot_quota_pauses().await?;
        Ok(open
            .into_iter()
            .map(|pause| (pause.assignment_id.clone(), pause))
            .collect())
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

    pub async fn mark_quota_menu_dismiss_attempted(
        &self,
        assignment_id: &str,
        pause_epoch: i64,
        now: DateTime<Utc>,
    ) -> Result<bool> {
        let changed = sqlx::query(
            "UPDATE botQuotaPauses SET menuDismissEpoch=?,updatedAt=? WHERE assignmentId=? AND pauseEpoch=? AND resumedAt IS NULL AND (menuDismissEpoch IS NULL OR menuDismissEpoch<>?)",
        )
        .bind(pause_epoch)
        .bind(format_timestamp(now))
        .bind(assignment_id)
        .bind(pause_epoch)
        .bind(pause_epoch)
        .execute(self.pool())
        .await?
        .rows_affected();
        Ok(changed == 1)
    }

    pub async fn mark_quota_unverified_notified(
        &self,
        assignment_id: &str,
        pause_epoch: i64,
        now: DateTime<Utc>,
    ) -> Result<bool> {
        let at = format_timestamp(now);
        let changed = sqlx::query(
            "UPDATE botQuotaPauses SET unverifiedNotifiedAt=?,updatedAt=? WHERE assignmentId=? AND pauseEpoch=? AND resumedAt IS NULL AND unverifiedNotifiedAt IS NULL",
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
            "UPDATE botQuotaPauses SET resumedAt=?,consecutiveAutoResumes=consecutiveAutoResumes+1,updatedAt=? WHERE assignmentId=? AND pauseEpoch=? AND resumedAt IS NULL AND limitReachedAt IS NULL AND consecutiveAutoResumes<?",
        )
        .bind(&at)
        .bind(&at)
        .bind(assignment_id)
        .bind(pause_epoch)
        .bind(MAX_CONSECUTIVE_AUTO_RESUMES)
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

    pub async fn rebind_bot_quota_pause_session(
        &self,
        assignment_id: &str,
        session_id: &str,
        session_instance: u64,
        tab_id: Option<&str>,
        now: DateTime<Utc>,
    ) -> Result<()> {
        sqlx::query(
            "UPDATE botQuotaPauses SET sessionId=?,sessionInstance=?,tabId=COALESCE(?,tabId),updatedAt=? WHERE assignmentId=?",
        )
        .bind(session_id)
        .bind(session_instance as i64)
        .bind(tab_id)
        .bind(format_timestamp(now))
        .bind(assignment_id)
        .execute(self.pool())
        .await?;
        Ok(())
    }

    pub async fn bot_quota_account_state(
        &self,
        agent: &str,
        account_key: &str,
    ) -> Result<Option<BotQuotaAccountState>> {
        sqlx::query("SELECT * FROM botQuotaAccountResumes WHERE agent=? AND accountKey=?")
            .bind(agent)
            .bind(account_key)
            .fetch_optional(self.pool())
            .await?
            .as_ref()
            .map(account_state_from_row)
            .transpose()
    }

    pub async fn record_quota_account_resume(
        &self,
        agent: &str,
        account_key: &str,
        assignment_id: &str,
        now: DateTime<Utc>,
    ) -> Result<()> {
        let at = format_timestamp(now);
        sqlx::query(
            "INSERT INTO botQuotaAccountResumes(agent,accountKey,lastResumedAt,lastAssignmentId,haltedAt,haltedByAssignmentId) VALUES(?,?,?,?,NULL,NULL) ON CONFLICT(agent,accountKey) DO UPDATE SET lastResumedAt=excluded.lastResumedAt,lastAssignmentId=excluded.lastAssignmentId,haltedAt=NULL,haltedByAssignmentId=NULL",
        )
        .bind(agent)
        .bind(account_key)
        .bind(&at)
        .bind(assignment_id)
        .execute(self.pool())
        .await?;
        Ok(())
    }

    /// Halts subsequent staggered resumes for `(agent, account_key)` when a
    /// worker on the same account pauses for quota again.
    pub async fn halt_quota_account_resumes(
        &self,
        agent: &str,
        account_key: &str,
        assignment_id: &str,
        now: DateTime<Utc>,
    ) -> Result<()> {
        let at = format_timestamp(now);
        sqlx::query(
            "UPDATE botQuotaAccountResumes SET haltedAt=?,haltedByAssignmentId=? WHERE agent=? AND accountKey=?",
        )
        .bind(&at)
        .bind(assignment_id)
        .bind(agent)
        .bind(account_key)
        .execute(self.pool())
        .await?;
        Ok(())
    }

    pub async fn clear_quota_account_halt(&self, agent: &str, account_key: &str) -> Result<()> {
        sqlx::query(
            "UPDATE botQuotaAccountResumes SET haltedAt=NULL,haltedByAssignmentId=NULL WHERE agent=? AND accountKey=?",
        )
        .bind(agent)
        .bind(account_key)
        .execute(self.pool())
        .await?;
        Ok(())
    }

    /// Clears `haltedAt` for any `(agent, accountKey)` that no longer has an
    /// open quota pause so a resolved wave cannot affect later pauses.
    pub async fn clear_quota_account_halts_not_in(
        &self,
        active: &[(String, String)],
    ) -> Result<()> {
        let rows: Vec<(String, String)> = sqlx::query_as(
            "SELECT agent,accountKey FROM botQuotaAccountResumes WHERE haltedAt IS NOT NULL",
        )
        .fetch_all(self.pool())
        .await?;
        for (agent, account_key) in rows {
            let still_open = active.iter().any(|(a, k)| a == &agent && k == &account_key);
            if !still_open {
                self.clear_quota_account_halt(&agent, &account_key).await?;
            }
        }
        Ok(())
    }

    /// True if another room message is currently queued or sending to this
    /// assignment (excluding an optional claimed resume message id).
    /// A message to this work is on its way into its Terminal.
    pub async fn has_sending_room_message(&self, assignment_id: &str) -> Result<bool> {
        Ok(sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM roomMessages WHERE targetKind='assignment' AND targetId=? AND delivery='sending')",
        )
        .bind(assignment_id)
        .fetch_one(self.pool())
        .await?)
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::runtime::NewBotAssignment;
    use chrono::Duration;

    async fn make_assignment(store: &RuntimeStore, id: &str, now: DateTime<Utc>) {
        if store.find_project("project").await.unwrap().is_none() {
            store
                .upsert_project(crate::runtime::Project {
                    id: "project".into(),
                    name: "Project".into(),
                    repo_path: "project".into(),
                    created_at: now,
                    updated_at: now,
                    kind: crate::runtime::ProjectKind::GitRepository,
                })
                .await
                .unwrap();
        }
        if store.management_bots().await.unwrap().bot("bot").is_none() {
            let bots = crate::runtime::ManagementBots {
                revision: 1,
                bots: vec![crate::runtime::ManagementBot {
                    id: "bot".into(),
                    name: "Bot".into(),
                    session_ids: vec!["chat".into()],
                    ..Default::default()
                }],
                ..Default::default()
            };
            store
                .set_metadata("management.bots.v1", &serde_json::to_string(&bots).unwrap())
                .await
                .unwrap();
        }
        store
            .create_bot_assignment(
                NewBotAssignment {
                    id: id.into(),
                    bot_id: "bot".into(),
                    chat_id: "chat".into(),
                    title: Some(id.into()),
                    task: "Work".into(),
                    project_id: "project".into(),
                    workspace_id: format!("ws-{id}"),
                    workspace_instance_id: format!("wsi-{id}"),
                    workspace_name: "Main".into(),
                    profile_id: "codex".into(),
                    profile_name: "Codex".into(),
                    agent_type: "codex".into(),
                },
                now,
            )
            .await
            .unwrap();
    }

    fn new_pause(id: &str) -> NewBotQuotaPause {
        NewBotQuotaPause {
            assignment_id: id.into(),
            bot_id: "bot".into(),
            chat_id: "chat".into(),
            kind: BotQuotaPauseKind::QuotaExhausted,
            reason: "Quota limit".into(),
            resets_at: None,
            reset_text: None,
            menu_open: false,
            session_id: Some(format!("s-{id}")),
            session_instance: Some(1),
            tab_id: Some(format!("tab-{id}")),
            conversation_id: Some(format!("conv-{id}")),
            account_key: Some("default".into()),
        }
    }

    #[tokio::test]
    async fn quota_auto_resume_defaults_true_and_persists() {
        let dir = tempfile::tempdir().unwrap();
        let store = RuntimeStore::open_for_test(dir.path()).await.unwrap();
        assert!(store.bot_quota_auto_resume().await.unwrap());
        store.set_bot_quota_auto_resume(false).await.unwrap();
        assert!(!store.bot_quota_auto_resume().await.unwrap());
        store.set_bot_quota_auto_resume(true).await.unwrap();
        assert!(store.bot_quota_auto_resume().await.unwrap());
    }

    #[tokio::test]
    async fn pause_preserves_streak_latches_limit_at_three_and_orders_by_stop_time() {
        let dir = tempfile::tempdir().unwrap();
        let store = RuntimeStore::open_for_test(dir.path()).await.unwrap();
        let t0 = Utc::now();
        make_assignment(&store, "a", t0).await;
        make_assignment(&store, "b", t0 + Duration::seconds(1)).await;

        store
            .record_bot_quota_pause(new_pause("b"), t0 + Duration::seconds(20))
            .await
            .unwrap();
        store
            .record_bot_quota_pause(new_pause("a"), t0 + Duration::seconds(10))
            .await
            .unwrap();
        let open = store.open_bot_quota_pauses().await.unwrap();
        assert_eq!(open[0].assignment_id, "a");
        assert_eq!(open[1].assignment_id, "b");

        for attempt in 1..=MAX_CONSECUTIVE_AUTO_RESUMES {
            let at = t0 + Duration::minutes(attempt * 2);
            let pause = store.bot_quota_pause("a").await.unwrap().unwrap();
            assert!(store
                .claim_quota_resume("a", pause.pause_epoch, at)
                .await
                .unwrap());
            let (next, is_new) = store
                .record_bot_quota_pause(new_pause("a"), at + Duration::seconds(10))
                .await
                .unwrap();
            assert!(is_new);
            assert_eq!(next.consecutive_auto_resumes, attempt);
            if attempt < MAX_CONSECUTIVE_AUTO_RESUMES {
                assert!(next.limit_reached_at.is_none());
            } else {
                assert!(next.limit_reached_at.is_some());
            }
        }
        let locked = store.bot_quota_pause("a").await.unwrap().unwrap();
        assert!(!store
            .claim_quota_resume("a", locked.pause_epoch, t0 + Duration::hours(1))
            .await
            .unwrap());
    }

    #[tokio::test]
    async fn account_resume_halt_and_clear_round_trip() {
        let dir = tempfile::tempdir().unwrap();
        let store = RuntimeStore::open_for_test(dir.path()).await.unwrap();
        let t0 = Utc::now();
        store
            .record_quota_account_resume("codex", "default", "a", t0)
            .await
            .unwrap();
        let state = store
            .bot_quota_account_state("codex", "default")
            .await
            .unwrap()
            .unwrap();
        assert_eq!(state.last_assignment_id, "a");
        assert!(state.halted_at.is_none());

        let t1 = t0 + Duration::seconds(5);
        store
            .halt_quota_account_resumes("codex", "default", "a", t1)
            .await
            .unwrap();
        let halted = store
            .bot_quota_account_state("codex", "default")
            .await
            .unwrap()
            .unwrap();
        assert!(halted.halted_at.is_some());
        assert_eq!(halted.halted_by_assignment_id.as_deref(), Some("a"));

        store
            .clear_quota_account_halt("codex", "default")
            .await
            .unwrap();
        let cleared = store
            .bot_quota_account_state("codex", "default")
            .await
            .unwrap()
            .unwrap();
        assert!(cleared.halted_at.is_none());

        // Halt again, then clear orphaned halts when no open pauses remain for codex/default.
        store
            .halt_quota_account_resumes("codex", "default", "a", t1 + Duration::seconds(10))
            .await
            .unwrap();
        store
            .clear_quota_account_halts_not_in(&[("claude".into(), "default".into())])
            .await
            .unwrap();
        let cleared_orphan = store
            .bot_quota_account_state("codex", "default")
            .await
            .unwrap()
            .unwrap();
        assert!(cleared_orphan.halted_at.is_none());
    }

    #[tokio::test]
    async fn quota_handover_settings_and_dispatch_meta_round_trip() {
        let dir = tempfile::tempdir().unwrap();
        let store = RuntimeStore::open_for_test(dir.path()).await.unwrap();
        let t0 = Utc::now();
        assert_eq!(
            store.bot_quota_handover_mode().await.unwrap(),
            QuotaHandoverMode::Auto
        );
        assert_eq!(
            store.bot_quota_handover_after_minutes().await.unwrap(),
            DEFAULT_QUOTA_HANDOVER_AFTER_MINUTES
        );
        store
            .set_bot_quota_handover_mode(QuotaHandoverMode::AskLead)
            .await
            .unwrap();
        store
            .set_bot_quota_handover_after_minutes(120)
            .await
            .unwrap();
        assert_eq!(
            store.bot_quota_handover_mode().await.unwrap(),
            QuotaHandoverMode::AskLead
        );
        assert_eq!(store.bot_quota_handover_after_minutes().await.unwrap(), 120);

        make_assignment(&store, "a", t0).await;
        assert_eq!(
            store.bot_assignment_dispatch_meta("a").await.unwrap(),
            (false, None)
        );
        store
            .set_bot_assignment_dispatch_meta("a", true, Some("bugfix"))
            .await
            .unwrap();
        assert_eq!(
            store.bot_assignment_dispatch_meta("a").await.unwrap(),
            (true, Some("bugfix".into()))
        );
    }

    #[tokio::test]
    async fn begin_handover_relinks_todos_batches_copies_requirements_and_rollback_reverts() {
        let dir = tempfile::tempdir().unwrap();
        let store = RuntimeStore::open_for_test(dir.path()).await.unwrap();
        let t0 = Utc::now();
        let at = format_timestamp(t0);
        make_assignment(&store, "old", t0).await;
        sqlx::query("UPDATE botAssignments SET state='stopped' WHERE id='old'")
            .execute(store.pool())
            .await
            .unwrap();
        store
            .record_bot_quota_pause(
                NewBotQuotaPause {
                    assignment_id: "old".into(),
                    bot_id: "bot".into(),
                    chat_id: "chat".into(),
                    kind: BotQuotaPauseKind::QuotaExhausted,
                    reason: "limit".into(),
                    resets_at: Some(t0 + Duration::hours(3)),
                    reset_text: Some("3 hours".into()),
                    menu_open: false,
                    session_id: None,
                    session_instance: None,
                    tab_id: None,
                    conversation_id: None,
                    account_key: Some("default".into()),
                },
                t0,
            )
            .await
            .unwrap();

        sqlx::query(
            "INSERT INTO botRequirements(id,assignmentId,position,text,messageId,state,note,createdAt,updatedAt) VALUES('req-1','old',1,'Keep uncommitted files',NULL,'pending',NULL,?,?)",
        )
        .bind(&at)
        .bind(&at)
        .execute(store.pool())
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO leadTodos(id,botId,sortOrder,title,content,status,assignmentId,waitForAssignmentId,version,createdAt,updatedAt) VALUES('todo-1','bot',0,'Fix','Fix bug','inProgress','old','old',1,?,?)",
        )
        .bind(&at)
        .bind(&at)
        .execute(store.pool())
        .await
        .unwrap();
        let batch = store
            .create_merge_batch("bot", "Batch 1", Some("project"), false, t0)
            .await
            .unwrap();
        sqlx::query(
            "INSERT INTO mergeBatchBranches(batchId,branch,workspaceId,assignmentId,requireVerification,requireReview,requireTest,createdAt,updatedAt) VALUES(?,'feat/a','ws-old','old',0,0,0,?,?)",
        )
        .bind(&batch.id)
        .bind(&at)
        .bind(&at)
        .execute(store.pool())
        .await
        .unwrap();

        let old = store.bot_assignment("old").await.unwrap().unwrap();
        let queued = store
            .post_bot_instruction("Lead", &old, "One more thing", None, t0)
            .await
            .unwrap();

        let handover = store
            .begin_quota_handover(
                NewQuotaHandover {
                    old_assignment_id: "old".into(),
                    new_assignment_id: "new".into(),
                    new_task: "Continue".into(),
                    profile_id: "claude".into(),
                    profile_name: "Claude".into(),
                    agent_type: "claude".into(),
                    work_type: Some("bugfix".into()),
                },
                t0 + Duration::minutes(1),
            )
            .await
            .unwrap()
            .expect("handover should start");
        assert_eq!(handover.state, "starting");
        assert_eq!(handover.handover_number, 1);
        assert!(store.open_bot_quota_pauses().await.unwrap().is_empty());
        let target = "SELECT targetId FROM roomMessages WHERE id=?";
        let moved: String = sqlx::query_scalar(target)
            .bind(&queued.id)
            .fetch_one(store.pool())
            .await
            .unwrap();
        assert_eq!(moved, "new");

        let (todo_assign, todo_wait): (String, String) = sqlx::query_as(
            "SELECT assignmentId,waitForAssignmentId FROM leadTodos WHERE id='todo-1'",
        )
        .fetch_one(store.pool())
        .await
        .unwrap();
        assert_eq!(todo_assign, "new");
        assert_eq!(todo_wait, "new");
        let batch_assign: String = sqlx::query_scalar(
            "SELECT assignmentId FROM mergeBatchBranches WHERE batchId=? AND branch='feat/a'",
        )
        .bind(&batch.id)
        .fetch_one(store.pool())
        .await
        .unwrap();
        assert_eq!(batch_assign, "new");
        // `new` keeps its own task requirement plus both copied requirements from `old`.
        let copied_reqs: i64 =
            sqlx::query_scalar("SELECT COUNT(*) FROM botRequirements WHERE assignmentId='new'")
                .fetch_one(store.pool())
                .await
                .unwrap();
        assert_eq!(copied_reqs, 3);
        let kept: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM botRequirements WHERE assignmentId='new' AND text='Keep uncommitted files'",
        )
        .fetch_one(store.pool())
        .await
        .unwrap();
        assert_eq!(kept, 1);

        let (outgoing, incoming) = store
            .quota_handovers_for_assignments(&["old".into(), "new".into()])
            .await
            .unwrap();
        assert_eq!(outgoing["old"].new_assignment_id, "new");
        assert_eq!(incoming["new"], "old");

        // Rollback reverts pause, todos, merge batch branch, and fails preparing replacement.
        store
            .rollback_quota_handover("old", "new", t0 + Duration::minutes(2))
            .await
            .unwrap();
        let reopened = store.bot_quota_pause("old").await.unwrap().unwrap();
        assert!(reopened.resumed_at.is_none());
        assert!(store.quota_handover_of("old").await.unwrap().is_none());
        assert!(reopened.handover_notified_at.is_some());
        let (todo_assign, todo_wait): (String, String) = sqlx::query_as(
            "SELECT assignmentId,waitForAssignmentId FROM leadTodos WHERE id='todo-1'",
        )
        .fetch_one(store.pool())
        .await
        .unwrap();
        assert_eq!(todo_assign, "old");
        assert_eq!(todo_wait, "old");
        let batch_assign: String = sqlx::query_scalar(
            "SELECT assignmentId FROM mergeBatchBranches WHERE batchId=? AND branch='feat/a'",
        )
        .bind(&batch.id)
        .fetch_one(store.pool())
        .await
        .unwrap();
        assert_eq!(batch_assign, "old");
        let new_state: String =
            sqlx::query_scalar("SELECT state FROM botAssignments WHERE id='new'")
                .fetch_one(store.pool())
                .await
                .unwrap();
        assert_eq!(new_state, "failed");
        let back: String = sqlx::query_scalar(target)
            .bind(&queued.id)
            .fetch_one(store.pool())
            .await
            .unwrap();
        assert_eq!(back, "old");

        // A message being typed holds the work where it is.
        sqlx::query("UPDATE roomMessages SET delivery='sending' WHERE id=?")
            .bind(&queued.id)
            .execute(store.pool())
            .await
            .unwrap();
        assert!(store.has_sending_room_message("old").await.unwrap());
        assert!(!store.quota_handover_allowed("old").await.unwrap());
    }

    #[tokio::test]
    async fn handover_cap_stops_after_two_handovers() {
        let dir = tempfile::tempdir().unwrap();
        let store = RuntimeStore::open_for_test(dir.path()).await.unwrap();
        let t0 = Utc::now();
        make_assignment(&store, "a0", t0).await;

        async fn pause_it(store: &RuntimeStore, id: &str, at: DateTime<Utc>) {
            sqlx::query("UPDATE botAssignments SET state='stopped' WHERE id=?")
                .bind(id)
                .execute(store.pool())
                .await
                .unwrap();
            store
                .record_bot_quota_pause(
                    NewBotQuotaPause {
                        assignment_id: id.into(),
                        bot_id: "bot".into(),
                        chat_id: "chat".into(),
                        kind: BotQuotaPauseKind::QuotaExhausted,
                        reason: "limit".into(),
                        resets_at: Some(at + Duration::hours(3)),
                        reset_text: None,
                        menu_open: false,
                        session_id: None,
                        session_instance: None,
                        tab_id: None,
                        conversation_id: None,
                        account_key: None,
                    },
                    at,
                )
                .await
                .unwrap();
        }

        pause_it(&store, "a0", t0).await;
        let h1 = store
            .begin_quota_handover(
                NewQuotaHandover {
                    old_assignment_id: "a0".into(),
                    new_assignment_id: "a1".into(),
                    new_task: "Take 1".into(),
                    profile_id: "claude".into(),
                    profile_name: "Claude".into(),
                    agent_type: "claude".into(),
                    work_type: None,
                },
                t0 + Duration::minutes(1),
            )
            .await
            .unwrap()
            .unwrap();
        assert_eq!(h1.handover_number, 1);
        store
            .complete_quota_handover("a0", "a1", t0 + Duration::minutes(1))
            .await
            .unwrap();

        pause_it(&store, "a1", t0 + Duration::minutes(2)).await;
        let h2 = store
            .begin_quota_handover(
                NewQuotaHandover {
                    old_assignment_id: "a1".into(),
                    new_assignment_id: "a2".into(),
                    new_task: "Take 2".into(),
                    profile_id: "agy".into(),
                    profile_name: "Agy".into(),
                    agent_type: "agy".into(),
                    work_type: None,
                },
                t0 + Duration::minutes(3),
            )
            .await
            .unwrap()
            .unwrap();
        assert_eq!(h2.handover_number, 2);
        store
            .complete_quota_handover("a1", "a2", t0 + Duration::minutes(3))
            .await
            .unwrap();
        assert_eq!(
            store.quota_handover_count_for("a2").await.unwrap(),
            MAX_QUOTA_HANDOVERS
        );

        pause_it(&store, "a2", t0 + Duration::minutes(4)).await;
        let h3 = store
            .begin_quota_handover(
                NewQuotaHandover {
                    old_assignment_id: "a2".into(),
                    new_assignment_id: "a3".into(),
                    new_task: "Take 3".into(),
                    profile_id: "codex".into(),
                    profile_name: "Codex".into(),
                    agent_type: "codex".into(),
                    work_type: None,
                },
                t0 + Duration::minutes(5),
            )
            .await
            .unwrap();
        assert!(h3.is_none());
    }

    async fn paused(store: &RuntimeStore, id: &str, now: DateTime<Utc>) -> BotQuotaPause {
        make_assignment(store, id, now).await;
        sqlx::query("UPDATE botAssignments SET state='stopped' WHERE id=?")
            .bind(id)
            .execute(store.pool())
            .await
            .unwrap();
        store
            .record_bot_quota_pause(new_pause(id), now)
            .await
            .unwrap()
            .0
    }

    #[tokio::test]
    async fn a_resume_is_claimed_with_its_message_and_a_new_pause_may_notify_again() {
        let dir = tempfile::tempdir().unwrap();
        let store = RuntimeStore::open_for_test(dir.path()).await.unwrap();
        let now = Utc::now();
        let pause = paused(&store, "a", now).await;
        assert!(store
            .mark_quota_handover_notified("a", pause.pause_epoch, now)
            .await
            .unwrap());
        let item = store.bot_assignment("a").await.unwrap().unwrap();

        let first = store
            .claim_and_post_quota_resume(&item, pause.pause_epoch, "Lead", "Go on", now)
            .await
            .unwrap()
            .expect("the first claim");
        assert!(store
            .claim_and_post_quota_resume(&item, pause.pause_epoch, "Lead", "Go on", now)
            .await
            .unwrap()
            .is_none());
        let claimed = store.bot_quota_pause("a").await.unwrap().unwrap();
        assert_eq!(
            claimed.resume_message_id.as_deref(),
            Some(first.id.as_str())
        );

        let again = store
            .record_bot_quota_pause(new_pause("a"), now + Duration::hours(1))
            .await
            .unwrap()
            .0;
        assert!(again.handover_notified_at.is_none());

        sqlx::query("UPDATE botQuotaPauses SET kind='somethingNewer'")
            .execute(store.pool())
            .await
            .unwrap();
        assert!(store.open_bot_quota_pauses().await.unwrap().is_empty());
    }

    #[tokio::test]
    async fn a_handover_obeys_dispatch_checks_and_a_failed_start_is_not_counted() {
        let dir = tempfile::tempdir().unwrap();
        let store = RuntimeStore::open_for_test(dir.path()).await.unwrap();
        let now = Utc::now();
        paused(&store, "a", now).await;
        sqlx::query("INSERT OR REPLACE INTO botDispatchState(botId,consecutiveFailures,pausedReason) VALUES('bot',0,'user')")
            .execute(store.pool())
            .await
            .unwrap();
        assert!(!store.quota_handover_allowed("a").await.unwrap());
        sqlx::query("UPDATE botDispatchState SET pausedReason=NULL")
            .execute(store.pool())
            .await
            .unwrap();

        store
            .begin_quota_handover(
                NewQuotaHandover {
                    old_assignment_id: "a".into(),
                    new_assignment_id: "b".into(),
                    new_task: "Continue".into(),
                    profile_id: "claude".into(),
                    profile_name: "Claude".into(),
                    agent_type: "claude".into(),
                    work_type: None,
                },
                now,
            )
            .await
            .unwrap()
            .unwrap();
        // What a failed launch leaves behind.
        sqlx::query("UPDATE botAssignments SET state='failed' WHERE id='b'")
            .execute(store.pool())
            .await
            .unwrap();
        sqlx::query("UPDATE botDispatchState SET consecutiveFailures=1")
            .execute(store.pool())
            .await
            .unwrap();
        store.rollback_quota_handover("a", "b", now).await.unwrap();
        let state = store.bot_dispatch_state("bot").await.unwrap();
        assert_eq!(state.consecutive_failures, 0);
        assert_eq!(store.latest_successor("a").await.unwrap(), "a");
    }
}
