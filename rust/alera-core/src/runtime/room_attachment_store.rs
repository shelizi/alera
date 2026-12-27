//! Files that came with a message of the group chat. The files stay where they
//! are; only their names and places are stored.
use super::RuntimeStore;
use anyhow::Result;
use serde::{Deserialize, Serialize};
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

impl RuntimeStore {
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
