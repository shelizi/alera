//! Full worker reports (up to 64 KB per turn) stored apart from the 4 KB
//! excerpt in `botAssignments.report` so existing apps keep the same payload
//! while the lead can read the full text on demand.
use super::{
    store::{format_timestamp, parse_timestamp},
    worker_report_summary::clip_full_report,
    RuntimeStore,
};
use anyhow::Result;
use chrono::{DateTime, Utc};
use sqlx::{sqlite::SqliteRow, Row, SqliteConnection};

pub(super) const BOT_ASSIGNMENT_REPORT_SCHEMA: &[&str] =
    &["CREATE TABLE IF NOT EXISTS botAssignmentReports (
        assignmentId TEXT NOT NULL REFERENCES botAssignments(id) ON DELETE CASCADE,
        turnSequence INTEGER NOT NULL,
        report TEXT NOT NULL,
        originalBytes INTEGER NOT NULL,
        truncated INTEGER NOT NULL DEFAULT 0,
        savedAt TEXT NOT NULL,
        PRIMARY KEY (assignmentId, turnSequence)
    );"];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StoredAssignmentReport {
    pub assignment_id: String,
    pub turn_sequence: i64,
    pub report: String,
    pub original_bytes: usize,
    pub truncated: bool,
    pub saved_at: DateTime<Utc>,
}

fn from_row(row: &SqliteRow) -> Result<StoredAssignmentReport> {
    Ok(StoredAssignmentReport {
        assignment_id: row.try_get("assignmentId")?,
        turn_sequence: row.try_get("turnSequence")?,
        report: row.try_get("report")?,
        original_bytes: row.try_get::<i64, _>("originalBytes")?.max(0) as usize,
        truncated: row.try_get("truncated")?,
        saved_at: parse_timestamp(&row.try_get::<String, _>("savedAt")?),
    })
}

/// Saves up to 64 KB (head and tail if longer). Empty reports are skipped.
pub(super) async fn save_report(
    connection: &mut SqliteConnection,
    assignment_id: &str,
    turn_sequence: i64,
    raw_report: &str,
    now: DateTime<Utc>,
) -> Result<()> {
    let (clipped, original_bytes, truncated) = clip_full_report(raw_report);
    if clipped.is_empty() {
        return Ok(());
    }
    sqlx::query(
        "INSERT INTO botAssignmentReports(assignmentId,turnSequence,report,originalBytes,truncated,savedAt) \
         VALUES(?,?,?,?,?,?) \
         ON CONFLICT(assignmentId,turnSequence) DO UPDATE SET \
         report=excluded.report,originalBytes=excluded.originalBytes,truncated=excluded.truncated,savedAt=excluded.savedAt",
    )
    .bind(assignment_id)
    .bind(turn_sequence)
    .bind(clipped)
    .bind(original_bytes as i64)
    .bind(truncated)
    .bind(format_timestamp(now))
    .execute(connection)
    .await?;
    Ok(())
}

pub(super) async fn delete_reports_for_assignment(
    connection: &mut SqliteConnection,
    assignment_id: &str,
) -> Result<()> {
    sqlx::query("DELETE FROM botAssignmentReports WHERE assignmentId=?")
        .bind(assignment_id)
        .execute(connection)
        .await?;
    Ok(())
}

pub(super) async fn delete_reports_for_bot(
    connection: &mut SqliteConnection,
    bot_id: &str,
) -> Result<()> {
    sqlx::query(
        "DELETE FROM botAssignmentReports WHERE assignmentId IN (SELECT id FROM botAssignments WHERE botId=?)",
    )
    .bind(bot_id)
    .execute(connection)
    .await?;
    Ok(())
}

pub(super) async fn delete_orphan_reports(connection: &mut SqliteConnection) -> Result<()> {
    sqlx::query(
        "DELETE FROM botAssignmentReports WHERE assignmentId NOT IN (SELECT id FROM botAssignments)",
    )
    .execute(connection)
    .await?;
    Ok(())
}

impl RuntimeStore {
    /// Returns the newest saved full report for an assignment, if any.
    pub async fn assignment_full_report(
        &self,
        assignment_id: &str,
    ) -> Result<Option<StoredAssignmentReport>> {
        sqlx::query(
            "SELECT * FROM botAssignmentReports WHERE assignmentId=? ORDER BY turnSequence DESC LIMIT 1",
        )
        .bind(assignment_id)
        .fetch_optional(self.pool())
        .await?
        .as_ref()
        .map(from_row)
        .transpose()
    }

    /// Returns the saved full report for a specific turn sequence, if any.
    pub async fn assignment_report_for_turn(
        &self,
        assignment_id: &str,
        turn_sequence: i64,
    ) -> Result<Option<StoredAssignmentReport>> {
        sqlx::query("SELECT * FROM botAssignmentReports WHERE assignmentId=? AND turnSequence=?")
            .bind(assignment_id)
            .bind(turn_sequence)
            .fetch_optional(self.pool())
            .await?
            .as_ref()
            .map(from_row)
            .transpose()
    }
}
