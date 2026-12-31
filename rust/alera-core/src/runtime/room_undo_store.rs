//! Messages the user takes back: before they leave, while the Host still holds
//! them, or afterwards, by asking whoever got them to ignore them.
use super::room_delivery_states::RoomDeliveryEvent;
use super::{
    bot_wake_store::{from_column, to_column},
    room_store::{message, RoomDelivery, RoomMessage},
    store::{format_timestamp, parse_timestamp},
    RuntimeStore,
};
use anyhow::Result;
use chrono::{DateTime, TimeDelta, Utc};
use serde::{Serialize, Serializer};
use sqlx::{Row, SqliteConnection};
use std::collections::HashMap;

pub const ROOM_UNDO_SECONDS: i64 = 3;

pub(super) const ROOM_UNDO_TABLES: &[&str] = &[
    "CREATE TABLE IF NOT EXISTS roomHolds (
        messageId TEXT PRIMARY KEY REFERENCES roomMessages(id) ON DELETE CASCADE,
        until TEXT NOT NULL
    );",
    "CREATE TABLE IF NOT EXISTS roomRecalls (
        messageId TEXT PRIMARY KEY REFERENCES roomMessages(id) ON DELETE CASCADE,
        delivery TEXT NOT NULL,
        askedAt TEXT NOT NULL
    );",
];

/// How far the request to ignore a message came.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RoomRecall(pub RoomDelivery);

impl Serialize for RoomRecall {
    fn serialize<S: Serializer>(&self, to: S) -> Result<S::Ok, S::Error> {
        to.serialize_str(match self.0 {
            RoomDelivery::Queued | RoomDelivery::Sending => "requested",
            RoomDelivery::Delivered => "delivered",
            _ => "failed",
        })
    }
}

/// Runs in the transaction that stores the message.
pub(super) async fn hold(
    connection: &mut SqliteConnection,
    id: &str,
    now: DateTime<Utc>,
) -> Result<()> {
    sqlx::query("DELETE FROM roomHolds WHERE messageId NOT IN (SELECT id FROM roomMessages WHERE delivery='queued')")
        .execute(&mut *connection)
        .await?;
    sqlx::query("INSERT INTO roomHolds(messageId,until) VALUES(?,?)")
        .bind(id)
        .bind(format_timestamp(
            now + TimeDelta::seconds(ROOM_UNDO_SECONDS),
        ))
        .execute(connection)
        .await?;
    Ok(())
}

impl RuntimeStore {
    pub async fn set_room_undo(&self, enabled: bool) -> Result<()> {
        sqlx::query("INSERT INTO roomState(id,undoOff) VALUES(1,?) ON CONFLICT(id) DO UPDATE SET undoOff=excluded.undoOff")
            .bind(!enabled)
            .execute(self.pool())
            .await?;
        Ok(())
    }

    /// Messages that wait for a possible undo, and until when.
    pub async fn room_holds(&self, now: DateTime<Utc>) -> Result<HashMap<String, DateTime<Utc>>> {
        let rows: Vec<(String, String)> = sqlx::query_as("SELECT messageId,until FROM roomHolds JOIN roomMessages ON id=messageId WHERE delivery='queued'")
            .fetch_all(self.pool())
            .await?;
        // A clock that was set back must not hold a message for long.
        let last = now + TimeDelta::seconds(ROOM_UNDO_SECONDS);
        Ok(rows
            .into_iter()
            .map(|(id, until)| (id, parse_timestamp(&until)))
            .filter(|(_, until)| *until > now && *until <= last)
            .collect())
    }

    /// False when it was not held.
    pub async fn end_room_hold(&self, id: &str) -> Result<bool> {
        let ended = sqlx::query("DELETE FROM roomHolds WHERE messageId=?")
            .bind(id)
            .execute(self.pool())
            .await?;
        Ok(ended.rows_affected() == 1)
    }

    /// False when that was asked before.
    pub async fn ask_to_ignore(&self, id: &str, now: DateTime<Utc>) -> Result<bool> {
        let asked = sqlx::query("INSERT INTO roomRecalls(messageId,delivery,askedAt) VALUES(?,'queued',?) ON CONFLICT(messageId) DO NOTHING")
            .bind(id)
            .bind(format_timestamp(now))
            .execute(self.pool())
            .await?;
        Ok(asked.rows_affected() == 1)
    }

    /// The message never left, so nobody has to ignore it.
    pub async fn drop_room_recall(&self, id: &str) -> Result<()> {
        sqlx::query("DELETE FROM roomRecalls WHERE messageId=?")
            .bind(id)
            .execute(self.pool())
            .await?;
        Ok(())
    }

    /// False when it was in another state by then.
    pub async fn move_room_recall(
        &self,
        id: &str,
        from: RoomDelivery,
        to: RoomDelivery,
    ) -> Result<bool> {
        let moved =
            sqlx::query("UPDATE roomRecalls SET delivery=? WHERE messageId=? AND delivery=?")
                .bind(to_column(to)?)
                .bind(id)
                .bind(to_column(from)?)
                .execute(self.pool())
                .await?;
        Ok(moved.rows_affected() == 1)
    }

    /// The Bot works on the message again: it says what became of it.
    pub async fn wait_for_room_answer(&self, id: &str) -> Result<()> {
        let change = RoomDeliveryEvent::IgnoreSettled.change().problem(None);
        change.apply(self.pool(), id).await?;
        Ok(())
    }

    /// Recalls that did not reach anyone yet, oldest first.
    pub async fn open_room_recalls(&self) -> Result<Vec<(RoomMessage, RoomDelivery)>> {
        sqlx::query("SELECT m.*,r.delivery AS recall FROM roomRecalls r JOIN roomMessages m ON m.id=r.messageId WHERE r.delivery IN ('queued','sending') ORDER BY r.askedAt,m.sequence")
            .fetch_all(self.pool())
            .await?
            .iter()
            .map(|row| Ok((message(row)?, from_column(row.try_get("recall")?)?)))
            .collect()
    }

    pub async fn room_recalls(&self, messages: &[&str]) -> Result<HashMap<String, RoomRecall>> {
        let rows: Vec<(String, String)> = sqlx::query_as("SELECT messageId,delivery FROM roomRecalls WHERE messageId IN (SELECT value FROM json_each(?))")
            .bind(serde_json::to_string(messages)?)
            .fetch_all(self.pool())
            .await?;
        rows.into_iter()
            .map(|(id, delivery)| Ok((id, RoomRecall(from_column(delivery)?))))
            .collect()
    }
}
