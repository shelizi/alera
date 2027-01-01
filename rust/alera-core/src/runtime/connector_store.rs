//! Connectors to outside services and what they sent. A secret is never here:
//! only the name it has in the credential store. None of this is synchronized.
use super::{
    store::{format_timestamp, parse_timestamp},
    RuntimeStore,
};
use anyhow::{Context, Result};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use sqlx::{sqlite::SqliteRow, Row, SqliteConnection};

const SCHEMA: &[&str] = &[
    "CREATE TABLE IF NOT EXISTS connectors (
        id TEXT PRIMARY KEY,
        kind TEXT NOT NULL,
        name TEXT NOT NULL,
        enabled INTEGER NOT NULL,
        projects TEXT NOT NULL,
        secretRef TEXT,
        notifySecretRef TEXT,
        config TEXT NOT NULL,
        problem TEXT,
        notifyProblem TEXT,
        createdAt TEXT NOT NULL
    )",
    "CREATE TABLE IF NOT EXISTS connectorSends (
        assignmentId TEXT NOT NULL,
        connectorId TEXT NOT NULL,
        kind TEXT NOT NULL,
        attempt INTEGER NOT NULL,
        externalId TEXT,
        state TEXT NOT NULL CHECK(state IN ('queued','sending','sent','uncertain','failed','skipped')),
        tries INTEGER NOT NULL DEFAULT 0,
        nextRetryAt TEXT,
        lastContactAt TEXT,
        problem TEXT,
        hintedAt TEXT,
        PRIMARY KEY(assignmentId,connectorId,kind,attempt)
    )",
    "CREATE INDEX IF NOT EXISTS connectorSendsByState ON connectorSends(state,nextRetryAt)",
];

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields, default)]
pub struct SlackNotify {
    pub claimed: bool,
    pub question: bool,
    pub reported: bool,
    pub accepted: bool,
}

impl Default for SlackNotify {
    fn default() -> Self {
        Self {
            claimed: true,
            question: true,
            reported: true,
            accepted: true,
        }
    }
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields, default)]
pub struct SlackConfig {
    pub channel_id: String,
    pub channel_label: String,
    pub dot_member_id: String,
    pub use_subagents: bool,
    pub notify: SlackNotify,
}

