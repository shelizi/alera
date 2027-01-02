//! Work an Agent left running when it ended a turn. Its last words are only a
//! step then. The room shows them and the lead receives a batched update. The report is held for a
//! limited time, because the Agent may never go on by itself.
use super::{
    bot_assignment_models::{BackgroundTask, BotAssignment, BotAssignmentState},
    bot_assignment_report_store::save_report,
    bot_assignment_store::{assignment, excerpt, find},
    room_store::post_progress,
    store::{format_timestamp, parse_timestamp},
    RuntimeStore,
};
use anyhow::{Context, Result};
use chrono::{DateTime, Duration, Utc};

/// The report of an unfinished turn, and how long it may stay untold.
#[derive(Clone, Copy, Debug)]
pub struct HeldTurn<'a> {
    pub tasks: &'a [BackgroundTask],
    pub until: DateTime<Utc>,
    /// The IDs of messages this turn did not answer for certain.
    pub waiting: &'a [String],
}

impl RuntimeStore {
    pub(super) async fn migrate_background_work(&self) -> Result<()> {
        for (column, definition) in [
            ("background", "TEXT"),
            ("backgroundUntil", "TEXT"),
            ("untold", "INTEGER NOT NULL DEFAULT 0"),
        ] {
            self.ensure_column("botAssignments", column, definition)
                .await?;
        }
        self.ensure_column("botWakes", "messageId", "TEXT").await?;
        self.ensure_column("botWakes", "hurriedAt", "TEXT").await
    }

    /// Remembers what runs, as ID and kind, and since when each was seen. What
    /// is there for longer than `hold_for` does not count any more: a service
    /// never ends, and nobody should wait for it at every turn. Returns the
    /// tasks, and until when they hold a report back.
    pub async fn note_background_work(
        &self,
        id: &str,
        running: &[(String, String)],
        hold_for: Duration,
        now: DateTime<Utc>,
    ) -> Result<(Vec<BackgroundTask>, Option<DateTime<Utc>>)> {
        // As exact as the limit that is stored.
        let now = parse_timestamp(&format_timestamp(now));
        let mut tx = self.begin_write().await?;
        let item = find(&mut tx, id).await?.context("Assignment not found")?;
        let tasks: Vec<BackgroundTask> = running
            .iter()
            .map(|(id, kind)| BackgroundTask {
                id: id.clone(),
                kind: kind.clone(),
                since: item
                    .background
                    .iter()
                    .find(|known| known.id == *id)
                    .map_or(now, |known| known.since),
            })
            .collect();
        if tasks != item.background {
            sqlx::query("UPDATE botAssignments SET background=? WHERE id=?")
                .bind(serde_json::to_string(&tasks)?)
                .bind(id)
                .execute(&mut *tx)
                .await?;
        }
        tx.commit().await?;
        let until = tasks.iter().map(|task| task.since + hold_for).max();
        Ok((tasks, until.filter(|until| *until > now)))
    }

    /// Keeps the work running and posts what the Agent said as a step of it.
    /// `waiting` are the IDs of messages this turn did not answer for certain.
    /// False when the work is not under way.
    pub async fn hold_bot_report(
        &self,
        id: &str,
        report: Option<&str>,
        waiting: &[String],
        until: DateTime<Utc>,
        now: DateTime<Utc>,
    ) -> Result<bool> {
        let mut tx = self.begin_write().await?;
        let item = find(&mut tx, id).await?.context("Assignment not found")?;
        if !matches!(
            item.state,
            BotAssignmentState::Running | BotAssignmentState::NeedsInput
        ) {
            return Ok(false);
        }
        let words = report.unwrap_or_default();
        let (kept, truncated) = excerpt(words);
        save_report(&mut tx, id, item.turn_sequence + 1, words, now).await?;
        sqlx::query("UPDATE botAssignments SET state='running',waitingSince=NULL,report=?,reportTruncated=?,backgroundUntil=?,untold=1,updatedAt=? WHERE id=?")
            .bind(Some(kept).filter(|kept| !kept.is_empty()))
            .bind(truncated)
            .bind(format_timestamp(until))
            .bind(format_timestamp(now))
            .bind(id)
            .execute(&mut *tx)
            .await?;
        post_progress(&mut tx, &item, id, words, waiting, now).await?;
        tx.commit().await?;
        Ok(true)
    }

    /// Call before the work stops because its turn failed. The user did not
    /// end that, so the Bot has to hear of it, with what was said last.
    pub async fn note_failed_turn(&self, id: &str, words: Option<&str>) -> Result<()> {
        let words = words.map(excerpt).filter(|(words, _)| !words.is_empty());
        let (report, truncated) = words.unzip();
        // An old report that was told already is not about this turn.
        sqlx::query("UPDATE botAssignments SET report=COALESCE(?1,CASE WHEN untold THEN report END),reportTruncated=COALESCE(?2,CASE WHEN untold THEN reportTruncated END,0),untold=1 WHERE id=?3 AND state IN('running','needsInput')")
            .bind(report)
            .bind(truncated)
            .bind(id)
            .execute(self.pool())
            .await?;
        Ok(())
    }

    /// The Agent went on, so its next words count.
    pub async fn release_bot_report(&self, id: &str) -> Result<()> {
        sqlx::query("UPDATE botAssignments SET backgroundUntil=NULL WHERE id=?")
            .bind(id)
            .execute(self.pool())
            .await?;
        Ok(())
    }

    pub async fn held_bot_reports(&self) -> Result<Vec<BotAssignment>> {
        sqlx::query("SELECT * FROM botAssignments WHERE state='running' AND backgroundUntil IS NOT NULL ORDER BY backgroundUntil,rowid")
            .fetch_all(self.pool())
            .await?
            .iter()
            .map(assignment)
            .collect()
    }
}
