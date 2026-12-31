//! What a worker was asked for, one entry per instruction. Only its Bot says
//! what is done, because a report is not proof. Also the messages a Bot sent
//! to its workers, and the order in which the waiting ones leave.
use super::{
    bot_wake_store::{from_column, to_column},
    room_store::{RoomAuthor, RoomDelivery, RoomMessage},
    store::{format_timestamp, parse_timestamp},
    RuntimeStore,
};
use anyhow::{bail, Result};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use sqlx::{Row, SqliteConnection};
use std::collections::HashMap;

/// Runs after the rooms were migrated, because it refers to their messages.
pub(super) const BOT_REQUIREMENT_SCHEMA: &[&str] = &[
    "CREATE TABLE IF NOT EXISTS botRequirements (
        id TEXT PRIMARY KEY,
        assignmentId TEXT NOT NULL REFERENCES botAssignments(id) ON DELETE CASCADE,
        position INTEGER NOT NULL,
        text TEXT NOT NULL,
        messageId TEXT,
        state TEXT NOT NULL,
        note TEXT,
        createdAt TEXT NOT NULL,
        updatedAt TEXT NOT NULL,
        UNIQUE(assignmentId,position)
    );",
    // Work from before requirements were kept. Someone already checked what
    // was accepted.
    "INSERT OR IGNORE INTO botRequirements(id,assignmentId,position,text,state,createdAt,updatedAt) SELECT id,id,0,task,CASE state WHEN 'accepted' THEN 'done' ELSE 'notStarted' END,createdAt,updatedAt FROM botAssignments;",
    // Waiting messages swap their places among themselves, so whatever else
    // waits for the same worker keeps its own.
    "CREATE TABLE IF NOT EXISTS roomMessageOrder (
        messageId TEXT PRIMARY KEY REFERENCES roomMessages(id) ON DELETE CASCADE,
        place INTEGER NOT NULL
    );",
];

const MAX_NOTE_CHARS: usize = 500;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum BotRequirementState {
    NotStarted,
    InProgress,
    Done,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BotRequirement {
    pub id: String,
    pub text: String,
    /// The message that added it. The task itself has none.
    pub message_id: Option<String>,
    /// Whether that message reached the worker, while it is still stored.
    pub delivery: Option<RoomDelivery>,
    /// Who wrote that message.
    pub author: Option<RoomAuthor>,
    /// The user asked the worker to ignore it.
    pub taken_back: bool,
    pub state: BotRequirementState,
    pub note: Option<String>,
    pub updated_at: DateTime<Utc>,
}

/// Entries whose message never reached the worker, or was taken back by the
/// user, count as `not_delivered`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BotProgress {
    pub total: i64,
    pub done: i64,
    pub in_progress: i64,
    pub not_started: i64,
    pub not_delivered: i64,
}

/// Runs in the transaction that stores what the worker is asked.
pub(super) async fn add_requirement(
    connection: &mut SqliteConnection,
    assignment: &str,
    text: &str,
    message: Option<&str>,
    now: DateTime<Utc>,
) -> Result<()> {
    let at = format_timestamp(now);
    sqlx::query("INSERT INTO botRequirements(id,assignmentId,position,text,messageId,state,createdAt,updatedAt) SELECT ?1,?2,COALESCE(MAX(r.position)+1,0),?3,?4,'notStarted',?5,?5 FROM botAssignments a LEFT JOIN botRequirements r ON r.assignmentId=a.id WHERE a.id=?2 GROUP BY a.id")
        .bind(message.unwrap_or(assignment)).bind(assignment).bind(text).bind(message).bind(at)
        .execute(connection).await?;
    Ok(())
}

impl RuntimeStore {
    /// In the order they were asked.
    pub async fn bot_requirements(&self, assignment: &str) -> Result<Vec<BotRequirement>> {
        sqlx::query("SELECT r.*,m.delivery,m.author,EXISTS(SELECT 1 FROM roomRecalls c WHERE c.messageId=m.id) AS takenBack FROM botRequirements r LEFT JOIN roomMessages m ON m.id=r.messageId WHERE r.assignmentId=? ORDER BY r.position")
            .bind(assignment)
            .fetch_all(self.pool())
            .await?
            .iter()
            .map(|row| {
                Ok(BotRequirement {
                    id: row.try_get("id")?,
                    text: row.try_get("text")?,
                    message_id: row.try_get("messageId")?,
                    delivery: row
                        .try_get::<Option<String>, _>("delivery")?
                        .map(from_column)
                        .transpose()?,
                    author: row
                        .try_get::<Option<String>, _>("author")?
                        .map(from_column)
                        .transpose()?,
                    taken_back: row.try_get("takenBack")?,
                    state: from_column(row.try_get("state")?)?,
                    note: row.try_get("note")?,
                    updated_at: parse_timestamp(&row.try_get::<String, _>("updatedAt")?),
                })
            })
            .collect()
    }

