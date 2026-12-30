//! Finds earlier messages of the group chat, and keeps the ones the user
//! pinned. A pinned message is never cleared away.
use super::{
    room_store::{message, RoomAuthor, RoomMessage},
    store::format_timestamp,
    RuntimeStore,
};
use anyhow::{bail, Result};
use chrono::{DateTime, Utc};

pub const MAX_ROOM_PINS: usize = 20;
/// Tells an app this reason from any other.
pub const TOO_MANY_ROOM_PINS: &str = "Only 20 messages can be pinned. Unpin one first.";
const ROOM_SEARCH_FUZZY_KEY: &str = "settings.roomSearch.fuzzy";

pub(super) const ROOM_PIN_TABLE: &str = "CREATE TABLE IF NOT EXISTS roomPins (
    messageId TEXT PRIMARY KEY REFERENCES roomMessages(id) ON DELETE CASCADE,
    pinnedAt TEXT NOT NULL
);";

/// Everything that is set has to match.
#[derive(Clone, Debug, Default)]
pub struct RoomSearch {
    pub text: Option<String>,
    pub author: Option<RoomAuthor>,
    /// A Bot, or the assignment of a worker.
    pub author_id: Option<String>,
    /// The program of a worker, such as `codex`.
    pub agent_type: Option<String>,
    pub project: Option<String>,
    pub from: Option<DateTime<Utc>>,
    pub until: Option<DateTime<Utc>>,
    pub before: Option<i64>,
    pub limit: i64,
}

fn containing(text: &str) -> String {
    let mut pattern = String::from("%");
    for c in text.chars() {
        if matches!(c, '%' | '_' | '\\') {
            pattern.push('\\');
        }
        pattern.push(c);
    }
    pattern.push('%');
    pattern
}

impl RuntimeStore {
    /// The user's last room-search choice. Older metadata means disabled.
    pub async fn room_search_fuzzy(&self) -> Result<bool> {
        Ok(self
            .get_metadata(ROOM_SEARCH_FUZZY_KEY)
            .await?
            .as_deref()
            .and_then(|value| value.parse().ok())
            .unwrap_or(false))
    }

    pub async fn set_room_search_fuzzy(&self, enabled: bool) -> Result<()> {
        self.set_metadata(
            ROOM_SEARCH_FUZZY_KEY,
            if enabled { "true" } else { "false" },
        )
        .await
    }

    pub async fn latest_room_sequence(&self) -> Result<i64> {
        sqlx::query_scalar("SELECT COALESCE(MAX(sequence),0) FROM roomMessages")
            .fetch_one(self.pool())
            .await
            .map_err(Into::into)
    }

    /// A bounded fuzzy-search candidate page, before text ranking.
    pub async fn room_search_candidates(
        &self,
        search: &RoomSearch,
        snapshot: i64,
        exact_text: bool,
        limit: i64,
    ) -> Result<Vec<RoomMessage>> {
        let author = search.author.map(super::bot_wake_store::to_column);
        let query = if exact_text {
            sqlx::query("SELECT m.* FROM roomMessages m WHERE (?1 IS NULL OR m.text LIKE ?1 ESCAPE '\\') AND (?2 IS NULL OR m.author=?2) AND (?3 IS NULL OR m.authorId=?3) AND (?4 IS NULL OR EXISTS(SELECT 1 FROM botAssignments a WHERE a.id=m.authorId AND a.agentType=?4) OR EXISTS(SELECT 1 FROM roomRemoteWork w WHERE w.command=m.authorId AND w.agentType=?4)) AND (?5 IS NULL OR m.projectId=?5 OR IFNULL(m.assignmentId,m.id) IN (SELECT command FROM roomRemoteWork WHERE project=?5)) AND (?6 IS NULL OR m.createdAt>=?6) AND (?7 IS NULL OR m.createdAt<?7) AND m.sequence<=?8 AND m.id NOT IN (SELECT messageId FROM roomMessageCopies) ORDER BY m.sequence DESC LIMIT ?9")
                .bind(search.text.as_deref().map(containing))
                .bind(author.transpose()?)
                .bind(&search.author_id)
                .bind(&search.agent_type)
                .bind(&search.project)
                .bind(search.from.map(format_timestamp))
                .bind(search.until.map(format_timestamp))
                .bind(snapshot)
                .bind(limit)
                .fetch_all(self.pool())
                .await?
        } else {
            sqlx::query("SELECT m.* FROM roomMessages m WHERE (?1 IS NULL OR m.author=?1) AND (?2 IS NULL OR m.authorId=?2) AND (?3 IS NULL OR EXISTS(SELECT 1 FROM botAssignments a WHERE a.id=m.authorId AND a.agentType=?3) OR EXISTS(SELECT 1 FROM roomRemoteWork w WHERE w.command=m.authorId AND w.agentType=?3)) AND (?4 IS NULL OR m.projectId=?4 OR IFNULL(m.assignmentId,m.id) IN (SELECT command FROM roomRemoteWork WHERE project=?4)) AND (?5 IS NULL OR m.createdAt>=?5) AND (?6 IS NULL OR m.createdAt<?6) AND m.sequence<=?7 AND m.id NOT IN (SELECT messageId FROM roomMessageCopies) ORDER BY m.sequence DESC LIMIT ?8")
                .bind(author.transpose()?)
                .bind(&search.author_id)
                .bind(&search.agent_type)
                .bind(&search.project)
                .bind(search.from.map(format_timestamp))
                .bind(search.until.map(format_timestamp))
                .bind(snapshot)
                .bind(limit)
                .fetch_all(self.pool())
                .await?
        };
        let mut messages = query.iter().map(message).collect::<Result<Vec<_>>>()?;
        messages.reverse();
        Ok(messages)
    }

