//! Files that came with a message of the group chat. The files stay where they
//! are; only their names and places are stored.
use super::RuntimeStore;
use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sqlx::SqliteConnection;
use std::collections::{HashMap, HashSet};

pub(super) const ROOM_ATTACHMENT_TABLE: &str = "CREATE TABLE IF NOT EXISTS roomAttachments (
    messageId TEXT PRIMARY KEY REFERENCES roomMessages(id) ON DELETE CASCADE,
    items TEXT NOT NULL
);";

pub(super) const ROOM_REPORT_PICTURE_TABLE: &str = "CREATE TABLE IF NOT EXISTS roomReportPictures (
    messageId TEXT NOT NULL REFERENCES roomMessages(id) ON DELETE CASCADE,
    attachmentId TEXT NOT NULL,
    sourcePath TEXT NOT NULL,
    PRIMARY KEY (messageId, attachmentId)
);";

/// In the form the history of a conversation has.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RoomAttachment {
    /// Set for an upload, a copied report picture, or a received peer file.
    pub id: Option<String>,
    pub name: String,
    pub path: String,
    pub image: bool,
    /// True after a received peer file passed its retention window and was removed.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub deleted: bool,
}

/// Normalizes a source path string for duplicate detection without touching disk.
pub fn comparable_source_path(raw: &str) -> String {
    if cfg!(windows) {
        raw.trim().replace('/', "\\").to_ascii_lowercase()
    } else {
        raw.trim().to_owned()
    }
}

/// Runs in the transaction that stores the message.
pub(super) async fn attach(
    connection: &mut SqliteConnection,
    message: &str,
    items: &[RoomAttachment],
) -> Result<()> {
    if !items.is_empty() {
        sqlx::query("INSERT INTO roomAttachments(messageId,items) VALUES(?,?)")
            .bind(message)
            .bind(serde_json::to_string(items)?)
            .execute(connection)
            .await?;
    }
    Ok(())
}

const REFERENCE_KEY: &str = "attachments.referenceKey";

impl RuntimeStore {
    /// The secret behind the references to files. It stays the same, so a
    /// client may keep what it read.
    pub async fn attachment_reference_key(&self) -> Result<String> {
        if let Some(key) = self.get_metadata(REFERENCE_KEY).await? {
            return Ok(key);
        }
        let [one, two] = [0; 2].map(|_| uuid::Uuid::new_v4().simple());
        sqlx::query("INSERT OR IGNORE INTO runtimeMetadata(key,value,updatedAt) VALUES(?,?,strftime('%Y-%m-%dT%H:%M:%fZ','now'))")
            .bind(REFERENCE_KEY)
            .bind(format!("{one}{two}"))
            .execute(self.pool())
            .await?;
        let key = self.get_metadata(REFERENCE_KEY).await?;
        key.context("The key for files is missing")
    }

    /// The files of each saved message of one conversation.
    pub async fn management_history_attachments(&self, session: &str) -> Result<Vec<Value>> {
        let rows: Vec<String> = sqlx::query_scalar("SELECT json_extract(eventJson,'$.attachments') FROM managementSessionHistory WHERE sessionId=? AND instr(eventJson,'\"attachments\"')>0 AND json_type(eventJson,'$.attachments')='array'")
            .bind(session)
            .fetch_all(self.pool())
            .await?;
        rows.iter()
            .map(|files| Ok(serde_json::from_str(files)?))
            .collect()
    }

    pub async fn room_attachments(
        &self,
        messages: &[&str],
    ) -> Result<HashMap<String, Vec<RoomAttachment>>> {
        if messages.is_empty() {
            return Ok(HashMap::new());
        }
        let rows: Vec<(String, String)> = sqlx::query_as("SELECT messageId,items FROM roomAttachments WHERE messageId IN (SELECT value FROM json_each(?))")
            .bind(serde_json::to_string(messages)?)
            .fetch_all(self.pool())
            .await?;
        rows.into_iter()
            .map(|(id, items)| Ok((id, serde_json::from_str(&items)?)))
            .collect()
    }

    pub async fn save_room_attachments(
        &self,
        message_id: &str,
        items: &[RoomAttachment],
    ) -> Result<()> {
        if items.is_empty() {
            return Ok(());
        }
        sqlx::query(
            "INSERT INTO roomAttachments(messageId,items) VALUES(?,?)
             ON CONFLICT(messageId) DO UPDATE SET items=excluded.items",
        )
        .bind(message_id)
        .bind(serde_json::to_string(items)?)
        .execute(self.pool())
        .await?;
        Ok(())
    }

