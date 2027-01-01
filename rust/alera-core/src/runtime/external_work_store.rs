//! Work given to external Agents: its number, its messages, the worktrees it
//! may use and what may be read of the access the user opened.
use super::{
    bot_assignment_models::{BotAssignment, NewBotAssignment},
    store::{format_timestamp, parse_timestamp},
    RuntimeStore,
};
use anyhow::{bail, Context, Result};
use chrono::{DateTime, Utc};
use sqlx::{sqlite::SqliteRow, Row, SqliteConnection};
use std::collections::BTreeSet;
use std::sync::{LazyLock, Mutex};
use uuid::Uuid;

#[path = "external_work_changes.rs"]
mod changes;
#[path = "external_work_claims.rs"]
mod claims;
#[cfg(test)]
#[path = "external_work_store_tests.rs"]
mod tests;

pub use changes::{external_changes, ExternalChanges, ExternalCommit, MAX_RISK_PATHS};
pub use claims::{ExternalCaller, ExternalClaimed, ExternalRefusal, ExternalUse};

/// The profile of external work is this and the ID of the Agent.
pub const EXTERNAL_PROFILE_PREFIX: &str = "external:";
pub const EXTERNAL_AGENT_TYPE: &str = "external";

/// Why work cannot be given to an external Agent.
pub const EXTERNAL_UNAVAILABLE: &str = "external_agent_unavailable";
pub const EXTERNAL_NOT_SHARED: &str = "external_project_not_shared";
pub const EXTERNAL_NEEDS_FRESH_WORKTREE: &str = "external_worktree_not_eligible";
pub const EXTERNAL_BUSY: &str = "external_agent_at_its_limit";

const SCHEMA: &[&str] = &[
    "CREATE TABLE IF NOT EXISTS externalWork (
        number INTEGER PRIMARY KEY AUTOINCREMENT,
        assignmentId TEXT NOT NULL UNIQUE,
        agentId TEXT NOT NULL,
        claimHash TEXT,
        claimGrantId TEXT,
        claimedAt TEXT,
        leaseExpiresAt TEXT,
        lastContactAt TEXT,
        baseCommit TEXT NOT NULL,
        branch TEXT NOT NULL,
        notifiedUnclaimedAt TEXT,
        notifiedStalledAt TEXT
    );",
    "CREATE INDEX IF NOT EXISTS externalWorkAgentIdx ON externalWork(agentId,number);",
    "CREATE INDEX IF NOT EXISTS externalWorkClaimIdx ON externalWork(claimHash);",
    "CREATE TABLE IF NOT EXISTS externalMessages (
        id TEXT PRIMARY KEY,
        assignmentId TEXT NOT NULL,
        author TEXT NOT NULL,
        kind TEXT NOT NULL,
        text TEXT NOT NULL,
        createdAt TEXT NOT NULL,
        readAt TEXT
    );",
    "CREATE INDEX IF NOT EXISTS externalMessageWorkIdx ON externalMessages(assignmentId);",
    "CREATE TABLE IF NOT EXISTS externalWorktrees (
        workspaceInstanceId TEXT PRIMARY KEY,
        baseCommit TEXT NOT NULL,
        createdAt TEXT NOT NULL
    );",
];

/// Bots whose external work changed outside the Host's own loop. Tools run
/// beside it, so it looks here to tell the apps and to wake the Bot.
static CHANGED: LazyLock<Mutex<BTreeSet<String>>> = LazyLock::new(Default::default);

fn note_change(bot: &str) {
    CHANGED
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .insert(bot.to_owned());
}

