//! The commands external Agents ran, and whether one may run now. Their output
//! is never stored.
use super::{
    store::{format_timestamp, parse_timestamp},
    RuntimeStore,
};
use anyhow::Result;
use chrono::{DateTime, Duration, Utc};
use serde::Serialize;
use sqlx::{sqlite::SqliteRow, Row};

const SCHEMA: &[&str] = &[
    "CREATE TABLE IF NOT EXISTS externalCommands (
        commandId TEXT PRIMARY KEY,
        assignmentId TEXT NOT NULL,
        agentId TEXT NOT NULL,
        command TEXT NOT NULL,
        cwd TEXT NOT NULL,
        startedAt TEXT NOT NULL,
        finishedAt TEXT,
        exitCode INTEGER,
        state TEXT NOT NULL
    )",
    "CREATE INDEX IF NOT EXISTS externalCommandsByWork ON externalCommands(assignmentId,startedAt)",
];
const KEPT: Duration = Duration::days(90);

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ExternalCommandRecord {
    pub command_id: String,
    pub assignment_id: String,
    pub agent_id: String,
    /// With known secrets masked.
    pub command: String,
    /// Relative to the worktree.
    pub cwd: String,
    pub started_at: DateTime<Utc>,
    pub finished_at: Option<DateTime<Utc>>,
    pub exit_code: Option<i64>,
    /// `running`, `exited`, `stopped`, `timedOut`, `accessEnded` or `lost`.
    pub state: String,
}

fn record(row: &SqliteRow) -> ExternalCommandRecord {
    ExternalCommandRecord {
        command_id: row.get("commandId"),
        assignment_id: row.get("assignmentId"),
        agent_id: row.get("agentId"),
        command: row.get("command"),
        cwd: row.get("cwd"),
        started_at: parse_timestamp(&row.get::<String, _>("startedAt")),
        finished_at: row
            .get::<Option<String>, _>("finishedAt")
            .map(|at| parse_timestamp(&at)),
        exit_code: row.get("exitCode"),
        state: row.get("state"),
    }
}

impl RuntimeStore {
    pub(super) async fn migrate_external_commands(&self) -> Result<()> {
        for statement in SCHEMA {
            sqlx::query(*statement).execute(self.pool()).await?;
        }
        Ok(())
    }

    /// Everything that has to hold for a command to start and to go on. It
    /// renews nothing, so asking does not keep a lease alive.
    pub async fn external_command_allowed(
        &self,
        assignment_id: &str,
        agent_id: &str,
        grant_id: &str,
        now: DateTime<Utc>,
    ) -> Result<bool> {
        let until: Option<String> = sqlx::query_scalar(
            "SELECT w.leaseExpiresAt FROM externalWork w
             JOIN botAssignments b ON b.id = w.assignmentId
             JOIN externalProjects p ON p.projectId = b.projectId
             JOIN externalAgents a ON a.agentId = w.agentId
             JOIN externalGrants g ON g.agentId = a.agentId AND g.grantId = w.claimGrantId
             JOIN externalSettings s ON s.id = 1
             WHERE w.assignmentId = ? AND a.agentId = ? AND g.grantId = ?
               AND s.enabled = 1 AND b.state = 'running'
               AND p.allowWrite = 1 AND p.allowCommands = 1
               AND a.revokedAt IS NULL AND a.access = 'write' AND a.allowCommands = 1
               AND g.state = 'active' AND g.access = 'write'",
        )
        .bind(assignment_id)
        .bind(agent_id)
        .bind(grant_id)
        .fetch_optional(self.pool())
        .await?
        .flatten();
        Ok(until.is_some_and(|until| parse_timestamp(&until) > now))
    }

    pub async fn add_external_command(&self, entry: &ExternalCommandRecord) -> Result<()> {
        sqlx::query("DELETE FROM externalCommands WHERE startedAt < ?")
            .bind(format_timestamp(entry.started_at - KEPT))
            .execute(self.pool())
            .await?;
        sqlx::query("INSERT INTO externalCommands(commandId,assignmentId,agentId,command,cwd,startedAt,state) VALUES(?,?,?,?,?,?,?)")
            .bind(&entry.command_id)
            .bind(&entry.assignment_id)
            .bind(&entry.agent_id)
            .bind(&entry.command)
            .bind(&entry.cwd)
            .bind(format_timestamp(entry.started_at))
            .bind(&entry.state)
            .execute(self.pool())
            .await?;
        self.note_external_command(&entry.assignment_id).await
    }

    pub async fn finish_external_command(
        &self,
        command_id: &str,
        state: &str,
        exit_code: Option<i64>,
        now: DateTime<Utc>,
    ) -> Result<()> {
        sqlx::query(
            "UPDATE externalCommands SET state=?,exitCode=?,finishedAt=? WHERE commandId=?",
        )
        .bind(state)
        .bind(exit_code)
        .bind(format_timestamp(now))
        .bind(command_id)
        .execute(self.pool())
        .await?;
        if let Some(entry) = self.external_command(command_id).await? {
            self.note_external_command(&entry.assignment_id).await?;
        }
        Ok(())
    }

    /// A new Host runs none of the commands of the one before.
    pub async fn lose_external_commands(&self, now: DateTime<Utc>) -> Result<()> {
        sqlx::query("UPDATE externalCommands SET state='lost',finishedAt=? WHERE state='running'")
            .bind(format_timestamp(now))
            .execute(self.pool())
            .await?;
        Ok(())
    }

    pub async fn external_command(
        &self,
        command_id: &str,
    ) -> Result<Option<ExternalCommandRecord>> {
        let row = sqlx::query("SELECT * FROM externalCommands WHERE commandId=?")
            .bind(command_id)
            .fetch_optional(self.pool())
            .await?;
        Ok(row.as_ref().map(record))
    }

    /// Newest first.
    pub async fn external_commands(
        &self,
        assignment_id: &str,
        limit: i64,
    ) -> Result<Vec<ExternalCommandRecord>> {
        let rows = sqlx::query("SELECT * FROM externalCommands WHERE assignmentId=? ORDER BY startedAt DESC, commandId LIMIT ?")
            .bind(assignment_id)
            .bind(limit)
            .fetch_all(self.pool())
            .await?;
        Ok(rows.iter().map(record).collect())
    }

    /// How many there are, and how many of them still run.
    pub async fn external_command_counts(&self, assignment_id: &str) -> Result<(i64, i64)> {
        let row = sqlx::query("SELECT COUNT(*), COALESCE(SUM(state='running'),0) FROM externalCommands WHERE assignmentId=?")
            .bind(assignment_id)
            .fetch_one(self.pool())
            .await?;
        Ok((row.get(0), row.get(1)))
    }
}
