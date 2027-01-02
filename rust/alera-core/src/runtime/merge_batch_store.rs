//! Persistent merge batches for the lead. The gate itself is enforced by the
//! Host when merging; these tables keep the evidence across restarts.
use super::{
    store::{format_timestamp, parse_timestamp},
    RuntimeStore,
};
use anyhow::{bail, Result};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use sqlx::Row;

pub(super) const MERGE_BATCH_SCHEMA: &[&str] = &[
    "CREATE TABLE IF NOT EXISTS mergeBatches (
        id TEXT PRIMARY KEY,
        title TEXT NOT NULL,
        projectId TEXT,
        createdByBotId TEXT NOT NULL,
        createdAt TEXT NOT NULL,
        updatedAt TEXT NOT NULL
    );",
    "CREATE INDEX IF NOT EXISTS mergeBatchesProjectIdx ON mergeBatches(projectId,updatedAt);",
    "CREATE TABLE IF NOT EXISTS mergeBatchBranches (
        batchId TEXT NOT NULL REFERENCES mergeBatches(id) ON DELETE CASCADE,
        branch TEXT NOT NULL,
        workspaceId TEXT NOT NULL,
        assignmentId TEXT,
        requireVerification INTEGER NOT NULL,
        requireReview INTEGER NOT NULL,
        requireTest INTEGER NOT NULL,
        mergedAt TEXT,
        mergedCommitId TEXT,
        integrationBranch TEXT,
        createdAt TEXT NOT NULL,
        updatedAt TEXT NOT NULL,
        PRIMARY KEY(batchId,branch)
    );",
    "CREATE TABLE IF NOT EXISTS mergeBatchChecks (
        id TEXT PRIMARY KEY,
        batchId TEXT NOT NULL REFERENCES mergeBatches(id) ON DELETE CASCADE,
        branch TEXT NOT NULL,
        checkKind TEXT NOT NULL,
        passed INTEGER NOT NULL,
        actor TEXT NOT NULL,
        recordedByBotId TEXT NOT NULL,
        recordedByName TEXT NOT NULL,
        commitId TEXT NOT NULL,
        note TEXT,
        createdAt TEXT NOT NULL
    );",
    "CREATE INDEX IF NOT EXISTS mergeBatchChecksBranchIdx ON mergeBatchChecks(batchId,branch,checkKind,createdAt);",
    "CREATE TABLE IF NOT EXISTS mergeBatchRuns (
        id TEXT PRIMARY KEY,
        batchId TEXT NOT NULL,
        branch TEXT NOT NULL,
        integrationBranch TEXT NOT NULL,
        repositoryPath TEXT NOT NULL,
        sourceCommit TEXT NOT NULL,
        botId TEXT NOT NULL,
        chatId TEXT NOT NULL,
        startedAt TEXT NOT NULL,
        UNIQUE(batchId,branch)
    );",
];

const MAX_TITLE_CHARS: usize = 80;
const MAX_ACTOR_CHARS: usize = 120;
const MAX_NOTE_CHARS: usize = 500;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum MergeCheckKind {
    Verification,
    Review,
    Test,
    HandsOn,
}

