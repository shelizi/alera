//! Files that came with a message of the group chat. The files stay where they
//! are; only their names and places are stored.
use super::RuntimeStore;
use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sqlx::SqliteConnection;
use std::collections::HashMap;

pub(super) const ROOM_ATTACHMENT_TABLE: &str = "CREATE TABLE IF NOT EXISTS roomAttachments (
    messageId TEXT PRIMARY KEY REFERENCES roomMessages(id) ON DELETE CASCADE,
    items TEXT NOT NULL
);";

/// In the form the history of a conversation has.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RoomAttachment {
    /// Set for an upload.
    pub id: Option<String>,
    pub name: String,
    pub path: String,
    pub image: bool,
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
}
