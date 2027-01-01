//! Durable state for cross-Host file transfers (A -> B).
//!
//! Incoming dispatches with files wait in `peerPendingDispatches` until every
//! declared file finishes SHA-256 verification. No `botAssignments` row is
//! created and no worktree is locked while waiting, so restarts never mark a
//! waiting dispatch `uncertain` and cancels remain safe.
use super::room_delivery_states::RoomDeliveryEvent;
use super::{
    bot_assignment_models::{BotAssignment, NewBotAssignment, USER_ASSIGNMENTS},
    bot_assignment_store::{insert as insert_assignment, refuse_busy_worktree},
    bot_wake_store::to_column,
    peer_control_store::begin_control,
    room_attachment_store::RoomAttachment,
    store::{format_timestamp, parse_timestamp},
    RuntimeStore,
};
use anyhow::{bail, ensure, Context, Result};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use sqlx::{sqlite::SqliteRow, Row, SqliteConnection};

pub(super) const PEER_FILES_SCHEMA: &[&str] = &[
    "CREATE TABLE IF NOT EXISTS peerPendingDispatches (
        source TEXT NOT NULL,
        command TEXT NOT NULL,
        assignmentId TEXT NOT NULL UNIQUE,
        messageId TEXT NOT NULL UNIQUE,
        projectId TEXT NOT NULL,
        workspaceId TEXT NOT NULL,
        profileId TEXT NOT NULL,
        text TEXT NOT NULL,
        body TEXT NOT NULL,
        state TEXT NOT NULL CHECK(state IN ('waiting','starting','started','cancelled','failed')),
        problem TEXT,
        createdAt TEXT NOT NULL,
        updatedAt TEXT NOT NULL,
        expiresAt TEXT NOT NULL,
        PRIMARY KEY(source, command)
    )",
    "CREATE INDEX IF NOT EXISTS peerPendingByState ON peerPendingDispatches(state, expiresAt)",
    "CREATE INDEX IF NOT EXISTS peerPendingByMessage ON peerPendingDispatches(messageId)",
    "CREATE TABLE IF NOT EXISTS peerIncomingFiles (
        source TEXT NOT NULL,
        command TEXT NOT NULL,
        assignmentId TEXT NOT NULL,
        messageId TEXT NOT NULL,
        fileId TEXT NOT NULL,
        slot INTEGER NOT NULL,
        originalName TEXT NOT NULL,
        safeName TEXT NOT NULL,
        relPath TEXT NOT NULL,
        expectedSize INTEGER NOT NULL,
        expectedSha256 TEXT NOT NULL,
        receivedBytes INTEGER NOT NULL DEFAULT 0,
        isImage INTEGER NOT NULL DEFAULT 0,
        state TEXT NOT NULL CHECK(state IN ('receiving','ready','failed','deleted')),
        problem TEXT,
        createdAt TEXT NOT NULL,
        updatedAt TEXT NOT NULL,
        PRIMARY KEY(source, command, fileId)
    )",
    "CREATE INDEX IF NOT EXISTS peerIncomingByAssignment ON peerIncomingFiles(assignmentId)",
    "CREATE INDEX IF NOT EXISTS peerIncomingByMessage ON peerIncomingFiles(messageId)",
    "CREATE INDEX IF NOT EXISTS peerIncomingByState ON peerIncomingFiles(state)",
    "CREATE TABLE IF NOT EXISTS remoteOutgoingFiles (
        command TEXT NOT NULL,
        fileId TEXT NOT NULL,
        slot INTEGER NOT NULL,
        name TEXT NOT NULL,
        localPath TEXT NOT NULL,
        uploadId TEXT,
        expectedSize INTEGER NOT NULL,
        expectedSha256 TEXT NOT NULL,
        sentBytes INTEGER NOT NULL DEFAULT 0,
        isImage INTEGER NOT NULL DEFAULT 0,
        state TEXT NOT NULL CHECK(state IN ('pending','sending','sent','failed','cancelled')),
        problem TEXT,
        updatedAt TEXT NOT NULL,
        PRIMARY KEY(command, fileId)
    )",
    "CREATE INDEX IF NOT EXISTS remoteOutgoingByCommand ON remoteOutgoingFiles(command, slot)",
];

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PeerPendingDispatch {
    pub source: String,
    pub command: String,
    pub assignment_id: String,
    pub message_id: String,
    pub project_id: String,
    pub workspace_id: String,
    pub profile_id: String,
    pub text: String,
    pub body: String,
    pub state: String,
    pub problem: Option<String>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
    pub expires_at: DateTime<Utc>,
}

