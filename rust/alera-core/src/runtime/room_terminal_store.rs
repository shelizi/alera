//! A Terminal a Bot shows in the group chat, which an app opens at one press.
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

pub(super) const ROOM_TERMINAL_TABLE: &str = "CREATE TABLE IF NOT EXISTS roomTerminals (
    messageId TEXT PRIMARY KEY REFERENCES roomMessages(id) ON DELETE CASCADE,
    terminal TEXT NOT NULL
);";

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RoomTerminal {
    pub project_id: String,
    pub workspace_id: String,
    pub workspace_instance_id: String,
    pub workspace_name: String,
    pub tab_id: String,
    pub title: String,
}

impl RuntimeStore {
    /// Answers the message the Bot works on, so the app it was written in knows
    /// that it was asked here.
    pub async fn show_terminal_in_room(
        &self,
        chat: &RoomChat,
        bot_name: &str,
        terminal: &RoomTerminal,
        now: DateTime<Utc>,
    ) -> Result<String> {
        let mut tx = self.pool().begin_with("BEGIN IMMEDIATE").await?;
        let text = [&terminal.title, &terminal.workspace_name]
            .into_iter()
            .filter(|part| !part.trim().is_empty())
            .map(|part| part.trim())
            .collect::<Vec<_>>()
            .join(" · ");
        let (id, project) = post_in_turn(&mut tx, chat, bot_name, &text, now).await?;
        sqlx::query("INSERT INTO roomTerminals(messageId,terminal) VALUES(?,?)")
            .bind(&id)
            .bind(serde_json::to_string(terminal)?)
            .execute(&mut *tx)
            .await?;
        prune(&mut tx, project.as_deref()).await?;
        tx.commit().await?;
        Ok(id)
    }

    pub async fn room_terminals(&self, ids: &[&str]) -> Result<HashMap<String, RoomTerminal>> {
        if ids.is_empty() {
            return Ok(HashMap::new());
        }
        let rows: Vec<(String, String)> = sqlx::query_as("SELECT messageId,terminal FROM roomTerminals WHERE messageId IN (SELECT value FROM json_each(?))")
            .bind(serde_json::to_string(ids)?)
            .fetch_all(self.pool())
            .await?;
        rows.into_iter()
            .map(|(id, terminal)| Ok((id, serde_json::from_str(&terminal)?)))
            .collect()
    }
}