impl MergeCheckKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Verification => "verification",
            Self::Review => "review",
            Self::Test => "test",
            Self::HandsOn => "handsOn",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "verification" => Some(Self::Verification),
            "review" => Some(Self::Review),
            "test" => Some(Self::Test),
            "handsOn" => Some(Self::HandsOn),
            _ => None,
        }
    }

    pub(super) fn all() -> [Self; 3] {
        [Self::Verification, Self::Review, Self::Test]
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MergeBatch {
    pub id: String,
    pub title: String,
    pub project_id: Option<String>,
    pub require_hands_on: bool,
    pub created_by_bot_id: String,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MergeBatchBranch {
    pub batch_id: String,
    pub branch: String,
    pub workspace_id: String,
    pub assignment_id: Option<String>,
    pub required_checks: Vec<MergeCheckKind>,
    pub merged_at: Option<DateTime<Utc>>,
    pub merged_commit_id: Option<String>,
    pub integration_branch: Option<String>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MergeCheck {
    pub id: String,
    pub batch_id: String,
    pub branch: String,
    pub kind: MergeCheckKind,
    pub passed: bool,
    /// The person or Agent the lead says did the check. This is evidence the
    /// lead entered, not an independent identity proof.
    pub actor: String,
    pub recorded_by_bot_id: String,
    pub recorded_by_name: String,
    pub commit_id: String,
    pub note: Option<String>,
    pub created_at: DateTime<Utc>,
}

fn batch(row: &sqlx::sqlite::SqliteRow) -> Result<MergeBatch> {
    Ok(MergeBatch {
        id: row.try_get("id")?,
        title: row.try_get("title")?,
        project_id: row.try_get("projectId")?,
        require_hands_on: row.try_get::<i64, _>("requireHandsOn")? != 0,
        created_by_bot_id: row.try_get("createdByBotId")?,
        created_at: parse_timestamp(&row.try_get::<String, _>("createdAt")?),
        updated_at: parse_timestamp(&row.try_get::<String, _>("updatedAt")?),
    })
}

fn branch(row: &sqlx::sqlite::SqliteRow) -> Result<MergeBatchBranch> {
    let mut required_checks: Vec<_> = MergeCheckKind::all()
        .into_iter()
        .filter(|kind| {
            let column = match kind {
                MergeCheckKind::Verification => "requireVerification",
                MergeCheckKind::Review => "requireReview",
                MergeCheckKind::Test => "requireTest",
                MergeCheckKind::HandsOn => return false,
            };
            row.try_get::<i64, _>(column).unwrap_or(0) != 0
        })
        .collect();
    if row.try_get::<i64, _>("requireHandsOn")? != 0 {
        required_checks.push(MergeCheckKind::HandsOn);
    }
    let time = |name: &str| -> Result<Option<DateTime<Utc>>> {
        Ok(row
            .try_get::<Option<String>, _>(name)?
            .map(|value| parse_timestamp(&value)))
    };
    Ok(MergeBatchBranch {
        batch_id: row.try_get("batchId")?,
        branch: row.try_get("branch")?,
        workspace_id: row.try_get("workspaceId")?,
        assignment_id: row.try_get("assignmentId")?,
        required_checks,
        merged_at: time("mergedAt")?,
        merged_commit_id: row.try_get("mergedCommitId")?,
        integration_branch: row.try_get("integrationBranch")?,
        created_at: parse_timestamp(&row.try_get::<String, _>("createdAt")?),
        updated_at: parse_timestamp(&row.try_get::<String, _>("updatedAt")?),
    })
}

/// A check written by a newer Host counts as not recorded.
fn known_check(row: &sqlx::sqlite::SqliteRow) -> bool {
    row.try_get("checkKind")
        .is_ok_and(|name| MergeCheckKind::parse(name).is_some())
}

fn check(row: &sqlx::sqlite::SqliteRow) -> Result<MergeCheck> {
    Ok(MergeCheck {
        id: row.try_get("id")?,
        batch_id: row.try_get("batchId")?,
        branch: row.try_get("branch")?,
        kind: MergeCheckKind::parse(row.try_get("checkKind")?)
            .ok_or_else(|| anyhow::anyhow!("Unknown merge check kind"))?,
        passed: row.try_get::<i64, _>("passed")? != 0,
        actor: row.try_get("actor")?,
        recorded_by_bot_id: row.try_get("recordedByBotId")?,
        recorded_by_name: row.try_get("recordedByName")?,
        commit_id: row.try_get("commitId")?,
        note: row.try_get("note")?,
        created_at: parse_timestamp(&row.try_get::<String, _>("createdAt")?),
    })
}

fn clean(text: &str, max: usize) -> bool {
    !text.trim().is_empty() && text.chars().count() <= max && !text.chars().any(char::is_control)
}

fn checks(valid: &[MergeCheckKind]) -> bool {
    !valid.is_empty()
        && valid
            .iter()
            .all(|kind| MergeCheckKind::all().contains(kind))
        && !valid
            .iter()
            .enumerate()
            .any(|(at, kind)| valid[..at].contains(kind))
}

fn commit_id(valid: &str) -> bool {
    valid.len() == 40 && valid.bytes().all(|byte| byte.is_ascii_hexdigit())
}

/// Fields recorded for one check on a branch in a merge batch.
pub struct NewMergeCheck<'a> {
    pub batch_id: &'a str,
    pub branch_name: &'a str,
    pub kind: MergeCheckKind,
    pub passed: bool,
    pub actor: &'a str,
    pub recorded_by_bot_id: &'a str,
    pub recorded_by_name: &'a str,
    pub commit: &'a str,
    pub note: Option<&'a str>,
    pub now: DateTime<Utc>,
}

impl RuntimeStore {
    pub async fn create_merge_batch(
        &self,
        bot: &str,
        title: &str,
        project: Option<&str>,
        require_hands_on: bool,
        now: DateTime<Utc>,
    ) -> Result<MergeBatch> {
        let title = title.trim();
        if !clean(title, MAX_TITLE_CHARS) || project.is_some_and(|project| !clean(project, 256)) {
            bail!("Invalid merge batch");
        }
        let id = uuid::Uuid::new_v4().to_string();
        let at = format_timestamp(now);
        sqlx::query("INSERT INTO mergeBatches(id,title,projectId,createdByBotId,createdAt,updatedAt,requireHandsOn) VALUES(?,?,?,?,?,?,?)")
            .bind(&id).bind(title).bind(project).bind(bot).bind(&at).bind(&at).bind(require_hands_on as i64)
            .execute(self.pool()).await?;
        Ok(MergeBatch {
            id,
            title: title.to_owned(),
            project_id: project.map(str::to_owned),
            require_hands_on,
            created_by_bot_id: bot.to_owned(),
            created_at: now,
            updated_at: now,
        })
    }

    pub async fn merge_batch(&self, id: &str) -> Result<Option<MergeBatch>> {
        sqlx::query("SELECT * FROM mergeBatches WHERE id=?")
            .bind(id)
            .fetch_optional(self.pool())
            .await?
            .as_ref()
            .map(batch)
            .transpose()
    }

    pub async fn merge_batches(&self, limit: usize) -> Result<Vec<MergeBatch>> {
        sqlx::query("SELECT * FROM mergeBatches ORDER BY updatedAt DESC,id DESC LIMIT ?")
            .bind(limit as i64)
            .fetch_all(self.pool())
            .await?
            .iter()
            .map(batch)
            .collect()
    }

    /// Adding the same branch again replaces what it requires. Earlier check
    /// evidence stays and is still tied to the commit it names.
    pub async fn upsert_merge_branch(
        &self,
        batch_id: &str,
        branch_name: &str,
        workspace_id: &str,
        assignment: Option<&str>,
        required_checks: &[MergeCheckKind],
        now: DateTime<Utc>,
    ) -> Result<MergeBatchBranch> {
        if !checks(required_checks)
            || !clean(branch_name, 256)
            || !clean(workspace_id, 256)
            || assignment.is_some_and(|id| !clean(id, 256))
        {
            bail!("Invalid merge branch");
        }
        let mut tx = self.begin_write().await?;
        if sqlx::query("SELECT 1 FROM mergeBatches WHERE id=?")
            .bind(batch_id)
            .fetch_optional(&mut *tx)
            .await?
            .is_none()
        {
            bail!("Merge batch not found");
        }
        let at = format_timestamp(now);
        sqlx::query("INSERT INTO mergeBatchBranches(batchId,branch,workspaceId,assignmentId,requireVerification,requireReview,requireTest,createdAt,updatedAt) VALUES(?,?,?,?,?,?,?,?,?) ON CONFLICT(batchId,branch) DO UPDATE SET workspaceId=excluded.workspaceId,assignmentId=excluded.assignmentId,requireVerification=excluded.requireVerification,requireReview=excluded.requireReview,requireTest=excluded.requireTest,updatedAt=excluded.updatedAt")
            .bind(batch_id).bind(branch_name).bind(workspace_id).bind(assignment)
            .bind(required_checks.contains(&MergeCheckKind::Verification) as i64)
            .bind(required_checks.contains(&MergeCheckKind::Review) as i64)
            .bind(required_checks.contains(&MergeCheckKind::Test) as i64)
            .bind(&at).bind(&at)
            .execute(&mut *tx).await?;
        sqlx::query("UPDATE mergeBatches SET updatedAt=? WHERE id=?")
            .bind(&at)
            .bind(batch_id)
            .execute(&mut *tx)
            .await?;
        tx.commit().await?;
        self.merge_batch_branch(batch_id, branch_name)
            .await?
            .ok_or_else(|| anyhow::anyhow!("Merge branch was not stored"))
    }

    pub async fn merge_batch_branch(
        &self,
        batch_id: &str,
        branch_name: &str,
    ) -> Result<Option<MergeBatchBranch>> {
        sqlx::query("SELECT b.*, m.requireHandsOn FROM mergeBatchBranches b JOIN mergeBatches m ON m.id=b.batchId WHERE b.batchId=? AND b.branch=?")
            .bind(batch_id)
            .bind(branch_name)
            .fetch_optional(self.pool())
            .await?
            .as_ref()
            .map(branch)
            .transpose()
    }

    pub async fn merge_batch_branches(&self, batch_id: &str) -> Result<Vec<MergeBatchBranch>> {
        sqlx::query("SELECT b.*, m.requireHandsOn FROM mergeBatchBranches b JOIN mergeBatches m ON m.id=b.batchId WHERE b.batchId=? ORDER BY b.branch")
            .bind(batch_id)
            .fetch_all(self.pool())
            .await?
            .iter()
            .map(branch)
            .collect()
    }

    pub async fn record_merge_check(&self, input: NewMergeCheck<'_>) -> Result<MergeCheck> {
        let NewMergeCheck {
            batch_id,
            branch_name,
            kind,
            passed,
            actor,
            recorded_by_bot_id,
            recorded_by_name,
            commit,
            note,
            now,
        } = input;
        let actor = actor.trim();
        let note = note.map(str::trim).filter(|note| !note.is_empty());
        let commit = commit.trim().to_ascii_lowercase();
        if kind == MergeCheckKind::HandsOn && note.is_none() {
            bail!("Describe the hands-on steps and observed result in note");
        }
        if !clean(actor, MAX_ACTOR_CHARS)
            || !clean(recorded_by_name, MAX_ACTOR_CHARS)
            || !commit_id(&commit)
            || note.is_some_and(|note| !clean(note, MAX_NOTE_CHARS))
        {
            bail!("Invalid merge check");
        }
        if self
            .merge_batch_branch(batch_id, branch_name)
            .await?
            .is_none()
        {
            bail!("Merge branch not found");
        }
        let id = uuid::Uuid::new_v4().to_string();
        let at = format_timestamp(now);
        sqlx::query("INSERT INTO mergeBatchChecks(id,batchId,branch,checkKind,passed,actor,recordedByBotId,recordedByName,commitId,note,createdAt) VALUES(?,?,?,?,?,?,?,?,?,?,?)")
            .bind(&id).bind(batch_id).bind(branch_name).bind(kind.as_str()).bind(passed as i64)
            .bind(actor).bind(recorded_by_bot_id).bind(recorded_by_name).bind(&commit).bind(note)
            .bind(&at)
            .execute(self.pool()).await?;
        Ok(MergeCheck {
            id,
            batch_id: batch_id.to_owned(),
            branch: branch_name.to_owned(),
            kind,
            passed,
            actor: actor.to_owned(),
            recorded_by_bot_id: recorded_by_bot_id.to_owned(),
            recorded_by_name: recorded_by_name.to_owned(),
            commit_id: commit,
            note: note.map(str::to_owned),
            created_at: now,
        })
    }

    /// The newest record of every check kind for every branch. rowid, not the
    /// timestamp, decides ties inside one write burst.
    pub async fn latest_merge_checks(&self, batch_id: &str) -> Result<Vec<MergeCheck>> {
        sqlx::query("SELECT c.* FROM mergeBatchChecks c JOIN (SELECT branch,checkKind,MAX(rowid) AS newest FROM mergeBatchChecks WHERE batchId=? GROUP BY branch,checkKind) newest ON newest.newest=c.rowid ORDER BY c.branch,c.checkKind")
            .bind(batch_id)
            .fetch_all(self.pool())
            .await?
            .iter()
            .filter(|row| known_check(row))
            .map(check)
            .collect()
    }

    /// Audit of a completed merge. Returning false means the branch is no
    /// longer in the batch; the merge itself has already happened then.
    pub async fn record_merge_result(
        &self,
        batch_id: &str,
        branch_name: &str,
        integration: &str,
        result_commit: &str,
        now: DateTime<Utc>,
    ) -> Result<bool> {
        let result_commit = result_commit.trim().to_ascii_lowercase();
        if !commit_id(&result_commit) || !clean(integration, 256) {
            bail!("Invalid merge result");
        }
        let at = format_timestamp(now);
        Ok(sqlx::query("UPDATE mergeBatchBranches SET mergedAt=?,mergedCommitId=?,integrationBranch=?,updatedAt=? WHERE batchId=? AND branch=?")
            .bind(&at).bind(&result_commit).bind(integration).bind(&at).bind(batch_id).bind(branch_name)
            .execute(self.pool()).await?.rows_affected() == 1)
    }
}

#[cfg(test)]
#[path = "merge_batch_store_tests.rs"]
mod merge_batch_store_tests;