/// A task of another computer whose files did not all arrive yet.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WaitingPeerWork {
    #[serde(skip)]
    pub source: String,
    pub assignment_id: String,
    pub command_id: String,
    pub runtime_id: String,
    pub project_id: String,
    pub workspace_id: String,
    pub title: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NewPeerPendingDispatch {
    pub source: String,
    pub command: String,
    pub assignment_id: String,
    pub message_id: String,
    pub project_id: String,
    pub workspace_id: String,
    pub profile_id: String,
    pub text: String,
    pub body: String,
    pub expires_at: DateTime<Utc>,
    pub files: Vec<NewPeerIncomingFile>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NewPeerIncomingFile {
    pub file_id: String,
    pub slot: i64,
    pub original_name: String,
    pub safe_name: String,
    pub rel_path: String,
    pub expected_size: u64,
    pub expected_sha256: String,
    pub is_image: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PeerIncomingFile {
    pub source: String,
    pub command: String,
    pub assignment_id: String,
    pub message_id: String,
    pub file_id: String,
    pub slot: i64,
    pub original_name: String,
    pub safe_name: String,
    pub rel_path: String,
    pub expected_size: u64,
    pub expected_sha256: String,
    pub received_bytes: u64,
    pub is_image: bool,
    pub state: String,
    pub problem: Option<String>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NewRemoteOutgoingFile {
    pub command: String,
    pub file_id: String,
    pub slot: i64,
    pub name: String,
    pub local_path: String,
    pub upload_id: Option<String>,
    pub expected_size: u64,
    pub expected_sha256: String,
    pub is_image: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RemoteOutgoingFile {
    pub command: String,
    pub file_id: String,
    pub slot: i64,
    pub name: String,
    /// Never transmitted to the peer or exposed to mobile clients.
    #[serde(skip_serializing)]
    pub local_path: String,
    #[serde(skip_serializing)]
    pub upload_id: Option<String>,
    pub expected_size: u64,
    pub expected_sha256: String,
    pub sent_bytes: u64,
    pub is_image: bool,
    pub state: String,
    pub problem: Option<String>,
    pub updated_at: DateTime<Utc>,
}

fn pending_row(row: &SqliteRow) -> Result<PeerPendingDispatch> {
    let created: String = row.try_get("createdAt")?;
    let updated: String = row.try_get("updatedAt")?;
    let expires: String = row.try_get("expiresAt")?;
    Ok(PeerPendingDispatch {
        source: row.try_get("source")?,
        command: row.try_get("command")?,
        assignment_id: row.try_get("assignmentId")?,
        message_id: row.try_get("messageId")?,
        project_id: row.try_get("projectId")?,
        workspace_id: row.try_get("workspaceId")?,
        profile_id: row.try_get("profileId")?,
        text: row.try_get("text")?,
        body: row.try_get("body")?,
        state: row.try_get("state")?,
        problem: row.try_get("problem")?,
        created_at: parse_timestamp(&created),
        updated_at: parse_timestamp(&updated),
        expires_at: parse_timestamp(&expires),
    })
}

fn incoming_row(row: &SqliteRow) -> Result<PeerIncomingFile> {
    let created: String = row.try_get("createdAt")?;
    let updated: String = row.try_get("updatedAt")?;
    let expected: i64 = row.try_get("expectedSize")?;
    let received: i64 = row.try_get("receivedBytes")?;
    let image: i64 = row.try_get("isImage")?;
    Ok(PeerIncomingFile {
        source: row.try_get("source")?,
        command: row.try_get("command")?,
        assignment_id: row.try_get("assignmentId")?,
        message_id: row.try_get("messageId")?,
        file_id: row.try_get("fileId")?,
        slot: row.try_get("slot")?,
        original_name: row.try_get("originalName")?,
        safe_name: row.try_get("safeName")?,
        rel_path: row.try_get("relPath")?,
        expected_size: expected.max(0) as u64,
        expected_sha256: row.try_get("expectedSha256")?,
        received_bytes: received.max(0) as u64,
        is_image: image != 0,
        state: row.try_get("state")?,
        problem: row.try_get("problem")?,
        created_at: parse_timestamp(&created),
        updated_at: parse_timestamp(&updated),
    })
}

fn outgoing_row(row: &SqliteRow) -> Result<RemoteOutgoingFile> {
    let updated: String = row.try_get("updatedAt")?;
    let expected: i64 = row.try_get("expectedSize")?;
    let sent: i64 = row.try_get("sentBytes")?;
    let image: i64 = row.try_get("isImage")?;
    Ok(RemoteOutgoingFile {
        command: row.try_get("command")?,
        file_id: row.try_get("fileId")?,
        slot: row.try_get("slot")?,
        name: row.try_get("name")?,
        local_path: row.try_get("localPath")?,
        upload_id: row.try_get("uploadId")?,
        expected_size: expected.max(0) as u64,
        expected_sha256: row.try_get("expectedSha256")?,
        sent_bytes: sent.max(0) as u64,
        is_image: image != 0,
        state: row.try_get("state")?,
        problem: row.try_get("problem")?,
        updated_at: parse_timestamp(&updated),
    })
}

/// Kept with the message on the sending computer before anything leaves it.
pub(super) async fn insert_outgoing_files(
    connection: &mut SqliteConnection,
    files: &[NewRemoteOutgoingFile],
    now: DateTime<Utc>,
) -> Result<()> {
    let at = format_timestamp(now);
    for file in files {
        sqlx::query(
            "INSERT INTO remoteOutgoingFiles(
                command,fileId,slot,name,localPath,uploadId,expectedSize,
                expectedSha256,sentBytes,isImage,state,problem,updatedAt
            ) VALUES(?,?,?,?,?,?,?,?,0,?,'pending',NULL,?)",
        )
        .bind(&file.command)
        .bind(&file.file_id)
        .bind(file.slot)
        .bind(&file.name)
        .bind(&file.local_path)
        .bind(&file.upload_id)
        .bind(i64::try_from(file.expected_size).context("file size overflow")?)
        .bind(&file.expected_sha256)
        .bind(i64::from(file.is_image))
        .bind(&at)
        .execute(&mut *connection)
        .await?;
    }
    Ok(())
}

/// What people read of a code that the other computer is told.
fn told_problem(code: &str) -> Option<&'static str> {
    match code {
        "stopped" | "access_closed" => None,
        "attachments_expired" => Some("The files did not finish arriving within 24 hours."),
        "task_too_large" => Some("The message and attached file paths exceed 4096 bytes."),
        _ => Some("The Agent could not be started."),
    }
}

/// What another computer announced. `command` is the task or the message the
/// files came with, and `place` the work and its message here.
pub(super) async fn insert_incoming_files(
    connection: &mut SqliteConnection,
    (source, command): (&str, &str),
    (assignment, message): (&str, &str),
    files: &[NewPeerIncomingFile],
    now: DateTime<Utc>,
) -> Result<()> {
    let at = format_timestamp(now);
    for file in files {
        sqlx::query(
            "INSERT INTO peerIncomingFiles(
                source,command,assignmentId,messageId,fileId,slot,
                originalName,safeName,relPath,expectedSize,expectedSha256,
                receivedBytes,isImage,state,problem,createdAt,updatedAt
            ) VALUES(?,?,?,?,?,?,?,?,?,?,?,0,?,'receiving',NULL,?,?)",
        )
        .bind(source)
        .bind(command)
        .bind(assignment)
        .bind(message)
        .bind(&file.file_id)
        .bind(file.slot)
        .bind(&file.original_name)
        .bind(&file.safe_name)
        .bind(&file.rel_path)
        .bind(i64::try_from(file.expected_size).context("file size overflow")?)
        .bind(&file.expected_sha256)
        .bind(i64::from(file.is_image))
        .bind(&at)
        .bind(&at)
        .execute(&mut *connection)
        .await?;
    }
    Ok(())
}

/// The chat keeps the names and says that the files are gone.
pub(super) async fn mark_files_removed(
    connection: &mut SqliteConnection,
    message_id: &str,
    file_ids: &std::collections::HashSet<String>,
) -> Result<()> {
    let saved: Option<String> =
        sqlx::query_scalar("SELECT items FROM roomAttachments WHERE messageId=?")
            .bind(message_id)
            .fetch_optional(&mut *connection)
            .await?;
    let Some(saved) = saved else {
        return Ok(());
    };
    let mut items: Vec<RoomAttachment> = serde_json::from_str(&saved)?;
    for item in &mut items {
        if item.id.as_ref().is_some_and(|id| file_ids.contains(id)) {
            item.deleted = true;
            item.image = false;
            item.path.clear();
        }
    }
    sqlx::query("UPDATE roomAttachments SET items=? WHERE messageId=?")
        .bind(serde_json::to_string(&items)?)
        .bind(message_id)
        .execute(&mut *connection)
        .await?;
    Ok(())
}

impl RuntimeStore {
    pub(super) async fn migrate_peer_files(&self) -> Result<()> {
        for sql in PEER_FILES_SCHEMA {
            sqlx::query(*sql).execute(self.pool()).await?;
        }
        Ok(())
    }

    /// Bytes currently reserved or stored on disk for one source computer.
    pub async fn peer_source_reserved_bytes(&self, source: &str) -> Result<u64> {
        let total: i64 = sqlx::query_scalar(
            "SELECT COALESCE(SUM(CASE
                WHEN state='ready' THEN expectedSize
                WHEN state='receiving' THEN MAX(receivedBytes, expectedSize)
                ELSE 0
            END), 0)
            FROM peerIncomingFiles WHERE source=?",
        )
        .bind(source)
        .fetch_one(self.pool())
        .await?;
        Ok(total.max(0) as u64)
    }

    /// Atomically creates a pending dispatch, its expected files, and a room
    /// message with `delivery=NULL` so Host restarts leave it alone while
    /// arrived images can already be previewed via `roomAttachments`.
    /// Returns `(pending, true)` on first insert or `(existing, false)` on replay.
    pub async fn create_peer_pending_dispatch(
        &self,
        new: &NewPeerPendingDispatch,
        now: DateTime<Utc>,
    ) -> Result<(PeerPendingDispatch, bool)> {
        let mut tx = self.begin_write().await?;
        if let Some(row) =
            sqlx::query("SELECT * FROM peerPendingDispatches WHERE source=? AND command=?")
                .bind(&new.source)
                .bind(&new.command)
                .fetch_optional(&mut *tx)
                .await?
        {
            let existing = pending_row(&row)?;
            return Ok((existing, false));
        }
        let at = format_timestamp(now);
        let expires = format_timestamp(new.expires_at);
        sqlx::query(
            "INSERT INTO peerPendingDispatches(
                source,command,assignmentId,messageId,projectId,workspaceId,profileId,
                text,body,state,problem,createdAt,updatedAt,expiresAt
            ) VALUES(?,?,?,?,?,?,?,?,?,'waiting',NULL,?,?,?)",
        )
        .bind(&new.source)
        .bind(&new.command)
        .bind(&new.assignment_id)
        .bind(&new.message_id)
        .bind(&new.project_id)
        .bind(&new.workspace_id)
        .bind(&new.profile_id)
        .bind(&new.text)
        .bind(&new.body)
        .bind(&at)
        .bind(&at)
        .bind(&expires)
        .execute(&mut *tx)
        .await?;
        insert_incoming_files(
            &mut tx,
            (&new.source, &new.command),
            (&new.assignment_id, &new.message_id),
            &new.files,
            now,
        )
        .await?;
        // Leave delivery NULL so open_room_messages and crash recovery skip it.
        sqlx::query(
            "INSERT INTO roomMessages(
                id,projectId,workspaceId,author,authorName,text,createdAt
            ) VALUES(?,?,?,'user','You',?,?)",
        )
        .bind(&new.message_id)
        .bind(&new.project_id)
        .bind(&new.workspace_id)
        .bind(&new.text)
        .bind(&at)
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        let created = self
            .peer_pending_dispatch(&new.source, &new.command)
            .await?
            .context("Pending dispatch was not stored")?;
        Ok((created, true))
    }

    pub async fn peer_pending_dispatch(
        &self,
        source: &str,
        command: &str,
    ) -> Result<Option<PeerPendingDispatch>> {
        sqlx::query("SELECT * FROM peerPendingDispatches WHERE source=? AND command=?")
            .bind(source)
            .bind(command)
            .fetch_optional(self.pool())
            .await?
            .as_ref()
            .map(pending_row)
            .transpose()
    }

    pub async fn peer_pending_dispatch_by_message(
        &self,
        message_ids: &[&str],
    ) -> Result<Vec<PeerPendingDispatch>> {
        if message_ids.is_empty() {
            return Ok(Vec::new());
        }
        let rows = sqlx::query(
            "SELECT * FROM peerPendingDispatches WHERE messageId IN (SELECT value FROM json_each(?))",
        )
        .bind(serde_json::to_string(message_ids)?)
        .fetch_all(self.pool())
        .await?;
        rows.iter().map(pending_row).collect()
    }

    pub async fn peer_incoming_files(
        &self,
        source: &str,
        command: &str,
    ) -> Result<Vec<PeerIncomingFile>> {
        let rows = sqlx::query(
            "SELECT * FROM peerIncomingFiles WHERE source=? AND command=? ORDER BY slot, fileId",
        )
        .bind(source)
        .bind(command)
        .fetch_all(self.pool())
        .await?;
        rows.iter().map(incoming_row).collect()
    }

    pub async fn peer_incoming_files_for_messages(
        &self,
        message_ids: &[&str],
    ) -> Result<Vec<PeerIncomingFile>> {
        if message_ids.is_empty() {
            return Ok(Vec::new());
        }
        let rows = sqlx::query(
            "SELECT * FROM peerIncomingFiles
             WHERE messageId IN (SELECT value FROM json_each(?))
             ORDER BY messageId, slot, fileId",
        )
        .bind(serde_json::to_string(message_ids)?)
        .fetch_all(self.pool())
        .await?;
        rows.iter().map(incoming_row).collect()
    }

    pub async fn peer_incoming_file(
        &self,
        source: &str,
        command: &str,
        file_id: &str,
    ) -> Result<Option<PeerIncomingFile>> {
        sqlx::query("SELECT * FROM peerIncomingFiles WHERE source=? AND command=? AND fileId=?")
            .bind(source)
            .bind(command)
            .bind(file_id)
            .fetch_optional(self.pool())
            .await?
            .as_ref()
            .map(incoming_row)
            .transpose()
    }

    pub async fn update_peer_incoming_progress(
        &self,
        source: &str,
        command: &str,
        file_id: &str,
        received_bytes: u64,
        now: DateTime<Utc>,
    ) -> Result<()> {
        sqlx::query(
            "UPDATE peerIncomingFiles SET receivedBytes=?, updatedAt=?
             WHERE source=? AND command=? AND fileId=? AND state='receiving'",
        )
        .bind(i64::try_from(received_bytes).context("received bytes overflow")?)
        .bind(format_timestamp(now))
        .bind(source)
        .bind(command)
        .bind(file_id)
        .execute(self.pool())
        .await?;
        Ok(())
    }

    pub async fn reset_peer_incoming_file(
        &self,
        source: &str,
        command: &str,
        file_id: &str,
        problem: Option<&str>,
        now: DateTime<Utc>,
    ) -> Result<()> {
        sqlx::query(
            "UPDATE peerIncomingFiles SET receivedBytes=0, problem=?, updatedAt=?
             WHERE source=? AND command=? AND fileId=? AND state='receiving'",
        )
        .bind(problem)
        .bind(format_timestamp(now))
        .bind(source)
        .bind(command)
        .bind(file_id)
        .execute(self.pool())
        .await?;
        Ok(())
    }

    /// Marks one verified file as ready and appends it to `roomAttachments`
    /// in the same transaction so B's chat previews it right away.
    /// Returns true if all files for this pending dispatch are now ready.
    pub async fn mark_peer_incoming_file_ready(
        &self,
        source: &str,
        command: &str,
        file_id: &str,
        abs_path: &str,
        is_image: bool,
        now: DateTime<Utc>,
    ) -> Result<bool> {
        let mut tx = self.begin_write().await?;
        let row = sqlx::query(
            "SELECT * FROM peerIncomingFiles WHERE source=? AND command=? AND fileId=?",
        )
        .bind(source)
        .bind(command)
        .bind(file_id)
        .fetch_optional(&mut *tx)
        .await?
        .context("Incoming file record missing")?;
        let file = incoming_row(&row)?;
        let at = format_timestamp(now);
        sqlx::query(
            "UPDATE peerIncomingFiles
             SET receivedBytes=expectedSize, isImage=?, state='ready', problem=NULL, updatedAt=?
             WHERE source=? AND command=? AND fileId=?",
        )
        .bind(i64::from(is_image))
        .bind(&at)
        .bind(source)
        .bind(command)
        .bind(file_id)
        .execute(&mut *tx)
        .await?;
        let existing_json: Option<String> =
            sqlx::query_scalar("SELECT items FROM roomAttachments WHERE messageId=?")
                .bind(&file.message_id)
                .fetch_optional(&mut *tx)
                .await?;
        let mut items: Vec<RoomAttachment> = match existing_json {
            Some(text) => serde_json::from_str(&text)?,
            None => Vec::new(),
        };
        if !items.iter().any(|item| item.id.as_deref() == Some(file_id)) {
            items.push(RoomAttachment {
                id: Some(file_id.to_owned()),
                name: file.safe_name,
                path: abs_path.to_owned(),
                image: is_image,
                deleted: false,
            });
            sqlx::query(
                "INSERT INTO roomAttachments(messageId,items) VALUES(?,?)
                 ON CONFLICT(messageId) DO UPDATE SET items=excluded.items",
            )
            .bind(&file.message_id)
            .bind(serde_json::to_string(&items)?)
            .execute(&mut *tx)
            .await?;
        }
        let not_ready: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM peerIncomingFiles
             WHERE source=? AND command=? AND state<>'ready'",
        )
        .bind(source)
        .bind(command)
        .fetch_one(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(not_ready == 0)
    }

    /// Transitions a waiting pending dispatch to `starting` and creates the
    /// `peerCommands` + `botAssignments` rows while reusing the existing room
    /// message. Returns `None` if another call already claimed or ended it.
    pub async fn promote_peer_pending_dispatch(
        &self,
        source: &str,
        command: &str,
        new: NewBotAssignment,
        now: DateTime<Utc>,
    ) -> Result<Option<BotAssignment>> {
        if new.bot_id != USER_ASSIGNMENTS {
            bail!("The assignment belongs to a Bot");
        }
        let mut tx = self.begin_write().await?;
        let row = sqlx::query("SELECT * FROM peerPendingDispatches WHERE source=? AND command=?")
            .bind(source)
            .bind(command)
            .fetch_optional(&mut *tx)
            .await?;
        let Some(row) = row else {
            return Ok(None);
        };
        let pending = pending_row(&row)?;
        if pending.state != "waiting" {
            return Ok(None);
        }
        let not_ready: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM peerIncomingFiles
             WHERE source=? AND command=? AND state<>'ready'",
        )
        .bind(source)
        .bind(command)
        .fetch_one(&mut *tx)
        .await?;
        ensure!(not_ready == 0, "Not all attachments are ready");
        refuse_busy_worktree(&mut tx, &new.workspace_id).await?;
        let at = format_timestamp(now);
        sqlx::query(
            "UPDATE peerPendingDispatches SET state='starting', updatedAt=?
             WHERE source=? AND command=? AND state='waiting'",
        )
        .bind(&at)
        .bind(source)
        .bind(command)
        .execute(&mut *tx)
        .await?;
        sqlx::query(
            "INSERT INTO peerCommands(source,command,body,assignment,day)
             VALUES(?,?,?,?,date('now'))",
        )
        .bind(source)
        .bind(command)
        .bind(&pending.body)
        .bind(&new.id)
        .execute(&mut *tx)
        .await?;
        RoomDeliveryEvent::PeerTaskStarts
            .change()
            .problem(None)
            .apply(&mut *tx, &pending.message_id)
            .await?;
        sqlx::query("UPDATE roomMessages SET targetKind=?, targetId=?, targetName=? WHERE id=?")
            .bind(to_column(super::room_store::RoomTargetKind::Assignment)?)
            .bind(&new.id)
            .bind(&new.profile_name)
            .bind(&pending.message_id)
            .execute(&mut *tx)
            .await?;
        begin_control(&mut tx, &new.id, &pending.body, now).await?;
        let created = insert_assignment(&mut tx, &new, now).await?;
        sqlx::query(
            "UPDATE peerPendingDispatches SET state='started', updatedAt=?
             WHERE source=? AND command=?",
        )
        .bind(&at)
        .bind(source)
        .bind(command)
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(Some(created))
    }

    /// Cancels or fails a pending dispatch without an Agent and marks its incoming file
    /// rows deleted so storage quota is released immediately.
    /// Returns the assignment ID (folder name under `peer-files`) if changed.
    pub async fn end_peer_pending_dispatch(
        &self,
        source: &str,
        command: &str,
        state: &str,
        problem: Option<&str>,
        now: DateTime<Utc>,
    ) -> Result<Option<(String, String)>> {
        ensure!(
            matches!(state, "cancelled" | "failed"),
            "Invalid pending state"
        );
        let mut tx = self.begin_write().await?;
        let row = sqlx::query(
            "SELECT assignmentId, messageId, state FROM peerPendingDispatches
             WHERE source=? AND command=?",
        )
        .bind(source)
        .bind(command)
        .fetch_optional(&mut *tx)
        .await?;
        let Some(row) = row else {
            return Ok(None);
        };
        let current: String = row.try_get("state")?;
        let assignment_id: String = row.try_get("assignmentId")?;
        let message_id: String = row.try_get("messageId")?;
        // A start that never opened a terminal takes its assignment back.
        let ended = current == "waiting"
            || current == "started"
                && !sqlx::query_scalar::<_, bool>(
                    "SELECT EXISTS(SELECT 1 FROM botAssignments WHERE id=?)",
                )
                .bind(&assignment_id)
                .fetch_one(&mut *tx)
                .await?;
        if !ended {
            return Ok(None);
        }
        let at = format_timestamp(now);
        sqlx::query(
            "UPDATE peerPendingDispatches SET state=?, problem=?, updatedAt=?
             WHERE source=? AND command=?",
        )
        .bind(state)
        .bind(problem)
        .bind(&at)
        .bind(source)
        .bind(command)
        .execute(&mut *tx)
        .await?;
        sqlx::query(
            "UPDATE peerIncomingFiles SET state='deleted', problem=?, updatedAt=?
             WHERE source=? AND command=?",
        )
        .bind(problem)
        .bind(&at)
        .bind(source)
        .bind(command)
        .execute(&mut *tx)
        .await?;
        let files: Vec<String> =
            sqlx::query_scalar("SELECT fileId FROM peerIncomingFiles WHERE source=? AND command=?")
                .bind(source)
                .bind(command)
                .fetch_all(&mut *tx)
                .await?;
        mark_files_removed(&mut tx, &message_id, &files.into_iter().collect()).await?;
        let event = if state == "cancelled" {
            RoomDeliveryEvent::PeerTaskCancelled
        } else {
            RoomDeliveryEvent::PeerTaskFailed
        };
        let told = problem.and_then(told_problem);
        event
            .change()
            .problem(told)
            .apply(&mut *tx, &message_id)
            .await?;
        tx.commit().await?;
        Ok(Some((assignment_id, message_id)))
    }

    /// Makes way for the same task again, after it was only ended because
    /// access was closed while its files were still on their way.
    pub async fn reopen_peer_pending_dispatch(&self, source: &str, command: &str) -> Result<()> {
        let mut tx = self.begin_write().await?;
        for statement in [
            "DELETE FROM peerIncomingFiles WHERE source=?1 AND command=?2 AND EXISTS(SELECT 1 FROM peerPendingDispatches WHERE source=?1 AND command=?2 AND state='cancelled' AND problem='access_closed')",
            "DELETE FROM peerPendingDispatches WHERE source=?1 AND command=?2 AND state='cancelled' AND problem='access_closed'",
        ] {
            sqlx::query(statement)
                .bind(source)
                .bind(command)
                .execute(&mut *tx)
                .await?;
        }
        tx.commit().await?;
        Ok(())
    }

    /// Tasks that got no Agent yet and still hold a place and space. Also a start
    /// that a Host which ended left behind. `None` means every account or source.
    pub async fn waiting_peer_work(
        &self,
        account: Option<&str>,
        runtime_id: Option<&str>,
    ) -> Result<Vec<WaitingPeerWork>> {
        let rows = sqlx::query(
            "SELECT * FROM peerPendingDispatches p
             WHERE state='waiting' OR (state='started'
                 AND NOT EXISTS(SELECT 1 FROM botAssignments WHERE id=p.assignmentId))
             ORDER BY createdAt, command",
        )
        .fetch_all(self.pool())
        .await?;
        let mut items = Vec::new();
        for row in &rows {
            let row = pending_row(row)?;
            let Ok((saved_account, saved_runtime, _)) =
                serde_json::from_str::<(String, String, String)>(&row.source)
            else {
                continue;
            };
            if account.is_some_and(|expected| saved_account != expected)
                || runtime_id.is_some_and(|id| saved_runtime != id)
            {
                continue;
            }
            let title = row.text.lines().next().unwrap_or_default();
            items.push(WaitingPeerWork {
                title: title.chars().take(80).collect(),
                source: row.source,
                assignment_id: row.assignment_id,
                command_id: row.command,
                runtime_id: saved_runtime,
                project_id: row.project_id,
                workspace_id: row.workspace_id,
            });
        }
        Ok(items)
    }

    /// Expires waiting dispatches older than their deadline and returns their
    /// assignment IDs for disk cleanup.
    pub async fn expire_peer_pending_dispatches(
        &self,
        now: DateTime<Utc>,
    ) -> Result<Vec<(String, String)>> {
        let cutoff = format_timestamp(now);
        let rows: Vec<(String, String)> = sqlx::query_as(
            "SELECT source, command FROM peerPendingDispatches
             WHERE state='waiting' AND expiresAt<=?",
        )
        .bind(&cutoff)
        .fetch_all(self.pool())
        .await?;
        let mut expired = Vec::new();
        for (source, command) in rows {
            if let Some(ended) = self
                .end_peer_pending_dispatch(
                    &source,
                    &command,
                    "failed",
                    Some("attachments_expired"),
                    now,
                )
                .await?
            {
                expired.push(ended);
            }
        }
        Ok(expired)
    }

    /// Finds assignment IDs whose incoming peer files have passed retention
    /// (7 days after the assignment ended, or 7 days after a failed/cancelled
    /// pending dispatch), marks their DB rows `deleted`, preserves filenames in
    /// `roomAttachments` with `deleted: true`, and returns assignment IDs to
    /// remove from disk.
    pub async fn prune_expired_peer_incoming_files(
        &self,
        retention_cutoff: DateTime<Utc>,
        now: DateTime<Utc>,
    ) -> Result<Vec<String>> {
        let cutoff = format_timestamp(retention_cutoff);
        let at = format_timestamp(now);
        let rows: Vec<(String, String, String)> = sqlx::query_as(
            "SELECT DISTINCT f.assignmentId, f.messageId, f.fileId
             FROM peerIncomingFiles f
             LEFT JOIN botAssignments a ON a.id = f.assignmentId
             LEFT JOIN peerPendingDispatches p ON p.source = f.source AND p.command = f.command
             WHERE f.state = 'ready' AND (
                 (a.id IS NOT NULL AND a.state IN ('accepted','stopped','failed','lost') AND COALESCE(a.endedAt, a.updatedAt) <= ?)
                 OR (a.id IS NULL AND p.state IN ('cancelled','failed') AND p.updatedAt <= ?)
             )",
        )
        .bind(&cutoff)
        .bind(&cutoff)
        .fetch_all(self.pool())
        .await?;
        if rows.is_empty() {
            return Ok(Vec::new());
        }
        let mut tx = self.begin_write().await?;
        let mut assignment_ids = Vec::new();
        let mut seen_assignments = std::collections::HashSet::new();
        let mut by_message: std::collections::HashMap<String, std::collections::HashSet<String>> =
            std::collections::HashMap::new();
        for (assignment_id, message_id, file_id) in rows {
            sqlx::query(
                "UPDATE peerIncomingFiles SET state='deleted', updatedAt=?
                 WHERE assignmentId=? AND fileId=?",
            )
            .bind(&at)
            .bind(&assignment_id)
            .bind(&file_id)
            .execute(&mut *tx)
            .await?;
            if seen_assignments.insert(assignment_id.clone()) {
                assignment_ids.push(assignment_id);
            }
            by_message.entry(message_id).or_default().insert(file_id);
        }
        for (message_id, deleted_ids) in by_message {
            mark_files_removed(&mut tx, &message_id, &deleted_ids).await?;
        }
        tx.commit().await?;
        Ok(assignment_ids)
    }

    pub async fn active_peer_file_assignment_ids(
        &self,
    ) -> Result<std::collections::HashSet<String>> {
        let rows: Vec<String> = sqlx::query_scalar(
            "SELECT DISTINCT assignmentId FROM peerIncomingFiles WHERE state IN ('receiving','ready')",
        )
        .fetch_all(self.pool())
        .await?;
        Ok(rows.into_iter().collect())
    }

    pub async fn remote_outgoing_files(&self, command: &str) -> Result<Vec<RemoteOutgoingFile>> {
        let rows =
            sqlx::query("SELECT * FROM remoteOutgoingFiles WHERE command=? ORDER BY slot, fileId")
                .bind(command)
                .fetch_all(self.pool())
                .await?;
        rows.iter().map(outgoing_row).collect()
    }

    /// By the work they belong to: those it was given out with, under its own
    /// ID, then those of its later messages, under theirs.
    pub async fn remote_outgoing_files_named(
        &self,
        commands: &[&str],
    ) -> Result<std::collections::HashMap<String, Vec<RemoteOutgoingFile>>> {
        if commands.is_empty() {
            return Ok(std::collections::HashMap::new());
        }
        let rows = sqlx::query(
            "SELECT f.*, coalesce(r.command, f.command) AS work
             FROM remoteOutgoingFiles f LEFT JOIN remoteMessages r ON r.id=f.command
             WHERE coalesce(r.command, f.command) IN (SELECT value FROM json_each(?))
             ORDER BY work, coalesce(r.sequence, 0), f.slot, f.fileId",
        )
        .bind(serde_json::to_string(commands)?)
        .fetch_all(self.pool())
        .await?;
        let mut grouped: std::collections::HashMap<String, Vec<RemoteOutgoingFile>> =
            std::collections::HashMap::new();
        for row in rows {
            let file = outgoing_row(&row)?;
            let work: String = row.try_get("work")?;
            grouped.entry(work).or_default().push(file);
        }
        Ok(grouped)
    }

    pub async fn update_remote_outgoing_file(
        &self,
        command: &str,
        file_id: &str,
        sent_bytes: u64,
        state: &str,
        problem: Option<&str>,
        now: DateTime<Utc>,
    ) -> Result<()> {
        ensure!(
            matches!(
                state,
                "pending" | "sending" | "sent" | "failed" | "cancelled"
            ),
            "Invalid outgoing file state"
        );
        sqlx::query(
            "UPDATE remoteOutgoingFiles
             SET sentBytes=?, state=?, problem=?, updatedAt=?
             WHERE command=? AND fileId=?",
        )
        .bind(i64::try_from(sent_bytes).context("sent bytes overflow")?)
        .bind(state)
        .bind(problem)
        .bind(format_timestamp(now))
        .bind(command)
        .bind(file_id)
        .execute(self.pool())
        .await?;
        Ok(())
    }

    pub async fn reset_remote_outgoing_files_for_retry(
        &self,
        command: &str,
        now: DateTime<Utc>,
    ) -> Result<()> {
        sqlx::query(
            "UPDATE remoteOutgoingFiles
             SET state='pending', problem=NULL, updatedAt=?
             WHERE command=? AND state='failed'",
        )
        .bind(format_timestamp(now))
        .bind(command)
        .execute(self.pool())
        .await?;
        Ok(())
    }
}

#[cfg(test)]
#[path = "peer_files_store_tests.rs"]
mod peer_files_store_tests;
