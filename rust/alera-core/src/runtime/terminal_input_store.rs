//! What the user did in the Terminal of work a Bot follows: words they typed
//! to its Agent, or an answer to what its screen asked. The Bot is told once,
//! and a card that waited for it is closed. Neither is a yes to anything else.
use super::{
    bot_assignment_models::BotAssignment,
    bot_assignment_store::find,
    bot_requirement_store::add_requirement,
    bot_wake_store::{enqueue_once, to_column, BotWakeCause},
    room_question_end_store::{RoomQuestionEnd, RoomQuestionEnded},
    room_store::{find as find_message, RoomDelivery, RoomMessage},
    store::format_timestamp,
    RuntimeStore,
};
use anyhow::{Context, Result};
use chrono::{DateTime, Utc};
use sqlx::SqliteConnection;

const MAX_SHOWN_CHARS: usize = 500;

impl RuntimeStore {
    /// Stored like a message of the user to this work, so it is a requirement
    /// of theirs, and it reached the worker already.
    pub async fn record_typed_words(
        &self,
        assignment: &str,
        words: &str,
        now: DateTime<Utc>,
    ) -> Result<RoomMessage> {
        let mut tx = self.begin_write().await?;
        let item = find(&mut tx, assignment)
            .await?
            .context("Assignment not found")?;
        let id = uuid::Uuid::new_v4().to_string();
        sqlx::query("INSERT INTO roomMessages(id,projectId,workspaceId,author,authorName,text,targetKind,targetId,targetName,delivery,createdAt) VALUES(?1,(SELECT id FROM projects WHERE id=?2),NULLIF(?3,''),'user','You',?4,'assignment',?5,?6,?7,?8)")
            .bind(&id).bind(&item.project_id).bind(&item.workspace_id).bind(words)
            .bind(&item.id).bind(&item.profile_name)
            .bind(to_column(RoomDelivery::Delivered)?).bind(format_timestamp(now))
            .execute(&mut *tx).await?;
        // A turn after accepted work begins as new work with these words as
        // its task. That requirement is theirs; there is no second one.
        let task = sqlx::query("UPDATE botRequirements SET messageId=?1 WHERE assignmentId=?2 AND id=?2 AND messageId IS NULL AND trim(text)=trim(?3) AND (SELECT COUNT(*) FROM botRequirements WHERE assignmentId=?2)=1 AND EXISTS(SELECT 1 FROM assignmentContinuations WHERE assignmentId=?2)")
            .bind(&id).bind(&item.id).bind(words)
            .execute(&mut *tx).await?;
        if task.rows_affected() == 0 {
            add_requirement(&mut tx, &item.id, words, Some(&id), now).await?;
        }
        let shown: String = words.chars().take(MAX_SHOWN_CHARS).collect();
        close_waiting_cards(&mut tx, &item.id, Some(shown), now).await?;
        enqueue_once(&mut tx, &item, BotWakeCause::UserTyped, now).await?;
        let stored = find_message(&mut tx, &id)
            .await?
            .context("Room message was not stored")?;
        tx.commit().await?;
        Ok(stored)
    }

    /// The user pressed a key that answers what the screen of the Agent asked.
    /// Which answer it was is not known.
    pub async fn record_terminal_answer(
        &self,
        item: &BotAssignment,
        now: DateTime<Utc>,
    ) -> Result<()> {
        let mut tx = self.begin_write().await?;
        close_waiting_cards(&mut tx, &item.id, None, now).await?;
        enqueue_once(&mut tx, item, BotWakeCause::TerminalAnswered, now).await?;
        tx.commit().await?;
        Ok(())
    }

    /// Nothing of it is taken as said or allowed by the user: no requirement,
    /// no message, and cards stay open.
    pub async fn record_unconfirmed_input(
        &self,
        item: &BotAssignment,
        now: DateTime<Utc>,
    ) -> Result<()> {
        let mut tx = self.begin_write().await?;
        enqueue_once(&mut tx, item, BotWakeCause::UnconfirmedInput, now).await?;
        tx.commit().await?;
        Ok(())
    }

    /// The card `question` waits for input in the Terminal of `assignment`.
    pub async fn set_question_waits_for(&self, question: &str, assignment: &str) -> Result<()> {
        sqlx::query("UPDATE roomQuestions SET waitsFor=? WHERE messageId=?")
            .bind(assignment)
            .bind(question)
            .execute(self.pool())
            .await?;
        Ok(())
    }
}

/// Work that went on under a new ID is still what the card named.
async fn close_waiting_cards(
    connection: &mut SqliteConnection,
    assignment: &str,
    words: Option<String>,
    now: DateTime<Utc>,
) -> Result<()> {
    let ended = RoomQuestionEnded {
        how: RoomQuestionEnd::Terminal,
        reason: words,
        by: None,
    };
    sqlx::query("WITH RECURSIVE same(id) AS (SELECT ?3 UNION SELECT previousId FROM assignmentContinuations JOIN same ON assignmentId=same.id) UPDATE roomQuestions SET closedAt=?1,ended=?2 WHERE closedAt IS NULL AND waitsFor IN (SELECT id FROM same)")
        .bind(format_timestamp(now))
        .bind(serde_json::to_string(&ended)?)
        .bind(assignment)
        .execute(connection)
        .await?;
    Ok(())
}

#[cfg(test)]
#[path = "terminal_input_store_tests.rs"]
mod terminal_input_store_tests;
