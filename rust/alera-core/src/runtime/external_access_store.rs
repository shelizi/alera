//! External Agents: settings, shared projects, grants, idempotency records and
//! audit. All of it is off and empty until the user of this computer says so,
//! and none of it is ever synchronized.
use super::{
    store::{format_timestamp, parse_timestamp},
    RuntimeStore,
};
use anyhow::{ensure, Context, Result};
use chrono::{DateTime, Duration, Utc};
use serde::Serialize;
use sqlx::{sqlite::SqliteRow, Row, SqliteConnection};

const SCHEMA: &[&str] = &[
    "CREATE TABLE IF NOT EXISTS externalSettings (
        id INTEGER PRIMARY KEY CHECK(id = 1),
        enabled INTEGER NOT NULL,
        denyGlobs TEXT NOT NULL,
        revision INTEGER NOT NULL
    )",
    "CREATE TABLE IF NOT EXISTS externalProjects (
        projectId TEXT PRIMARY KEY,
        allowWrite INTEGER NOT NULL,
        addedAt TEXT NOT NULL
    )",
    "CREATE TABLE IF NOT EXISTS externalAgents (
        agentId TEXT PRIMARY KEY,
        displayName TEXT NOT NULL,
        access TEXT NOT NULL,
        maxConcurrent INTEGER NOT NULL DEFAULT 1,
        createdAt TEXT NOT NULL,
        revokedAt TEXT
    )",
    "CREATE TABLE IF NOT EXISTS externalGrants (
        grantId TEXT PRIMARY KEY,
        agentId TEXT,
        clientName TEXT NOT NULL,
        access TEXT NOT NULL,
        state TEXT NOT NULL CHECK(state IN ('pending','active','replaced','revoked')),
        firstSeenAt TEXT NOT NULL,
        lastSeenAt TEXT NOT NULL
    )",
    "CREATE TABLE IF NOT EXISTS externalRequests (
        assignmentId TEXT NOT NULL,
        tool TEXT NOT NULL,
        requestId TEXT NOT NULL,
        claimHash TEXT NOT NULL,
        argsSha256 TEXT NOT NULL,
        state TEXT NOT NULL CHECK(state IN ('started','done','unknown')),
        result TEXT,
        createdAt TEXT NOT NULL,
        PRIMARY KEY(assignmentId,tool,requestId)
    )",
    "CREATE INDEX IF NOT EXISTS externalRequestsByClaim ON externalRequests(claimHash,tool,requestId)",
    "CREATE TABLE IF NOT EXISTS externalAudit (
        id INTEGER PRIMARY KEY AUTOINCREMENT,
        at TEXT NOT NULL,
        agentId TEXT NOT NULL,
        grantId TEXT NOT NULL,
        tool TEXT NOT NULL,
        assignmentId TEXT,
        path TEXT,
        code TEXT NOT NULL
    )",
    "CREATE INDEX IF NOT EXISTS externalAuditByTime ON externalAudit(at)",
];

