use anyhow::Result;
use sqlx::Row;

use super::{OrchestrationCoordinatorRun, OrchestrationPolicyStatus, RuntimeStore};

/// Read model for policy review. The run's potentially large spec, lifecycle
/// history and tasks are not part of this projection.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OrchestrationRunPolicySnapshot {
    pub run_id: String,
    pub workspace_id: String,
    pub status: OrchestrationPolicyStatus,
    pub policy_json: Option<String>,
    pub updated_at: Option<String>,
}

const POLICY_COLUMNS: &str =
    "id, workspace_id, execution_policy_status, execution_policy, execution_policy_updated_at";
const REVIEWABLE_POLICY_PREDICATE: &str =
    "execution_policy_status IN ('draft','approved','rejected')";

pub(super) const POLICY_REVIEW_INDEX_SQL: &str =
    "CREATE INDEX IF NOT EXISTS orchestrationRunsPolicyReviewIdx
     ON orchestrationCoordinatorRuns(created_at DESC, id DESC)
     WHERE execution_policy_status IN ('draft','approved','rejected');";

fn policy_snapshot_from_row(
    row: sqlx::sqlite::SqliteRow,
) -> Result<OrchestrationRunPolicySnapshot> {
    Ok(OrchestrationRunPolicySnapshot {
        run_id: row.try_get("id")?,
        workspace_id: row.try_get("workspace_id")?,
        status: row
            .try_get::<Option<String>, _>("execution_policy_status")?
            .and_then(|value| OrchestrationPolicyStatus::parse(&value))
            .unwrap_or_default(),
        policy_json: row.try_get("execution_policy")?,
        updated_at: row.try_get("execution_policy_updated_at")?,
    })
}

impl RuntimeStore {
    pub async fn orchestration_run_policy_by_id(
        &self,
        run_id: &str,
    ) -> Result<Option<OrchestrationRunPolicySnapshot>> {
        let row = sqlx::query(sqlx::AssertSqlSafe(format!(
            "SELECT {POLICY_COLUMNS} FROM orchestrationCoordinatorRuns WHERE id = ?"
        )))
        .bind(run_id)
        .fetch_optional(self.pool())
        .await?;
        row.map(policy_snapshot_from_row).transpose()
    }

    /// The local desktop summary never reads policy text, specifications,
    /// commands, timestamps or run identifiers from SQLite.
    pub async fn native_execution_policy_counts(&self, workspace_id: &str) -> Result<Option<(i64, i64, i64)>> {
        Ok(sqlx::query_as::<_, (i64, i64, i64)>(sqlx::AssertSqlSafe(format!(
            "SELECT COUNT(CASE WHEN execution_policy_status = 'draft' THEN 1 END),
                    COUNT(CASE WHEN execution_policy_status = 'approved' THEN 1 END),
                    COUNT(CASE WHEN execution_policy_status = 'rejected' THEN 1 END)
             FROM orchestrationCoordinatorRuns
             WHERE {REVIEWABLE_POLICY_PREDICATE} AND workspace_id = ?1
             HAVING EXISTS (SELECT 1 FROM workspaces WHERE id = ?1 AND archivedAt IS NULL)"
        )))
        .bind(workspace_id)
        .fetch_optional(self.pool())
        .await?)
    }

    /// Bounded local stage overview. Archived/missing differs from empty;
    /// oversized policy text is not materialized by the driver.
    pub async fn native_execution_policy_rows(
        &self,
        workspace_id: &str,
    ) -> Result<Option<Vec<(String, Option<String>)>>> {
        let rows = sqlx::query_as::<_, (Option<String>, Option<String>)>(
            "SELECT p.execution_policy_status,
                    CASE WHEN length(CAST(p.execution_policy AS BLOB)) <= 65536
                         THEN p.execution_policy END
             FROM workspaces w
             LEFT JOIN orchestrationCoordinatorRuns p
               ON p.workspace_id = w.id AND p.execution_policy_status IN ('draft','approved','rejected')
             WHERE w.id = ?1 AND w.archivedAt IS NULL
             ORDER BY p.created_at DESC, p.id DESC LIMIT 25"
        )
        .bind(workspace_id)
        .fetch_all(self.pool())
        .await?;
        if rows.is_empty() {
            return Ok(None);
        }
        Ok(Some(rows.into_iter().filter_map(|(status, policy)| {
            status.map(|status| (status, policy))
        }).collect()))
    }

    /// Bounded single-snapshot metadata for the local, read-only draft comparison.
    /// Only draft rows need a private identity or timestamp. Do not fetch spec/task data.
    pub async fn native_execution_review_rows(
        &self,
        workspace_id: &str,
    ) -> Result<Option<Vec<(String, Option<String>, Option<String>, Option<String>)>>> {
        let rows = sqlx::query_as::<_, (Option<String>, Option<String>, Option<String>, Option<String>)>(
            "SELECT p.execution_policy_status,
                    CASE WHEN length(CAST(p.execution_policy AS BLOB)) BETWEEN 1 AND 65536
                         THEN p.execution_policy END,
                    CASE WHEN p.execution_policy_status = 'draft'
                         AND length(CAST(p.id AS BLOB)) BETWEEN 1 AND 256 THEN p.id END,
                    CASE WHEN p.execution_policy_status = 'draft'
                         AND length(CAST(p.execution_policy_updated_at AS BLOB)) BETWEEN 1 AND 64
                         THEN p.execution_policy_updated_at END
             FROM workspaces w
             LEFT JOIN orchestrationCoordinatorRuns p
               ON p.workspace_id = w.id AND p.execution_policy_status IN ('draft','approved','rejected')
             WHERE w.id = ?1 AND w.hostId = 'local' AND w.status = 'active' AND w.archivedAt IS NULL
             ORDER BY p.created_at DESC, p.id DESC LIMIT 25",
        )
        .bind(workspace_id)
        .fetch_all(self.pool())
        .await?;
        if rows.is_empty() {
            return Ok(None);
        }
        Ok(Some(rows.into_iter().filter_map(|(status, policy, id, updated)| {
            status.map(|status| (status, policy, id, updated))
        }).collect()))
    }

