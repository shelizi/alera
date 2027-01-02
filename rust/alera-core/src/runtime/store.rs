use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::path::Path;
use std::time::Duration;

use anyhow::{ensure, Result};
use chrono::{DateTime, SecondsFormat, TimeZone, Utc};
use sqlx::sqlite::{SqliteConnectOptions, SqliteJournalMode, SqlitePoolOptions, SqliteSynchronous};
use sqlx::{Row, Sqlite, SqlitePool, Transaction};
use uuid::Uuid;

use super::bot_closing_store::{keep_tabs_of_work, LeavingTabs};
use super::runtime_schema::RUNTIME_SCHEMA;
#[path = "store_tab_transfer.rs"]
mod tab_transfer;
use super::store_error::RuntimeStoreError;
use super::{harden_sqlite_files, open_private_runtime_file, prepare_private_runtime_directory};
use super::{
    CascadePreview, LinkedReview, MobileAccessSettings, MobileDevice, MobileDevicePermission,
    MobilePairingOffer, Project, ProjectConfig, ProjectConfigMap, ProjectConfigRecord, ProjectKind,
    RuntimeSettings, SshAuthKind, SshBootstrapStatus, SshTarget, WorkbenchLayoutRecord, Workspace,
    WorkspaceKind, WorkspaceRelation, WorkspaceScratchDocument, WorkspaceStatus,
    WorkspaceTabRecord, WorkspaceTag,
};

pub const RUNTIME_DATABASE_FILE_NAME: &str = "runtime.sqlite";
pub const LOCAL_HOST_ID: &str = "local";
const RUNTIME_STORE_MAX_CONNECTIONS: u32 = 4;
const WORKSPACE_METADATA_BATCH_SIZE: usize = 400;
// The Host actor and terminal-exit/reconciliation callbacks can briefly
// contend for SQLite's single WAL writer. Await the write lock rather than
// failing a user-visible orchestration request during a short burst.
const RUNTIME_STORE_BUSY_TIMEOUT: Duration = Duration::from_secs(15);
const MAX_WORKSPACE_SCRATCH_BYTES: usize = 256 * 1024;

#[derive(Clone)]
pub struct RuntimeStore {
    pool: SqlitePool,
    pub(super) git_favorites_read_cache: super::git_favorites_store::FavoriteReadCache,
    pub(super) assignment_reads: super::assignment_read_cache::AssignmentReads,
    pub(super) read_tally: super::read_tally::ReadTally,
    close_on_drop: Option<std::sync::Arc<super::test_temp_dir::CloseOnDropPool>>,
}

#[derive(Default)]
struct WorkspaceListMetadata {
    tag_ids: BTreeMap<String, Vec<String>>,
    tag_names: BTreeMap<String, Vec<String>>,
    parent_workspace_ids: BTreeMap<String, Option<String>>,
    section_ids: BTreeMap<String, Option<String>>,
    child_counts: BTreeMap<String, i64>,
}

/// Minimal registry observation for single-workspace, read-only Git routes.
/// Not a full Workspace receipt and not suitable for mutation/navigation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GitReadWorkspace {
    pub id: String,
    pub instance_id: String,
    pub project_id: String,
    pub name: String,
    pub branch: Option<String>,
    pub path: String,
    pub status: WorkspaceStatus,
    pub source_branch: Option<String>,
    pub archived: bool,
}

impl GitReadWorkspace {
    fn from_row(row: sqlx::sqlite::SqliteRow) -> Result<Self> {
        Ok(Self {
            id: row.try_get("id")?,
            instance_id: row.try_get("instanceId")?,
            project_id: row.try_get("projectId")?,
            name: row.try_get("name")?,
            branch: empty_to_none(row.try_get("branch")?),
            path: row.try_get("path")?,
            status: WorkspaceStatus::from_db(row.try_get::<String, _>("status")?.as_str()),
            source_branch: empty_to_none(row.try_get("sourceBranch")?),
            archived: row.try_get::<i64, _>("archived")? != 0,
        })
    }
}

pub struct SshTargetBootstrapStateUpdate<'a> {
    pub status: SshBootstrapStatus,
    pub install_dir: Option<&'a str>,
    pub runtime_version: Option<&'a str>,
    pub runtime_platform: Option<&'a str>,
    pub runtime_arch: Option<&'a str>,
    pub last_error: Option<&'a str>,
}

/// [`RuntimeStore::begin_write`] for a migration, which only has the pool.
pub(super) async fn begin_write_on(pool: &SqlitePool) -> Result<Transaction<'static, Sqlite>> {
    let started = std::time::Instant::now();
    let begun = pool.begin_with("BEGIN IMMEDIATE").await;
    super::write_wait::add_write_wait(started.elapsed());
    Ok(begun?)
}

impl RuntimeStore {
    /// Never let a generic Store deletion erase a transferred Terminal or its
    /// original Host-observed exit, including malformed/null JSON markers.
    /// Call inside the SAME SQLite write transaction that deletes the row.
    /// Authorized original-PTY retirement must use an exact guarded API.
    pub(crate) async fn ensure_ordinary_tab_can_be_deleted(
        tx: &mut Transaction<'_, Sqlite>,
        tab_id: &str,
    ) -> Result<()> {
        let raw: Option<String> =
            sqlx::query_scalar("SELECT payloadJson FROM workspaceTabs WHERE id = ?")
                .bind(tab_id)
                .fetch_optional(&mut **tx)
                .await?;
        if let Some(raw) = raw {
            let payload: serde_json::Value = serde_json::from_str(&raw)?;
            ensure!(
                payload.get("lastTerminalTabTransfer").is_none()
                    && payload.get("lastTerminalTabExit").is_none(),
                "Transferred Terminal evidence cannot be erased by ordinary Tab deletion."
            );
        }
        Ok(())
    }

    pub(crate) async fn ensure_workspace_tabs_can_be_deleted(
        tx: &mut Transaction<'_, Sqlite>,
        workspace_id: &str,
    ) -> Result<()> {
        let rows = sqlx::query("SELECT id FROM workspaceTabs WHERE workspaceId = ?")
            .bind(workspace_id)
            .fetch_all(&mut **tx)
            .await?;
        for row in rows {
            let tab_id: String = row.try_get("id")?;
            Self::ensure_ordinary_tab_can_be_deleted(tx, &tab_id).await?;
        }
        // A moved Tab may already live in another Workspace while still
        // referring to this Workspace as its original source / execution
        // scope. Deleting the *empty source* would erase recovery provenance.
        // Do not, however, globally block unrelated Workspace cleanup for an
        // orphan or malformed receipt in some *other* Workspace: it cannot
        // establish a connection to the requested Workspace. The owning Tab
        // itself was already rejected by the first check above.
        let rows = sqlx::query(
            "SELECT workspaceId, payloadJson FROM workspaceTabs \
             WHERE payloadJson LIKE '%lastTerminalTabTransfer%' \
                OR payloadJson LIKE '%lastTerminalTabExit%'",
        )
        .fetch_all(&mut **tx)
        .await?;
        for row in rows {
            let owner: String = row.try_get("workspaceId")?;
            let raw: String = row.try_get("payloadJson")?;
            let payload: serde_json::Value = serde_json::from_str(&raw)?;
            if let Some(receipt) = payload.get("lastTerminalTabTransfer") {
                ensure!(
                    receipt["from"].as_str() != Some(workspace_id)
                        && receipt["to"].as_str() != Some(workspace_id)
                        && payload["terminalExecutionWorkspaceId"].as_str() != Some(workspace_id),
                    "Workspace is still an original or destination scope for a transferred Terminal."
                );
            } else if payload.get("lastTerminalTabExit").is_some() {
                ensure!(
                    owner != workspace_id,
                    "Workspace deletion cannot erase an orphan original PTY exit marker."
                );
            }
        }
        Ok(())
    }

    /// Read-only Host preflight before any irreversible process shutdown.
    /// The destructive Store mutation repeats every guard in its own
    /// transaction; a preflight snapshot is never deletion permission.
    pub async fn ensure_workspace_cleanup_preserves_terminal_transfer_evidence(
        &self,
        workspace_id: &str,
    ) -> Result<()> {
        let mut tx = self.pool.begin().await?;
        Self::ensure_workspace_tabs_can_be_deleted(&mut tx, workspace_id).await
    }

    pub async fn open(runtime_dir: &Path) -> Result<Self> {
        let store = Self::connect(runtime_dir).await?;
        store.migrate().await?;
        harden_sqlite_files(&runtime_dir.join(RUNTIME_DATABASE_FILE_NAME))?;
        Ok(store)
    }

    /// Leaves the schema as it is. Everything but `open_for_test` needs `open`.
    pub(super) async fn connect(runtime_dir: &Path) -> Result<Self> {
        prepare_private_runtime_directory(runtime_dir)?;
        let path = runtime_dir.join(RUNTIME_DATABASE_FILE_NAME);
        open_private_runtime_file(&path)?;
        let options = SqliteConnectOptions::new()
            .filename(&path)
            .create_if_missing(true)
            .journal_mode(SqliteJournalMode::Wal)
            .synchronous(SqliteSynchronous::Normal)
            .busy_timeout(RUNTIME_STORE_BUSY_TIMEOUT);
        // SQLite gives every pooled connection its own worker thread. The
        // runtime actor serializes ordinary mutations, while a few background
        // jobs can read concurrently, so the default of ten only leaves idle
        // threads and connection-local caches behind after a burst.
        let pool = SqlitePoolOptions::new()
            .max_connections(RUNTIME_STORE_MAX_CONNECTIONS)
            .connect_with(options)
            .await?;
        Ok(RuntimeStore {
            close_on_drop: {
                #[cfg(test)]
                {
                    Some(std::sync::Arc::new(
                        super::test_temp_dir::CloseOnDropPool::new(pool.clone()),
                    ))
                }
                #[cfg(not(test))]
                {
                    None
                }
            },
            pool,
            git_favorites_read_cache: Default::default(),
            assignment_reads: Default::default(),
            read_tally: Default::default(),
        })
    }

    pub(super) fn enable_close_on_drop_for_test(&mut self) {
        if self.close_on_drop.is_none() {
            self.close_on_drop = Some(std::sync::Arc::new(
                super::test_temp_dir::CloseOnDropPool::new(self.pool.clone()),
            ));
        }
    }