    /// Records copied report pictures for a Bot or Worker message only.
    /// Returns the number of newly attached pictures and the attachment IDs
    /// that were actually stored (callers delete files for skipped entries).
    pub async fn attach_report_pictures(
        &self,
        message_id: &str,
        items: &[(RoomAttachment, Vec<String>)],
        max_per_message: usize,
    ) -> Result<HashSet<String>> {
        if items.is_empty() {
            return Ok(HashSet::new());
        }
        let mut tx = self.pool().begin_with("BEGIN IMMEDIATE").await?;
        let author: Option<String> =
            sqlx::query_scalar("SELECT author FROM roomMessages WHERE id=?")
                .bind(message_id)
                .fetch_optional(&mut *tx)
                .await?;
        if !matches!(author.as_deref(), Some("bot" | "worker")) {
            return Ok(HashSet::new());
        }
        let existing_json: Option<String> =
            sqlx::query_scalar("SELECT items FROM roomAttachments WHERE messageId=?")
                .bind(message_id)
                .fetch_optional(&mut *tx)
                .await?;
        let mut attachments: Vec<RoomAttachment> = match existing_json {
            Some(text) => serde_json::from_str(&text)?,
            None => Vec::new(),
        };
        let existing_rows: Vec<(String, String)> = sqlx::query_as(
            "SELECT attachmentId,sourcePath FROM roomReportPictures WHERE messageId=?",
        )
        .bind(message_id)
        .fetch_all(&mut *tx)
        .await?;
        let mut existing_ids: HashSet<String> =
            existing_rows.iter().map(|(id, _)| id.clone()).collect();
        let mut existing_sources: HashSet<String> =
            existing_rows.iter().map(|(_, path)| path.clone()).collect();
        let mut accepted = HashSet::new();
        for (attachment, sources) in items {
            if existing_ids.len() >= max_per_message {
                break;
            }
            let Some(id) = attachment.id.as_deref() else {
                continue;
            };
            if sources
                .iter()
                .any(|source| existing_sources.contains(source))
            {
                continue;
            }
            attachments.push(attachment.clone());
            existing_ids.insert(id.to_owned());
            for source in sources {
                existing_sources.insert(source.clone());
                sqlx::query(
                    "INSERT OR IGNORE INTO roomReportPictures(messageId,attachmentId,sourcePath) VALUES(?,?,?)",
                )
                .bind(message_id)
                .bind(id)
                .bind(source)
                .execute(&mut *tx)
                .await?;
            }
            accepted.insert(id.to_owned());
        }
        if !accepted.is_empty() {
            sqlx::query(
                "INSERT INTO roomAttachments(messageId,items) VALUES(?,?)
                 ON CONFLICT(messageId) DO UPDATE SET items=excluded.items",
            )
            .bind(message_id)
            .bind(serde_json::to_string(&attachments)?)
            .execute(&mut *tx)
            .await?;
        }
        tx.commit().await?;
        Ok(accepted)
    }

    pub async fn report_picture_sources(
        &self,
        messages: &[&str],
    ) -> Result<HashMap<String, HashSet<String>>> {
        if messages.is_empty() {
            return Ok(HashMap::new());
        }
        let rows: Vec<(String, String)> = sqlx::query_as(
            "SELECT messageId,sourcePath FROM roomReportPictures WHERE messageId IN (SELECT value FROM json_each(?))",
        )
        .bind(serde_json::to_string(messages)?)
        .fetch_all(self.pool())
        .await?;
        let mut out: HashMap<String, HashSet<String>> = HashMap::new();
        for (id, source) in rows {
            out.entry(id).or_default().insert(source);
        }
        Ok(out)
    }

    pub async fn report_picture_count(&self, message_id: &str) -> Result<usize> {
        let count: i64 = sqlx::query_scalar(
            "SELECT COUNT(DISTINCT attachmentId) FROM roomReportPictures WHERE messageId=?",
        )
        .bind(message_id)
        .fetch_one(self.pool())
        .await?;
        Ok(count.max(0) as usize)
    }

    /// Removes metadata rows whose messages are gone, and returns which of the
    /// given directory names still own live copied report pictures.
    pub async fn live_report_picture_message_ids(
        &self,
        message_ids: &[String],
    ) -> Result<HashSet<String>> {
        sqlx::query(
            "DELETE FROM roomReportPictures WHERE messageId NOT IN (SELECT id FROM roomMessages)",
        )
        .execute(self.pool())
        .await?;
        if message_ids.is_empty() {
            return Ok(HashSet::new());
        }
        let rows: Vec<String> = sqlx::query_scalar(
            "SELECT DISTINCT messageId FROM roomReportPictures
             WHERE messageId IN (SELECT value FROM json_each(?))
             AND messageId IN (SELECT id FROM roomMessages)",
        )
        .bind(serde_json::to_string(message_ids)?)
        .fetch_all(self.pool())
        .await?;
        Ok(rows.into_iter().collect())
    }

    pub async fn latest_worker_message_id(&self, assignment_id: &str) -> Result<Option<String>> {
        Ok(sqlx::query_scalar(
            "SELECT id FROM roomMessages WHERE assignmentId=? AND author='worker' ORDER BY sequence DESC LIMIT 1",
        )
        .bind(assignment_id)
        .fetch_optional(self.pool())
        .await?)
    }
}