pub const MAX_PENDING_EXTERNAL_GRANTS: i64 = 5;
pub const MAX_EXTERNAL_AGENT_CONCURRENT: u32 = 4;
const PENDING_HOURS: i64 = 24;
const AUDIT_DAYS: i64 = 90;
const AUDIT_ROWS: i64 = 10_000;
const REQUEST_DAYS_AFTER_WORK: i64 = 7;

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ExternalSettings {
    pub enabled: bool,
    pub deny_globs: Vec<String>,
    pub revision: i64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ExternalProject {
    pub project_id: String,
    pub allow_write: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExternalAgent {
    pub agent_id: String,
    pub display_name: String,
    pub can_write: bool,
    pub max_concurrent: u32,
    pub revoked: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExternalGrant {
    pub grant_id: String,
    pub agent_id: Option<String>,
    pub client_name: String,
    /// The widest access one of its calls asked for.
    pub can_write: bool,
    pub state: String,
    pub first_seen_at: DateTime<Utc>,
    pub last_seen_at: DateTime<Utc>,
}

/// What a grant with a valid signature may do here.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ExternalStanding {
    /// `new` when it was not known before this call.
    Pending {
        new: bool,
    },
    Active(ExternalAgent),
    Refused,
}

pub enum ExternalAgentChoice {
    Existing(String),
    New {
        agent_id: String,
        display_name: String,
    },
}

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

fn access_name(can_write: bool) -> &'static str {
    if can_write {
        "write"
    } else {
        "read"
    }
}

fn agent(row: &SqliteRow) -> ExternalAgent {
    ExternalAgent {
        agent_id: row.get("agentId"),
        display_name: row.get("displayName"),
        can_write: row.get::<String, _>("access") == "write",
        max_concurrent: u32::try_from(row.get::<i64, _>("maxConcurrent"))
            .unwrap_or(1)
            .clamp(1, MAX_EXTERNAL_AGENT_CONCURRENT),
        revoked: row.get::<Option<String>, _>("revokedAt").is_some(),
    }
}

fn grant(row: &SqliteRow) -> ExternalGrant {
    ExternalGrant {
        grant_id: row.get("grantId"),
        agent_id: row.get("agentId"),
        client_name: row.get("clientName"),
        can_write: row.get::<String, _>("access") == "write",
        state: row.get("state"),
        first_seen_at: parse_timestamp(&row.get::<String, _>("firstSeenAt")),
        last_seen_at: parse_timestamp(&row.get::<String, _>("lastSeenAt")),
    }
}

async fn find_agent(connection: &mut SqliteConnection, id: &str) -> Result<Option<ExternalAgent>> {
    let row = sqlx::query("SELECT * FROM externalAgents WHERE agentId = ?")
        .bind(id)
        .fetch_optional(connection)
        .await?;
    Ok(row.as_ref().map(agent))
}

async fn drop_old_pending(connection: &mut SqliteConnection, now: DateTime<Utc>) -> Result<()> {
    sqlx::query("DELETE FROM externalGrants WHERE state = 'pending' AND firstSeenAt < ?")
        .bind(format_timestamp(now - Duration::hours(PENDING_HOURS)))
        .execute(connection)
        .await?;
    Ok(())
}

impl RuntimeStore {
    pub(super) async fn migrate_external_access(&self) -> Result<()> {
        for statement in SCHEMA {
            sqlx::query(*statement).execute(self.pool()).await?;
        }
        Ok(())
    }

    pub async fn external_settings(&self) -> Result<ExternalSettings> {
        let row = sqlx::query("SELECT * FROM externalSettings WHERE id = 1")
            .fetch_optional(self.pool())
            .await?;
        let Some(row) = row else {
            return Ok(ExternalSettings::default());
        };
        Ok(ExternalSettings {
            enabled: row.get::<i64, _>("enabled") != 0,
            deny_globs: serde_json::from_str(&row.get::<String, _>("denyGlobs"))
                .context("the external deny list is damaged")?,
            revision: row.get("revision"),
        })
    }

    /// None when `expected` is not the stored revision, and nothing changes.
    pub async fn set_external_access(
        &self,
        expected: i64,
        enabled: bool,
        projects: &[ExternalProject],
        deny_globs: &[String],
        now: DateTime<Utc>,
    ) -> Result<Option<ExternalSettings>> {
        let mut transaction = self.pool().begin().await?;
        let revision: i64 = sqlx::query("SELECT revision FROM externalSettings WHERE id = 1")
            .fetch_optional(&mut *transaction)
            .await?
            .map_or(0, |row| row.get(0));
        if revision != expected {
            return Ok(None);
        }
        sqlx::query("INSERT INTO externalSettings(id,enabled,denyGlobs,revision) VALUES(1,?,?,?) ON CONFLICT(id) DO UPDATE SET enabled=excluded.enabled, denyGlobs=excluded.denyGlobs, revision=excluded.revision")
            .bind(i64::from(enabled))
            .bind(serde_json::to_string(deny_globs)?)
            .bind(revision + 1)
            .execute(&mut *transaction)
            .await?;
        sqlx::query("DELETE FROM externalProjects")
            .execute(&mut *transaction)
            .await?;
        for project in projects {
            sqlx::query("INSERT INTO externalProjects(projectId,allowWrite,addedAt) VALUES(?,?,?)")
                .bind(&project.project_id)
                .bind(i64::from(project.allow_write))
                .bind(format_timestamp(now))
                .execute(&mut *transaction)
                .await?;
        }
        transaction.commit().await?;
        Ok(Some(ExternalSettings {
            enabled,
            deny_globs: deny_globs.to_vec(),
            revision: revision + 1,
        }))
    }

    /// Turns everything off and keeps the rest, which is all a phone may do.
    pub async fn disable_external_access(&self) -> Result<()> {
        sqlx::query(
            "UPDATE externalSettings SET enabled = 0, revision = revision + 1 WHERE id = 1",
        )
        .execute(self.pool())
        .await?;
        Ok(())
    }

    pub async fn external_projects(&self) -> Result<Vec<ExternalProject>> {
        let rows = sqlx::query("SELECT * FROM externalProjects ORDER BY addedAt, projectId")
            .fetch_all(self.pool())
            .await?;
        Ok(rows
            .iter()
            .map(|row| ExternalProject {
                project_id: row.get("projectId"),
                allow_write: row.get::<i64, _>("allowWrite") != 0,
            })
            .collect())
    }

    /// None when the project is not shared.
    pub async fn external_project(&self, project_id: &str) -> Result<Option<ExternalProject>> {
        let row = sqlx::query("SELECT allowWrite FROM externalProjects WHERE projectId = ?")
            .bind(project_id)
            .fetch_optional(self.pool())
            .await?;
        Ok(row.map(|row| ExternalProject {
            project_id: project_id.to_owned(),
            allow_write: row.get::<i64, _>(0) != 0,
        }))
    }

    pub async fn external_agents(&self) -> Result<Vec<ExternalAgent>> {
        let rows = sqlx::query("SELECT * FROM externalAgents ORDER BY createdAt, agentId")
            .fetch_all(self.pool())
            .await?;
        Ok(rows.iter().map(agent).collect())
    }

    pub async fn external_agent(&self, agent_id: &str) -> Result<Option<ExternalAgent>> {
        find_agent(&mut *self.pool().acquire().await?, agent_id).await
    }

    /// Grants that are waiting or in use.
    pub async fn external_grants(&self, now: DateTime<Utc>) -> Result<Vec<ExternalGrant>> {
        drop_old_pending(&mut *self.pool().acquire().await?, now).await?;
        let rows = sqlx::query("SELECT * FROM externalGrants WHERE state IN ('pending','active') ORDER BY firstSeenAt, grantId")
            .fetch_all(self.pool())
            .await?;
        Ok(rows.iter().map(grant).collect())
    }

    /// Records the call of a grant whose signature was already checked.
    pub async fn see_external_grant(
        &self,
        grant_id: &str,
        client_name: &str,
        wants_write: bool,
        now: DateTime<Utc>,
    ) -> Result<ExternalStanding> {
        let mut transaction = self.pool().begin().await?;
        drop_old_pending(&mut transaction, now).await?;
        let row = sqlx::query("SELECT * FROM externalGrants WHERE grantId = ?")
            .bind(grant_id)
            .fetch_optional(&mut *transaction)
            .await?;
        let standing = match row.as_ref().map(grant) {
            None => {
                let pending: i64 =
                    sqlx::query("SELECT COUNT(*) FROM externalGrants WHERE state = 'pending'")
                        .fetch_one(&mut *transaction)
                        .await?
                        .get(0);
                if pending >= MAX_PENDING_EXTERNAL_GRANTS {
                    ExternalStanding::Refused
                } else {
                    sqlx::query("INSERT INTO externalGrants(grantId,clientName,access,state,firstSeenAt,lastSeenAt) VALUES(?,?,?,'pending',?,?)")
                        .bind(grant_id)
                        .bind(client_name)
                        .bind(access_name(wants_write))
                        .bind(format_timestamp(now))
                        .bind(format_timestamp(now))
                        .execute(&mut *transaction)
                        .await?;
                    ExternalStanding::Pending { new: true }
                }
            }
            Some(known) => {
                sqlx::query(
                    "UPDATE externalGrants SET lastSeenAt = ?, access = ? WHERE grantId = ?",
                )
                .bind(format_timestamp(now))
                .bind(access_name(known.can_write || wants_write))
                .bind(grant_id)
                .execute(&mut *transaction)
                .await?;
                match (known.state.as_str(), known.agent_id) {
                    ("pending", _) => ExternalStanding::Pending { new: false },
                    ("active", Some(id)) => match find_agent(&mut transaction, &id).await? {
                        Some(agent) if !agent.revoked => ExternalStanding::Active(agent),
                        _ => ExternalStanding::Refused,
                    },
                    _ => ExternalStanding::Refused,
                }
            }
        };
        transaction.commit().await?;
        Ok(standing)
    }

    /// The agent a grant may act for now, without recording a call.
    pub async fn active_external_agent(&self, grant_id: &str) -> Result<Option<ExternalAgent>> {
        let row = sqlx::query("SELECT a.* FROM externalAgents a JOIN externalGrants g ON g.agentId = a.agentId WHERE g.grantId = ? AND g.state = 'active' AND a.revokedAt IS NULL")
            .bind(grant_id)
            .fetch_optional(self.pool())
            .await?;
        Ok(row.as_ref().map(agent))
    }

    /// Joining an existing Agent replaces the grant it had.
    pub async fn confirm_external_grant(
        &self,
        grant_id: &str,
        choice: ExternalAgentChoice,
        now: DateTime<Utc>,
    ) -> Result<ExternalAgent> {
        let mut transaction = self.pool().begin().await?;
        drop_old_pending(&mut transaction, now).await?;
        let pending =
            sqlx::query("SELECT 1 FROM externalGrants WHERE grantId = ? AND state = 'pending'")
                .bind(grant_id)
                .fetch_optional(&mut *transaction)
                .await?;
        ensure!(
            pending.is_some(),
            "This connection is not waiting any more."
        );
        let agent_id = match choice {
            ExternalAgentChoice::Existing(id) => {
                let known = find_agent(&mut transaction, &id).await?;
                ensure!(
                    known.is_some_and(|agent| !agent.revoked),
                    "There is no such external Agent."
                );
                sqlx::query("UPDATE externalGrants SET state = 'replaced' WHERE agentId = ? AND state = 'active'")
                    .bind(&id)
                    .execute(&mut *transaction)
                    .await?;
                id
            }
            ExternalAgentChoice::New {
                agent_id,
                display_name,
            } => {
                // What it may change is limited by each shared project and
                // by the scope the cloud signed for each call.
                sqlx::query("INSERT INTO externalAgents(agentId,displayName,access,createdAt) VALUES(?,?,'write',?)")
                    .bind(&agent_id)
                    .bind(display_name)
                    .bind(format_timestamp(now))
                    .execute(&mut *transaction)
                    .await?;
                agent_id
            }
        };
        sqlx::query("UPDATE externalGrants SET state = 'active', agentId = ? WHERE grantId = ?")
            .bind(&agent_id)
            .bind(grant_id)
            .execute(&mut *transaction)
            .await?;
        let agent = find_agent(&mut transaction, &agent_id)
            .await?
            .context("the external Agent is gone")?;
        transaction.commit().await?;
        Ok(agent)
    }

    /// A grant that was never seen here is stored as revoked, so that it
    /// cannot become a waiting one later.
    pub async fn revoke_external_grant(&self, grant_id: &str, now: DateTime<Utc>) -> Result<()> {
        sqlx::query("INSERT INTO externalGrants(grantId,clientName,access,state,firstSeenAt,lastSeenAt) VALUES(?,'','read','revoked',?,?) ON CONFLICT(grantId) DO UPDATE SET state = 'revoked'")
            .bind(grant_id)
            .bind(format_timestamp(now))
            .bind(format_timestamp(now))
            .execute(self.pool())
            .await?;
        Ok(())
    }

    pub async fn revoke_external_agent(&self, agent_id: &str, now: DateTime<Utc>) -> Result<()> {
        let mut transaction = self.pool().begin().await?;
        sqlx::query(
            "UPDATE externalAgents SET revokedAt = COALESCE(revokedAt, ?) WHERE agentId = ?",
        )
        .bind(format_timestamp(now))
        .bind(agent_id)
        .execute(&mut *transaction)
        .await?;
        sqlx::query("UPDATE externalGrants SET state = 'revoked' WHERE agentId = ?")
            .bind(agent_id)
            .execute(&mut *transaction)
            .await?;
        transaction.commit().await?;
        Ok(())
    }

    pub async fn update_external_agent(
        &self,
        agent_id: &str,
        display_name: Option<&str>,
        max_concurrent: Option<u32>,
    ) -> Result<Option<ExternalAgent>> {
        sqlx::query("UPDATE externalAgents SET displayName = COALESCE(?, displayName), maxConcurrent = COALESCE(?, maxConcurrent) WHERE agentId = ?")
            .bind(display_name)
            .bind(max_concurrent.map(i64::from))
            .bind(agent_id)
            .execute(self.pool())
            .await?;
        self.external_agent(agent_id).await
    }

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

#[cfg(test)]
#[path = "external_access_store_tests.rs"]
mod tests;
