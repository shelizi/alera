//! A message for several Bots. The first one has the message everyone sees, and
//! each other Bot a copy of its own, so each is sent, answered and undone by
//! the same rules as any message.
use super::{
    room_store::{message, post, NewRoomMessage, RoomDelivery, RoomMessage, RoomTarget},
    room_undo_store::hold,
    RuntimeStore,
};
use anyhow::Result;
use chrono::{DateTime, Utc};
use sqlx::{Row, SqliteConnection};
use std::collections::HashMap;

/// A copy never stays without the message it belongs to.
pub(super) const ROOM_COPY_TABLES: &[&str] = &[
    "CREATE TABLE IF NOT EXISTS roomMessageCopies (
        messageId TEXT PRIMARY KEY REFERENCES roomMessages(id) ON DELETE CASCADE,
        originalId TEXT NOT NULL REFERENCES roomMessages(id) ON DELETE CASCADE
    );",
    "CREATE INDEX IF NOT EXISTS roomMessageCopyIdx ON roomMessageCopies(originalId);",
    "CREATE TRIGGER IF NOT EXISTS roomMessageCopyGone AFTER DELETE ON roomMessageCopies
        BEGIN DELETE FROM roomMessages WHERE id=OLD.messageId; END;",
    // What one answer is about besides its `replyTo`.
    "CREATE TABLE IF NOT EXISTS roomAlsoAnswered (
        messageId TEXT NOT NULL REFERENCES roomMessages(id) ON DELETE CASCADE,
        answeredId TEXT NOT NULL REFERENCES roomMessages(id) ON DELETE CASCADE,
        PRIMARY KEY(messageId,answeredId)
    ) WITHOUT ROWID;",
    "CREATE INDEX IF NOT EXISTS roomAlsoAnsweredIdx ON roomAlsoAnswered(answeredId);",
];

/// Runs in the transaction that stores the answer.
pub(super) async fn keep_also_answered(
    connection: &mut SqliteConnection,
    answer: &str,
    questions: &[String],
    quoted: Option<&str>,
) -> Result<()> {
    for id in questions.iter().filter(|id| Some(id.as_str()) != quoted) {
        sqlx::query("INSERT OR IGNORE INTO roomAlsoAnswered(messageId,answeredId) SELECT ?1,id FROM roomMessages WHERE id=?2")
            .bind(answer)
            .bind(id)
            .execute(&mut *connection)
            .await?;
    }
    Ok(())
}

/// Runs in the transaction that stores the message itself.
pub(super) async fn copy_for(
    connection: &mut SqliteConnection,
    new: &NewRoomMessage,
    others: &[RoomTarget],
    held: bool,
    now: DateTime<Utc>,
) -> Result<()> {
    for target in others {
        let copy = NewRoomMessage {
            id: uuid::Uuid::new_v4().to_string(),
            target: Some(target.clone()),
            ..new.clone()
        };
        post(connection, &copy, Some(RoomDelivery::Queued), now).await?;
        sqlx::query("INSERT INTO roomMessageCopies(messageId,originalId) VALUES(?,?)")
            .bind(&copy.id)
            .bind(&new.id)
            .execute(&mut *connection)
            .await?;
        if held {
            hold(connection, &copy.id, now).await?;
        }
    }
    Ok(())
}

impl RuntimeStore {
    /// The copies of each of these messages, in the order they were named.
    pub async fn room_copies(&self, ids: &[&str]) -> Result<HashMap<String, Vec<RoomMessage>>> {
        let mut found: HashMap<String, Vec<RoomMessage>> = HashMap::new();
        if ids.is_empty() {
            return Ok(found);
        }
        let rows = sqlx::query("SELECT m.*,c.originalId FROM roomMessageCopies c JOIN roomMessages m ON m.id=c.messageId WHERE c.originalId IN (SELECT value FROM json_each(?)) ORDER BY m.sequence")
            .bind(serde_json::to_string(ids)?)
            .fetch_all(self.pool())
            .await?;
        for row in &rows {
            let original = row.try_get("originalId")?;
            found.entry(original).or_default().push(message(row)?);
        }
        Ok(found)
    }

    /// The other messages that each of these answers, oldest first.
    pub async fn room_also_answered(&self, ids: &[&str]) -> Result<HashMap<String, Vec<String>>> {
        let mut found: HashMap<String, Vec<String>> = HashMap::new();
        if ids.is_empty() {
            return Ok(found);
        }
        let rows: Vec<(String, String)> = sqlx::query_as("SELECT a.messageId,a.answeredId FROM roomAlsoAnswered a JOIN roomMessages m ON m.id=a.answeredId WHERE a.messageId IN (SELECT value FROM json_each(?)) ORDER BY m.sequence")
            .bind(serde_json::to_string(ids)?)
            .fetch_all(self.pool())
            .await?;
        for (answer, answered) in rows {
            found.entry(answer).or_default().push(answered);
        }
        Ok(found)
    }

    /// The message everyone sees, for each of these that is a copy.
    pub async fn room_originals(&self, ids: &[&str]) -> Result<HashMap<String, String>> {
        if ids.is_empty() {
            return Ok(HashMap::new());
        }
        let rows: Vec<(String, String)> = sqlx::query_as("SELECT messageId,originalId FROM roomMessageCopies WHERE messageId IN (SELECT value FROM json_each(?))")
            .bind(serde_json::to_string(ids)?)
            .fetch_all(self.pool())
            .await?;
        Ok(rows.into_iter().collect())
    }
}

#[cfg(test)]
#[path = "room_copy_store_tests.rs"]
mod tests;