    /// For every assignment of a Bot at once.
    pub async fn bot_progress(&self, bot: &str) -> Result<HashMap<String, BotProgress>> {
        let rows = sqlx::query("SELECT r.assignmentId,CASE WHEN m.delivery IN ('failed','cancelled') OR EXISTS(SELECT 1 FROM roomRecalls c WHERE c.messageId=m.id) THEN 'notDelivered' ELSE r.state END AS state,COUNT(*) AS n FROM botRequirements r JOIN botAssignments a ON a.id=r.assignmentId LEFT JOIN roomMessages m ON m.id=r.messageId WHERE a.botId=? GROUP BY 1,2")
            .bind(bot)
            .fetch_all(self.pool())
            .await?;
        let mut all: HashMap<String, BotProgress> = HashMap::new();
        for row in rows {
            let progress = all.entry(row.try_get("assignmentId")?).or_default();
            let count: i64 = row.try_get("n")?;
            match row.try_get::<String, _>("state")?.as_str() {
                "notDelivered" => {
                    progress.not_delivered = count;
                    continue;
                }
                "done" => progress.done = count,
                "inProgress" => progress.in_progress = count,
                _ => progress.not_started = count,
            }
            progress.total += count;
        }
        Ok(all)
    }

    /// False when the assignment has no such requirement.
    pub async fn set_bot_requirement(
        &self,
        assignment: &str,
        id: &str,
        state: BotRequirementState,
        note: Option<&str>,
        now: DateTime<Utc>,
    ) -> Result<bool> {
        if note.is_some_and(|note| note.chars().count() > MAX_NOTE_CHARS) {
            bail!("A note may have {MAX_NOTE_CHARS} characters");
        }
        Ok(sqlx::query("UPDATE botRequirements SET state=?,note=COALESCE(?,note),updatedAt=? WHERE id=? AND assignmentId=?")
            .bind(to_column(state)?).bind(note).bind(format_timestamp(now)).bind(id).bind(assignment)
            .execute(self.pool()).await?.rows_affected() == 1)
    }

    /// What the user told a worker directly since its Bot last got a message
    /// about that work, oldest first.
    pub async fn user_messages_since_told(&self, assignment: &str) -> Result<Vec<RoomMessage>> {
        sqlx::query("SELECT * FROM roomMessages WHERE author='user' AND targetKind='assignment' AND targetId=?1 AND delivery NOT IN ('failed','cancelled') AND id NOT IN (SELECT messageId FROM roomRecalls) AND createdAt>COALESCE((SELECT MAX(sentAt) FROM botWakes WHERE assignmentId=?1 AND state='delivered'),'') ORDER BY sequence")
            .bind(assignment)
            .fetch_all(self.pool()).await?.iter().map(super::room_store::message).collect()
    }

    /// What a Bot sent to its workers: first what still waits, in the order
    /// it leaves, then the rest, newest first.
    pub async fn bot_sent_messages(
        &self,
        bot: &str,
        assignment: Option<&str>,
        limit: usize,
    ) -> Result<Vec<RoomMessage>> {
        // Few messages wait, so those are found by their state. `+` keeps an
        // index out that would read all of them.
        let of = match assignment {
            Some(_) => "author='bot' AND +authorId=?1 AND targetKind='assignment' AND targetId=?2",
            None => "author='bot' AND authorId=?1 AND targetKind='assignment' AND ?2 IS NULL",
        };
        sqlx::query(sqlx::AssertSqlSafe(format!(
            "SELECT m.* FROM roomMessages m LEFT JOIN roomMessageOrder o ON o.messageId=m.id WHERE m.sequence IN (
               SELECT sequence FROM roomMessages WHERE author='bot' AND +authorId=?1 AND +targetKind='assignment' AND (?2 IS NULL OR targetId=?2) AND delivery IN ('queued','sending')
               UNION SELECT * FROM (SELECT sequence FROM roomMessages WHERE {of} ORDER BY sequence DESC LIMIT ?3))
             ORDER BY m.delivery NOT IN ('queued','sending'),CASE WHEN m.delivery IN ('queued','sending') THEN COALESCE(o.place,m.sequence) ELSE -m.sequence END LIMIT ?3"
        )))
            .bind(bot).bind(assignment).bind(limit as i64)
            .fetch_all(self.pool()).await?.iter().map(super::room_store::message).collect()
    }

    /// The named messages take the places they hold now, in the given order.
    /// False, and nothing changed, when one of them no longer waits.
    pub async fn reorder_bot_messages(
        &self,
        bot: &str,
        assignment: &str,
        ids: &[String],
    ) -> Result<bool> {
        let mut tx = self.begin_write().await?;
        let mut places = Vec::new();
        for (at, id) in ids.iter().enumerate() {
            if ids[..at].contains(id) {
                bail!("A message is named twice");
            }
            let place: Option<i64> = sqlx::query_scalar("SELECT COALESCE(o.place,m.sequence) FROM roomMessages m LEFT JOIN roomMessageOrder o ON o.messageId=m.id WHERE m.id=? AND m.author='bot' AND m.authorId=? AND m.targetKind='assignment' AND m.targetId=? AND m.delivery='queued'")
                .bind(id).bind(bot).bind(assignment).fetch_optional(&mut *tx).await?;
            let Some(place) = place else {
                return Ok(false);
            };
            places.push(place);
        }
        places.sort_unstable();
        for (id, place) in ids.iter().zip(places) {
            sqlx::query("INSERT INTO roomMessageOrder(messageId,place) VALUES(?,?) ON CONFLICT(messageId) DO UPDATE SET place=excluded.place")
                .bind(id).bind(place).execute(&mut *tx).await?;
        }
        tx.commit().await?;
        Ok(true)
    }
}

#[cfg(test)]
#[path = "bot_requirement_store_tests.rs"]
mod bot_requirement_store_tests;