impl Default for SlackConfig {
    fn default() -> Self {
        Self {
            channel_id: String::new(),
            channel_label: String::new(),
            dot_member_id: String::new(),
            use_subagents: true,
            notify: SlackNotify::default(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Connector {
    pub id: String,
    pub kind: String,
    pub name: String,
    pub enabled: bool,
    pub projects: Vec<String>,
    pub config: SlackConfig,
    /// Where the user token is kept, when there is one.
    pub token_ref: Option<String>,
    /// Where the webhook address is kept, when there is one.
    pub webhook_ref: Option<String>,
    /// Why Alera turned it off.
    pub problem: Option<String>,
    /// Why only the notifications stopped.
    pub notify_problem: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConnectorSendKey {
    pub assignment_id: String,
    pub connector_id: String,
    pub kind: String,
    pub attempt: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConnectorSend {
    pub key: ConnectorSendKey,
    pub state: String,
    pub tries: i64,
    pub external_id: Option<String>,
    pub last_contact_at: Option<DateTime<Utc>>,
    pub problem: Option<String>,
}

fn connector(row: &SqliteRow) -> Result<Connector> {
    Ok(Connector {
        id: row.try_get("id")?,
        kind: row.try_get("kind")?,
        name: row.try_get("name")?,
        enabled: row.try_get::<i64, _>("enabled")? != 0,
        projects: serde_json::from_str(&row.try_get::<String, _>("projects")?)
            .context("the projects of a connector are damaged")?,
        config: serde_json::from_str(&row.try_get::<String, _>("config")?)
            .context("the settings of a connector are damaged")?,
        token_ref: row.try_get("secretRef")?,
        webhook_ref: row.try_get("notifySecretRef")?,
        problem: row.try_get("problem")?,
        notify_problem: row.try_get("notifyProblem")?,
    })
}

fn send(row: &SqliteRow) -> Result<ConnectorSend> {
    Ok(ConnectorSend {
        key: ConnectorSendKey {
            assignment_id: row.try_get("assignmentId")?,
            connector_id: row.try_get("connectorId")?,
            kind: row.try_get("kind")?,
            attempt: row.try_get("attempt")?,
        },
        state: row.try_get("state")?,
        tries: row.try_get("tries")?,
        external_id: row.try_get("externalId")?,
        last_contact_at: row
            .try_get::<Option<String>, _>("lastContactAt")?
            .map(|value| parse_timestamp(&value)),
        problem: row.try_get("problem")?,
    })
}

impl RuntimeStore {
    pub(super) async fn migrate_connectors(&self) -> Result<()> {
        for statement in SCHEMA {
            sqlx::query(*statement).execute(self.pool()).await?;
        }
        Ok(())
    }

    pub async fn connectors(&self) -> Result<Vec<Connector>> {
        sqlx::query("SELECT * FROM connectors ORDER BY createdAt, id")
            .fetch_all(self.pool())
            .await?
            .iter()
            .map(connector)
            .collect()
    }

    pub async fn connector(&self, id: &str) -> Result<Option<Connector>> {
        sqlx::query("SELECT * FROM connectors WHERE id = ?")
            .bind(id)
            .fetch_optional(self.pool())
            .await?
            .as_ref()
            .map(connector)
            .transpose()
    }

    /// The secrets have their own writer. Saving clears why it was turned off.
    pub async fn save_connector(&self, saved: &Connector, now: DateTime<Utc>) -> Result<()> {
        sqlx::query("INSERT INTO connectors(id,kind,name,enabled,projects,config,createdAt) VALUES(?,?,?,?,?,?,?) ON CONFLICT(id) DO UPDATE SET name=excluded.name, enabled=excluded.enabled, projects=excluded.projects, config=excluded.config, problem=NULL, notifyProblem=NULL")
            .bind(&saved.id)
            .bind(&saved.kind)
            .bind(&saved.name)
            .bind(i64::from(saved.enabled))
            .bind(serde_json::to_string(&saved.projects)?)
            .bind(serde_json::to_string(&saved.config)?)
            .bind(format_timestamp(now))
            .execute(self.pool())
            .await?;
        Ok(())
    }

    /// Without its token a connector is off.
    pub async fn set_connector_token_ref(&self, id: &str, reference: Option<&str>) -> Result<()> {
        sqlx::query("UPDATE connectors SET secretRef = ?1, problem = NULL, enabled = CASE WHEN ?1 IS NULL THEN 0 ELSE enabled END WHERE id = ?2")
            .bind(reference)
            .bind(id)
            .execute(self.pool())
            .await?;
        Ok(())
    }

    pub async fn set_connector_webhook_ref(&self, id: &str, reference: Option<&str>) -> Result<()> {
        sqlx::query("UPDATE connectors SET notifySecretRef = ?, notifyProblem = NULL WHERE id = ?")
            .bind(reference)
            .bind(id)
            .execute(self.pool())
            .await?;
        Ok(())
    }

    pub async fn disable_connector(&self, id: &str, problem: &str) -> Result<()> {
        sqlx::query("UPDATE connectors SET enabled = 0, problem = ? WHERE id = ?")
            .bind(problem)
            .bind(id)
            .execute(self.pool())
            .await?;
        Ok(())
    }

    pub async fn stop_connector_notices(&self, id: &str, problem: &str) -> Result<()> {
        sqlx::query("UPDATE connectors SET notifyProblem = ? WHERE id = ?")
            .bind(problem)
            .bind(id)
            .execute(self.pool())
            .await?;
        Ok(())
    }

    /// External work that is open, or changed after `since`, each with a
    /// stamp that differs whenever there may be something new to tell.
    pub async fn connector_works(&self, since: DateTime<Utc>) -> Result<Vec<(String, String)>> {
        Ok(sqlx::query_as("SELECT w.assignmentId, a.state || '|' || (w.claimedAt IS NOT NULL) || '|' || (SELECT COUNT(*) FROM externalMessages m WHERE m.assignmentId = w.assignmentId) FROM externalWork w JOIN botAssignments a ON a.id = w.assignmentId WHERE a.state IN ('preparing','running','needsInput','reported') OR a.updatedAt >= ? ORDER BY w.number")
            .bind(format_timestamp(since))
            .fetch_all(self.pool())
            .await?)
    }

    /// What is already known of one work. It only reads.
    pub async fn connector_sends_of(&self, assignment: &str) -> Result<Vec<ConnectorSend>> {
        sqlx::query("SELECT * FROM connectorSends WHERE assignmentId=?")
            .bind(assignment)
            .fetch_all(self.pool())
            .await?
            .iter()
            .map(send)
            .collect()
    }

    /// False when it is already known, so nothing is ever sent twice.
    pub async fn add_connector_send(&self, key: &ConnectorSendKey, send_it: bool) -> Result<bool> {
        let added = sqlx::query("INSERT OR IGNORE INTO connectorSends(assignmentId,connectorId,kind,attempt,state) VALUES(?,?,?,?,?)")
            .bind(&key.assignment_id)
            .bind(&key.connector_id)
            .bind(&key.kind)
            .bind(key.attempt)
            .bind(if send_it { "queued" } else { "skipped" })
            .execute(self.pool())
            .await?;
        Ok(added.rows_affected() == 1)
    }

    pub async fn connector_send(&self, key: &ConnectorSendKey) -> Result<Option<ConnectorSend>> {
        sqlx::query("SELECT * FROM connectorSends WHERE assignmentId=? AND connectorId=? AND kind=? AND attempt=?")
            .bind(&key.assignment_id)
            .bind(&key.connector_id)
            .bind(&key.kind)
            .bind(key.attempt)
            .fetch_optional(self.pool())
            .await?
            .as_ref()
            .map(send)
            .transpose()
    }

    pub async fn due_connector_sends(&self, now: DateTime<Utc>) -> Result<Vec<ConnectorSend>> {
        sqlx::query("SELECT * FROM connectorSends WHERE state='queued' AND (nextRetryAt IS NULL OR nextRetryAt <= ?) ORDER BY rowid")
            .bind(format_timestamp(now))
            .fetch_all(self.pool())
            .await?
            .iter()
            .map(send)
            .collect()
    }

    /// Stored before the request leaves.
    pub async fn start_connector_send(&self, key: &ConnectorSendKey) -> Result<bool> {
        let started = sqlx::query("UPDATE connectorSends SET state='sending', tries=tries+1 WHERE assignmentId=? AND connectorId=? AND kind=? AND attempt=? AND state='queued'")
            .bind(&key.assignment_id)
            .bind(&key.connector_id)
            .bind(&key.kind)
            .bind(key.attempt)
            .execute(self.pool())
            .await?;
        Ok(started.rows_affected() == 1)
    }

    pub async fn finish_connector_send(
        &self,
        key: &ConnectorSendKey,
        state: &str,
        external_id: Option<&str>,
        problem: Option<&str>,
        next_retry: Option<DateTime<Utc>>,
        now: DateTime<Utc>,
    ) -> Result<()> {
        sqlx::query("UPDATE connectorSends SET state=?, externalId=?, problem=?, nextRetryAt=?, lastContactAt=? WHERE assignmentId=? AND connectorId=? AND kind=? AND attempt=?")
            .bind(state)
            .bind(external_id)
            .bind(problem)
            .bind(next_retry.map(format_timestamp))
            .bind(format_timestamp(now))
            .bind(&key.assignment_id)
            .bind(&key.connector_id)
            .bind(&key.kind)
            .bind(key.attempt)
            .execute(self.pool())
            .await?;
        Ok(())
    }

    /// At Host start: whether these arrived cannot be found out.
    pub async fn interrupt_connector_sends(&self) -> Result<()> {
        sqlx::query("UPDATE connectorSends SET state='uncertain' WHERE state='sending'")
            .execute(self.pool())
            .await?;
        Ok(())
    }

    /// Wakes sent before `before` that the user was not yet told about.
    pub async fn unhinted_connector_wakes(
        &self,
        before: DateTime<Utc>,
    ) -> Result<Vec<ConnectorSend>> {
        sqlx::query("SELECT * FROM connectorSends WHERE kind='wake' AND state='sent' AND hintedAt IS NULL AND lastContactAt <= ?")
            .bind(format_timestamp(before))
            .fetch_all(self.pool())
            .await?
            .iter()
            .map(send)
            .collect()
    }

    pub async fn note_connector_hint(
        &self,
        key: &ConnectorSendKey,
        now: DateTime<Utc>,
    ) -> Result<()> {
        sqlx::query("UPDATE connectorSends SET hintedAt=? WHERE assignmentId=? AND connectorId=? AND kind=? AND attempt=?")
            .bind(format_timestamp(now))
            .bind(&key.assignment_id)
            .bind(&key.connector_id)
            .bind(&key.kind)
            .bind(key.attempt)
            .execute(self.pool())
            .await?;
        Ok(())
    }

    /// The newest wake of a work, for its card.
    pub async fn external_wake(&self, assignment: &str) -> Result<Option<ConnectorSend>> {
        sqlx::query("SELECT * FROM connectorSends WHERE assignmentId=? AND kind='wake' AND state!='skipped' ORDER BY attempt DESC, rowid DESC LIMIT 1")
            .bind(assignment)
            .fetch_optional(self.pool())
            .await?
            .as_ref()
            .map(send)
            .transpose()
    }

    /// Off when any connector says so, on or not: it is about what the Agent
    /// may do, not about what is delivered.
    pub async fn external_uses_subagents(&self) -> Result<bool> {
        let mut connection = self.pool().acquire().await?;
        uses_subagents(&mut connection).await
    }
}

pub(super) async fn uses_subagents(connection: &mut SqliteConnection) -> Result<bool> {
    let configs: Vec<String> = sqlx::query_scalar("SELECT config FROM connectors")
        .fetch_all(connection)
        .await?;
    for config in configs {
        let config: SlackConfig =
            serde_json::from_str(&config).context("the settings of a connector are damaged")?;
        if !config.use_subagents {
            return Ok(false);
        }
    }
    Ok(true)
}

#[cfg(test)]
#[path = "connector_store_tests.rs"]
mod tests;
