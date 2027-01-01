//! The idempotency records of external calls and their audit. The tables are
//! built with the others in `external_access_store.rs`.
use super::{store::format_timestamp, RuntimeStore};
use anyhow::Result;
use chrono::{DateTime, Duration, Utc};
use serde::Serialize;
use sqlx::{sqlite::SqliteRow, Row};

const AUDIT_DAYS: i64 = 90;
const AUDIT_ROWS: i64 = 10_000;
const REQUEST_DAYS_AFTER_WORK: i64 = 7;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExternalRequestKey {
    pub assignment_id: String,
    pub tool: String,
    pub request_id: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExternalRequestRecord {
    pub assignment_id: String,
    pub args_sha256: String,
    pub state: String,
    pub result: Option<String>,
}

/// Never holds contents, arguments or a claimId.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ExternalAuditEntry {
    pub id: i64,
    pub at: String,
    pub agent_id: String,
    pub grant_id: String,
    pub tool: String,
    pub assignment_id: Option<String>,
    pub path: Option<String>,
    pub code: String,
}

impl RuntimeStore {
    /// The record of a call, found by the claim it was made with.
    pub async fn external_request_by_claim(
        &self,
        claim_hash: &str,
        tool: &str,
        request_id: &str,
    ) -> Result<Option<ExternalRequestRecord>> {
        let row = sqlx::query(
            "SELECT * FROM externalRequests WHERE claimHash = ? AND tool = ? AND requestId = ?",
        )
        .bind(claim_hash)
        .bind(tool)
        .bind(request_id)
        .fetch_optional(self.pool())
        .await?;
        Ok(row.as_ref().map(request_record))
    }

    pub async fn external_request(
        &self,
        key: &ExternalRequestKey,
    ) -> Result<Option<ExternalRequestRecord>> {
        let row = sqlx::query(
            "SELECT * FROM externalRequests WHERE assignmentId = ? AND tool = ? AND requestId = ?",
        )
        .bind(&key.assignment_id)
        .bind(&key.tool)
        .bind(&key.request_id)
        .fetch_optional(self.pool())
        .await?;
        Ok(row.as_ref().map(request_record))
    }

    /// False when the key is already there, and nothing may run then.
    pub async fn begin_external_request(
        &self,
        key: &ExternalRequestKey,
        claim_hash: &str,
        args_sha256: &str,
        now: DateTime<Utc>,
    ) -> Result<bool> {
        sqlx::query("DELETE FROM externalRequests WHERE assignmentId IN (SELECT id FROM botAssignments WHERE endedAt < ?)")
            .bind(format_timestamp(now - Duration::days(REQUEST_DAYS_AFTER_WORK)))
            .execute(self.pool())
            .await?;
        let stored = sqlx::query("INSERT OR IGNORE INTO externalRequests(assignmentId,tool,requestId,claimHash,argsSha256,state,createdAt) VALUES(?,?,?,?,?,'started',?)")
            .bind(&key.assignment_id)
            .bind(&key.tool)
            .bind(&key.request_id)
            .bind(claim_hash)
            .bind(args_sha256)
            .bind(format_timestamp(now))
            .execute(self.pool())
            .await?;
        Ok(stored.rows_affected() == 1)
    }

    pub async fn finish_external_request(
        &self,
        key: &ExternalRequestKey,
        state: &str,
        result: Option<&str>,
    ) -> Result<()> {
        sqlx::query("UPDATE externalRequests SET state = ?, result = ? WHERE assignmentId = ? AND tool = ? AND requestId = ?")
            .bind(state)
            .bind(result)
            .bind(&key.assignment_id)
            .bind(&key.tool)
            .bind(&key.request_id)
            .execute(self.pool())
            .await?;
        Ok(())
    }

    /// For a call that changed nothing and may be made again.
    pub async fn forget_external_request(&self, key: &ExternalRequestKey) -> Result<()> {
        sqlx::query(
            "DELETE FROM externalRequests WHERE assignmentId = ? AND tool = ? AND requestId = ?",
        )
        .bind(&key.assignment_id)
        .bind(&key.tool)
        .bind(&key.request_id)
        .execute(self.pool())
        .await?;
        Ok(())
    }

    pub async fn add_external_audit(
        &self,
        entry: &ExternalAuditEntry,
        now: DateTime<Utc>,
    ) -> Result<()> {
        sqlx::query("INSERT INTO externalAudit(at,agentId,grantId,tool,assignmentId,path,code) VALUES(?,?,?,?,?,?,?)")
            .bind(format_timestamp(now))
            .bind(&entry.agent_id)
            .bind(&entry.grant_id)
            .bind(&entry.tool)
            .bind(&entry.assignment_id)
            .bind(&entry.path)
            .bind(&entry.code)
            .execute(self.pool())
            .await?;
        sqlx::query("DELETE FROM externalAudit WHERE at < ? OR id <= (SELECT MAX(id) FROM externalAudit) - ?")
            .bind(format_timestamp(now - Duration::days(AUDIT_DAYS)))
            .bind(AUDIT_ROWS)
            .execute(self.pool())
            .await?;
        Ok(())
    }

    /// Newest first.
    pub async fn external_audit(
        &self,
        before: Option<i64>,
        limit: i64,
    ) -> Result<Vec<ExternalAuditEntry>> {
        let rows = sqlx::query("SELECT * FROM externalAudit WHERE id < ? ORDER BY id DESC LIMIT ?")
            .bind(before.unwrap_or(i64::MAX))
            .bind(limit.clamp(1, 100))
            .fetch_all(self.pool())
            .await?;
        Ok(rows
            .iter()
            .map(|row| ExternalAuditEntry {
                id: row.get("id"),
                at: row.get("at"),
                agent_id: row.get("agentId"),
                grant_id: row.get("grantId"),
                tool: row.get("tool"),
                assignment_id: row.get("assignmentId"),
                path: row.get("path"),
                code: row.get("code"),
            })
            .collect())
    }
}

fn request_record(row: &SqliteRow) -> ExternalRequestRecord {
    ExternalRequestRecord {
        assignment_id: row.get("assignmentId"),
        args_sha256: row.get("argsSha256"),
        state: row.get("state"),
        result: row.get("result"),
    }
}
