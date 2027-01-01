//! Messages to accepted work that no turn was recorded for, and the
//! conversation in which a message to some work is answered.
use super::{
    bot_assignment_models::{BotAssignment, BotAssignmentState},
    store::format_timestamp,
    RuntimeStore,
};
use anyhow::Result;
use chrono::{DateTime, Duration, Utc};
use sqlx::Row;

/// Older messages stay as they are, so an update does not tell of old work.
const LOOK_BACK: Duration = Duration::hours(24);

/// Accepted work that was sent a message, after which its Agent finished a
/// turn, while nothing goes on from the work.
#[derive(Clone, Debug)]
pub struct MissedFollowup {
    pub assignment_id: String,
    pub tab_id: String,
    pub session_id: String,
    /// The words of the newest of these messages.
    pub asked: String,
    /// The IDs of messages that were sent before the work was accepted.
    pub read_before: Vec<String>,
    pub finished_at: DateTime<Utc>,
    pub interrupted: bool,
    /// The beginning of what the Agent said last.
    pub preview: String,
}

impl RuntimeStore {
    /// Whether a message was sent to this work that no report answered.
    pub async fn message_awaits_answer(&self, item: &BotAssignment) -> Result<bool> {
        let since = match item.state {
            BotAssignmentState::Accepted => item.ended_at,
            _ => item.reported_at,
        };
        let found: i64 = sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM roomMessages WHERE targetKind='assignment' AND targetId=? AND +delivery IN ('sending','delivered') AND createdAt>?)")
            .bind(&item.id)
            .bind(format_timestamp(since.unwrap_or(item.created_at)))
            .fetch_one(self.pool())
            .await?;
        Ok(found != 0)
    }

    /// The work is done in this conversation from now on.
    pub async fn follow_conversation(&self, id: &str, conversation: &str) -> Result<()> {
        sqlx::query("UPDATE botAssignments SET conversationId=? WHERE id=?")
            .bind(conversation)
            .bind(id)
            .execute(self.pool())
            .await?;
        Ok(())
    }

    pub async fn missed_followups(&self, now: DateTime<Utc>) -> Result<Vec<MissedFollowup>> {
        // With one MAX, SQLite takes the other columns from the same row.
        let rows = sqlx::query("SELECT a.id,a.tabId,a.sessionId,a.endedAt,m.text,MAX(m.sequence),t.finishedAt,t.interrupted,t.preview FROM roomMessages m JOIN botAssignments a ON a.id=m.targetId JOIN agentActivity t ON t.tabId=a.tabId AND t.sessionId=a.sessionId WHERE m.delivery='delivered' AND m.targetKind='assignment' AND m.createdAt>? AND a.state='accepted' AND m.createdAt>a.endedAt AND t.turnOpen=0 AND t.finishedAt>CAST((julianday(m.createdAt)-2440587.5)*86400000000 AS INTEGER) AND NOT EXISTS(SELECT 1 FROM assignmentContinuations c WHERE c.previousId=a.id) GROUP BY a.id")
            .bind(format_timestamp(now - LOOK_BACK))
            .fetch_all(self.pool())
            .await?;
        let mut found = Vec::new();
        for row in rows {
            let assignment_id: String = row.try_get("id")?;
            let ended: String = row.try_get("endedAt")?;
            let read_before = sqlx::query_scalar("SELECT id FROM roomMessages WHERE targetKind='assignment' AND targetId=? AND +delivery='delivered' AND createdAt<=?")
                .bind(&assignment_id)
                .bind(ended)
                .fetch_all(self.pool())
                .await?;
            let finished: i64 = row.try_get("finishedAt")?;
            found.push(MissedFollowup {
                assignment_id,
                tab_id: row.try_get("tabId")?,
                session_id: row.try_get("sessionId")?,
                asked: row.try_get("text")?,
                read_before,
                finished_at: DateTime::from_timestamp_micros(finished).unwrap_or(now),
                interrupted: row.try_get("interrupted")?,
                preview: row.try_get("preview")?,
            });
        }
        Ok(found)
    }
}