    /// For a transaction that reads before it writes. A plain `BEGIN` takes the
    /// write lock only at the first write, where SQLite refuses at once instead
    /// of waiting when another connection writes.
    pub(super) async fn begin_write(&self) -> Result<Transaction<'static, Sqlite>> {
        begin_write_on(&self.pool).await
    }

    pub fn pool(&self) -> &SqlitePool {
        &self.pool
    }

    async fn migrate(&self) -> Result<()> {
        for statement in RUNTIME_SCHEMA {
            sqlx::query(*statement).execute(&self.pool).await?;
        }
        for statement in super::workspace_section_store::SECTION_SCHEMA {
            sqlx::query(*statement).execute(&self.pool).await?;
        }
        for statement in super::bot_assignment_store::BOT_ASSIGNMENT_SCHEMA
            .iter()
            .chain(super::bot_assignment_report_store::BOT_ASSIGNMENT_REPORT_SCHEMA)
            .chain(super::bot_quota_pause_store::BOT_QUOTA_PAUSE_SCHEMA)
            .chain(super::quota_threshold_store::QUOTA_THRESHOLD_SCHEMA)
            .chain(super::quota_recovery_store::QUOTA_RECOVERY_SCHEMA)
            .chain(super::quota_reading_store::QUOTA_READING_SCHEMA)
            .chain(super::quota_calibration_store::QUOTA_CALIBRATION_SCHEMA)
            .chain(super::quota_use_up_store::QUOTA_USE_UP_SCHEMA)
            .chain(super::work_usage_store::WORK_USAGE_SCHEMA)
            .chain(super::bot_report_format_store::BOT_REPORT_FORMAT_SCHEMA)
            .chain(super::bot_wake_store::BOT_WAKE_SCHEMA)
            .chain(super::bot_reminder_store::BOT_REMINDER_SCHEMA)
            .chain(super::lead_todo_store::LEAD_TODO_SCHEMA)
            .chain(super::agent_activity_store::AGENT_ACTIVITY_SCHEMA)
            .chain(super::assignment_read_cache::ASSIGNMENT_CHANGE_SCHEMA)
        {
            sqlx::query(*statement).execute(&self.pool).await?;
        }
        self.ensure_column("quotaReadings", "paceScope", "TEXT")
            .await?;
        self.ensure_column("quotaReadings", "paceScopeObservedAt", "INTEGER")
            .await?;
        self.ensure_column("quotaCalibrations", "previousPeriodHalfLife", "REAL")
            .await?;
        self.ensure_column(
            "quotaCalibrations",
            "previousPeriodDisabled",
            "INTEGER NOT NULL DEFAULT 0",
        )
        .await?;
        self.ensure_column(
            "workUsage",
            "algorithmVersion",
            "INTEGER NOT NULL DEFAULT 0",
        )
        .await?;
        self.ensure_column("quotaRecoveryWatches", "lastRemaining", "REAL")
            .await?;
        self.ensure_column("botQuotaPauses", "tabId", "TEXT")
            .await?;
        self.ensure_column("botQuotaPauses", "conversationId", "TEXT")
            .await?;
        self.ensure_column("botQuotaPauses", "accountKey", "TEXT")
            .await?;
        self.ensure_column(
            "botQuotaPauses",
            "consecutiveAutoResumes",
            "INTEGER NOT NULL DEFAULT 0",
        )
        .await?;
        self.ensure_column("botQuotaPauses", "limitReachedAt", "TEXT")
            .await?;
        self.ensure_column("botQuotaPauses", "menuDismissEpoch", "INTEGER")
            .await?;
        self.ensure_column("botQuotaPauses", "unverifiedNotifiedAt", "TEXT")
            .await?;
        self.ensure_column("botQuotaPauses", "handoverNotifiedAt", "TEXT")
            .await?;
        self.ensure_column("botAssignments", "userNamed", "INTEGER NOT NULL DEFAULT 0")
            .await?;
        self.ensure_column("botAssignments", "workType", "TEXT")
            .await?;
        self.ensure_column("workUsage", "workType", "TEXT").await?;
        self.ensure_column("workUsage", "estimatedWeekPercent", "REAL")
            .await?;
        self.ensure_column("workUsage", "estimatedP80WeekPercent", "REAL")
            .await?;
        self.ensure_column("leadTodos", "title", "TEXT NOT NULL DEFAULT ''")
            .await?;
        self.ensure_column("leadTodos", "staleRemindedAt", "TEXT")
            .await?;
        self.ensure_column(
            "leadTodos",
            "keepOpenOnAcceptance",
            "INTEGER NOT NULL DEFAULT 0",
        )
        .await?;
        super::lead_todo_store::migrate_legacy_titles(&self.pool).await?;
        self.migrate_background_work().await?;
        self.migrate_bot_work().await?;
        sqlx::query(super::unaccepted_work_store::OPEN_REASON_TABLE)
            .execute(&self.pool)
            .await?;
        // Null for a turn from before this was recorded.
        self.ensure_column("agentActivity", "turnOpen", "INTEGER")
            .await?;
        super::room_store::migrate_rooms(&self.pool).await?;
        // After the rooms, which it indexes too.
        for statement in super::lead_rule_store::LEAD_RULE_SCHEMA {
            sqlx::query(*statement).execute(&self.pool).await?;
        }
        self.migrate_peer_access().await?;
        self.migrate_peer_work().await?;
        self.migrate_peer_files().await?;
        self.migrate_peer_control().await?;
        self.migrate_remote_room_work().await?;
        self.migrate_external_access().await?;
        self.migrate_external_work().await?;
        self.migrate_connectors().await?;
        for statement in super::bot_requirement_store::BOT_REQUIREMENT_SCHEMA
            .iter()
            .chain(super::bot_closing_store::BOT_CLOSING_SCHEMA)
            .chain(super::room_change_store::ROOM_CHANGE_TABLES)
            .chain(super::work_title_store::WORK_TITLE_TABLES)
            .chain(super::merge_batch_store::MERGE_BATCH_SCHEMA)
        {
            sqlx::query(*statement).execute(&self.pool).await?;
        }
        self.ensure_column(
            "mergeBatches",
            "requireHandsOn",
            "INTEGER NOT NULL DEFAULT 0",
        )
        .await?;
        for statement in super::project_clone_job_store::PROJECT_CLONE_JOB_SCHEMA {
            sqlx::query(*statement).execute(&self.pool).await?;
        }
        self.migrate_legacy_orchestration_schema().await?;
        for statement in super::orchestration_message_store::ORCHESTRATION_SCHEMA {
            sqlx::query(*statement).execute(&self.pool).await?;
        }
        self.ensure_orchestration_dependency_index().await?;
        self.set_metadata(
            "orchestration.schemaVersion",
            super::orchestration_message_store::ORCHESTRATION_SCHEMA_VERSION,
        )
        .await?;
        self.ensure_column(
            "managementSessions",
            "historyEpoch",
            "INTEGER NOT NULL DEFAULT 0",
        )
        .await?;
        self.ensure_column(
            "managementSessions",
            "connection",
            "TEXT NOT NULL DEFAULT 'acp'",
        )
        .await?;
        // Null for a conversation from before this was recorded.
        self.ensure_column("managementSessions", "nativeUnused", "INTEGER")
            .await?;
        self.ensure_column("sshTargets", "installDir", "TEXT")
            .await?;
        self.ensure_column("sshTargets", "runtimeVersion", "TEXT")
            .await?;
        self.ensure_column("sshTargets", "runtimePlatform", "TEXT")
            .await?;
        self.ensure_column("sshTargets", "runtimeArch", "TEXT")
            .await?;
        self.ensure_column(
            "sshTargets",
            "bootstrapStatus",
            "TEXT NOT NULL DEFAULT 'notInstalled'",
        )
        .await?;
        self.ensure_column("sshTargets", "lastBootstrapAt", "TEXT")
            .await?;
        self.ensure_column("sshTargets", "lastCheckedAt", "TEXT")
            .await?;
        self.ensure_column("sshTargets", "lastError", "TEXT")
            .await?;
        self.ensure_column("workspaces", "isPinned", "INTEGER NOT NULL DEFAULT 0")
            .await?;
        self.ensure_column("workspaces", "archivedAt", "TEXT")
            .await?;
        self.ensure_column(
            "mobileAccessSettings",
            "endpointMode",
            "TEXT NOT NULL DEFAULT 'loopback'",
        )
        .await?;
        self.ensure_column(
            "mobileAccessSettings",
            "remoteAccessEnabled",
            "INTEGER NOT NULL DEFAULT 0",
        )
        .await?;
        self.ensure_column(
            "mobileAccessSettings",
            "netbirdEndpoint",
            "TEXT NOT NULL DEFAULT 'ip'",
        )
        .await?;
        self.ensure_column("mobileDevices", "lastIp", "TEXT")
            .await?;
        self.ensure_column(
            "agentProfiles",
            "launchMode",
            "TEXT NOT NULL DEFAULT 'command'",
        )
        .await?;
        self.ensure_column("agentProfiles", "managedConfig", "TEXT")
            .await?;
        self.ensure_column("agentProfiles", "sortOrder", "INTEGER NOT NULL DEFAULT 0")
            .await?;
        self.ensure_column("agentProfiles", "customPrompt", "TEXT NOT NULL DEFAULT ''")
            .await?;
        self.ensure_column("agentProfiles", "revision", "INTEGER NOT NULL DEFAULT 0")
            .await?;
        // Orchestration tables are created idempotently above, but CREATE TABLE
        // IF NOT EXISTS is a no-op on an existing database, so every column
        // added after the v2 rebuild must also be backfilled here.
        self.ensure_column("orchestrationCoordinatorRuns", "execution_policy", "TEXT")
            .await?;
        self.ensure_column(
            "orchestrationCoordinatorRuns",
            "execution_policy_status",
            "TEXT NOT NULL DEFAULT 'none'",
        )
        .await?;
        self.ensure_column(
            "orchestrationCoordinatorRuns",
            "execution_policy_updated_at",
            "TEXT",
        )
        .await?;
        // This index references columns added after the v2 rebuild. Install
        // it only after the legacy column migrations have completed.
        sqlx::query(super::orchestration_policy_store::POLICY_REVIEW_INDEX_SQL)
            .execute(&self.pool)
            .await?;
        self.ensure_column("orchestrationTasks", "stage_id", "TEXT")
            .await?;
        self.ensure_column("orchestrationDispatchContexts", "agent_profile", "TEXT")
            .await?;
        self.ensure_column("orchestrationDispatchContexts", "agent_quota_group", "TEXT")
            .await?;
        for statement in super::runtime_schema::AGENT_PROFILE_REFERENCE_TRIGGERS {
            sqlx::query(*statement).execute(&self.pool).await?;
        }
        Ok(())
    }

    async fn migrate_legacy_orchestration_schema(&self) -> Result<()> {
        let current = self.get_metadata("orchestration.schemaVersion").await?;
        match current.as_deref() {
            Some(super::orchestration_message_store::ORCHESTRATION_SCHEMA_VERSION) => return Ok(()),
            Some(other) => anyhow::bail!(
                "unsupported orchestration schema version {other}; refusing destructive migration"
            ),
            None => {}
        }
        let task_columns = sqlx::query("PRAGMA table_info(orchestrationTasks)")
            .fetch_all(&self.pool)
            .await?;
        if task_columns.is_empty()
            || task_columns.iter().any(|row| {
                row.try_get::<String, _>("name")
                    .is_ok_and(|name| name == "workspace_id")
            })
        {
            return Ok(());
        }

        let mut tx = self.begin_write().await?;
        for index in [
            "orchestrationMessagesIdIdx",
            "orchestrationMessagesInboxIdx",
            "orchestrationMessagesUndeliveredIdx",
            "orchestrationMessagesThreadIdx",
            "orchestrationMessagesCoordinatorInboxIdx",
            "orchestrationMessagesExpiryIdx",
            "orchestrationTasksStatusIdx",
            "orchestrationTasksRunStatusWorkspaceIdx",
            "orchestrationTasksReadyOrderIdx",
            "orchestrationTasksParentIdx",
            "orchestrationDispatchTaskIdx",
            "orchestrationDispatchStatusIdx",
            "orchestrationDispatchActiveHandleIdx",
            "orchestrationDispatchAcceptanceDeadlineIdx",
            "orchestrationDispatchActivityDeadlineIdx",
            "orchestrationGatesTaskIdx",
            "orchestrationGatesPendingTaskIdx",
        ] {
            sqlx::query(sqlx::AssertSqlSafe(format!("DROP INDEX IF EXISTS {index}")))
                .execute(&mut *tx)
                .await?;
        }
        for table in [
            "orchestrationMessages",
            "orchestrationTasks",
            "orchestrationDispatchContexts",
            "orchestrationDecisionGates",
            "orchestrationCoordinatorRuns",
        ] {
            sqlx::query(sqlx::AssertSqlSafe(format!(
                "ALTER TABLE {table} RENAME TO {table}LegacyV1"
            )))
            .execute(&mut *tx)
            .await?;
        }
        for statement in super::orchestration_message_store::ORCHESTRATION_SCHEMA {
            sqlx::query(*statement).execute(&mut *tx).await?;
        }
        sqlx::query(
            "INSERT INTO orchestrationMessages \
             (id, from_handle, to_handle, subject, body, type, priority, thread_id, payload, \
              read, sequence, created_at, delivered_at, state) \
             SELECT id, from_handle, to_handle, subject, body, type, priority, thread_id, payload, \
                    read, sequence, created_at, delivered_at, \
                    CASE WHEN read != 0 THEN 'read' \
                         WHEN delivered_at IS NOT NULL THEN 'delivered' ELSE 'queued' END \
             FROM orchestrationMessagesLegacyV1",
        )
        .execute(&mut *tx)
        .await?;
        sqlx::query(
            "INSERT INTO orchestrationTasks \
             (id, parent_id, created_by_terminal_handle, task_title, display_name, spec, status, \
              deps, result, created_at, completed_at, workspace_id, coordinator_handle) \
             SELECT id, parent_id, created_by_terminal_handle, task_title, display_name, spec, status, \
                    deps, result, created_at, completed_at, 'global', \
                    COALESCE(created_by_terminal_handle, 'coord') \
             FROM orchestrationTasksLegacyV1",
        )
        .execute(&mut *tx)
        .await?;
        sqlx::query(
            "INSERT INTO orchestrationDispatchContexts \
             (id, task_id, assignee_handle, status, failure_count, last_failure, dispatched_at, \
              completed_at, created_at, last_heartbeat_at, workspace_id, coordinator_handle, \
              accepted_at, last_activity_at) \
             SELECT d.id, d.task_id, d.assignee_handle, d.status, d.failure_count, d.last_failure, \
                    d.dispatched_at, d.completed_at, d.created_at, d.last_heartbeat_at, \
                    t.workspace_id, t.coordinator_handle, \
                    CASE WHEN d.status = 'dispatched' THEN d.dispatched_at ELSE NULL END, \
                    COALESCE(d.last_heartbeat_at, d.dispatched_at, d.created_at) \
             FROM orchestrationDispatchContextsLegacyV1 d \
             JOIN orchestrationTasks t ON t.id = d.task_id",
        )
        .execute(&mut *tx)
        .await?;
        sqlx::query(
            "INSERT INTO orchestrationDecisionGates \
             (id, task_id, question, options, status, resolution, created_at, resolved_at) \
             SELECT id, task_id, question, options, status, resolution, created_at, resolved_at \
             FROM orchestrationDecisionGatesLegacyV1",
        )
        .execute(&mut *tx)
        .await?;
        sqlx::query(
            "INSERT INTO orchestrationCoordinatorRuns \
             (id, spec, status, coordinator_handle, poll_interval_ms, created_at, completed_at, \
              workspace_id, max_concurrent, last_activity_at) \
             SELECT id, spec, status, coordinator_handle, poll_interval_ms, created_at, completed_at, \
                    'global', 4, created_at \
             FROM orchestrationCoordinatorRunsLegacyV1",
        )
        .execute(&mut *tx)
        .await?;
        for table in [
            "orchestrationMessagesLegacyV1",
            "orchestrationTasksLegacyV1",
            "orchestrationDispatchContextsLegacyV1",
            "orchestrationDecisionGatesLegacyV1",
            "orchestrationCoordinatorRunsLegacyV1",
        ] {
            sqlx::query(sqlx::AssertSqlSafe(format!("DROP TABLE {table}")))
                .execute(&mut *tx)
                .await?;
        }
        tx.commit().await?;
        Ok(())
    }

    pub async fn get_metadata(&self, key: &str) -> Result<Option<String>> {
        let row = sqlx::query("SELECT value FROM runtimeMetadata WHERE key = ?")
            .bind(key)
            .fetch_optional(&self.pool)
            .await?;
        row.map(|row| row.try_get("value"))
            .transpose()
            .map_err(Into::into)
    }

    pub async fn set_metadata(&self, key: &str, value: &str) -> Result<()> {
        sqlx::query(
            "INSERT INTO runtimeMetadata (key, value, updatedAt) VALUES (?, ?, ?) \
             ON CONFLICT(key) DO UPDATE SET value = excluded.value, updatedAt = excluded.updatedAt",
        )
        .bind(key)
        .bind(value)
        .bind(format_timestamp(Utc::now()))
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    pub async fn get_workspace_directory(&self) -> Result<Option<String>> {
        self.get_metadata("settings.general.workspaceDirectory")
            .await
    }

    pub async fn set_workspace_directory(&self, path: Option<&str>) -> Result<RuntimeSettings> {
        match path.map(str::trim).filter(|value| !value.is_empty()) {
            Some(value) => {
                self.set_metadata("settings.general.workspaceDirectory", value)
                    .await?;
            }
            None => {
                sqlx::query("DELETE FROM runtimeMetadata WHERE key = ?")
                    .bind("settings.general.workspaceDirectory")
                    .execute(&self.pool)
                    .await?;
            }
        }
        self.runtime_settings().await
    }

    pub async fn rename_workspace(&self, workspace_id: &str, name: &str) -> Result<Workspace> {
        let name = name.trim();
        if name.is_empty() {
            anyhow::bail!(RuntimeStoreError::Message(
                "Workspace name cannot be empty.".to_string(),
            ));
        }
        sqlx::query("UPDATE workspaces SET name = ?, updatedAt = ? WHERE id = ?")
            .bind(name)
            .bind(format_timestamp(Utc::now()))
            .bind(workspace_id)
            .execute(&self.pool)
            .await?;
        self.find_workspace(workspace_id).await?.ok_or_else(|| {
            RuntimeStoreError::Message(format!("Workspace not found: {workspace_id}")).into()
        })
    }

    /// Automatic archival is a metadata-only conditional write. Recheck the
    /// owner's current threshold, timestamps, pin and saved tabs in the same
    /// SQLite statement; never close sessions or delete layouts here.
    pub async fn archive_idle_workspace_if_safe(
        &self,
        workspace_id: &str,
        expected_days: i64,
        now: DateTime<Utc>,
    ) -> Result<bool> {
        if !(1..=36_500).contains(&expected_days) {
            return Ok(false);
        }
        let Some(cutoff) = now.checked_sub_signed(chrono::Duration::days(expected_days)) else {
            return Ok(false);
        };
        let cutoff = format_timestamp(cutoff);
        let timestamp = format_timestamp(now);
        let changed = sqlx::query(
            "UPDATE workspaces SET archivedAt = ?, updatedAt = ?
             WHERE id = ? AND kind = 'linked' AND status = 'active'
               AND hostId = 'local' AND isPinned = 0 AND archivedAt IS NULL
               AND julianday(createdAt) <= julianday(?)
               AND julianday(updatedAt) <= julianday(?)
               AND COALESCE((SELECT value FROM runtimeMetadata
                   WHERE key = 'settings.general.autoArchiveWorkspacesAfterDays'), '30') = ?
               AND NOT EXISTS (SELECT 1 FROM workspaceTabs WHERE workspaceId = workspaces.id)
               AND NOT EXISTS (SELECT 1 FROM runtimeMetadata
                   WHERE key = 'workspace.activity.' || workspaces.id
                     AND (julianday(value) IS NULL OR julianday(value) > julianday(?)))",
        )
        .bind(&timestamp)
        .bind(&timestamp)
        .bind(workspace_id)
        .bind(&cutoff)
        .bind(&cutoff)
        .bind(expected_days.to_string())
        .bind(&cutoff)
        .execute(&self.pool)
        .await?
        .rows_affected()
            != 0;
        Ok(changed)
    }

    /// Toggle archive state atomically without replacing concurrent workspace
    /// metadata, Git path, branch, tags, pin status, or parent relationships.
    pub async fn set_workspace_archived(
        &self,
        workspace_id: &str,
        archived: bool,
    ) -> Result<Workspace> {
        let timestamp = format_timestamp(Utc::now());
        let archived_at = if archived {
            Some(timestamp.clone())
        } else {
            None
        };
        let result = sqlx::query(
            "UPDATE workspaces SET archivedAt = ?, updatedAt = ? WHERE id = ? AND status != 'removed'",
        )
        .bind(archived_at)
        .bind(timestamp)
        .bind(workspace_id)
        .execute(&self.pool)
        .await?;
        if result.rows_affected() == 0 {
            anyhow::bail!("Workspace not found or removed: {workspace_id}");
        }
        self.find_workspace(workspace_id).await?.ok_or_else(|| {
            RuntimeStoreError::Message(format!("Workspace not found: {workspace_id}")).into()
        })
    }

    pub async fn mobile_access_settings(&self) -> Result<MobileAccessSettings> {
        let row = sqlx::query(
            "SELECT enabled, remoteAccessEnabled, bindHost, port, endpointMode, netbirdEndpoint, \
             serverPublicKeyB64, updatedAt \
             FROM mobileAccessSettings WHERE id = 1",
        )
        .fetch_optional(&self.pool)
        .await?;
        match row {
            Some(row) => {
                Ok(super::mobile_access_settings_row::mobile_access_settings_from_row(row)?)
            }
            None => Ok(MobileAccessSettings::default()),
        }
    }

    pub async fn set_mobile_access_settings(
        &self,
        mut settings: MobileAccessSettings,
    ) -> Result<MobileAccessSettings> {
        if settings.bind_host.trim().is_empty() {
            settings.bind_host = MobileAccessSettings::default().bind_host;
        }
        if settings.port <= 0 {
            settings.port = MobileAccessSettings::default().port;
        }
        settings.updated_at = Utc::now();
        sqlx::query(
            "INSERT INTO mobileAccessSettings \
             (id, enabled, remoteAccessEnabled, bindHost, port, endpointMode, netbirdEndpoint, \
             serverPublicKeyB64, updatedAt) \
             VALUES (1, ?, ?, ?, ?, ?, ?, ?, ?) \
             ON CONFLICT(id) DO UPDATE SET \
             enabled = excluded.enabled, remoteAccessEnabled = excluded.remoteAccessEnabled, bindHost = excluded.bindHost, port = excluded.port, \
             endpointMode = excluded.endpointMode, \
             netbirdEndpoint = excluded.netbirdEndpoint, \
             serverPublicKeyB64 = excluded.serverPublicKeyB64, updatedAt = excluded.updatedAt",
        )
        .bind(if settings.enabled { 1_i64 } else { 0_i64 })
        .bind(if settings.remote_access_enabled { 1_i64 } else { 0_i64 })
        .bind(&settings.bind_host)
        .bind(settings.port)
        .bind(settings.endpoint_mode.as_str())
        .bind(settings.netbird_endpoint.as_str())
        .bind(&settings.server_public_key_b64)
        .bind(format_timestamp(settings.updated_at))
        .execute(&self.pool)
        .await?;
        self.mobile_access_settings().await
    }

    pub async fn list_mobile_pairing_offers(&self) -> Result<Vec<MobilePairingOffer>> {
        let rows = sqlx::query(
            "SELECT id, endpoint, secretHash, expectedDeviceName, serverPublicKeyB64, \
             createdAt, expiresAt, claimedDeviceId FROM mobilePairingOffers \
             WHERE claimedDeviceId IS NULL AND expiresAt > ? ORDER BY createdAt DESC",
        )
        .bind(format_timestamp(Utc::now()))
        .fetch_all(&self.pool)
        .await?;
        rows.into_iter()
            .map(mobile_pairing_offer_from_row)
            .collect()
    }

    pub async fn find_mobile_pairing_offer(
        &self,
        offer_id: &str,
    ) -> Result<Option<MobilePairingOffer>> {
        let row = sqlx::query(
            "SELECT id, endpoint, secretHash, expectedDeviceName, serverPublicKeyB64, \
             createdAt, expiresAt, claimedDeviceId FROM mobilePairingOffers WHERE id = ?",
        )
        .bind(offer_id)
        .fetch_optional(&self.pool)
        .await?;
        row.map(mobile_pairing_offer_from_row).transpose()
    }

    pub async fn delete_mobile_pairing_offer(&self, offer_id: &str) -> Result<bool> {
        // Claimed offers stay in place as the audit trail of a completed pairing.
        let result =
            sqlx::query("DELETE FROM mobilePairingOffers WHERE id = ? AND claimedDeviceId IS NULL")
                .bind(offer_id)
                .execute(&self.pool)
                .await?;
        Ok(result.rows_affected() > 0)
    }

    pub async fn upsert_mobile_pairing_offer(
        &self,
        offer: MobilePairingOffer,
    ) -> Result<MobilePairingOffer> {
        sqlx::query(
            "INSERT INTO mobilePairingOffers \
             (id, endpoint, secretHash, expectedDeviceName, serverPublicKeyB64, createdAt, expiresAt, claimedDeviceId) \
             VALUES (?, ?, ?, ?, ?, ?, ?, ?) \
             ON CONFLICT(id) DO UPDATE SET \
             endpoint = excluded.endpoint, secretHash = excluded.secretHash, \
             expectedDeviceName = excluded.expectedDeviceName, serverPublicKeyB64 = excluded.serverPublicKeyB64, \
             expiresAt = excluded.expiresAt, claimedDeviceId = excluded.claimedDeviceId",
        )
        .bind(&offer.id)
        .bind(&offer.endpoint)
        .bind(&offer.secret_hash)
        .bind(&offer.expected_device_name)
        .bind(&offer.server_public_key_b64)
        .bind(format_timestamp(offer.created_at))
        .bind(format_timestamp(offer.expires_at))
        .bind(&offer.claimed_device_id)
        .execute(&self.pool)
        .await?;
        Ok(offer)
    }

    pub async fn claim_mobile_pairing_offer(
        &self,
        offer_id: &str,
        secret_hash: &str,
        device: MobileDevice,
    ) -> Result<MobileDevice> {
        let mut tx = self.begin_write().await?;
        let row = sqlx::query(
            "SELECT id, endpoint, secretHash, expectedDeviceName, serverPublicKeyB64, \
             createdAt, expiresAt, claimedDeviceId FROM mobilePairingOffers WHERE id = ?",
        )
        .bind(offer_id)
        .fetch_optional(&mut *tx)
        .await?;
        let offer = row
            .map(mobile_pairing_offer_from_row)
            .transpose()?
            .ok_or_else(|| RuntimeStoreError::Message("pairing offer not found".to_string()))?;
        if offer.claimed_device_id.is_some() {
            return Err(
                RuntimeStoreError::Message("pairing offer already claimed".to_string()).into(),
            );
        }
        if Utc::now() > offer.expires_at {
            return Err(RuntimeStoreError::Message("pairing offer expired".to_string()).into());
        }
        if offer.secret_hash != secret_hash {
            return Err(RuntimeStoreError::Message("pairing secret is invalid".to_string()).into());
        }
        let result = sqlx::query(
            "UPDATE mobilePairingOffers SET claimedDeviceId = ? \
             WHERE id = ? AND claimedDeviceId IS NULL",
        )
        .bind(&device.id)
        .bind(&offer.id)
        .execute(&mut *tx)
        .await?;
        if result.rows_affected() != 1 {
            return Err(
                RuntimeStoreError::Message("pairing offer already claimed".to_string()).into(),
            );
        }
        sqlx::query(
            "INSERT INTO mobileDevices \
             (id, displayName, tokenHash, publicKeyB64, permission, pairedAt, lastSeenAt, lastIp, revokedAt) \
             VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)",
        )
        .bind(&device.id)
        .bind(&device.display_name)
        .bind(&device.token_hash)
        .bind(&device.public_key_b64)
        .bind(device.permission.as_str())
        .bind(format_timestamp(device.paired_at))
        .bind(device.last_seen_at.map(format_timestamp))
        .bind(&device.last_ip)
        .bind(device.revoked_at.map(format_timestamp))
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(device)
    }

    pub async fn list_mobile_devices(&self, include_revoked: bool) -> Result<Vec<MobileDevice>> {
        let rows = if include_revoked {
            sqlx::query(
                "SELECT id, displayName, tokenHash, publicKeyB64, permission, pairedAt, lastSeenAt, lastIp, revokedAt \
                 FROM mobileDevices ORDER BY pairedAt DESC",
            )
            .fetch_all(&self.pool)
            .await?
        } else {
            sqlx::query(
                "SELECT id, displayName, tokenHash, publicKeyB64, permission, pairedAt, lastSeenAt, lastIp, revokedAt \
                 FROM mobileDevices WHERE revokedAt IS NULL ORDER BY pairedAt DESC",
            )
            .fetch_all(&self.pool)
            .await?
        };
        rows.into_iter().map(mobile_device_from_row).collect()
    }

    pub async fn find_mobile_device(&self, device_id: &str) -> Result<Option<MobileDevice>> {
        let row = sqlx::query(
            "SELECT id, displayName, tokenHash, publicKeyB64, permission, pairedAt, lastSeenAt, lastIp, revokedAt \
             FROM mobileDevices WHERE id = ?",
        )
        .bind(device_id)
        .fetch_optional(&self.pool)
        .await?;
        row.map(mobile_device_from_row).transpose()
    }

    pub async fn upsert_mobile_device(&self, device: MobileDevice) -> Result<MobileDevice> {
        sqlx::query(
            "INSERT INTO mobileDevices \
             (id, displayName, tokenHash, publicKeyB64, permission, pairedAt, lastSeenAt, lastIp, revokedAt) \
             VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?) \
             ON CONFLICT(id) DO UPDATE SET \
             displayName = excluded.displayName, tokenHash = excluded.tokenHash, publicKeyB64 = excluded.publicKeyB64, \
             permission = excluded.permission, lastSeenAt = excluded.lastSeenAt, \
             lastIp = COALESCE(excluded.lastIp, mobileDevices.lastIp), \
             revokedAt = COALESCE(mobileDevices.revokedAt, excluded.revokedAt)",
        )
        .bind(&device.id)
        .bind(&device.display_name)
        .bind(&device.token_hash)
        .bind(&device.public_key_b64)
        .bind(device.permission.as_str())
        .bind(format_timestamp(device.paired_at))
        .bind(device.last_seen_at.map(format_timestamp))
        .bind(&device.last_ip)
        .bind(device.revoked_at.map(format_timestamp))
        .execute(&self.pool)
        .await?;
        Ok(device)
    }

    pub async fn mark_mobile_device_seen_if_active(
        &self,
        device_id: &str,
        seen_at: DateTime<Utc>,
    ) -> Result<Option<MobileDevice>> {
        self.mark_mobile_device_seen_with_ip(device_id, seen_at, None)
            .await
    }

    pub async fn mark_mobile_device_seen_with_ip(
        &self,
        device_id: &str,
        seen_at: DateTime<Utc>,
        peer_ip: Option<&str>,
    ) -> Result<Option<MobileDevice>> {
        let mut tx = self.pool.begin().await?;
        let result = sqlx::query(
            "UPDATE mobileDevices SET lastSeenAt = ?, lastIp = COALESCE(?, lastIp) \
             WHERE id = ? AND revokedAt IS NULL",
        )
        .bind(format_timestamp(seen_at))
        .bind(peer_ip)
        .bind(device_id)
        .execute(&mut *tx)
        .await?;
        if result.rows_affected() != 1 {
            tx.commit().await?;
            return Ok(None);
        }
        let row = sqlx::query(
            "SELECT id, displayName, tokenHash, publicKeyB64, permission, pairedAt, lastSeenAt, lastIp, revokedAt \
             FROM mobileDevices WHERE id = ?",
        )
        .bind(device_id)
        .fetch_optional(&mut *tx)
        .await?;
        tx.commit().await?;
        row.map(mobile_device_from_row).transpose()
    }

    pub async fn revoke_mobile_device(&self, device_id: &str) -> Result<()> {
        let now = format_timestamp(Utc::now());
        sqlx::query("UPDATE mobileDevices SET revokedAt = ? WHERE id = ?")
            .bind(now)
            .bind(device_id)
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    /// Permanently remove a revoked device record. Active devices must be
    /// revoked first so accidental hard-deletes do not bypass the soft revoke.
    pub async fn delete_mobile_device(&self, device_id: &str) -> Result<bool> {
        let result =
            sqlx::query("DELETE FROM mobileDevices WHERE id = ? AND revokedAt IS NOT NULL")
                .bind(device_id)
                .execute(&self.pool)
                .await?;
        Ok(result.rows_affected() == 1)
    }

    pub async fn rename_mobile_device(
        &self,
        device_id: &str,
        display_name: &str,
    ) -> Result<Option<MobileDevice>> {
        let result = sqlx::query(
            "UPDATE mobileDevices SET displayName = ? WHERE id = ? AND revokedAt IS NULL",
        )
        .bind(display_name)
        .bind(device_id)
        .execute(&self.pool)
        .await?;
        if result.rows_affected() == 0 {
            return Ok(None);
        }
        self.find_mobile_device(device_id).await
    }

    pub async fn list_projects(&self) -> Result<Vec<Project>> {
        let rows = sqlx::query(
            "SELECT id, name, repoPath, createdAt, updatedAt, kind \
             FROM projects ORDER BY updatedAt DESC, name COLLATE NOCASE ASC",
        )
        .fetch_all(&self.pool)
        .await?;
        rows.into_iter().map(project_from_row).collect()
    }

    pub async fn find_project(&self, project_id: &str) -> Result<Option<Project>> {
        let row = sqlx::query(
            "SELECT id, name, repoPath, createdAt, updatedAt, kind FROM projects WHERE id = ?",
        )
        .bind(project_id)
        .fetch_optional(&self.pool)
        .await?;
        row.map(project_from_row).transpose()
    }

    pub async fn upsert_project(&self, project: Project) -> Result<Project> {
        sqlx::query(
            "INSERT INTO projects (id, name, repoPath, createdAt, updatedAt, kind) \
             VALUES (?, ?, ?, ?, ?, ?) \
             ON CONFLICT(id) DO UPDATE SET \
             name = excluded.name, repoPath = excluded.repoPath, \
             updatedAt = excluded.updatedAt, kind = excluded.kind",
        )
        .bind(&project.id)
        .bind(&project.name)
        .bind(&project.repo_path)
        .bind(format_timestamp(project.created_at))
        .bind(format_timestamp(project.updated_at))
        .bind(project.kind.as_str())
        .execute(&self.pool)
        .await?;
        Ok(project)
    }

    pub async fn remove_project(&self, project_id: &str) -> Result<()> {
        let mut tx = self.begin_write().await?;
        let workspace_ids: Vec<String> =
            sqlx::query("SELECT id FROM workspaces WHERE projectId = ?")
                .bind(project_id)
                .fetch_all(&mut *tx)
                .await?
                .into_iter()
                .map(|row| row.try_get("id"))
                .collect::<Result<Vec<String>, _>>()?;
        // Verify every Workspace before deleting the first one. A late
        // transferred Tab must abort the entire Project removal, not leave
        // its source project partially destroyed.
        for workspace_id in &workspace_ids {
            Self::ensure_workspace_tabs_can_be_deleted(&mut tx, workspace_id).await?;
        }
        for workspace_id in workspace_ids {
            sqlx::query("DELETE FROM workspaceTabs WHERE workspaceId = ?")
                .bind(&workspace_id)
                .execute(&mut *tx)
                .await?;
            sqlx::query("DELETE FROM workbenchLayouts WHERE workspaceId = ?")
                .bind(&workspace_id)
                .execute(&mut *tx)
                .await?;
            sqlx::query("DELETE FROM workspaceTagAssignments WHERE workspaceId = ?")
                .bind(&workspace_id)
                .execute(&mut *tx)
                .await?;
            sqlx::query("DELETE FROM linkedReviews WHERE workspaceId = ?")
                .bind(&workspace_id)
                .execute(&mut *tx)
                .await?;
            sqlx::query(
                "DELETE FROM workspaceRelations \
                 WHERE parentWorkspaceId = ? OR childWorkspaceId = ?",
            )
            .bind(&workspace_id)
            .bind(&workspace_id)
            .execute(&mut *tx)
            .await?;
        }
        sqlx::query("DELETE FROM workspaces WHERE projectId = ?")
            .bind(project_id)
            .execute(&mut *tx)
            .await?;
        sqlx::query("DELETE FROM projects WHERE id = ?")
            .bind(project_id)
            .execute(&mut *tx)
            .await?;
        sqlx::query("DELETE FROM projectConfigs WHERE projectId = ?")
            .bind(project_id)
            .execute(&mut *tx)
            .await?;
        sqlx::query("DELETE FROM projectCloneJobs WHERE projectId = ?")
            .bind(project_id)
            .execute(&mut *tx)
            .await?;
        tx.commit().await?;
        Ok(())
    }

    pub async fn find_project_config(&self, project_id: &str) -> Result<Option<ProjectConfig>> {
        let row = sqlx::query("SELECT dataJson FROM projectConfigs WHERE projectId = ?")
            .bind(project_id)
            .fetch_optional(&self.pool)
            .await?;
        row.map(project_config_from_row).transpose()
    }

    pub async fn list_project_configs(&self) -> Result<ProjectConfigMap> {
        let rows = sqlx::query("SELECT projectId, dataJson FROM projectConfigs")
            .fetch_all(&self.pool)
            .await?;
        let mut configs = ProjectConfigMap::new();
        for row in rows {
            let project_id: String = row.try_get("projectId")?;
            configs.insert(project_id, project_config_from_row(row)?);
        }
        Ok(configs)
    }

    pub async fn upsert_project_config(
        &self,
        project_id: &str,
        config: ProjectConfig,
        updated_at: DateTime<Utc>,
    ) -> Result<ProjectConfigRecord> {
        sqlx::query(
            "INSERT INTO projectConfigs (projectId, dataJson, updatedAt) VALUES (?, ?, ?) \
             ON CONFLICT(projectId) DO UPDATE SET dataJson = excluded.dataJson, updatedAt = excluded.updatedAt",
        )
        .bind(project_id)
        .bind(serde_json::to_string(&config)?)
        .bind(format_timestamp(updated_at))
        .execute(&self.pool)
        .await?;
        Ok(ProjectConfigRecord {
            project_id: project_id.to_string(),
            config,
            updated_at,
        })
    }

    pub async fn remove_project_config(&self, project_id: &str) -> Result<()> {
        sqlx::query("DELETE FROM projectConfigs WHERE projectId = ?")
            .bind(project_id)
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    pub async fn list_workspaces(&self, project_id: &str) -> Result<Vec<Workspace>> {
        let rows = sqlx::query(
            "SELECT id, instanceId, hostId, projectId, name, branch, path, createdAt, updatedAt, \
             kind, status, sourceBranch, reusesExistingBranch, isPinned, archivedAt \
             FROM workspaces WHERE projectId = ? AND status = 'active' \
             ORDER BY CASE kind WHEN 'main' THEN 0 ELSE 1 END, createdAt ASC, name COLLATE NOCASE ASC",
        )
        .bind(project_id)
        .fetch_all(&self.pool)
        .await?;
        self.workspace_rows(rows).await
    }

    pub async fn list_all_workspaces(&self) -> Result<Vec<Workspace>> {
        let rows = sqlx::query(
            "SELECT id, instanceId, hostId, projectId, name, branch, path, createdAt, updatedAt, \
             kind, status, sourceBranch, reusesExistingBranch, isPinned, archivedAt \
             FROM workspaces WHERE status = 'active' \
             ORDER BY projectId ASC, CASE kind WHEN 'main' THEN 0 ELSE 1 END, createdAt ASC",
        )
        .fetch_all(&self.pool)
        .await?;
        self.workspace_rows(rows).await
    }

    /// Candidates for validating one Git Status root. If the exact active
    /// path is registered, its canonical directory is the deepest possible
    /// boundary. Otherwise return every active root for the legacy canonical
    /// containment check. This is a single SQLite snapshot, with no workspace
    /// metadata hydration, and must only be used for the supplied candidate.
    pub async fn git_status_root_candidates(&self, candidate: &str) -> Result<Vec<String>> {
        Ok(sqlx::query_scalar(
            "WITH exact_root AS (SELECT path FROM workspaces WHERE status = 'active' AND path COLLATE BINARY = ? LIMIT 1)
             SELECT path FROM exact_root
             UNION ALL
             SELECT path FROM workspaces WHERE status = 'active' AND NOT EXISTS (SELECT 1 FROM exact_root)",
        )
        .bind(candidate)
        .fetch_all(&self.pool)
        .await?)
    }

    /// Keep the same identity and status semantics as find_workspace, without
    /// loading display tags, relations, section and other unrelated metadata.
    pub async fn find_git_read_workspace(
        &self,
        workspace_id: &str,
    ) -> Result<Option<GitReadWorkspace>> {
        sqlx::query(
            "SELECT id, instanceId, projectId, name, branch, path, status, sourceBranch,
             archivedAt IS NOT NULL AS archived FROM workspaces WHERE id = ?",
        )
        .bind(workspace_id)
        .fetch_optional(&self.pool)
        .await?
        .map(GitReadWorkspace::from_row)
        .transpose()
    }

    /// Active project registrations for branch protection and navigation
    /// hints only. Archived registrations still protect their branch.
    pub async fn list_git_read_workspaces(
        &self,
        project_id: &str,
    ) -> Result<Vec<GitReadWorkspace>> {
        sqlx::query(
            "SELECT id, instanceId, projectId, name, branch, path, status, sourceBranch,
             archivedAt IS NOT NULL AS archived FROM workspaces
             WHERE projectId = ? AND status = 'active'
             ORDER BY CASE kind WHEN 'main' THEN 0 ELSE 1 END, createdAt ASC, name COLLATE NOCASE ASC",
        )
        .bind(project_id)
        .fetch_all(&self.pool)
        .await?
        .into_iter()
        .map(GitReadWorkspace::from_row)
        .collect()
    }

    pub async fn find_workspace(&self, workspace_id: &str) -> Result<Option<Workspace>> {
        let row = sqlx::query(
            "SELECT id, instanceId, hostId, projectId, name, branch, path, createdAt, updatedAt, \
             kind, status, sourceBranch, reusesExistingBranch, isPinned, archivedAt FROM workspaces WHERE id = ?",
        )
        .bind(workspace_id)
        .fetch_optional(&self.pool)
        .await?;
        let Some(row) = row else {
            return Ok(None);
        };
        // The row mapper no longer queries tags itself. One id still goes
        // through the same batched lookup the workspace lists use.
        Ok(self.workspace_rows(vec![row]).await?.into_iter().next())
    }

    pub async fn upsert_workspace(&self, mut workspace: Workspace) -> Result<Workspace> {
        if workspace.instance_id.trim().is_empty() {
            workspace.instance_id = Uuid::new_v4().to_string();
        }
        if workspace.host_id.trim().is_empty() {
            workspace.host_id = LOCAL_HOST_ID.to_string();
        }
        sqlx::query(
            "INSERT INTO workspaces \
             (id, instanceId, hostId, projectId, name, branch, path, createdAt, updatedAt, \
              kind, status, sourceBranch, reusesExistingBranch, isPinned, archivedAt) \
             VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?) \
             ON CONFLICT(id) DO UPDATE SET \
             instanceId = excluded.instanceId, hostId = excluded.hostId, projectId = excluded.projectId, \
             name = excluded.name, branch = excluded.branch, path = excluded.path, \
             updatedAt = excluded.updatedAt, kind = excluded.kind, status = excluded.status, \
             sourceBranch = excluded.sourceBranch, reusesExistingBranch = excluded.reusesExistingBranch, \
             isPinned = excluded.isPinned, archivedAt = excluded.archivedAt",
        )
        .bind(&workspace.id)
        .bind(&workspace.instance_id)
        .bind(&workspace.host_id)
        .bind(&workspace.project_id)
        .bind(&workspace.name)
        .bind(&workspace.branch)
        .bind(&workspace.path)
        .bind(format_timestamp(workspace.created_at))
        .bind(format_timestamp(workspace.updated_at))
        .bind(workspace.kind.as_str())
        .bind(workspace.status.as_str())
        .bind(&workspace.source_branch)
        .bind(if workspace.reuses_existing_branch { 1_i64 } else { 0_i64 })
        .bind(if workspace.is_pinned { 1_i64 } else { 0_i64 })
        .bind(workspace.archived_at.map(format_timestamp))
        .execute(&self.pool)
        .await?;
        self.find_workspace(&workspace.id).await?.ok_or_else(|| {
            anyhow::anyhow!(RuntimeStoreError::Message(format!(
                "workspace not found after upsert: {}",
                workspace.id
            )))
        })
    }

    pub async fn remove_workspace(&self, workspace_id: &str, cascade_tabs: bool) -> Result<()> {
        let mut tx = self.begin_write().await?;
        // Even cascadeTabs=false deletes the Layout and Workspace that a
        // transferred Terminal's persisted original receipt still names.
        Self::ensure_workspace_tabs_can_be_deleted(&mut tx, workspace_id).await?;
        if cascade_tabs {
            sqlx::query("DELETE FROM workspaceTabs WHERE workspaceId = ?")
                .bind(workspace_id)
                .execute(&mut *tx)
                .await?;
        }
        sqlx::query("DELETE FROM linkedReviews WHERE workspaceId = ?")
            .bind(workspace_id)
            .execute(&mut *tx)
            .await?;
        sqlx::query("DELETE FROM workbenchLayouts WHERE workspaceId = ?")
            .bind(workspace_id)
            .execute(&mut *tx)
            .await?;
        sqlx::query("DELETE FROM workspaceTagAssignments WHERE workspaceId = ?")
            .bind(workspace_id)
            .execute(&mut *tx)
            .await?;
        sqlx::query(
            "DELETE FROM workspaceRelations WHERE parentWorkspaceId = ? OR childWorkspaceId = ?",
        )
        .bind(workspace_id)
        .bind(workspace_id)
        .execute(&mut *tx)
        .await?;
        sqlx::query("DELETE FROM workspaces WHERE id = ?")
            .bind(workspace_id)
            .execute(&mut *tx)
            .await?;
        tx.commit().await?;
        Ok(())
    }

    pub async fn remove_workspaces_for_project(&self, project_id: &str) -> Result<()> {
        let workspaces = self.list_workspaces(project_id).await?;
        for workspace in workspaces {
            self.remove_workspace(&workspace.id, true).await?;
        }
        Ok(())
    }

    pub async fn list_workspace_tabs(&self, workspace_id: &str) -> Result<Vec<WorkspaceTabRecord>> {
        let rows = sqlx::query(
            "SELECT id, workspaceId, kind, title, createdAt, updatedAt, payloadJson \
             FROM workspaceTabs WHERE workspaceId = ? ORDER BY createdAt ASC",
        )
        .bind(workspace_id)
        .fetch_all(&self.pool)
        .await?;
        let bytes = rows
            .iter()
            .filter_map(|row| row.try_get::<&str, _>("payloadJson").ok())
            .map(str::len)
            .sum();
        self.read_tally.note("workspaceTabs.ofWorkspace", bytes);
        rows.into_iter().map(tab_from_row).collect()
    }

    pub async fn terminal_tab_counts_by_workspace(&self) -> Result<BTreeMap<String, i64>> {
        let rows = sqlx::query(
            "SELECT workspaceId, COUNT(*) AS terminalCount FROM workspaceTabs \
             WHERE kind = 'terminal' GROUP BY workspaceId",
        )
        .fetch_all(&self.pool)
        .await?;
        let mut counts = BTreeMap::new();
        for row in rows {
            counts.insert(
                row.try_get::<String, _>("workspaceId")?,
                row.try_get::<i64, _>("terminalCount")?,
            );
        }
        Ok(counts)
    }

    /// Read a capped local claim inventory without selecting titles, commands,
    /// or tab payloads. Missing session keys are legacy terminal tab IDs.
    /// Non-object, ambiguous, oversized, or partial inventories are unavailable.
    pub async fn native_terminal_tab_claims(
        &self,
        workspace: &str,
    ) -> Result<Option<Vec<(String, String)>>> {
        let rows = sqlx::query_as::<_, (Option<String>, Option<String>, bool)>(
            "SELECT CASE WHEN length(CAST(t.id AS BLOB)) <= 256 THEN t.id END, CASE
                WHEN length(CAST(t.payloadJson AS BLOB)) > 65536 THEN NULL
                WHEN NOT json_valid(t.payloadJson) THEN NULL
                WHEN json_type(t.payloadJson) <> 'object' THEN NULL
                WHEN (SELECT count(*) FROM json_each(t.payloadJson)
                      WHERE key = 'terminalSessionId') > 1 THEN NULL
                WHEN json_type(t.payloadJson, '$.terminalSessionId') IS NULL
                    AND length(CAST(t.id AS BLOB)) <= 256 THEN t.id
                WHEN json_type(t.payloadJson, '$.terminalSessionId') = 'text'
                    AND length(CAST(json_extract(t.payloadJson, '$.terminalSessionId') AS BLOB)) <= 256
                    THEN json_extract(t.payloadJson, '$.terminalSessionId')
                ELSE NULL END, t.workspaceId IS NOT NULL
             FROM workspaces w LEFT JOIN workspaceTabs t
               ON t.workspaceId = w.id AND t.kind = 'terminal'
             WHERE w.id = ? AND w.hostId = 'local' AND w.status = 'active'
               AND w.archivedAt IS NULL LIMIT 257",
        )
        .bind(workspace)
        .fetch_all(&self.pool)
        .await?;
        match rows.as_slice() {
            [] => Ok(None),
            [(None, None, false)] => Ok(Some(Vec::new())),
            rows if rows.len() <= 256 => Ok(rows
                .iter()
                .map(|(tab, session, _)| Some((tab.as_ref()?.clone(), session.as_ref()?.clone())))
                .collect()),
            _ => Ok(None),
        }
    }

    /// Minimal shared pin catalog, without exposing other tab payload fields.
    pub async fn pinned_terminal_tab_identities(&self) -> Result<Vec<(String, String, String)>> {
        let rows = sqlx::query(
            "SELECT workspaceId, id, json_extract(payloadJson, '$.terminalSessionId') AS sessionId \
             FROM workspaceTabs WHERE kind = 'terminal' AND CASE WHEN json_valid(payloadJson) \
             THEN json_type(payloadJson, '$.pinned') = 'true' \
               AND json_type(payloadJson, '$.terminalSessionId') = 'text' ELSE 0 END \
             ORDER BY workspaceId, id",
        ).fetch_all(&self.pool).await?;
        let mut identities = Vec::new();
        for row in rows {
            let session: String = row.try_get("sessionId")?;
            if !session.trim().is_empty() {
                identities.push((row.try_get("workspaceId")?, row.try_get("id")?, session));
            }
        }
        Ok(identities)
    }

    pub async fn find_workspace_tab(&self, tab_id: &str) -> Result<Option<WorkspaceTabRecord>> {
        let row = sqlx::query(
            "SELECT id, workspaceId, kind, title, createdAt, updatedAt, payloadJson \
             FROM workspaceTabs WHERE id = ?",
        )
        .bind(tab_id)
        .fetch_optional(&self.pool)
        .await?;
        row.map(tab_from_row).transpose()
    }

    /// Read a scratch Tab's Host-owned document. A valid untitled Tab without
    /// a row is the empty revision zero document, which supports safe migration.
    pub async fn read_workspace_scratch(
        &self,
        workspace_id: &str,
        tab_id: &str,
    ) -> Result<Option<WorkspaceScratchDocument>> {
        ensure!(
            !workspace_id.trim().is_empty()
                && workspace_id.len() <= 256
                && valid_scratch_tab_id(tab_id),
            "workspace_scratch_invalid_identity"
        );
        let tab =
            sqlx::query("SELECT workspaceId, kind, payloadJson FROM workspaceTabs WHERE id = ?")
                .bind(tab_id)
                .fetch_optional(&self.pool)
                .await?;
        let Some(tab) = tab else { return Ok(None) };
        let stored_workspace: String = tab.try_get("workspaceId")?;
        let kind: String = tab.try_get("kind")?;
        let payload: String = tab.try_get("payloadJson")?;
        let payload: serde_json::Value = serde_json::from_str(&payload)?;
        if stored_workspace != workspace_id
            || kind != "editor"
            || payload.get("untitled") != Some(&serde_json::Value::Bool(true))
        {
            return Ok(None);
        }
        let row = sqlx::query(
            "SELECT revision, content FROM workspaceScratchDocuments \
             WHERE workspaceId = ? AND tabId = ?",
        )
        .bind(workspace_id)
        .bind(tab_id)
        .fetch_optional(&self.pool)
        .await?;
        match row {
            Some(row) => {
                let revision: i64 = row.try_get("revision")?;
                let content: String = row.try_get("content")?;
                ensure!(revision > 0, "workspace_scratch_invalid_revision");
                ensure!(
                    content.len() <= MAX_WORKSPACE_SCRATCH_BYTES,
                    "workspace_scratch_too_large"
                );
                Ok(Some(WorkspaceScratchDocument {
                    workspace_id: workspace_id.to_owned(),
                    tab_id: tab_id.to_owned(),
                    revision: revision as u64,
                    content,
                }))
            }
            None => Ok(Some(WorkspaceScratchDocument {
                workspace_id: workspace_id.to_owned(),
                tab_id: tab_id.to_owned(),
                revision: 0,
                content: String::new(),
            })),
        }
    }

    /// Ensure the stable scratch Tab identity exists before the first draft
    /// write. Existing rows are only accepted if they already are scratch tabs.
    pub async fn ensure_workspace_scratch_tab(
        &self,
        workspace_id: &str,
        tab_id: &str,
        title: &str,
    ) -> Result<WorkspaceTabRecord> {
        ensure!(
            !workspace_id.trim().is_empty() && !tab_id.trim().is_empty(),
            "workspace_scratch_invalid_identity"
        );
        let title = title.trim();
        ensure!(
            !workspace_id.trim().is_empty()
                && workspace_id.len() <= 256
                && valid_scratch_tab_id(tab_id),
            "workspace_scratch_invalid_identity"
        );
        ensure!(
            !title.is_empty() && title.len() <= 512 && !title.chars().any(char::is_control),
            "workspace_scratch_invalid_title"
        );
        let mut tx = self.begin_write().await?;
        ensure!(
            sqlx::query_scalar::<_, bool>("SELECT EXISTS(SELECT 1 FROM workspaces WHERE id = ?)")
                .bind(workspace_id)
                .fetch_one(&mut *tx)
                .await?,
            "workspace_scratch_workspace_not_found"
        );
        if let Some(row) = sqlx::query(
            "SELECT id, workspaceId, kind, title, createdAt, updatedAt, payloadJson \
             FROM workspaceTabs WHERE id = ?",
        )
        .bind(tab_id)
        .fetch_optional(&mut *tx)
        .await?
        {
            let tab = tab_from_row(row)?;
            ensure!(
                tab.workspace_id == workspace_id
                    && tab.kind == "editor"
                    && tab.payload.get("untitled") == Some(&serde_json::Value::Bool(true)),
                "workspace_scratch_identity_conflict"
            );
            tx.rollback().await?;
            return Ok(tab);
        }
        let now = Utc::now();
        let tab = WorkspaceTabRecord {
            id: tab_id.to_owned(),
            workspace_id: workspace_id.to_owned(),
            kind: "editor".to_owned(),
            title: title.to_owned(),
            created_at: now,
            updated_at: now,
            payload: serde_json::json!({"untitled": true}),
        };
        sqlx::query(
            "INSERT INTO workspaceTabs (id, workspaceId, kind, title, createdAt, updatedAt, payloadJson) \
             VALUES (?, ?, ?, ?, ?, ?, ?)",
        )
        .bind(&tab.id)
        .bind(&tab.workspace_id)
        .bind(&tab.kind)
        .bind(&tab.title)
        .bind(format_timestamp(tab.created_at))
        .bind(format_timestamp(tab.updated_at))
        .bind(serde_json::to_string(&tab.payload)?)
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(tab)
    }

    /// Replace scratch text only when the caller still holds the current Host
    /// revision. Revision zero creates the first migrated or newly opened row.
    pub async fn compare_and_set_workspace_scratch(
        &self,
        workspace_id: &str,
        tab_id: &str,
        expected_revision: u64,
        content: &str,
    ) -> Result<WorkspaceScratchDocument> {
        ensure!(
            !workspace_id.trim().is_empty()
                && workspace_id.len() <= 256
                && valid_scratch_tab_id(tab_id),
            "workspace_scratch_invalid_identity"
        );
        ensure!(
            content.len() <= MAX_WORKSPACE_SCRATCH_BYTES && !content.contains('\0'),
            "workspace_scratch_invalid_content"
        );
        ensure!(
            expected_revision < i64::MAX as u64,
            "workspace_scratch_invalid_revision"
        );
        let mut tx = self.begin_write().await?;
        let tab =
            sqlx::query("SELECT workspaceId, kind, payloadJson FROM workspaceTabs WHERE id = ?")
                .bind(tab_id)
                .fetch_optional(&mut *tx)
                .await?
                .ok_or_else(|| anyhow::anyhow!("workspace_scratch_not_found"))?;
        let stored_workspace: String = tab.try_get("workspaceId")?;
        let kind: String = tab.try_get("kind")?;
        let payload: String = tab.try_get("payloadJson")?;
        let payload: serde_json::Value = serde_json::from_str(&payload)?;
        ensure!(
            stored_workspace == workspace_id
                && kind == "editor"
                && payload.get("untitled") == Some(&serde_json::Value::Bool(true)),
            "workspace_scratch_identity_conflict"
        );
        let current = sqlx::query_scalar::<_, i64>(
            "SELECT revision FROM workspaceScratchDocuments WHERE workspaceId = ? AND tabId = ?",
        )
        .bind(workspace_id)
        .bind(tab_id)
        .fetch_optional(&mut *tx)
        .await?;
        let current_revision = current.unwrap_or(0);
        ensure!(current_revision >= 0, "workspace_scratch_invalid_revision");
        ensure!(
            current_revision as u64 == expected_revision,
            "workspace_scratch_revision_conflict"
        );
        let revision = current_revision + 1;
        let updated_at = format_timestamp(Utc::now());
        sqlx::query(
            "INSERT INTO workspaceScratchDocuments (tabId, workspaceId, revision, content, updatedAt) \
             VALUES (?, ?, ?, ?, ?) ON CONFLICT(tabId) DO UPDATE SET \
             workspaceId = excluded.workspaceId, revision = excluded.revision, \
             content = excluded.content, updatedAt = excluded.updatedAt",
        )
        .bind(tab_id)
        .bind(workspace_id)
        .bind(revision)
        .bind(content)
        .bind(updated_at)
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(WorkspaceScratchDocument {
            workspace_id: workspace_id.to_owned(),
            tab_id: tab_id.to_owned(),
            revision: revision as u64,
            content: content.to_owned(),
        })
    }

    pub async fn remove_workspace_scratch_tab(
        &self,
        workspace_id: &str,
        tab_id: &str,
    ) -> Result<bool> {
        ensure!(
            !workspace_id.trim().is_empty()
                && workspace_id.len() <= 256
                && valid_scratch_tab_id(tab_id),
            "workspace_scratch_invalid_identity"
        );
        let mut tx = self.begin_write().await?;
        let row =
            sqlx::query("SELECT workspaceId, kind, payloadJson FROM workspaceTabs WHERE id = ?")
                .bind(tab_id)
                .fetch_optional(&mut *tx)
                .await?;
        let Some(row) = row else {
            tx.rollback().await?;
            return Ok(false);
        };
        let stored_workspace: String = row.try_get("workspaceId")?;
        let kind: String = row.try_get("kind")?;
        let payload: String = row.try_get("payloadJson")?;
        let payload: serde_json::Value = serde_json::from_str(&payload)?;
        if stored_workspace != workspace_id
            || kind != "editor"
            || payload.get("untitled") != Some(&serde_json::Value::Bool(true))
        {
            tx.rollback().await?;
            return Ok(false);
        }
        let removed = sqlx::query("DELETE FROM workspaceTabs WHERE id = ? AND workspaceId = ?")
            .bind(tab_id)
            .bind(workspace_id)
            .execute(&mut *tx)
            .await?
            .rows_affected()
            == 1;
        tx.commit().await?;
        Ok(removed)
    }

    pub async fn rename_workspace_scratch_tab(
        &self,
        workspace_id: &str,
        tab_id: &str,
        expected_title: &str,
        title: &str,
    ) -> Result<WorkspaceTabRecord> {
        ensure!(
            !workspace_id.trim().is_empty()
                && workspace_id.len() <= 256
                && valid_scratch_tab_id(tab_id),
            "workspace_scratch_invalid_identity"
        );
        let expected_title = expected_title.trim();
        let title = title.trim();
        ensure!(
            !expected_title.is_empty()
                && !title.is_empty()
                && title.len() <= 512
                && !title.chars().any(char::is_control),
            "workspace_scratch_invalid_title"
        );
        let mut tx = self.begin_write().await?;
        let row = sqlx::query(
            "SELECT id, workspaceId, kind, title, createdAt, updatedAt, payloadJson \
             FROM workspaceTabs WHERE id = ?",
        )
        .bind(tab_id)
        .fetch_optional(&mut *tx)
        .await?
        .ok_or_else(|| anyhow::anyhow!("workspace_scratch_not_found"))?;
        let stored_revision: String = row.try_get("updatedAt")?;
        let mut tab = tab_from_row(row)?;
        ensure!(
            tab.workspace_id == workspace_id
                && tab.kind == "editor"
                && tab.payload.get("untitled") == Some(&serde_json::Value::Bool(true)),
            "workspace_scratch_identity_conflict"
        );
        ensure!(
            tab.title == expected_title,
            "workspace_scratch_title_conflict"
        );
        tab.title = title.to_owned();
        let payload = tab
            .payload
            .as_object_mut()
            .ok_or_else(|| anyhow::anyhow!("workspace_scratch_invalid_payload"))?;
        payload.insert("manualTitle".to_owned(), serde_json::json!(true));
        let persisted_at = format_timestamp(std::cmp::max(
            Utc::now(),
            tab.updated_at + chrono::Duration::milliseconds(1),
        ));
        let updated = sqlx::query(
            "UPDATE workspaceTabs SET title = ?, updatedAt = ?, payloadJson = ? \
             WHERE id = ? AND workspaceId = ? AND updatedAt = ?",
        )
        .bind(&tab.title)
        .bind(&persisted_at)
        .bind(serde_json::to_string(&tab.payload)?)
        .bind(tab_id)
        .bind(workspace_id)
        .bind(stored_revision)
        .execute(&mut *tx)
        .await?;
        ensure!(
            updated.rows_affected() == 1,
            "workspace_scratch_title_conflict"
        );
        tx.commit().await?;
        tab.updated_at = parse_timestamp(&persisted_at);
        Ok(tab)
    }

    /// Insert a newly generated default shell only if the Workspace is still
    /// empty. The single SQLite write is the concurrency boundary, not a
    /// preceding list read (which other clients could invalidate).
    pub async fn insert_initial_terminal_if_empty(&self, tab: &WorkspaceTabRecord) -> Result<bool> {
        anyhow::ensure!(
            tab.kind == "terminal"
                && tab
                    .payload
                    .get("terminalSessionId")
                    .and_then(serde_json::Value::as_str)
                    .is_some_and(|id| !id.is_empty())
                && ["lastTerminalTabTransfer", "lastTerminalTabExit"]
                    .iter()
                    .all(|key| tab.payload.get(*key).is_none()),
            "Initial shell must be a new terminal without Host transfer evidence."
        );
        let result = sqlx::query(
            "INSERT INTO workspaceTabs (id, workspaceId, kind, title, createdAt, updatedAt, payloadJson) \
             SELECT ?, ?, ?, ?, ?, ?, ? \
             WHERE EXISTS (SELECT 1 FROM workspaces WHERE id = ?) \
             AND NOT EXISTS (SELECT 1 FROM workspaceTabs WHERE workspaceId = ?)",
        )
        .bind(&tab.id)
        .bind(&tab.workspace_id)
        .bind(&tab.kind)
        .bind(&tab.title)
        .bind(format_timestamp(tab.created_at))
        .bind(format_timestamp(tab.updated_at))
        .bind(serde_json::to_string(&tab.payload)?)
        .bind(&tab.workspace_id)
        .bind(&tab.workspace_id)
        .execute(&self.pool)
        .await?;
        Ok(result.rows_affected() == 1)
    }

    pub async fn upsert_workspace_tab(
        &self,
        mut tab: WorkspaceTabRecord,
    ) -> Result<WorkspaceTabRecord> {
        if tab.payload.is_null() {
            tab.payload = serde_json::json!({});
        }
        // The Host RPC protects transferred Tab provenance, but other Store
        // callers (automation, title updates, old clients) may bypass it.
        // Re-check the authoritative row IN THIS SQLITE TRANSACTION before
        // any ordinary upsert. The only legitimate mutations of original
        // transfer and PTY-exit evidence use dedicated transactional methods.
        let mut tx = self.begin_write().await?;
        let current = sqlx::query(
            "SELECT id, workspaceId, kind, title, createdAt, updatedAt, payloadJson \
             FROM workspaceTabs WHERE id = ?",
        )
        .bind(&tab.id)
        .fetch_optional(&mut *tx)
        .await?;
        if let Some(row) = current {
            let stored = tab_from_row(row)?;
            // Never move a revision backwards after a stale title/status
            // upsert: pin CAS needs monotonically changing timestamps.
            if format_timestamp(tab.updated_at) <= format_timestamp(stored.updated_at) {
                tab.updated_at = std::cmp::max(
                    Utc::now(),
                    stored.updated_at + chrono::Duration::milliseconds(1),
                );
            }
            // Ordinary title/status upserts may carry an older pin snapshot.
            // Only the guarded pin transaction below may change this key.
            if let Some(payload) = tab.payload.as_object_mut() {
                if stored.payload.get("pinned") == Some(&serde_json::json!(true)) {
                    payload.insert("pinned".into(), serde_json::json!(true));
                    // A stale preview payload must not make a pinned Tab
                    // replaceable again during a title/status refresh.
                    payload.remove("preview");
                } else {
                    payload.remove("pinned");
                }
            }
            // Preserve private desktop shell recovery state through stale
            // UI/Agent title updates, including writers bypassing Host RPC.
            let shell_key = crate::windows_terminal_shell::DESKTOP_WINDOWS_SHELL_KEY;
            if let Some(shell) = stored.payload.get(shell_key) {
                anyhow::ensure!(
                    tab.kind == stored.kind && tab.workspace_id == stored.workspace_id,
                    "Desktop terminal shell owner cannot change through ordinary upsert"
                );
                if !tab.payload.is_object() {
                    tab.payload = serde_json::json!({});
                }
                tab.payload[shell_key] = shell.clone();
            } else {
                anyhow::ensure!(
                    tab.payload.get(shell_key).is_none(),
                    "An ordinary Tab upsert cannot add a desktop shell recovery record"
                );
            }
            let protected_evidence = ["lastTerminalTabTransfer", "lastTerminalTabExit"];
            let has_evidence = protected_evidence
                .iter()
                .any(|key| stored.payload.get(*key).is_some());
            if has_evidence {
                anyhow::ensure!(
                    tab.kind == stored.kind && tab.workspace_id == stored.workspace_id,
                    "Transferred Terminal kind and Workspace owner are Host-owned."
                );
                for key in [
                    "lastTerminalTabTransfer",
                    "lastTerminalTabExit",
                    "terminalSessionId",
                    "terminalExecutionWorkspaceId",
                    "terminalExecutionWorkingDirectory",
                ] {
                    anyhow::ensure!(
                        tab.payload.get(key) == stored.payload.get(key),
                        "Transferred Terminal Host-owned evidence changed during upsert: {key}."
                    );
                }
            } else {
                anyhow::ensure!(
                    protected_evidence
                        .iter()
                        .all(|key| tab.payload.get(*key).is_none()),
                    "An ordinary Tab upsert cannot forge a Terminal transfer or PTY exit receipt."
                );
            }
        } else {
            anyhow::ensure!(
                ["lastTerminalTabTransfer", "lastTerminalTabExit"]
                    .iter()
                    .all(|key| tab.payload.get(*key).is_none()),
                "A new Tab cannot create Host-owned Terminal transfer or PTY exit evidence."
            );
        }
        sqlx::query(
            "INSERT INTO workspaceTabs (id, workspaceId, kind, title, createdAt, updatedAt, payloadJson) \
             VALUES (?, ?, ?, ?, ?, ?, ?) \
             ON CONFLICT(id) DO UPDATE SET \
             workspaceId = excluded.workspaceId, kind = excluded.kind, title = excluded.title, \
             updatedAt = excluded.updatedAt, payloadJson = excluded.payloadJson",
        )
        .bind(&tab.id)
        .bind(&tab.workspace_id)
        .bind(&tab.kind)
        .bind(&tab.title)
        .bind(format_timestamp(tab.created_at))
        .bind(format_timestamp(tab.updated_at))
        .bind(serde_json::to_string(&tab.payload)?)
        .execute(&mut *tx)
        .await?;
        if tab.kind != "editor"
            || tab.payload.get("untitled") != Some(&serde_json::Value::Bool(true))
        {
            sqlx::query("DELETE FROM workspaceScratchDocuments WHERE tabId = ?")
                .bind(&tab.id)
                .execute(&mut *tx)
                .await?;
        }
        tx.commit().await?;
        Ok(tab)
    }

    /// Change only pinned/preview inside a single SQLite write transaction.
    /// Fail closed when a delayed UI action refers to an old Tab, Workspace,
    /// Terminal session, or revision. Other Host-owned payload survives.
    pub async fn compare_and_set_workspace_tab_pin(
        &self,
        workspace_id: &str,
        tab_id: &str,
        expected_updated_at: DateTime<Utc>,
        expected_pinned: bool,
        pinned: bool,
        expected_terminal_session_id: Option<&str>,
    ) -> Result<WorkspaceTabRecord> {
        ensure!(
            !workspace_id.is_empty() && !tab_id.is_empty(),
            "workspace_tab_pin_invalid_identity"
        );
        let mut tx = self.begin_write().await?;
        let row = sqlx::query(
            "SELECT id, workspaceId, kind, title, createdAt, updatedAt, payloadJson \
             FROM workspaceTabs WHERE id = ?",
        )
        .bind(tab_id)
        .fetch_optional(&mut *tx)
        .await?
        .ok_or_else(|| anyhow::anyhow!("workspace_tab_pin_not_found"))?;
        // Preserve the literal SQLite revision in the guarded UPDATE:
        // legacy rows may use a valid RFC3339 encoding without millisecond
        // digits. Reformatting that timestamp would falsely fail the CAS.
        let stored_revision: String = row.try_get("updatedAt")?;
        let mut tab = tab_from_row(row)?;
        ensure!(
            tab.workspace_id == workspace_id,
            "workspace_tab_pin_identity_conflict"
        );
        ensure!(
            tab.updated_at == expected_updated_at
                && (tab.payload.get("pinned") == Some(&serde_json::json!(true))) == expected_pinned,
            "workspace_tab_pin_revision_conflict"
        );
        ensure!(
            tab.payload
                .get("pinned")
                .is_none_or(serde_json::Value::is_boolean),
            "workspace_tab_pin_invalid_payload"
        );
        ensure!(
            tab.payload
                .get("terminalSessionId")
                .and_then(serde_json::Value::as_str)
                == expected_terminal_session_id,
            "workspace_tab_pin_identity_conflict"
        );
        let payload = tab
            .payload
            .as_object_mut()
            .ok_or_else(|| anyhow::anyhow!("workspace_tab_pin_invalid_payload"))?;
        if pinned {
            payload.insert("pinned".into(), serde_json::json!(true));
            payload.remove("preview");
        } else {
            payload.remove("pinned");
        }
        let updated_at = std::cmp::max(
            Utc::now(),
            tab.updated_at + chrono::Duration::milliseconds(1),
        );
        let persisted_at = format_timestamp(updated_at);
        let updated = sqlx::query(
            "UPDATE workspaceTabs SET updatedAt = ?, payloadJson = ? \
             WHERE id = ? AND workspaceId = ? AND updatedAt = ?",
        )
        .bind(&persisted_at)
        .bind(serde_json::to_string(&tab.payload)?)
        .bind(tab_id)
        .bind(workspace_id)
        .bind(stored_revision)
        .execute(&mut *tx)
        .await?;
        ensure!(
            updated.rows_affected() == 1,
            "workspace_tab_pin_revision_conflict"
        );
        tx.commit().await?;
        // SQLite stores milliseconds. Return the persisted revision, not
        // Utc::now's nanos, so a follow-up pin/unpin CAS can round-trip.
        tab.updated_at = parse_timestamp(&persisted_at);
        Ok(tab)
    }

    /// Atomic title-only mutation used by native desktop. A stale tab,
    /// replaced terminal, or concurrent Classic edit cannot be overwritten.
    pub async fn compare_and_set_workspace_tab_title(
        &self,
        workspace_id: &str,
        tab_id: &str,
        expected_updated_at: DateTime<Utc>,
        expected_terminal_session_id: &str,
        expected_title: &str,
        title: &str,
    ) -> Result<WorkspaceTabRecord> {
        let title = title.trim();
        ensure!(
            !title.is_empty() && title.len() <= 512 && !title.chars().any(char::is_control),
            "Invalid Tab title"
        );
        ensure!(
            !workspace_id.is_empty()
                && !tab_id.is_empty()
                && !expected_terminal_session_id.is_empty(),
            "Invalid Tab identity"
        );
        let mut tx = self.begin_write().await?;
        let row = sqlx::query(
            "SELECT id, workspaceId, kind, title, createdAt, updatedAt, payloadJson FROM workspaceTabs WHERE id = ?",
        ).bind(tab_id).fetch_optional(&mut *tx).await?
            .ok_or_else(|| anyhow::anyhow!("Tab no longer exists"))?;
        let stored_revision: String = row.try_get("updatedAt")?;
        let mut tab = tab_from_row(row)?;
        ensure!(
            tab.workspace_id == workspace_id
                && matches!(tab.kind.as_str(), "terminal" | "codex")
                && tab
                    .payload
                    .get("terminalSessionId")
                    .and_then(serde_json::Value::as_str)
                    == Some(expected_terminal_session_id),
            "Tab identity changed"
        );
        ensure!(
            tab.updated_at == expected_updated_at && tab.title == expected_title,
            "Tab revision or title changed"
        );
        let payload = tab
            .payload
            .as_object_mut()
            .ok_or_else(|| anyhow::anyhow!("Invalid Tab payload"))?;
        payload.insert("agentTitleSource".into(), serde_json::json!("manual"));
        payload.insert(
            "agentTitleRevision".into(),
            serde_json::json!(Uuid::new_v4().to_string()),
        );
        payload.insert("agentTitleStatus".into(), serde_json::json!("idle"));
        payload.insert("manualTitle".into(), serde_json::json!(true));
        tab.title = title.to_owned();
        let persisted_at = format_timestamp(std::cmp::max(
            Utc::now(),
            tab.updated_at + chrono::Duration::milliseconds(1),
        ));
        let updated = sqlx::query(
            "UPDATE workspaceTabs SET title = ?, updatedAt = ?, payloadJson = ? WHERE id = ? AND workspaceId = ? AND updatedAt = ?",
        ).bind(&tab.title).bind(&persisted_at).bind(serde_json::to_string(&tab.payload)?)
            .bind(tab_id).bind(workspace_id).bind(stored_revision)
            .execute(&mut *tx).await?;
        ensure!(updated.rows_affected() == 1, "Tab revision changed");
        tx.commit().await?;
        tab.updated_at = parse_timestamp(&persisted_at);
        Ok(tab)
    }

    pub async fn rename_workspace_tab(
        &self,
        tab_id: &str,
        title: &str,
    ) -> Result<WorkspaceTabRecord> {
        let title = title.trim();
        if title.is_empty() {
            anyhow::bail!(RuntimeStoreError::Message(
                "Tab title cannot be empty.".to_string(),
            ));
        }
        let mut tab = self.find_workspace_tab(tab_id).await?.ok_or_else(|| {
            RuntimeStoreError::Message(format!("Workspace tab not found: {tab_id}"))
        })?;
        tab.title = title.to_string();
        if !tab.payload.is_object() {
            tab.payload = serde_json::json!({});
        }
        tab.payload["agentTitleSource"] = serde_json::json!("manual");
        tab.payload["agentTitleRevision"] = serde_json::json!(uuid::Uuid::new_v4().to_string());
        tab.payload["agentTitleStatus"] = serde_json::json!("idle");
        tab.updated_at = Utc::now();
        if !tab.payload.is_object() {
            tab.payload = serde_json::json!({});
        }
        tab.payload
            .as_object_mut()
            .expect("tab payload was normalized to an object")
            .insert("manualTitle".to_string(), serde_json::json!(true));
        self.upsert_workspace_tab(tab).await
    }

    pub async fn find_linked_review(&self, workspace_id: &str) -> Result<Option<LinkedReview>> {
        let row = sqlx::query(
            "SELECT workspaceId, dismissed, provider, number, url, linkedAt \
             FROM linkedReviews WHERE workspaceId = ?",
        )
        .bind(workspace_id)
        .fetch_optional(&self.pool)
        .await?;
        row.map(linked_review_from_row).transpose()
    }

    pub async fn upsert_linked_review(&self, review: LinkedReview) -> Result<LinkedReview> {
        sqlx::query(
            "INSERT INTO linkedReviews (workspaceId, dismissed, provider, number, url, linkedAt) \
             VALUES (?, ?, ?, ?, ?, ?) \
             ON CONFLICT(workspaceId) DO UPDATE SET \
             dismissed = excluded.dismissed, provider = excluded.provider, \
             number = excluded.number, url = excluded.url, linkedAt = excluded.linkedAt",
        )
        .bind(&review.workspace_id)
        .bind(i64::from(review.dismissed))
        .bind(&review.provider)
        .bind(review.number)
        .bind(&review.url)
        .bind(format_timestamp(review.linked_at))
        .execute(&self.pool)
        .await?;
        Ok(review)
    }

    /// Atomically update the shared Classic review intent only if the previously
    /// observed row (or absence of one) is unchanged.
    pub async fn compare_and_set_linked_review(
        &self,
        expected: Option<&LinkedReview>,
        mut review: LinkedReview,
    ) -> Result<Option<LinkedReview>> {
        // Persisted timestamps have millisecond resolution.
        review.linked_at = parse_timestamp(&format_timestamp(review.linked_at));
        let result = if let Some(old) = expected {
            if old.workspace_id != review.workspace_id {
                return Ok(None);
            }
            // Ensure a distinct version even for consecutive writes in one ms.
            if review.linked_at <= old.linked_at {
                review.linked_at = old.linked_at + chrono::Duration::milliseconds(1);
            }
            sqlx::query(
                "UPDATE linkedReviews SET dismissed=?, provider=?, number=?, url=?, linkedAt=? \
                 WHERE workspaceId=? AND dismissed=? AND provider IS ? AND number IS ? \
                 AND url IS ? AND linkedAt=?",
            )
            .bind(i64::from(review.dismissed))
            .bind(&review.provider)
            .bind(review.number)
            .bind(&review.url)
            .bind(format_timestamp(review.linked_at))
            .bind(&review.workspace_id)
            .bind(i64::from(old.dismissed))
            .bind(&old.provider)
            .bind(old.number)
            .bind(&old.url)
            .bind(format_timestamp(old.linked_at))
            .execute(&self.pool)
            .await?
        } else {
            sqlx::query(
                "INSERT INTO linkedReviews (workspaceId, dismissed, provider, number, url, linkedAt) \
                 VALUES (?, ?, ?, ?, ?, ?) ON CONFLICT(workspaceId) DO NOTHING",
            )
            .bind(&review.workspace_id)
            .bind(i64::from(review.dismissed))
            .bind(&review.provider)
            .bind(review.number)
            .bind(&review.url)
            .bind(format_timestamp(review.linked_at))
            .execute(&self.pool)
            .await?
        };
        Ok((result.rows_affected() == 1).then_some(review))
    }

    pub async fn remove_linked_review(&self, workspace_id: &str) -> Result<()> {
        sqlx::query("DELETE FROM linkedReviews WHERE workspaceId = ?")
            .bind(workspace_id)
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    pub async fn remove_workspace_tabs_for_workspace(&self, workspace_id: &str) -> Result<()> {
        let mut tx = self.begin_write().await?;
        Self::ensure_workspace_tabs_can_be_deleted(&mut tx, workspace_id).await?;
        keep_tabs_of_work(&mut tx, LeavingTabs::OfWorkspace(workspace_id)).await?;
        sqlx::query("DELETE FROM workspaceTabs WHERE workspaceId = ?")
            .bind(workspace_id)
            .execute(&mut *tx)
            .await?;
        tx.commit().await?;
        Ok(())
    }

    pub async fn sleep_workspace(&self, workspace_id: &str) -> Result<()> {
        let mut tx = self.begin_write().await?;
        Self::ensure_workspace_tabs_can_be_deleted(&mut tx, workspace_id).await?;
        keep_tabs_of_work(&mut tx, LeavingTabs::OfWorkspace(workspace_id)).await?;
        sqlx::query("DELETE FROM workspaceTabs WHERE workspaceId = ?")
            .bind(workspace_id)
            .execute(&mut *tx)
            .await?;
        sqlx::query("DELETE FROM workbenchLayouts WHERE workspaceId = ?")
            .bind(workspace_id)
            .execute(&mut *tx)
            .await?;
        tx.commit().await?;
        Ok(())
    }

    /// Archive a linked workspace and retire its saved tabs/layout atomically.
    /// The Host serializes this operation with terminal attachment and applies
    /// the ordinary sleep effect after commit. A replay does not delete tabs.
    pub async fn archive_workspace(&self, workspace_id: &str) -> Result<bool> {
        let mut tx = self.pool.begin().await?;
        let timestamp = format_timestamp(Utc::now());
        let changed = sqlx::query(
            "UPDATE workspaces SET archivedAt = ?, updatedAt = ? WHERE id = ? AND kind = 'linked' AND status = 'active' AND archivedAt IS NULL",
        )
        .bind(&timestamp)
        .bind(&timestamp)
        .bind(workspace_id)
        .execute(&mut *tx)
        .await?
        .rows_affected() != 0;
        if !changed {
            let already_archived: i64 = sqlx::query_scalar(
                "SELECT COUNT(*) FROM workspaces WHERE id = ? AND kind = 'linked' AND status = 'active' AND archivedAt IS NOT NULL",
            )
            .bind(workspace_id)
            .fetch_one(&mut *tx)
            .await?;
            ensure!(
                already_archived == 1,
                "Only an active linked workspace can be archived"
            );
            tx.commit().await?;
            return Ok(false);
        }
        Self::ensure_workspace_tabs_can_be_deleted(&mut tx, workspace_id).await?;
        keep_tabs_of_work(&mut tx, LeavingTabs::OfWorkspace(workspace_id)).await?;
        sqlx::query("DELETE FROM workspaceTabs WHERE workspaceId = ?")
            .bind(workspace_id)
            .execute(&mut *tx)
            .await?;
        sqlx::query("DELETE FROM workbenchLayouts WHERE workspaceId = ?")
            .bind(workspace_id)
            .execute(&mut *tx)
            .await?;
        tx.commit().await?;
        Ok(true)
    }

    pub async fn find_workbench_layout(
        &self,
        workspace_id: &str,
    ) -> Result<Option<WorkbenchLayoutRecord>> {
        let row =
            sqlx::query("SELECT workspaceId, dataJson FROM workbenchLayouts WHERE workspaceId = ?")
                .bind(workspace_id)
                .fetch_optional(&self.pool)
                .await?;
        row.map(layout_from_row).transpose()
    }

    pub async fn upsert_workbench_layout(
        &self,
        layout: WorkbenchLayoutRecord,
    ) -> Result<WorkbenchLayoutRecord> {
        // Persist normal Layout edits only if they still agree with the
        // currently stored ownership of any cross-workspace Terminal. Read
        // and write under one SQLite transaction to avoid a stale watcher
        // undoing an already committed PTY transfer.
        let mut tx = self.begin_write().await?;
        tab_transfer::ensure_layout_matches_transferred_terminals(
            &mut tx,
            &layout.workspace_id,
            &layout.data,
        )
        .await?;
        sqlx::query(
            "INSERT INTO workbenchLayouts (workspaceId, dataJson) VALUES (?, ?) \
             ON CONFLICT(workspaceId) DO UPDATE SET dataJson = excluded.dataJson",
        )
        .bind(&layout.workspace_id)
        .bind(serde_json::to_string(&layout.data)?)
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(layout)
    }

    pub async fn remove_workbench_layout(&self, workspace_id: &str) -> Result<()> {
        sqlx::query("DELETE FROM workbenchLayouts WHERE workspaceId = ?")
            .bind(workspace_id)
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    pub async fn list_tags(&self) -> Result<Vec<WorkspaceTag>> {
        let rows = sqlx::query(
            "SELECT id, name, color, createdAt, updatedAt FROM workspaceTags \
             ORDER BY name COLLATE NOCASE ASC",
        )
        .fetch_all(&self.pool)
        .await?;
        rows.into_iter().map(tag_from_row).collect()
    }

    pub async fn upsert_tag(&self, tag: WorkspaceTag) -> Result<WorkspaceTag> {
        // Tag names are unique (COLLATE NOCASE). Callers mint a fresh id per
        // create, so a duplicate name must reuse the existing row instead of
        // tripping the unique name index.
        if let Some(row) = sqlx::query(
            "SELECT id, name, color, createdAt, updatedAt FROM workspaceTags \
             WHERE name = ? COLLATE NOCASE AND id != ?",
        )
        .bind(&tag.name)
        .bind(&tag.id)
        .fetch_optional(&self.pool)
        .await?
        {
            return tag_from_row(row);
        }
        sqlx::query(
            "INSERT INTO workspaceTags (id, name, color, createdAt, updatedAt) VALUES (?, ?, ?, ?, ?) \
             ON CONFLICT(id) DO UPDATE SET name = excluded.name, color = excluded.color, updatedAt = excluded.updatedAt",
        )
        .bind(&tag.id)
        .bind(&tag.name)
        .bind(&tag.color)
        .bind(format_timestamp(tag.created_at))
        .bind(format_timestamp(tag.updated_at))
        .execute(&self.pool)
        .await?;
        Ok(tag)
    }

    pub async fn remove_tag(&self, tag_id: &str) -> Result<()> {
        let mut tx = self.pool.begin().await?;
        sqlx::query("DELETE FROM workspaceTagAssignments WHERE tagId = ?")
            .bind(tag_id)
            .execute(&mut *tx)
            .await?;
        sqlx::query("DELETE FROM workspaceTags WHERE id = ?")
            .bind(tag_id)
            .execute(&mut *tx)
            .await?;
        tx.commit().await?;
        Ok(())
    }

    pub async fn assign_tag(&self, workspace_id: &str, tag_id: &str) -> Result<()> {
        sqlx::query(
            "INSERT OR IGNORE INTO workspaceTagAssignments (workspaceId, tagId) VALUES (?, ?)",
        )
        .bind(workspace_id)
        .bind(tag_id)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    pub async fn unassign_tag(&self, workspace_id: &str, tag_id: &str) -> Result<()> {
        sqlx::query("DELETE FROM workspaceTagAssignments WHERE workspaceId = ? AND tagId = ?")
            .bind(workspace_id)
            .bind(tag_id)
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    pub async fn set_workspace_tags(
        &self,
        workspace_id: &str,
        tag_ids: &[String],
    ) -> Result<Workspace> {
        let mut tx = self.pool.begin().await?;
        sqlx::query("DELETE FROM workspaceTagAssignments WHERE workspaceId = ?")
            .bind(workspace_id)
            .execute(&mut *tx)
            .await?;
        for tag_id in tag_ids {
            sqlx::query(
                "INSERT OR IGNORE INTO workspaceTagAssignments (workspaceId, tagId) VALUES (?, ?)",
            )
            .bind(workspace_id)
            .bind(tag_id)
            .execute(&mut *tx)
            .await?;
        }
        tx.commit().await?;
        self.find_workspace(workspace_id).await?.ok_or_else(|| {
            RuntimeStoreError::Message(format!("Workspace not found: {workspace_id}")).into()
        })
    }

    pub async fn list_relations(&self) -> Result<Vec<WorkspaceRelation>> {
        let rows = sqlx::query(
            "SELECT id, parentWorkspaceId, parentInstanceId, childWorkspaceId, childInstanceId, createdAt \
             FROM workspaceRelations ORDER BY createdAt ASC",
        )
        .fetch_all(&self.pool)
        .await?;
        rows.into_iter().map(relation_from_row).collect()
    }

    pub async fn link_workspaces(
        &self,
        parent_workspace_id: &str,
        child_workspace_id: &str,
    ) -> Result<WorkspaceRelation> {
        if parent_workspace_id == child_workspace_id {
            return Err(RuntimeStoreError::Message(
                "Workspace cannot be related to itself".to_string(),
            )
            .into());
        }
        let parent = self
            .find_workspace(parent_workspace_id)
            .await?
            .ok_or_else(|| RuntimeStoreError::Message("Parent workspace not found".to_string()))?;
        let child = self
            .find_workspace(child_workspace_id)
            .await?
            .ok_or_else(|| RuntimeStoreError::Message("Child workspace not found".to_string()))?;
        if parent.project_id != child.project_id {
            return Err(RuntimeStoreError::Message(
                "Parent workspace must belong to the same project".to_string(),
            )
            .into());
        }
        if self
            .descendant_ids(child_workspace_id)
            .await?
            .contains(parent_workspace_id)
        {
            return Err(RuntimeStoreError::Message(
                "Workspace relation would create a cycle".to_string(),
            )
            .into());
        }
        let existing_parent: Option<String> = sqlx::query(
            "SELECT parentWorkspaceId FROM workspaceRelations WHERE childWorkspaceId = ?",
        )
        .bind(child_workspace_id)
        .fetch_optional(&self.pool)
        .await?
        .map(|row| row.try_get("parentWorkspaceId"))
        .transpose()?;
        if existing_parent
            .as_deref()
            .is_some_and(|existing| existing != parent_workspace_id)
        {
            return Err(RuntimeStoreError::Message(
                "Child workspace already has a parent".to_string(),
            )
            .into());
        }
        let now = Utc::now();
        let relation = WorkspaceRelation {
            id: existing_relation_id(&self.pool, parent_workspace_id, child_workspace_id)
                .await?
                .unwrap_or_else(|| Uuid::new_v4().to_string()),
            parent_workspace_id: parent.id,
            parent_instance_id: parent.instance_id,
            child_workspace_id: child.id,
            child_instance_id: child.instance_id,
            created_at: now,
        };
        sqlx::query(
            "INSERT OR IGNORE INTO workspaceRelations \
             (id, parentWorkspaceId, parentInstanceId, childWorkspaceId, childInstanceId, createdAt) \
             VALUES (?, ?, ?, ?, ?, ?)",
        )
        .bind(&relation.id)
        .bind(&relation.parent_workspace_id)
        .bind(&relation.parent_instance_id)
        .bind(&relation.child_workspace_id)
        .bind(&relation.child_instance_id)
        .bind(format_timestamp(relation.created_at))
        .execute(&self.pool)
        .await?;
        Ok(relation)
    }

    pub async fn unlink_workspaces(
        &self,
        parent_workspace_id: &str,
        child_workspace_id: &str,
    ) -> Result<()> {
        sqlx::query(
            "DELETE FROM workspaceRelations WHERE parentWorkspaceId = ? AND childWorkspaceId = ?",
        )
        .bind(parent_workspace_id)
        .bind(child_workspace_id)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    pub async fn cascade_preview(
        &self,
        root_workspace_ids: &[String],
        tag_ids: &[String],
        include_descendants: bool,
        include_tags: bool,
    ) -> Result<CascadePreview> {
        let mut ids = BTreeSet::<String>::new();
        for id in root_workspace_ids {
            ids.insert(id.clone());
            if include_descendants {
                ids.extend(self.descendant_ids(id).await?);
            }
        }
        if include_tags {
            for tag_id in tag_ids {
                let rows =
                    sqlx::query("SELECT workspaceId FROM workspaceTagAssignments WHERE tagId = ?")
                        .bind(tag_id)
                        .fetch_all(&self.pool)
                        .await?;
                for row in rows {
                    ids.insert(row.try_get("workspaceId")?);
                }
            }
        }
        Ok(CascadePreview {
            workspace_ids: ids.into_iter().collect(),
        })
    }

    pub async fn list_ssh_targets(&self) -> Result<Vec<SshTarget>> {
        let rows = sqlx::query(
            "SELECT id, alias, host, port, username, platform, arch, authKind, createdAt, updatedAt, lastStatus, \
             installDir, runtimeVersion, runtimePlatform, runtimeArch, bootstrapStatus, lastBootstrapAt, lastCheckedAt, lastError \
             FROM sshTargets ORDER BY alias COLLATE NOCASE ASC",
        )
        .fetch_all(&self.pool)
        .await?;
        rows.into_iter().map(ssh_target_from_row).collect()
    }

    pub async fn find_ssh_target(&self, target_id: &str) -> Result<Option<SshTarget>> {
        let row = sqlx::query(
            "SELECT id, alias, host, port, username, platform, arch, authKind, createdAt, updatedAt, lastStatus, \
             installDir, runtimeVersion, runtimePlatform, runtimeArch, bootstrapStatus, lastBootstrapAt, lastCheckedAt, lastError \
             FROM sshTargets WHERE id = ?",
        )
        .bind(target_id)
        .fetch_optional(&self.pool)
        .await?;
        row.map(ssh_target_from_row).transpose()
    }

    pub async fn upsert_ssh_target(&self, target: SshTarget) -> Result<SshTarget> {
        sqlx::query(
            "INSERT INTO sshTargets \
             (id, alias, host, port, username, platform, arch, authKind, createdAt, updatedAt, lastStatus, \
              installDir, runtimeVersion, runtimePlatform, runtimeArch, bootstrapStatus, lastBootstrapAt, lastCheckedAt, lastError) \
             VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?) \
             ON CONFLICT(id) DO UPDATE SET \
             alias = excluded.alias, host = excluded.host, port = excluded.port, username = excluded.username, \
             platform = excluded.platform, arch = excluded.arch, authKind = excluded.authKind, \
             updatedAt = excluded.updatedAt, lastStatus = excluded.lastStatus, installDir = excluded.installDir",
        )
        .bind(&target.id)
        .bind(&target.alias)
        .bind(&target.host)
        .bind(target.port)
        .bind(&target.username)
        .bind(&target.platform)
        .bind(&target.arch)
        .bind(target.auth_kind.as_str())
        .bind(format_timestamp(target.created_at))
        .bind(format_timestamp(target.updated_at))
        .bind(&target.last_status)
        .bind(&target.install_dir)
        .bind(&target.runtime_version)
        .bind(&target.runtime_platform)
        .bind(&target.runtime_arch)
        .bind(target.bootstrap_status.as_str())
        .bind(target.last_bootstrap_at.map(format_timestamp))
        .bind(target.last_checked_at.map(format_timestamp))
        .bind(&target.last_error)
        .execute(&self.pool)
        .await?;
        self.find_ssh_target(&target.id).await?.ok_or_else(|| {
            anyhow::anyhow!(RuntimeStoreError::Message(format!(
                "ssh target not found after upsert: {}",
                target.id
            )))
        })
    }

    pub async fn update_ssh_target_bootstrap_state(
        &self,
        target_id: &str,
        update: SshTargetBootstrapStateUpdate<'_>,
    ) -> Result<SshTarget> {
        let now = format_timestamp(Utc::now());
        sqlx::query(
            "UPDATE sshTargets SET \
             bootstrapStatus = ?, installDir = COALESCE(?, installDir), runtimeVersion = COALESCE(?, runtimeVersion), \
             runtimePlatform = COALESCE(?, runtimePlatform), runtimeArch = COALESCE(?, runtimeArch), \
             lastError = ?, lastBootstrapAt = ?, updatedAt = ? WHERE id = ?",
        )
        .bind(update.status.as_str())
        .bind(update.install_dir)
        .bind(update.runtime_version)
        .bind(update.runtime_platform)
        .bind(update.runtime_arch)
        .bind(update.last_error)
        .bind(&now)
        .bind(&now)
        .bind(target_id)
        .execute(&self.pool)
        .await?;
        self.find_ssh_target(target_id).await?.ok_or_else(|| {
            anyhow::anyhow!(RuntimeStoreError::Message(format!(
                "ssh target not found: {target_id}"
            )))
        })
    }

    pub async fn mark_ssh_target_checked(&self, target_id: &str) -> Result<SshTarget> {
        let now = format_timestamp(Utc::now());
        sqlx::query("UPDATE sshTargets SET lastCheckedAt = ?, updatedAt = ? WHERE id = ?")
            .bind(&now)
            .bind(&now)
            .bind(target_id)
            .execute(&self.pool)
            .await?;
        self.find_ssh_target(target_id).await?.ok_or_else(|| {
            anyhow::anyhow!(RuntimeStoreError::Message(format!(
                "ssh target not found: {target_id}"
            )))
        })
    }

    pub async fn remove_ssh_target(&self, target_id: &str) -> Result<()> {
        sqlx::query("DELETE FROM sshTargets WHERE id = ?")
            .bind(target_id)
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    async fn workspace_rows(&self, rows: Vec<sqlx::sqlite::SqliteRow>) -> Result<Vec<Workspace>> {
        if rows.is_empty() {
            return Ok(Vec::new());
        }

        let workspace_ids = rows
            .iter()
            .map(|row| row.try_get::<String, _>("id"))
            .collect::<Result<Vec<_>, _>>()?;
        let mut metadata = WorkspaceListMetadata::default();
        for batch in workspace_ids.chunks(WORKSPACE_METADATA_BATCH_SIZE) {
            let placeholders = vec!["?"; batch.len()].join(", ");
            let sql = format!(
                "SELECT workspaceId, tagId FROM workspaceTagAssignments \
                 WHERE workspaceId IN ({placeholders}) ORDER BY workspaceId ASC, tagId ASC"
            );
            let mut query = sqlx::query(sqlx::AssertSqlSafe(sql));
            for id in batch {
                query = query.bind(id.as_str());
            }
            for row in query.fetch_all(&self.pool).await? {
                metadata
                    .tag_ids
                    .entry(row.try_get("workspaceId")?)
                    .or_default()
                    .push(row.try_get("tagId")?);
            }

            let sql = format!(
                "SELECT assignments.workspaceId AS workspaceId, tags.name AS tagName \
                 FROM workspaceTagAssignments assignments \
                 JOIN workspaceTags tags ON tags.id = assignments.tagId \
                 WHERE assignments.workspaceId IN ({placeholders}) \
                 ORDER BY assignments.workspaceId ASC, tags.name COLLATE NOCASE ASC"
            );
            let mut query = sqlx::query(sqlx::AssertSqlSafe(sql));
            for id in batch {
                query = query.bind(id.as_str());
            }
            for row in query.fetch_all(&self.pool).await? {
                metadata
                    .tag_names
                    .entry(row.try_get("workspaceId")?)
                    .or_default()
                    .push(row.try_get("tagName")?);
            }

            let sql = format!(
                "SELECT workspaces.id AS workspaceId, \
                        parents.parentWorkspaceId AS parentWorkspaceId, \
                        sections.sectionId AS sectionId, \
                        (SELECT COUNT(*) FROM workspaceRelations children \
                         WHERE children.parentWorkspaceId = workspaces.id) AS childCount \
                 FROM workspaces \
                 LEFT JOIN workspaceRelations parents \
                   ON parents.childWorkspaceId = workspaces.id \
                 LEFT JOIN workspaceSectionAssignments sections \
                   ON sections.workspaceId = workspaces.id \
                 WHERE workspaces.id IN ({placeholders})"
            );
            let mut query = sqlx::query(sqlx::AssertSqlSafe(sql));
            for id in batch {
                query = query.bind(id.as_str());
            }
            for row in query.fetch_all(&self.pool).await? {
                let id: String = row.try_get("workspaceId")?;
                metadata.parent_workspace_ids.insert(
                    id.clone(),
                    row.try_get::<Option<String>, _>("parentWorkspaceId")?,
                );
                metadata
                    .section_ids
                    .insert(id.clone(), row.try_get::<Option<String>, _>("sectionId")?);
                metadata.child_counts.insert(id, row.try_get("childCount")?);
            }
        }

        rows.into_iter()
            .map(|row| Self::workspace_from_row(row, &metadata))
            .collect()
    }

    fn workspace_from_row(
        row: sqlx::sqlite::SqliteRow,
        metadata: &WorkspaceListMetadata,
    ) -> Result<Workspace> {
        let id: String = row.try_get("id")?;
        Ok(Workspace {
            id: id.clone(),
            instance_id: row.try_get("instanceId")?,
            host_id: row.try_get("hostId")?,
            project_id: row.try_get("projectId")?,
            name: row.try_get("name")?,
            branch: empty_to_none(row.try_get("branch")?),
            path: row.try_get("path")?,
            created_at: parse_timestamp(row.try_get::<String, _>("createdAt")?.as_str()),
            updated_at: parse_timestamp(row.try_get::<String, _>("updatedAt")?.as_str()),
            kind: WorkspaceKind::from_db(row.try_get::<String, _>("kind")?.as_str()),
            status: WorkspaceStatus::from_db(row.try_get::<String, _>("status")?.as_str()),
            source_branch: empty_to_none(row.try_get("sourceBranch")?),
            reuses_existing_branch: row.try_get::<i64, _>("reusesExistingBranch")? == 1,
            is_pinned: row.try_get::<i64, _>("isPinned")? == 1,
            tag_ids: metadata.tag_ids.get(&id).cloned().unwrap_or_default(),
            tag_names: metadata.tag_names.get(&id).cloned().unwrap_or_default(),
            parent_workspace_id: metadata.parent_workspace_ids.get(&id).cloned().flatten(),
            section_id: metadata.section_ids.get(&id).cloned().flatten(),
            child_count: metadata.child_counts.get(&id).copied().unwrap_or_default(),
            archived_at: row
                .try_get::<Option<String>, _>("archivedAt")?
                .map(|value| parse_timestamp(&value)),
        })
    }

    async fn descendant_ids(&self, workspace_id: &str) -> Result<BTreeSet<String>> {
        let mut seen = BTreeSet::<String>::new();
        let mut queue = VecDeque::<String>::from([workspace_id.to_string()]);
        while let Some(parent) = queue.pop_front() {
            let rows = sqlx::query(
                "SELECT childWorkspaceId FROM workspaceRelations WHERE parentWorkspaceId = ?",
            )
            .bind(parent)
            .fetch_all(&self.pool)
            .await?;
            for row in rows {
                let child: String = row.try_get("childWorkspaceId")?;
                if seen.insert(child.clone()) {
                    queue.push_back(child);
                }
            }
        }
        Ok(seen)
    }
}

fn project_from_row(row: sqlx::sqlite::SqliteRow) -> Result<Project> {
    Ok(Project {
        id: row.try_get("id")?,
        name: row.try_get("name")?,
        repo_path: row.try_get("repoPath")?,
        created_at: parse_timestamp(row.try_get::<String, _>("createdAt")?.as_str()),
        updated_at: parse_timestamp(row.try_get::<String, _>("updatedAt")?.as_str()),
        kind: ProjectKind::from_db(row.try_get::<String, _>("kind")?.as_str()),
    })
}

pub(super) fn tab_from_row(row: sqlx::sqlite::SqliteRow) -> Result<WorkspaceTabRecord> {
    let payload_json: String = row.try_get("payloadJson")?;
    Ok(WorkspaceTabRecord {
        id: row.try_get("id")?,
        workspace_id: row.try_get("workspaceId")?,
        kind: row.try_get("kind")?,
        title: row.try_get("title")?,
        created_at: parse_timestamp(row.try_get::<String, _>("createdAt")?.as_str()),
        updated_at: parse_timestamp(row.try_get::<String, _>("updatedAt")?.as_str()),
        payload: serde_json::from_str(&payload_json).unwrap_or_else(|_| serde_json::json!({})),
    })
}

fn linked_review_from_row(row: sqlx::sqlite::SqliteRow) -> Result<LinkedReview> {
    let dismissed: i64 = row.try_get("dismissed")?;
    Ok(LinkedReview {
        workspace_id: row.try_get("workspaceId")?,
        dismissed: dismissed != 0,
        provider: row.try_get("provider")?,
        number: row.try_get("number")?,
        url: row.try_get("url")?,
        linked_at: parse_timestamp(row.try_get::<String, _>("linkedAt")?.as_str()),
    })
}

fn layout_from_row(row: sqlx::sqlite::SqliteRow) -> Result<WorkbenchLayoutRecord> {
    let data_json: String = row.try_get("dataJson")?;
    Ok(WorkbenchLayoutRecord {
        workspace_id: row.try_get("workspaceId")?,
        data: serde_json::from_str(&data_json).unwrap_or_else(|_| serde_json::json!({})),
    })
}

fn project_config_from_row(row: sqlx::sqlite::SqliteRow) -> Result<ProjectConfig> {
    let data_json: String = row.try_get("dataJson")?;
    Ok(serde_json::from_str(&data_json).unwrap_or_default())
}

fn tag_from_row(row: sqlx::sqlite::SqliteRow) -> Result<WorkspaceTag> {
    Ok(WorkspaceTag {
        id: row.try_get("id")?,
        name: row.try_get("name")?,
        color: row.try_get("color")?,
        created_at: parse_timestamp(row.try_get::<String, _>("createdAt")?.as_str()),
        updated_at: parse_timestamp(row.try_get::<String, _>("updatedAt")?.as_str()),
    })
}

fn relation_from_row(row: sqlx::sqlite::SqliteRow) -> Result<WorkspaceRelation> {
    Ok(WorkspaceRelation {
        id: row.try_get("id")?,
        parent_workspace_id: row.try_get("parentWorkspaceId")?,
        parent_instance_id: row.try_get("parentInstanceId")?,
        child_workspace_id: row.try_get("childWorkspaceId")?,
        child_instance_id: row.try_get("childInstanceId")?,
        created_at: parse_timestamp(row.try_get::<String, _>("createdAt")?.as_str()),
    })
}

fn ssh_target_from_row(row: sqlx::sqlite::SqliteRow) -> Result<SshTarget> {
    let last_bootstrap_at = row
        .try_get::<Option<String>, _>("lastBootstrapAt")?
        .map(|value| parse_timestamp(&value));
    let last_checked_at = row
        .try_get::<Option<String>, _>("lastCheckedAt")?
        .map(|value| parse_timestamp(&value));
    Ok(SshTarget {
        id: row.try_get("id")?,
        alias: row.try_get("alias")?,
        host: row.try_get("host")?,
        port: row.try_get("port")?,
        username: row.try_get("username")?,
        platform: row.try_get("platform")?,
        arch: row.try_get("arch")?,
        auth_kind: SshAuthKind::from_db(row.try_get::<String, _>("authKind")?.as_str()),
        created_at: parse_timestamp(row.try_get::<String, _>("createdAt")?.as_str()),
        updated_at: parse_timestamp(row.try_get::<String, _>("updatedAt")?.as_str()),
        last_status: row.try_get("lastStatus")?,
        install_dir: row.try_get("installDir")?,
        runtime_version: row.try_get("runtimeVersion")?,
        runtime_platform: row.try_get("runtimePlatform")?,
        runtime_arch: row.try_get("runtimeArch")?,
        bootstrap_status: SshBootstrapStatus::from_db(
            row.try_get::<String, _>("bootstrapStatus")?.as_str(),
        ),
        last_bootstrap_at,
        last_checked_at,
        last_error: row.try_get("lastError")?,
    })
}

fn mobile_device_from_row(row: sqlx::sqlite::SqliteRow) -> Result<MobileDevice> {
    let last_seen_at = row
        .try_get::<Option<String>, _>("lastSeenAt")?
        .map(|value| parse_timestamp(&value));
    let revoked_at = row
        .try_get::<Option<String>, _>("revokedAt")?
        .map(|value| parse_timestamp(&value));
    Ok(MobileDevice {
        id: row.try_get("id")?,
        display_name: row.try_get("displayName")?,
        token_hash: row.try_get("tokenHash")?,
        public_key_b64: row.try_get("publicKeyB64")?,
        permission: MobileDevicePermission::from_db(
            row.try_get::<String, _>("permission")?.as_str(),
        ),
        paired_at: parse_timestamp(row.try_get::<String, _>("pairedAt")?.as_str()),
        last_seen_at,
        last_ip: row.try_get("lastIp")?,
        revoked_at,
    })
}

fn mobile_pairing_offer_from_row(row: sqlx::sqlite::SqliteRow) -> Result<MobilePairingOffer> {
    Ok(MobilePairingOffer {
        id: row.try_get("id")?,
        endpoint: row.try_get("endpoint")?,
        secret_hash: row.try_get("secretHash")?,
        expected_device_name: row.try_get("expectedDeviceName")?,
        server_public_key_b64: row.try_get("serverPublicKeyB64")?,
        created_at: parse_timestamp(row.try_get::<String, _>("createdAt")?.as_str()),
        expires_at: parse_timestamp(row.try_get::<String, _>("expiresAt")?.as_str()),
        claimed_device_id: row.try_get("claimedDeviceId")?,
    })
}

async fn existing_relation_id(
    pool: &SqlitePool,
    parent_workspace_id: &str,
    child_workspace_id: &str,
) -> Result<Option<String>> {
    sqlx::query(
        "SELECT id FROM workspaceRelations WHERE parentWorkspaceId = ? AND childWorkspaceId = ?",
    )
    .bind(parent_workspace_id)
    .bind(child_workspace_id)
    .fetch_optional(pool)
    .await?
    .map(|row| row.try_get("id"))
    .transpose()
    .map_err(Into::into)
}

pub fn format_timestamp(value: DateTime<Utc>) -> String {
    value.to_rfc3339_opts(SecondsFormat::Millis, true)
}

pub fn parse_timestamp(value: &str) -> DateTime<Utc> {
    DateTime::parse_from_rfc3339(value)
        .map(|dt| dt.with_timezone(&Utc))
        .unwrap_or_else(|_| Utc.timestamp_opt(0, 0).single().expect("epoch is valid"))
}

fn empty_to_none(value: Option<String>) -> Option<String> {
    value.filter(|v| !v.trim().is_empty())
}

fn valid_scratch_tab_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 256
        && id
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-'))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn connection_pool_is_bounded_for_sqlite_worker_threads() {
        let (_dir, store) = store().await;

        assert_eq!(
            store.pool.options().get_max_connections(),
            RUNTIME_STORE_MAX_CONNECTIONS
        );
    }

    #[tokio::test]
    async fn scratch_documents_use_compare_and_set_and_follow_tab_lifecycle() {
        let (_dir, store) = store().await;
        store
            .upsert_workspace(workspace("ws-scratch", "project-1"))
            .await
            .unwrap();
        let now = Utc::now();
        store
            .upsert_workspace_tab(WorkspaceTabRecord {
                id: "scratch-1".into(),
                workspace_id: "ws-scratch".into(),
                kind: "editor".into(),
                title: "Untitled 1".into(),
                created_at: now,
                updated_at: now,
                payload: serde_json::json!({"untitled": true}),
            })
            .await
            .unwrap();

        let empty = store
            .read_workspace_scratch("ws-scratch", "scratch-1")
            .await
            .unwrap()
            .unwrap();
        assert_eq!(empty.revision, 0);
        let saved = store
            .compare_and_set_workspace_scratch("ws-scratch", "scratch-1", 0, "first")
            .await
            .unwrap();
        assert_eq!(saved.revision, 1);
        let oversized = "x".repeat(MAX_WORKSPACE_SCRATCH_BYTES + 1);
        assert!(store
            .compare_and_set_workspace_scratch("ws-scratch", "scratch-1", 1, &oversized)
            .await
            .is_err());
        assert!(store
            .compare_and_set_workspace_scratch("ws-scratch", "scratch-1", 0, "stale")
            .await
            .unwrap_err()
            .to_string()
            .contains("workspace_scratch_revision_conflict"));
        assert_eq!(
            store
                .read_workspace_scratch("ws-scratch", "scratch-1")
                .await
                .unwrap()
                .unwrap(),
            saved
        );
        store
            .rename_workspace_scratch_tab("ws-scratch", "scratch-1", "Untitled 1", "Shared name")
            .await
            .unwrap();
        assert!(store
            .rename_workspace_scratch_tab("ws-scratch", "scratch-1", "Untitled 1", "Stale rename",)
            .await
            .unwrap_err()
            .to_string()
            .contains("workspace_scratch_title_conflict"));
        assert_eq!(
            store
                .read_workspace_scratch("ws-scratch", "scratch-1")
                .await
                .unwrap()
                .unwrap()
                .content,
            "first"
        );

        assert!(store
            .remove_workspace_scratch_tab("ws-scratch", "scratch-1")
            .await
            .unwrap());
        assert!(store
            .read_workspace_scratch("ws-scratch", "scratch-1")
            .await
            .unwrap()
            .is_none());

        store
            .upsert_workspace_tab(WorkspaceTabRecord {
                id: "scratch-converted".into(),
                workspace_id: "ws-scratch".into(),
                kind: "editor".into(),
                title: "saved.txt".into(),
                created_at: now,
                updated_at: now,
                payload: serde_json::json!({"untitled": false, "filePath": "saved.txt"}),
            })
            .await
            .unwrap();
        assert!(!store
            .remove_workspace_scratch_tab("ws-scratch", "scratch-converted")
            .await
            .unwrap());
        assert!(store
            .find_workspace_tab("scratch-converted")
            .await
            .unwrap()
            .is_some());
    }

    #[tokio::test]
    async fn initial_terminal_insert_is_atomic_and_preserves_any_existing_tab() {
        let (_dir, store) = store().await;
        store
            .upsert_workspace(workspace("ws-1", "project-1"))
            .await
            .unwrap();
        store
            .upsert_workspace(workspace("ws-2", "project-1"))
            .await
            .unwrap();
        let now = Utc::now();
        let tab = |id: &str, workspace_id: &str| WorkspaceTabRecord {
            id: id.into(),
            workspace_id: workspace_id.into(),
            kind: "terminal".into(),
            title: "Terminal 1".into(),
            created_at: now,
            updated_at: now,
            payload: serde_json::json!({"terminalSessionId": id}),
        };
        let first = tab("first", "ws-1");
        let second = tab("second", "ws-1");
        let (a, b) = tokio::join!(
            store.insert_initial_terminal_if_empty(&first),
            store.insert_initial_terminal_if_empty(&second),
        );
        assert_ne!(a.unwrap(), b.unwrap());
        assert_eq!(store.list_workspace_tabs("ws-1").await.unwrap().len(), 1);
        let mut editor = tab("editor", "ws-2");
        editor.kind = "editor".into();
        editor.payload = serde_json::json!({});
        store.upsert_workspace_tab(editor).await.unwrap();
        assert!(!store
            .insert_initial_terminal_if_empty(&tab("extra", "ws-2"))
            .await
            .unwrap());
        assert_eq!(
            store.list_workspace_tabs("ws-2").await.unwrap()[0].id,
            "editor"
        );
        assert!(!store
            .insert_initial_terminal_if_empty(&tab("orphan", "missing"))
            .await
            .unwrap());
    }

    #[tokio::test]
    async fn tab_pin_cas_preserves_host_payload_and_rejects_recycled_or_stale_tabs() {
        let (_dir, store) = store().await;
        let now = Utc::now();
        let original = WorkspaceTabRecord {
            id: "tab-1".into(),
            workspace_id: "ws-1".into(),
            kind: "terminal".into(),
            title: "Agent".into(),
            created_at: now,
            updated_at: now,
            payload: serde_json::json!({
                "terminalSessionId": "session-1",
                "agentTitleRevision": "agent-title-1",
                "preview": true,
                "customHostField": {"status": "running"}
            }),
        };
        store.upsert_workspace_tab(original.clone()).await.unwrap();
        let now = store
            .find_workspace_tab("tab-1")
            .await
            .unwrap()
            .unwrap()
            .updated_at;
        let first = store
            .compare_and_set_workspace_tab_pin("ws-1", "tab-1", now, false, true, Some("session-1"))
            .await
            .unwrap();
        assert_eq!(first.payload["pinned"], true);
        assert_eq!(
            store.pinned_terminal_tab_identities().await.unwrap(),
            vec![(
                "ws-1".to_string(),
                "tab-1".to_string(),
                "session-1".to_string()
            )]
        );
        assert_eq!(
            first.updated_at,
            store
                .find_workspace_tab("tab-1")
                .await
                .unwrap()
                .unwrap()
                .updated_at,
            "Pin CAS readback revision must match actual SQLite milliseconds"
        );
        assert!(first.payload.get("preview").is_none());
        assert_eq!(first.payload["agentTitleRevision"], "agent-title-1");
        assert_eq!(first.payload["customHostField"]["status"], "running");
        assert!(first.updated_at > now);

        for (workspace, revision, session) in [
            ("ws-2", first.updated_at, "session-1"),
            ("ws-1", now, "session-1"),
            ("ws-1", first.updated_at, "recycled-session"),
        ] {
            assert!(store
                .compare_and_set_workspace_tab_pin(
                    workspace,
                    "tab-1",
                    revision,
                    true,
                    false,
                    Some(session),
                )
                .await
                .is_err());
        }
        // Ordinary Host title/status upserts may be based on the old view,
        // but must not resurrect its obsolete pinned/preview state.
        let mut stale_upsert = original.clone();
        stale_upsert.title = "New title".into();
        stale_upsert.payload["preview"] = serde_json::json!(true);
        let saved = store.upsert_workspace_tab(stale_upsert).await.unwrap();
        assert_eq!(saved.payload["pinned"], true);
        assert!(saved.payload.get("preview").is_none());
        assert_eq!(
            store
                .find_workspace_tab("tab-1")
                .await
                .unwrap()
                .unwrap()
                .payload["pinned"],
            true
        );
        // A fresh read may legitimately unpin while preserving unrelated
        // fields, and a repeat of its old revision must fail.
        let current = store.find_workspace_tab("tab-1").await.unwrap().unwrap();
        let unpinned = store
            .compare_and_set_workspace_tab_pin(
                "ws-1",
                "tab-1",
                current.updated_at,
                true,
                false,
                Some("session-1"),
            )
            .await
            .unwrap();
        assert!(unpinned.payload.get("pinned").is_none());
        assert!(store
            .pinned_terminal_tab_identities()
            .await
            .unwrap()
            .is_empty());
        assert_eq!(unpinned.payload["customHostField"]["status"], "running");
        assert!(store
            .compare_and_set_workspace_tab_pin(
                "ws-1",
                "tab-1",
                current.updated_at,
                true,
                true,
                Some("session-1"),
            )
            .await
            .is_err());
    }

    #[tokio::test]
    async fn tab_pin_cas_accepts_legacy_rfc3339_revision_without_milliseconds() {
        let (_dir, store) = store().await;
        let now = Utc::now();
        store
            .upsert_workspace_tab(WorkspaceTabRecord {
                id: "tab-legacy".into(),
                workspace_id: "ws-legacy".into(),
                kind: "terminal".into(),
                title: "Legacy".into(),
                created_at: now,
                updated_at: now,
                payload: serde_json::json!({"terminalSessionId":"session-legacy"}),
            })
            .await
            .unwrap();
        sqlx::query("UPDATE workspaceTabs SET updatedAt = ? WHERE id = ?")
            .bind("2026-11-09T14:00:00Z")
            .bind("tab-legacy")
            .execute(&store.pool)
            .await
            .unwrap();
        let previous = store
            .find_workspace_tab("tab-legacy")
            .await
            .unwrap()
            .unwrap();
        let pinned = store
            .compare_and_set_workspace_tab_pin(
                "ws-legacy",
                "tab-legacy",
                previous.updated_at,
                false,
                true,
                Some("session-legacy"),
            )
            .await
            .unwrap();
        assert_eq!(pinned.payload["pinned"], true);
        assert!(pinned.updated_at > previous.updated_at);
    }

    #[tokio::test]
    async fn concurrent_classic_native_pin_writers_cannot_overwrite_each_other() {
        let (dir, classic) = store().await;
        // Separate RuntimeStore instances represent two real UI clients
        // backed by distinct SQLite pools, not merely two calls on one lock.
        let native = RuntimeStore::open(dir.path()).await.unwrap();
        let created = Utc::now();
        classic
            .upsert_workspace_tab(WorkspaceTabRecord {
                id: "tab-concurrent".into(),
                workspace_id: "ws-concurrent".into(),
                kind: "terminal".into(),
                title: "shared agent".into(),
                created_at: created,
                updated_at: created,
                payload: serde_json::json!({
                    "terminalSessionId": "host-pty-1",
                    "agentTitleRevision": "keep-this-revision",
                }),
            })
            .await
            .unwrap();
        let current = classic
            .find_workspace_tab("tab-concurrent")
            .await
            .unwrap()
            .unwrap();
        let (classic_result, native_result) = tokio::join!(
            classic.compare_and_set_workspace_tab_pin(
                "ws-concurrent",
                "tab-concurrent",
                current.updated_at,
                false,
                true,
                Some("host-pty-1")
            ),
            native.compare_and_set_workspace_tab_pin(
                "ws-concurrent",
                "tab-concurrent",
                current.updated_at,
                false,
                true,
                Some("host-pty-1")
            ),
        );
        assert_eq!(
            usize::from(classic_result.is_ok()) + usize::from(native_result.is_ok()),
            1,
            "exactly one of two simultaneous revision-matched writes may succeed"
        );
        let rejected = classic_result
            .err()
            .or_else(|| native_result.err())
            .unwrap();
        assert!(
            rejected
                .to_string()
                .contains("workspace_tab_pin_revision_conflict"),
            "losing writer should receive a version conflict, not a SQLite busy error: {rejected}"
        );
        let committed = classic
            .find_workspace_tab("tab-concurrent")
            .await
            .unwrap()
            .unwrap();
        assert_eq!(committed.payload["pinned"], true);
        assert_eq!(committed.payload["terminalSessionId"], "host-pty-1");
        assert_eq!(
            committed.payload["agentTitleRevision"],
            "keep-this-revision"
        );
    }

    async fn store() -> (tempfile::TempDir, RuntimeStore) {
        let dir = tempfile::tempdir().unwrap();
        let store = RuntimeStore::open_for_test(dir.path()).await.unwrap();
        (dir, store)
    }

    fn project(id: &str) -> Project {
        let now = Utc::now();
        Project {
            id: id.to_string(),
            name: id.to_string(),
            repo_path: format!("/tmp/{id}"),
            created_at: now,
            updated_at: now,
            kind: ProjectKind::GitRepository,
        }
    }

    fn workspace(id: &str, project_id: &str) -> Workspace {
        let now = Utc::now();
        Workspace {
            id: id.to_string(),
            instance_id: format!("inst-{id}"),
            host_id: LOCAL_HOST_ID.to_string(),
            project_id: project_id.to_string(),
            name: id.to_string(),
            branch: Some("main".to_string()),
            path: format!("/tmp/{project_id}/{id}"),
            created_at: now,
            updated_at: now,
            kind: WorkspaceKind::Linked,
            status: WorkspaceStatus::Active,
            source_branch: None,
            reuses_existing_branch: false,
            is_pinned: false,
            tag_ids: Vec::new(),
            tag_names: Vec::new(),
            parent_workspace_id: None,
            section_id: None,
            child_count: 0,
            archived_at: None,
        }
    }

    fn ssh_target(id: &str) -> SshTarget {
        let now = Utc::now();
        SshTarget {
            id: id.to_string(),
            alias: id.to_string(),
            host: format!("{id}.example.test"),
            port: 22,
            username: "alera".to_string(),
            platform: None,
            arch: None,
            auth_kind: SshAuthKind::Agent,
            created_at: now,
            updated_at: now,
            last_status: None,
            install_dir: None,
            runtime_version: None,
            runtime_platform: None,
            runtime_arch: None,
            bootstrap_status: SshBootstrapStatus::NotInstalled,
            last_bootstrap_at: None,
            last_checked_at: None,
            last_error: None,
        }
    }

    #[tokio::test]
    async fn workspace_relations_prevent_cycles() {
        let (_dir, store) = store().await;
        store.upsert_project(project("p")).await.unwrap();
        store.upsert_workspace(workspace("a", "p")).await.unwrap();
        store.upsert_workspace(workspace("b", "p")).await.unwrap();
        store.link_workspaces("a", "b").await.unwrap();
        let error = store.link_workspaces("b", "a").await.unwrap_err();
        assert!(error.to_string().contains("cycle"));
    }

    #[tokio::test]
    async fn workspace_relations_require_the_same_project() {
        let (_dir, store) = store().await;
        store.upsert_project(project("p")).await.unwrap();
        store.upsert_project(project("other")).await.unwrap();
        store.upsert_workspace(workspace("a", "p")).await.unwrap();
        store.upsert_workspace(workspace("b", "p")).await.unwrap();
        store
            .upsert_workspace(workspace("x", "other"))
            .await
            .unwrap();

        let error = store.link_workspaces("x", "a").await.unwrap_err();
        assert!(error.to_string().contains("same project"));

        store.link_workspaces("a", "b").await.unwrap();
        let relations = store.list_relations().await.unwrap();
        assert_eq!(relations.len(), 1);
        assert_eq!(relations[0].parent_workspace_id, "a");
        assert_eq!(relations[0].child_workspace_id, "b");
    }

    #[tokio::test]
    async fn cascade_preview_combines_descendants_and_tags() {
        let (_dir, store) = store().await;
        store.upsert_project(project("p")).await.unwrap();
        store.upsert_workspace(workspace("a", "p")).await.unwrap();
        store.upsert_workspace(workspace("b", "p")).await.unwrap();
        store.upsert_workspace(workspace("c", "p")).await.unwrap();
        store.link_workspaces("a", "b").await.unwrap();
        let now = Utc::now();
        store
            .upsert_tag(WorkspaceTag {
                id: "tag".to_string(),
                name: "Review".to_string(),
                color: None,
                created_at: now,
                updated_at: now,
            })
            .await
            .unwrap();
        store.assign_tag("c", "tag").await.unwrap();
        let preview = store
            .cascade_preview(&["a".to_string()], &["tag".to_string()], true, true)
            .await
            .unwrap();
        assert_eq!(preview.workspace_ids, vec!["a", "b", "c"]);
    }

    #[tokio::test]
    async fn upsert_tag_reuses_existing_row_for_duplicate_name() {
        let (_dir, store) = store().await;
        let now = Utc::now();
        let original = store
            .upsert_tag(WorkspaceTag {
                id: "tag-1".to_string(),
                name: "Review".to_string(),
                color: None,
                created_at: now,
                updated_at: now,
            })
            .await
            .unwrap();
        let duplicate = store
            .upsert_tag(WorkspaceTag {
                id: "tag-2".to_string(),
                name: "review".to_string(),
                color: None,
                created_at: now,
                updated_at: now,
            })
            .await
            .unwrap();

        assert_eq!(duplicate.id, original.id);
        assert_eq!(duplicate.name, "Review");
        let tags = store.list_tags().await.unwrap();
        assert_eq!(tags.len(), 1);
    }

    #[tokio::test]
    async fn workspaces_include_tag_ids_and_names() {
        let (_dir, store) = store().await;
        store.upsert_project(project("p")).await.unwrap();
        store.upsert_workspace(workspace("w", "p")).await.unwrap();
        let now = Utc::now();
        store
            .upsert_tag(WorkspaceTag {
                id: "tag-review".to_string(),
                name: "Review".to_string(),
                color: None,
                created_at: now,
                updated_at: now,
            })
            .await
            .unwrap();
        store
            .upsert_tag(WorkspaceTag {
                id: "tag-mobile".to_string(),
                name: "Mobile".to_string(),
                color: None,
                created_at: now,
                updated_at: now,
            })
            .await
            .unwrap();
        store.assign_tag("w", "tag-review").await.unwrap();
        store.assign_tag("w", "tag-mobile").await.unwrap();

        let workspaces = store.list_workspaces("p").await.unwrap();

        assert_eq!(workspaces[0].tag_ids, vec!["tag-mobile", "tag-review"]);
        assert_eq!(workspaces[0].tag_names, vec!["Mobile", "Review"]);
    }

    #[tokio::test]
    async fn workspace_list_batches_metadata_without_changing_values_or_order() {
        let (_dir, store) = store().await;
        store.upsert_project(project("p")).await.unwrap();
        let now = Utc::now();
        for (id, offset) in [("parent", 0), ("child-a", 1), ("child-b", 2)] {
            let mut value = workspace(id, "p");
            value.created_at = now + chrono::Duration::seconds(offset);
            value.updated_at = value.created_at;
            store.upsert_workspace(value).await.unwrap();
        }

        for (id, name) in [("a-tag", "Alpha"), ("z-tag", "Zeta")] {
            store
                .upsert_tag(WorkspaceTag {
                    id: id.to_string(),
                    name: name.to_string(),
                    color: None,
                    created_at: now,
                    updated_at: now,
                })
                .await
                .unwrap();
        }
        store.assign_tag("parent", "z-tag").await.unwrap();
        store.assign_tag("parent", "a-tag").await.unwrap();
        store.assign_tag("child-a", "z-tag").await.unwrap();
        store.link_workspaces("parent", "child-a").await.unwrap();
        store.link_workspaces("parent", "child-b").await.unwrap();
        let section = store
            .create_workspace_section("Focused", "parent")
            .await
            .unwrap();

        let workspaces = store.list_workspaces("p").await.unwrap();

        assert_eq!(
            workspaces
                .iter()
                .map(|workspace| workspace.id.as_str())
                .collect::<Vec<_>>(),
            vec!["parent", "child-a", "child-b"]
        );
        assert_eq!(workspaces[0].tag_ids, vec!["a-tag", "z-tag"]);
        assert_eq!(workspaces[0].tag_names, vec!["Alpha", "Zeta"]);
        assert_eq!(
            workspaces[0].section_id.as_deref(),
            Some(section.id.as_str())
        );
        assert_eq!(workspaces[0].child_count, 2);
        assert_eq!(workspaces[1].parent_workspace_id.as_deref(), Some("parent"));
        assert_eq!(workspaces[1].tag_ids, vec!["z-tag"]);
        assert_eq!(workspaces[1].tag_names, vec!["Zeta"]);
        assert_eq!(workspaces[1].child_count, 0);
        assert_eq!(workspaces[2].parent_workspace_id.as_deref(), Some("parent"));
        assert!(workspaces[2].tag_ids.is_empty());
        assert!(workspaces[2].section_id.is_none());
        assert_eq!(workspaces[2].child_count, 0);
    }

    #[tokio::test]
    async fn metadata_round_trips_values() {
        let (_dir, store) = store().await;
        assert_eq!(store.get_metadata("migration").await.unwrap(), None);

        store.set_metadata("migration", "done").await.unwrap();
        assert_eq!(
            store.get_metadata("migration").await.unwrap(),
            Some("done".to_string())
        );
    }

    #[tokio::test]
    async fn legacy_orchestration_schema_migrates_without_losing_records() {
        let (dir, store) = store().await;
        for table in [
            "orchestrationAuditEvents",
            "orchestrationDecisionGates",
            "orchestrationDispatchContexts",
            "orchestrationMessages",
            "orchestrationTasks",
            "orchestrationCoordinatorRuns",
        ] {
            sqlx::query(sqlx::AssertSqlSafe(format!("DROP TABLE IF EXISTS {table}")))
                .execute(store.pool())
                .await
                .unwrap();
        }
        sqlx::query("DELETE FROM runtimeMetadata WHERE key = 'orchestration.schemaVersion'")
            .execute(store.pool())
            .await
            .unwrap();
        for statement in [
            "CREATE TABLE orchestrationMessages (
                id TEXT NOT NULL, from_handle TEXT NOT NULL, to_handle TEXT NOT NULL,
                subject TEXT NOT NULL, body TEXT NOT NULL DEFAULT '', type TEXT NOT NULL,
                priority TEXT NOT NULL, thread_id TEXT, payload TEXT, read INTEGER NOT NULL DEFAULT 0,
                sequence INTEGER PRIMARY KEY AUTOINCREMENT, created_at TEXT NOT NULL,
                delivered_at TEXT
            )",
            "CREATE TABLE orchestrationTasks (
                id TEXT PRIMARY KEY, parent_id TEXT, created_by_terminal_handle TEXT,
                task_title TEXT, display_name TEXT, spec TEXT NOT NULL, status TEXT NOT NULL,
                deps TEXT NOT NULL DEFAULT '[]', result TEXT, created_at TEXT NOT NULL,
                completed_at TEXT
            )",
            "CREATE TABLE orchestrationDispatchContexts (
                id TEXT PRIMARY KEY, task_id TEXT NOT NULL, assignee_handle TEXT,
                status TEXT NOT NULL, failure_count INTEGER NOT NULL DEFAULT 0,
                last_failure TEXT, dispatched_at TEXT, completed_at TEXT,
                created_at TEXT NOT NULL, last_heartbeat_at TEXT
            )",
            "CREATE TABLE orchestrationDecisionGates (
                id TEXT PRIMARY KEY, task_id TEXT NOT NULL, question TEXT NOT NULL,
                options TEXT NOT NULL DEFAULT '[]', status TEXT NOT NULL, resolution TEXT,
                created_at TEXT NOT NULL, resolved_at TEXT
            )",
            "CREATE TABLE orchestrationCoordinatorRuns (
                id TEXT PRIMARY KEY, spec TEXT NOT NULL, status TEXT NOT NULL,
                coordinator_handle TEXT, poll_interval_ms INTEGER NOT NULL,
                created_at TEXT NOT NULL, completed_at TEXT
            )",
        ] {
            sqlx::query(statement)
                .execute(store.pool())
                .await
                .unwrap();
        }
        // Columns are named because another connection of the pool may not have
        // seen yet that the tables were replaced.
        sqlx::query(
            "INSERT INTO orchestrationTasks (
              id, parent_id, created_by_terminal_handle, task_title, display_name,
              spec, status, deps, result, created_at, completed_at) VALUES
             ('task-v1', NULL, 'owner', NULL, 'Legacy Task', 'work', 'dispatched', '[]',
              NULL, '2026-01-01 00:00:00', NULL)",
        )
        .execute(store.pool())
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO orchestrationDispatchContexts (
              id, task_id, assignee_handle, status, failure_count,
              last_failure, dispatched_at, completed_at, created_at, last_heartbeat_at) VALUES
             ('dispatch-v1', 'task-v1', 'worker', 'dispatched', 0, NULL,
              '2026-01-01 00:01:00', NULL, '2026-01-01 00:01:00', NULL)",
        )
        .execute(store.pool())
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO orchestrationMessages (
              id, from_handle, to_handle, subject, body, type,
              priority, thread_id, payload, read, sequence, created_at, delivered_at) VALUES
             ('message-v1', 'worker', 'owner', 'done', 'body', 'status', 'normal',
              NULL, NULL, 0, 1, '2026-01-01 00:02:00', NULL)",
        )
        .execute(store.pool())
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO orchestrationDecisionGates (
              id, task_id, question, options,
              status, resolution, created_at, resolved_at) VALUES
             ('gate-v1', 'task-v1', 'Proceed?', '[]', 'pending', NULL,
              '2026-01-01 00:03:00', NULL)",
        )
        .execute(store.pool())
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO orchestrationCoordinatorRuns (
              id, spec, status,
              coordinator_handle, poll_interval_ms, created_at, completed_at) VALUES
             ('run-v1', 'coordinate', 'running', 'owner', 2000,
              '2026-01-01 00:00:00', NULL)",
        )
        .execute(store.pool())
        .await
        .unwrap();
        drop(store);

        let migrated = RuntimeStore::open(dir.path()).await.unwrap();
        let task = migrated
            .orchestration_task_by_id("task-v1")
            .await
            .unwrap()
            .unwrap();
        assert_eq!(task.workspace_id, "global");
        assert_eq!(task.coordinator_handle, "owner");
        let dispatch = migrated
            .orchestration_dispatch_by_id("dispatch-v1")
            .await
            .unwrap()
            .unwrap();
        assert_eq!(dispatch.workspace_id, "global");
        assert_eq!(
            dispatch.accepted_at.as_deref(),
            dispatch.dispatched_at.as_deref()
        );
        let messages = migrated.orchestration_inbox(10).await.unwrap();
        assert_eq!(messages[0].id, "message-v1");
        assert_eq!(messages[0].state, "queued");
        assert_eq!(
            migrated.list_orchestration_gates(None, None).await.unwrap()[0].id,
            "gate-v1"
        );
        assert_eq!(
            migrated
                .orchestration_coordinator_run_by_id("run-v1")
                .await
                .unwrap()
                .unwrap()
                .workspace_id,
            "global"
        );
        assert_eq!(
            migrated
                .get_metadata("orchestration.schemaVersion")
                .await
                .unwrap()
                .as_deref(),
            Some("2")
        );
    }

    #[tokio::test]
    async fn ssh_target_upsert_preserves_runtime_state_and_updates_install_dir() {
        let (_dir, store) = store().await;
        store.upsert_ssh_target(ssh_target("remote")).await.unwrap();
        let installed = store
            .update_ssh_target_bootstrap_state(
                "remote",
                SshTargetBootstrapStateUpdate {
                    status: SshBootstrapStatus::Installed,
                    install_dir: Some("/home/alera/.alera/runtime"),
                    runtime_version: Some("1.2.3"),
                    runtime_platform: Some("linux"),
                    runtime_arch: Some("x64"),
                    last_error: None,
                },
            )
            .await
            .unwrap();
        assert_eq!(installed.bootstrap_status, SshBootstrapStatus::Installed);

        let mut updated = ssh_target("remote");
        updated.host = "renamed.example.test".to_string();
        let cleared = store.upsert_ssh_target(updated).await.unwrap();

        assert_eq!(cleared.host, "renamed.example.test");
        assert_eq!(cleared.bootstrap_status, SshBootstrapStatus::Installed);
        assert_eq!(cleared.runtime_version.as_deref(), Some("1.2.3"));
        assert_eq!(cleared.install_dir, None);

        let mut updated = cleared;
        updated.install_dir = Some("/custom/alera/runtime".to_string());
        let updated = store.upsert_ssh_target(updated).await.unwrap();

        assert_eq!(updated.host, "renamed.example.test");
        assert_eq!(updated.bootstrap_status, SshBootstrapStatus::Installed);
        assert_eq!(updated.runtime_version.as_deref(), Some("1.2.3"));
        assert_eq!(
            updated.install_dir.as_deref(),
            Some("/custom/alera/runtime")
        );
    }
}
