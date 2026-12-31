//! What a piece of work changed: the state its worktree had when it began, and
//! the comparison made when it reported. The result is stored with the report,
//! so later changes do not rewrite it.
use super::{store::format_timestamp, RuntimeStore};
use crate::git::{WorkChanges, WorkSnapshot};
use anyhow::Result;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

/// Reports whose differences are kept. The list of files always stays.
const KEEP_DIFFS: i64 = 100;
/// Of all files of one report.
const MAX_DIFF_BYTES: usize = 512 * 1024;

pub(super) const ROOM_CHANGE_TABLES: &[&str] = &[
    "CREATE TABLE IF NOT EXISTS workBaselines (
        assignmentId TEXT PRIMARY KEY REFERENCES botAssignments(id) ON DELETE CASCADE,
        workspaceId TEXT NOT NULL,
        snapshot TEXT NOT NULL,
        shared INTEGER NOT NULL DEFAULT 0,
        takenAt TEXT NOT NULL
    );",
    "CREATE TABLE IF NOT EXISTS workSecretPrints (
        assignmentId TEXT PRIMARY KEY REFERENCES botAssignments(id) ON DELETE CASCADE,
        prints TEXT NOT NULL
    );",
    "CREATE TABLE IF NOT EXISTS roomChanges (
        messageId TEXT PRIMARY KEY REFERENCES roomMessages(id) ON DELETE CASCADE,
        changes TEXT NOT NULL
    );",
    "CREATE TABLE IF NOT EXISTS roomChangeDiffs (
        messageId TEXT NOT NULL REFERENCES roomChanges(messageId) ON DELETE CASCADE,
        path TEXT NOT NULL,
        diff TEXT NOT NULL,
        truncated INTEGER NOT NULL,
        PRIMARY KEY(messageId,path)
    );",
];

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RoomChangedFile {
    pub path: String,
    pub added: usize,
    pub removed: usize,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RoomChanges {
    pub files: Vec<RoomChangedFile>,
    /// Changed files that are not in the list.
    pub more: usize,
    /// Another Agent worked in the same worktree meanwhile.
    pub shared: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorkBaseline {
    pub snapshot: WorkSnapshot,
    pub shared: bool,
}

impl RuntimeStore {
    pub async fn set_work_baseline(
        &self,
        assignment: &str,
        workspace: &str,
        baseline: &WorkBaseline,
        now: DateTime<Utc>,
    ) -> Result<()> {
        // The work may be gone, which is no error.
        sqlx::query("INSERT INTO workBaselines(assignmentId,workspaceId,snapshot,shared,takenAt) SELECT id,?,?,?,? FROM botAssignments WHERE id=? ON CONFLICT(assignmentId) DO UPDATE SET workspaceId=excluded.workspaceId,snapshot=excluded.snapshot,shared=excluded.shared,takenAt=excluded.takenAt")
            .bind(workspace)
            .bind(serde_json::to_string(&baseline.snapshot)?)
            .bind(baseline.shared)
            .bind(format_timestamp(now))
            .bind(assignment)
            .execute(self.pool())
            .await?;
        Ok(())
    }

    pub async fn drop_work_baseline(&self, assignment: &str) -> Result<()> {
        sqlx::query("DELETE FROM workBaselines WHERE assignmentId=?")
            .bind(assignment)
            .execute(self.pool())
            .await?;
        Ok(())
    }

    pub async fn work_baseline(&self, assignment: &str) -> Result<Option<WorkBaseline>> {
        let found: Option<(String, bool)> =
            sqlx::query_as("SELECT snapshot,shared FROM workBaselines WHERE assignmentId=?")
                .bind(assignment)
                .fetch_optional(self.pool())
                .await?;
        found
            .map(|(snapshot, shared)| {
                Ok(WorkBaseline {
                    snapshot: serde_json::from_str(&snapshot)?,
                    shared,
                })
            })
            .transpose()
    }

    /// The Agent in this Terminal works there too.
    pub async fn share_work_baselines(&self, workspace: &str, session: &str) -> Result<()> {
        sqlx::query("UPDATE workBaselines SET shared=1 WHERE workspaceId=? AND assignmentId NOT IN (SELECT id FROM botAssignments WHERE sessionId=?)")
            .bind(workspace)
            .bind(session)
            .execute(self.pool())
            .await?;
        Ok(())
    }

    /// Adds what changed to the report of this turn. False when the report is
    /// not there or nothing changed.
    pub async fn keep_room_changes(
        &self,
        assignment: &str,
        turn: i64,
        found: &WorkChanges,
        shared: bool,
    ) -> Result<bool> {
        if found.files.is_empty() {
            return Ok(false);
        }
        let mut tx = self.begin_write().await?;
        let report: Option<String> = sqlx::query_scalar("SELECT id FROM roomMessages WHERE assignmentId=? AND event='reported' AND turnSequence=?")
            .bind(assignment).bind(turn).fetch_optional(&mut *tx).await?;
        let Some(report) = report else {
            return Ok(false);
        };
        let list = RoomChanges {
            files: found
                .files
                .iter()
                .map(|file| RoomChangedFile {
                    path: file.path.clone(),
                    added: file.added,
                    removed: file.removed,
                })
                .collect(),
            more: found.more,
            shared,
        };
        let new = sqlx::query("INSERT OR IGNORE INTO roomChanges(messageId,changes) VALUES(?,?)")
            .bind(&report)
            .bind(serde_json::to_string(&list)?)
            .execute(&mut *tx)
            .await?;
        if new.rows_affected() == 0 {
            return Ok(false);
        }
        let mut room = MAX_DIFF_BYTES;
        for file in &found.files {
            let fits = file.diff.len() <= room;
            let diff = if fits { file.diff.as_str() } else { "" };
            room -= diff.len();
            sqlx::query(
                "INSERT INTO roomChangeDiffs(messageId,path,diff,truncated) VALUES(?,?,?,?)",
            )
            .bind(&report)
            .bind(&file.path)
            .bind(diff)
            .bind(file.truncated || !fits)
            .execute(&mut *tx)
            .await?;
        }
        sqlx::query("DELETE FROM roomChangeDiffs WHERE messageId IN (SELECT messageId FROM roomChanges ORDER BY rowid DESC LIMIT -1 OFFSET ?)")
            .bind(KEEP_DIFFS).execute(&mut *tx).await?;
        tx.commit().await?;
        Ok(true)
    }

    pub async fn room_changes(&self, messages: &[&str]) -> Result<HashMap<String, RoomChanges>> {
        if messages.is_empty() {
            return Ok(HashMap::new());
        }
        let rows: Vec<(String, String)> = sqlx::query_as("SELECT messageId,changes FROM roomChanges WHERE messageId IN (SELECT value FROM json_each(?))")
            .bind(serde_json::to_string(messages)?)
            .fetch_all(self.pool())
            .await?;
        rows.into_iter()
            .map(|(id, changes)| Ok((id, serde_json::from_str(&changes)?)))
            .collect()
    }

    /// Digests of what the secret files of a worktree held when a work began.
    pub async fn set_secret_prints(&self, assignment: &str, prints: &str) -> Result<()> {
        // The work may be gone, which is no error.
        sqlx::query("INSERT INTO workSecretPrints(assignmentId,prints) SELECT id,? FROM botAssignments WHERE id=? ON CONFLICT(assignmentId) DO UPDATE SET prints=excluded.prints")
            .bind(prints)
            .bind(assignment)
            .execute(self.pool())
            .await?;
        Ok(())
    }

    pub async fn secret_prints(&self, assignment: &str) -> Result<Option<String>> {
        let found = sqlx::query_scalar("SELECT prints FROM workSecretPrints WHERE assignmentId=?")
            .bind(assignment)
            .fetch_optional(self.pool())
            .await?;
        Ok(found)
    }

    /// ID and words of the reports of a piece of work, newest first.
    pub async fn work_reports(
        &self,
        assignment: &str,
        limit: i64,
    ) -> Result<Vec<(String, String)>> {
        Ok(sqlx::query_as("SELECT id,text FROM roomMessages WHERE assignmentId=? AND event='reported' ORDER BY sequence DESC LIMIT ?")
            .bind(assignment)
            .bind(limit)
            .fetch_all(self.pool())
            .await?)
    }

    /// Only a path of the stored list can be read, never a file.
    pub async fn room_change_diff(
        &self,
        message: &str,
        path: &str,
    ) -> Result<Option<(String, bool)>> {
        Ok(sqlx::query_as(
            "SELECT diff,truncated FROM roomChangeDiffs WHERE messageId=? AND path=?",
        )
        .bind(message)
        .bind(path)
        .fetch_optional(self.pool())
        .await?)
    }
}
