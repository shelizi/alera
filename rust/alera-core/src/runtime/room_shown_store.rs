//! A worktree a Bot shows in the group chat, which an app offers to look at.
//! The message itself names it, so an app that knows no such button still says
//! which one was meant.
use super::{
    room_question_store::post_in_turn,
    room_store::{prune, RoomChat},
    RuntimeStore,
};
use anyhow::Result;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

pub(super) const SHOWN_WORKTREE_TABLE: &str = "CREATE TABLE IF NOT EXISTS shownWorktrees (
    messageId TEXT PRIMARY KEY REFERENCES roomMessages(id) ON DELETE CASCADE,
    worktree TEXT NOT NULL
);";

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ShownWorktree {
    pub project_id: String,
    pub workspace_id: String,
    pub workspace_instance_id: String,
    pub workspace_name: String,
}

impl RuntimeStore {
    /// Answers the message the Bot works on.
    pub async fn show_worktree_in_room(
        &self,
        chat: &RoomChat,
        bot_name: &str,
        text: &str,
        worktree: &ShownWorktree,
        now: DateTime<Utc>,
    ) -> Result<String> {
        let mut tx = self.pool().begin_with("BEGIN IMMEDIATE").await?;
        let (id, project) = post_in_turn(&mut tx, chat, bot_name, text, now).await?;
        sqlx::query("INSERT INTO shownWorktrees(messageId,worktree) VALUES(?,?)")
            .bind(&id)
            .bind(serde_json::to_string(worktree)?)
            .execute(&mut *tx)
            .await?;
        prune(&mut tx, project.as_deref()).await?;
        tx.commit().await?;
        Ok(id)
    }

    pub async fn shown_worktrees(&self, ids: &[&str]) -> Result<HashMap<String, ShownWorktree>> {
        if ids.is_empty() {
            return Ok(HashMap::new());
        }
        let rows: Vec<(String, String)> = sqlx::query_as("SELECT messageId,worktree FROM shownWorktrees WHERE messageId IN (SELECT value FROM json_each(?))")
            .bind(serde_json::to_string(ids)?)
            .fetch_all(self.pool())
            .await?;
        rows.into_iter()
            .map(|(id, worktree)| Ok((id, serde_json::from_str(&worktree)?)))
            .collect()
    }

    /// The last report of this work that says what it changed.
    pub async fn last_work_changes(&self, assignment: &str) -> Result<Option<String>> {
        Ok(sqlx::query_scalar("SELECT c.messageId FROM roomChanges c JOIN roomMessages m ON m.id=c.messageId WHERE m.assignmentId=? ORDER BY m.sequence DESC LIMIT 1")
            .bind(assignment)
            .fetch_optional(self.pool())
            .await?)
    }
}