pub fn take_external_work_changes() -> Vec<String> {
    let mut changed = CHANGED.lock().unwrap_or_else(|error| error.into_inner());
    std::mem::take(&mut *changed).into_iter().collect()
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExternalWork {
    pub number: i64,
    pub assignment_id: String,
    pub agent_id: String,
    pub claim_grant_id: Option<String>,
    pub claimed: bool,
    /// When the present or last claim was made. None while never claimed.
    pub claimed_at: Option<DateTime<Utc>>,
    pub lease_expires_at: Option<DateTime<Utc>>,
    pub last_contact_at: Option<DateTime<Utc>>,
    pub base_commit: String,
    pub branch: String,
    pub notified_unclaimed_at: Option<DateTime<Utc>>,
    pub notified_stalled_at: Option<DateTime<Utc>>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExternalMessage {
    pub id: String,
    /// `lead`, `user` or `agent`.
    pub author: String,
    /// `note`, `question`, `answer`, `feedback` or `report`.
    pub kind: String,
    pub text: String,
    pub created_at: DateTime<Utc>,
    pub read: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExternalAgentRecord {
    pub agent_id: String,
    pub display_name: String,
    pub max_concurrent: i64,
}

fn time(row: &SqliteRow, name: &str) -> Result<Option<DateTime<Utc>>> {
    Ok(row
        .try_get::<Option<String>, _>(name)?
        .map(|value| parse_timestamp(&value)))
}

fn work(row: &SqliteRow) -> Result<ExternalWork> {
    Ok(ExternalWork {
        number: row.try_get("number")?,
        assignment_id: row.try_get("assignmentId")?,
        agent_id: row.try_get("agentId")?,
        claim_grant_id: row.try_get("claimGrantId")?,
        claimed: row.try_get::<Option<String>, _>("claimHash")?.is_some(),
        claimed_at: time(row, "claimedAt")?,
        lease_expires_at: time(row, "leaseExpiresAt")?,
        last_contact_at: time(row, "lastContactAt")?,
        base_commit: row.try_get("baseCommit")?,
        branch: row.try_get("branch")?,
        notified_unclaimed_at: time(row, "notifiedUnclaimedAt")?,
        notified_stalled_at: time(row, "notifiedStalledAt")?,
    })
}

fn message(row: &SqliteRow) -> Result<ExternalMessage> {
    Ok(ExternalMessage {
        id: row.try_get("id")?,
        author: row.try_get("author")?,
        kind: row.try_get("kind")?,
        text: row.try_get("text")?,
        created_at: parse_timestamp(&row.try_get::<String, _>("createdAt")?),
        read: row.try_get::<Option<String>, _>("readAt")?.is_some(),
    })
}

async fn work_of(
    connection: &mut SqliteConnection,
    assignment: &str,
) -> Result<Option<ExternalWork>> {
    sqlx::query("SELECT * FROM externalWork WHERE assignmentId=?")
        .bind(assignment)
        .fetch_optional(connection)
        .await?
        .as_ref()
        .map(work)
        .transpose()
}

async fn messages_of(
    connection: &mut SqliteConnection,
    assignment: &str,
) -> Result<Vec<ExternalMessage>> {
    sqlx::query("SELECT * FROM externalMessages WHERE assignmentId=? ORDER BY createdAt,rowid")
        .bind(assignment)
        .fetch_all(connection)
        .await?
        .iter()
        .map(message)
        .collect()
}

async fn add_message(
    connection: &mut SqliteConnection,
    assignment: &str,
    author: &str,
    kind: &str,
    text: &str,
    now: DateTime<Utc>,
) -> Result<()> {
    sqlx::query("INSERT INTO externalMessages(id,assignmentId,author,kind,text,createdAt) VALUES(?,?,?,?,?,?)")
        .bind(Uuid::new_v4().to_string())
        .bind(assignment)
        .bind(author)
        .bind(kind)
        .bind(text)
        .bind(format_timestamp(now))
        .execute(connection)
        .await?;
    Ok(())
}

// The tables below belong to the access settings. They are only read here,
// and a database without them shares nothing.

async fn has_access_tables(connection: &mut SqliteConnection) -> Result<bool> {
    let found: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM sqlite_master WHERE type='table' AND name IN ('externalSettings','externalProjects','externalAgents')",
    )
    .fetch_one(connection)
    .await?;
    Ok(found == 3)
}

async fn enabled(connection: &mut SqliteConnection) -> Result<bool> {
    if !has_access_tables(connection).await? {
        return Ok(false);
    }
    let on: Option<bool> = sqlx::query_scalar("SELECT enabled FROM externalSettings WHERE id=1")
        .fetch_optional(connection)
        .await?;
    Ok(on == Some(true))
}

/// Whether the project allows changes, or None when it is not shared.
async fn shared_project(
    connection: &mut SqliteConnection,
    project: &str,
) -> Result<Option<bool>> {
    if !enabled(connection).await? {
        return Ok(None);
    }
    Ok(
        sqlx::query_scalar("SELECT allowWrite FROM externalProjects WHERE projectId=?")
            .bind(project)
            .fetch_optional(connection)
            .await?,
    )
}

async fn agents(connection: &mut SqliteConnection) -> Result<Vec<ExternalAgentRecord>> {
    if !enabled(connection).await? {
        return Ok(Vec::new());
    }
    sqlx::query("SELECT agentId,displayName,maxConcurrent FROM externalAgents WHERE revokedAt IS NULL ORDER BY createdAt,agentId")
        .fetch_all(connection)
        .await?
        .iter()
        .map(|row| {
            Ok(ExternalAgentRecord {
                agent_id: row.try_get("agentId")?,
                display_name: row.try_get("displayName")?,
                max_concurrent: row.try_get("maxConcurrent")?,
            })
        })
        .collect()
}

/// Everything that must hold before work is stored for an external Agent.
async fn refuse_external(
    connection: &mut SqliteConnection,
    agent: &str,
    project: &str,
    instance: &str,
) -> Result<()> {
    let Some(record) = agents(connection)
        .await?
        .into_iter()
        .find(|record| record.agent_id == agent)
    else {
        bail!(EXTERNAL_UNAVAILABLE);
    };
    if shared_project(connection, project).await?.is_none() {
        bail!(EXTERNAL_NOT_SHARED);
    }
    let fresh: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM externalWorktrees WHERE workspaceInstanceId=?")
            .bind(instance)
            .fetch_one(&mut *connection)
            .await?;
    if fresh == 0 {
        bail!(EXTERNAL_NEEDS_FRESH_WORKTREE);
    }
    let under_way: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM botAssignments WHERE profileId=? AND state IN ('preparing','running','needsInput')",
    )
    .bind(format!("{EXTERNAL_PROFILE_PREFIX}{agent}"))
    .fetch_one(connection)
    .await?;
    if under_way >= record.max_concurrent.clamp(1, 4) {
        bail!(EXTERNAL_BUSY);
    }
    Ok(())
}

/// Runs in the transaction that stores the assignment, before it is stored, so
/// two approvals cannot both take the last place of an Agent.
pub(super) async fn record_external_assignment(
    connection: &mut SqliteConnection,
    new: &NewBotAssignment,
) -> Result<()> {
    let Some(agent) = new.profile_id.strip_prefix(EXTERNAL_PROFILE_PREFIX) else {
        return Ok(());
    };
    refuse_external(
        connection,
        agent,
        &new.project_id,
        &new.workspace_instance_id,
    )
    .await?;
    let base: String = sqlx::query_scalar(
        "SELECT baseCommit FROM externalWorktrees WHERE workspaceInstanceId=?",
    )
    .bind(&new.workspace_instance_id)
    .fetch_one(&mut *connection)
    .await?;
    let branch: Option<String> = sqlx::query_scalar("SELECT branch FROM workspaces WHERE id=?")
        .bind(&new.workspace_id)
        .fetch_optional(&mut *connection)
        .await?
        .flatten();
    sqlx::query(
        "INSERT INTO externalWork(assignmentId,agentId,baseCommit,branch) VALUES(?,?,?,?)",
    )
    .bind(&new.id)
    .bind(agent)
    .bind(base)
    .bind(branch.unwrap_or_default())
    .execute(connection)
    .await?;
    Ok(())
}

impl BotAssignment {
    /// Done by an external Agent, so it has no Terminal.
    pub fn is_external(&self) -> bool {
        self.profile_id.starts_with(EXTERNAL_PROFILE_PREFIX)
    }
}

impl RuntimeStore {
    pub(super) async fn migrate_external_work(&self) -> Result<()> {
        for statement in SCHEMA {
            sqlx::query(*statement).execute(self.pool()).await?;
        }
        Ok(())
    }

    /// A worktree that was created without setup or copies.
    pub async fn record_external_worktree(
        &self,
        instance: &str,
        base_commit: &str,
        now: DateTime<Utc>,
    ) -> Result<()> {
        sqlx::query("INSERT OR REPLACE INTO externalWorktrees(workspaceInstanceId,baseCommit,createdAt) VALUES(?,?,?)")
            .bind(instance)
            .bind(base_commit)
            .bind(format_timestamp(now))
            .execute(self.pool())
            .await?;
        Ok(())
    }

    /// Stands in for the access settings in tests, which another part stores.
    #[doc(hidden)]
    pub async fn open_external_access_for_test(
        &self,
        agents: &[(&str, i64)],
        projects: &[(&str, bool)],
    ) -> Result<()> {
        for statement in [
            "CREATE TABLE IF NOT EXISTS externalSettings (id INTEGER PRIMARY KEY, enabled INTEGER NOT NULL)",
            "CREATE TABLE IF NOT EXISTS externalProjects (projectId TEXT PRIMARY KEY, allowWrite INTEGER NOT NULL)",
            "CREATE TABLE IF NOT EXISTS externalAgents (agentId TEXT PRIMARY KEY, displayName TEXT NOT NULL, maxConcurrent INTEGER NOT NULL DEFAULT 1, createdAt TEXT NOT NULL, revokedAt TEXT)",
            "INSERT OR REPLACE INTO externalSettings(id,enabled) VALUES(1,1)",
            "DELETE FROM externalProjects",
            "DELETE FROM externalAgents",
        ] {
            sqlx::query(statement).execute(self.pool()).await?;
        }
        for (agent, places) in agents {
            sqlx::query("INSERT INTO externalAgents(agentId,displayName,maxConcurrent,createdAt) VALUES(?1,?1,?2,'2026-12-01T00:00:00Z')")
                .bind(agent)
                .bind(places)
                .execute(self.pool())
                .await?;
        }
        for (project, allow_write) in projects {
            sqlx::query("INSERT INTO externalProjects(projectId,allowWrite) VALUES(?,?)")
                .bind(project)
                .bind(allow_write)
                .execute(self.pool())
                .await?;
        }
        Ok(())
    }

    /// Agents that can be given work now.
    pub async fn external_agents(&self) -> Result<Vec<ExternalAgentRecord>> {
        let mut connection = self.pool().acquire().await?;
        agents(&mut connection).await
    }

    /// Whether the project allows changes, or None when it is not shared.
    pub async fn external_project(&self, project: &str) -> Result<Option<bool>> {
        let mut connection = self.pool().acquire().await?;
        shared_project(&mut connection, project).await
    }

    /// Lets a proposal be refused early. Storing the work checks again.
    pub async fn check_external_dispatch(
        &self,
        agent: &str,
        project: &str,
        instance: &str,
    ) -> Result<()> {
        let mut connection = self.pool().acquire().await?;
        refuse_external(&mut connection, agent, project, instance).await
    }

    pub async fn external_work(&self, assignment: &str) -> Result<Option<ExternalWork>> {
        let mut connection = self.pool().acquire().await?;
        work_of(&mut connection, assignment).await
    }

    /// Oldest first, also what has ended.
    pub async fn external_work_of_agent(&self, agent: &str) -> Result<Vec<ExternalWork>> {
        sqlx::query("SELECT * FROM externalWork WHERE agentId=? ORDER BY number")
            .bind(agent)
            .fetch_all(self.pool())
            .await?
            .iter()
            .map(work)
            .collect()
    }

    pub async fn external_work_numbered(&self, number: i64) -> Result<Option<ExternalWork>> {
        sqlx::query("SELECT * FROM externalWork WHERE number=?")
            .bind(number)
            .fetch_optional(self.pool())
            .await?
            .as_ref()
            .map(work)
            .transpose()
    }

    pub async fn external_messages(&self, assignment: &str) -> Result<Vec<ExternalMessage>> {
        let mut connection = self.pool().acquire().await?;
        messages_of(&mut connection, assignment).await
    }

    /// What the lead or the user writes. The Agent reads it at its next call.
    /// Returns its kind, which follows from where the work is.
    pub async fn post_external_message(
        &self,
        assignment: &str,
        author: &str,
        text: &str,
        now: DateTime<Utc>,
    ) -> Result<&'static str> {
        use super::bot_assignment_models::BotAssignmentState as State;
        let mut tx = self.begin_write().await?;
        let item = super::bot_assignment_store::find(&mut tx, assignment)
            .await?
            .context("Assignment not found")?;
        let kind = match item.state {
            State::Preparing | State::Running => "note",
            State::NeedsInput => "answer",
            State::Reported => "feedback",
            _ => bail!("This work is closed."),
        };
        add_message(&mut tx, assignment, author, kind, text, now).await?;
        sqlx::query("UPDATE externalWork SET notifiedUnclaimedAt=NULL WHERE assignmentId=?")
            .bind(assignment)
            .execute(&mut *tx)
            .await?;
        tx.commit().await?;
        note_change(&item.bot_id);
        Ok(kind)
    }

    pub async fn note_external_unclaimed(&self, assignment: &str, now: DateTime<Utc>) -> Result<()> {
        sqlx::query("UPDATE externalWork SET notifiedUnclaimedAt=? WHERE assignmentId=?")
            .bind(format_timestamp(now))
            .bind(assignment)
            .execute(self.pool())
            .await?;
        Ok(())
    }

    pub async fn note_external_stalled(&self, assignment: &str, now: DateTime<Utc>) -> Result<()> {
        sqlx::query("UPDATE externalWork SET notifiedStalledAt=? WHERE assignmentId=?")
            .bind(format_timestamp(now))
            .bind(assignment)
            .execute(self.pool())
            .await?;
        Ok(())
    }
}