    /// The newest matches, oldest first like a page of messages.
    pub async fn search_room_messages(&self, search: &RoomSearch) -> Result<Vec<RoomMessage>> {
        let author = search.author.map(super::bot_wake_store::to_column);
        let mut found = sqlx::query("SELECT m.* FROM roomMessages m WHERE (?1 IS NULL OR m.text LIKE ?1 ESCAPE '\\') AND (?2 IS NULL OR m.author=?2) AND (?3 IS NULL OR m.authorId=?3) AND (?4 IS NULL OR EXISTS(SELECT 1 FROM botAssignments a WHERE a.id=m.authorId AND a.agentType=?4) OR EXISTS(SELECT 1 FROM roomRemoteWork w WHERE w.command=m.authorId AND w.agentType=?4)) AND (?5 IS NULL OR m.projectId=?5 OR IFNULL(m.assignmentId,m.id) IN (SELECT command FROM roomRemoteWork WHERE project=?5)) AND (?6 IS NULL OR m.createdAt>=?6) AND (?7 IS NULL OR m.createdAt<?7) AND (?8 IS NULL OR m.sequence<?8) AND m.id NOT IN (SELECT messageId FROM roomMessageCopies) ORDER BY m.sequence DESC LIMIT ?9")
            .bind(search.text.as_deref().map(containing))
            .bind(author.transpose()?)
            .bind(&search.author_id)
            .bind(&search.agent_type)
            .bind(&search.project)
            .bind(search.from.map(format_timestamp))
            .bind(search.until.map(format_timestamp))
            .bind(search.before)
            .bind(search.limit)
            .fetch_all(self.pool())
            .await?
            .iter()
            .map(message)
            .collect::<Result<Vec<_>>>()?;
        found.reverse();
        Ok(found)
    }

    /// Pinning again keeps the place. Only the user can call this.
    pub async fn pin_room_message(&self, id: &str, pinned: bool, now: DateTime<Utc>) -> Result<()> {
        if !pinned {
            sqlx::query("DELETE FROM roomPins WHERE messageId=?")
                .bind(id)
                .execute(self.pool())
                .await?;
            return Ok(());
        }
        let mut tx = self.pool().begin_with("BEGIN IMMEDIATE").await?;
        let known: Option<bool> = sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM roomPins p WHERE p.messageId=m.id) FROM roomMessages m WHERE m.id=?")
            .bind(id).fetch_optional(&mut *tx).await?;
        match known {
            None => bail!("Message not found."),
            Some(true) => return Ok(()),
            Some(false) => {}
        }
        let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM roomPins")
            .fetch_one(&mut *tx)
            .await?;
        if count >= MAX_ROOM_PINS as i64 {
            bail!(TOO_MANY_ROOM_PINS);
        }
        sqlx::query("INSERT INTO roomPins(messageId,pinnedAt) VALUES(?,?)")
            .bind(id)
            .bind(format_timestamp(now))
            .execute(&mut *tx)
            .await?;
        tx.commit().await?;
        Ok(())
    }

    /// Newest pin first.
    pub async fn room_pins(&self) -> Result<Vec<RoomMessage>> {
        sqlx::query("SELECT m.* FROM roomPins p JOIN roomMessages m ON m.id=p.messageId ORDER BY p.pinnedAt DESC,p.rowid DESC")
            .fetch_all(self.pool())
            .await?
            .iter()
            .map(message)
            .collect()
    }
}
