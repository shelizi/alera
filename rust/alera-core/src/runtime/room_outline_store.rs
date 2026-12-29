//! What was said in the group chat since a Bot last got a message there. The
//! Bot reads one line of each, made by the Host without any request to a model.
use super::{
    room_store::{message, RoomMessage},
    store::format_timestamp,
    RuntimeStore,
};
use anyhow::Result;
use chrono::{DateTime, Utc};

/// Up to where the Bot of a chat was told.
pub(super) const ROOM_OUTLINE_TABLE: &str = "CREATE TABLE IF NOT EXISTS roomOutlineMarks (
    chatId TEXT PRIMARY KEY,
    sequence INTEGER NOT NULL
);";

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RoomOutline {
    /// The newest ones, oldest first.
    pub messages: Vec<RoomMessage>,
    /// Older ones that did not fit.
    pub earlier: i64,
    /// What to remember once the Bot has it.
    pub until: i64,
}

impl RuntimeStore {
    /// Leaves out what the Bot wrote or got itself, news of work it gave or
    /// got, which it is told of anyway, what an Agent says on its way, and what
    /// was taken back. A message that can still be undone, and all after it,
    /// waits for the next time.
    pub async fn room_outline(
        &self,
        bot: &str,
        chat: &str,
        without: &[&str],
        limit: i64,
        now: DateTime<Utc>,
    ) -> Result<RoomOutline> {
        let marked: Option<i64> =
            sqlx::query_scalar("SELECT sequence FROM roomOutlineMarks WHERE chatId=?")
                .bind(chat)
                .fetch_optional(self.pool())
                .await?;
        // A chat from before this was recorded begins at its last message.
        let after = match marked {
            Some(marked) => marked,
            None => sqlx::query_scalar::<_, Option<i64>>("SELECT MAX(sequence) FROM roomMessages WHERE chatId=? AND id NOT IN (SELECT value FROM json_each(?))")
                .bind(chat)
                .bind(serde_json::to_string(without)?)
                .fetch_one(self.pool())
                .await?
                .unwrap_or_default(),
        };
        let held: Option<i64> = sqlx::query_scalar("SELECT MIN(m.sequence) FROM roomHolds h JOIN roomMessages m ON m.id=h.messageId WHERE m.delivery='queued' AND h.until>?")
            .bind(format_timestamp(now))
            .fetch_one(self.pool())
            .await?;
        let newest: i64 = sqlx::query_scalar("SELECT COALESCE(MAX(sequence),0) FROM roomMessages")
            .fetch_one(self.pool())
            .await?;
        let until = held.map_or(newest, |held| held - 1).max(after);
        const LISTED: &str = "FROM roomMessages m WHERE m.sequence>?1 AND m.sequence<=?2
            AND m.id NOT IN (SELECT value FROM json_each(?3))
            AND m.id NOT IN (SELECT messageId FROM roomMessageCopies)
            AND NOT EXISTS(SELECT 1 FROM roomMessageCopies c JOIN roomMessages o ON o.id=c.messageId WHERE c.originalId=m.id AND (o.targetId IS ?4 OR o.id IN (SELECT value FROM json_each(?3))))
            AND NOT (m.author='bot' AND m.authorId IS ?4)
            AND NOT (m.targetKind IS 'bot' AND m.targetId IS ?4)
            AND (m.delivery IS NULL OR m.delivery<>'cancelled')
            AND m.id NOT IN (SELECT messageId FROM roomRecalls)
            AND (m.author<>'worker' OR m.event IS NOT NULL OR m.id IN (SELECT messageId FROM roomQuestions))
            AND NOT EXISTS(SELECT 1 FROM botAssignments a WHERE (a.id=m.assignmentId AND (a.botId=?4 OR a.workerBotId IS ?4)) OR (a.id=m.targetId AND m.targetKind='assignment' AND a.workerBotId IS ?4))";
        let without = serde_json::to_string(without)?;
        let count: i64 =
            sqlx::query_scalar(sqlx::AssertSqlSafe(format!("SELECT COUNT(*) {LISTED}")))
                .bind(after)
                .bind(until)
                .bind(&without)
                .bind(bot)
                .fetch_one(self.pool())
                .await?;
        let mut messages = sqlx::query(sqlx::AssertSqlSafe(format!(
            "SELECT m.* {LISTED} ORDER BY m.sequence DESC LIMIT ?5"
        )))
        .bind(after)
        .bind(until)
        .bind(&without)
        .bind(bot)
        .bind(limit)
        .fetch_all(self.pool())
        .await?
        .iter()
        .map(message)
        .collect::<Result<Vec<_>>>()?;
        messages.reverse();
        Ok(RoomOutline {
            earlier: count - messages.len() as i64,
            messages,
            until,
        })
    }

    /// Call once the Bot has the outline, and never before.
    pub async fn mark_room_outline(&self, chat: &str, until: i64) -> Result<()> {
        sqlx::query(
            "DELETE FROM roomOutlineMarks WHERE chatId NOT IN (SELECT chatId FROM roomChats)",
        )
        .execute(self.pool())
        .await?;
        sqlx::query("INSERT INTO roomOutlineMarks(chatId,sequence) VALUES(?,?) ON CONFLICT(chatId) DO UPDATE SET sequence=MAX(sequence,excluded.sequence)")
            .bind(chat)
            .bind(until)
            .execute(self.pool())
            .await?;
        Ok(())
    }
}