    /// A single ordered read of the policy-bearing runs, including finished
    /// runs and rejected policies just as the legacy review screen did.
    pub async fn list_orchestration_run_policies(
        &self,
        workspace_id: Option<&str>,
    ) -> Result<Vec<OrchestrationRunPolicySnapshot>> {
        let mut sql = format!(
            "SELECT {POLICY_COLUMNS} FROM orchestrationCoordinatorRuns
             INDEXED BY orchestrationRunsPolicyReviewIdx
             WHERE {REVIEWABLE_POLICY_PREDICATE}"
        );
        if workspace_id.is_some() {
            sql.push_str(" AND workspace_id = ?");
        }
        sql.push_str(" ORDER BY created_at DESC, id DESC");
        let mut query = sqlx::query(sqlx::AssertSqlSafe(sql));
        if let Some(workspace_id) = workspace_id {
            query = query.bind(workspace_id);
        }
        query
            .fetch_all(self.pool())
            .await?
            .into_iter()
            .map(policy_snapshot_from_row)
            .collect()
    }

    /// Stores a proposed execution policy and parks the run at `draft` until the
    /// user resolves it. The policy JSON is validated by the caller, which owns
    /// the agent profile catalog the stages reference.
    pub async fn propose_orchestration_execution_policy(
        &self,
        run_id: &str,
        policy_json: &str,
    ) -> Result<OrchestrationCoordinatorRun> {
        let result = sqlx::query(
            "UPDATE orchestrationCoordinatorRuns \
             SET execution_policy = ?, execution_policy_status = 'draft', \
                 execution_policy_updated_at = datetime('now') \
             WHERE id = ? AND status NOT IN ('completed','failed','stopped')",
        )
        .bind(policy_json)
        .bind(run_id)
        .execute(self.pool())
        .await?;
        if result.rows_affected() == 0 {
            anyhow::bail!("run {run_id} is missing or already finished");
        }
        self.require_orchestration_run(run_id).await
    }

    /// Resolves a proposed policy. Only a `draft` can be resolved, so an
    /// approval cannot silently overwrite a decision already made.
    pub async fn resolve_orchestration_execution_policy(
        &self,
        run_id: &str,
        approved: bool,
    ) -> Result<OrchestrationCoordinatorRun> {
        let next = if approved {
            OrchestrationPolicyStatus::Approved
        } else {
            OrchestrationPolicyStatus::Rejected
        };
        let result = sqlx::query(
            "UPDATE orchestrationCoordinatorRuns \
             SET execution_policy_status = ?, execution_policy_updated_at = datetime('now') \
             WHERE id = ? AND execution_policy_status = 'draft'",
        )
        .bind(next.as_str())
        .bind(run_id)
        .execute(self.pool())
        .await?;
        if result.rows_affected() == 0 {
            anyhow::bail!("run {run_id} has no execution policy awaiting a decision");
        }
        self.require_orchestration_run(run_id).await
    }

    /// Binds a task to a stage of its run's policy, so dispatch can resolve the
    /// preferred profile and the fallback list.
    pub async fn set_orchestration_task_stage(
        &self,
        task_id: &str,
        stage_id: Option<&str>,
    ) -> Result<()> {
        let result = sqlx::query("UPDATE orchestrationTasks SET stage_id = ? WHERE id = ?")
            .bind(stage_id)
            .bind(task_id)
            .execute(self.pool())
            .await?;
        if result.rows_affected() == 0 {
            anyhow::bail!("orchestration task not found: {task_id}");
        }
        Ok(())
    }

    /// Records which declared profile launched a dispatch. Set after creation
    /// rather than threaded through the insert, which already carries eight
    /// arguments.
    pub async fn set_orchestration_dispatch_profile(
        &self,
        dispatch_id: &str,
        profile: Option<&str>,
        quota_group: Option<&str>,
    ) -> Result<()> {
        sqlx::query(
            "UPDATE orchestrationDispatchContexts \
             SET agent_profile = ?, agent_quota_group = ? WHERE id = ?",
        )
        .bind(profile)
        .bind(quota_group)
        .bind(dispatch_id)
        .execute(self.pool())
        .await?;
        Ok(())
    }

    /// Profiles already tried for a task, oldest first. Fallback selection
    /// skips these and compares the quota group of the most recent one.
    pub async fn orchestration_task_attempted_profiles(
        &self,
        task_id: &str,
    ) -> Result<Vec<String>> {
        let rows = sqlx::query(
            "SELECT agent_profile FROM orchestrationDispatchContexts \
             WHERE task_id = ? AND agent_profile IS NOT NULL ORDER BY rowid ASC",
        )
        .bind(task_id)
        .fetch_all(self.pool())
        .await?;
        let mut seen = Vec::<String>::new();
        for row in rows {
            let profile: String = row.try_get("agent_profile")?;
            if !seen.iter().any(|name| name.eq_ignore_ascii_case(&profile)) {
                seen.push(profile);
            }
        }
        Ok(seen)
    }

    async fn require_orchestration_run(&self, run_id: &str) -> Result<OrchestrationCoordinatorRun> {
        self.orchestration_coordinator_run_by_id(run_id)
            .await?
            .ok_or_else(|| anyhow::anyhow!("coordinator run not found: {run_id}"))
    }
}

#[cfg(test)]
#[path = "orchestration_policy_store_tests.rs"]
mod orchestration_policy_store_tests;
