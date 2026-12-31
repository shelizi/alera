//! A conversation the user had handed over to the lead of the group chat. The
//! message itself says all of it in words, so an app that knows no such card
//! can still be read. The row beside it is also what lets the lead read that
//! one conversation, and no other.
use super::{
    bot_wake_store::to_column,
    room_store::{find, prune, shorten, RoomDelivery, RoomMessage, RoomTarget, RoomTargetKind},
    store::format_timestamp,
    RuntimeStore,
};
use crate::management_acp::ManagementProvider;
use anyhow::{Context, Result};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

/// One turn hands over once, however often its Agent asks for it.
pub(super) const ROOM_HANDOFF_TABLE: &str = "CREATE TABLE IF NOT EXISTS roomHandoffs (
    messageId TEXT PRIMARY KEY REFERENCES roomMessages(id) ON DELETE CASCADE,
    sessionId TEXT NOT NULL,
    turnId TEXT NOT NULL,
    handoff TEXT NOT NULL,
    UNIQUE(sessionId,turnId)
);";

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RoomHandoff {
    pub management_session_id: String,
    pub title: String,
    pub provider: ManagementProvider,
    /// None for a conversation without a Bot.
    pub bot_name: Option<String>,
    pub project_name: Option<String>,
    pub workspace_name: Option<String>,
    /// What the user wrote there last, oldest first, as Alera stored it.
    pub user_words: Vec<String>,
    /// Written by the Agent of that conversation. Nobody checked it.
    pub summary: String,
}

/// The message in the group chat, and whether it was there before.
pub struct HandedOver {
    pub message: RoomMessage,
    pub known: bool,
}

impl RuntimeStore {
    /// None when this Bot does not lead any more.
    #[allow(clippy::too_many_arguments)]
    pub async fn hand_to_lead(
        &self,
        handoff: &RoomHandoff,
        turn: &str,
        text: &str,
        lead: &RoomTarget,
        project_id: Option<&str>,
        workspace_id: Option<&str>,
        now: DateTime<Utc>,
    ) -> Result<Option<HandedOver>> {
        let mut tx = self.pool().begin_with("BEGIN IMMEDIATE").await?;
        let known: Option<String> =
            sqlx::query_scalar("SELECT messageId FROM roomHandoffs WHERE sessionId=? AND turnId=?")
                .bind(&handoff.management_session_id)
                .bind(turn)
                .fetch_optional(&mut *tx)
                .await?;
        if let Some(id) = known {
            let message = find(&mut tx, &id).await?;
            let message = message.context("The message of the handoff is gone")?;
            return Ok(Some(HandedOver {
                message,
                known: true,
            }));
        }
        let leads: Option<String> =
            sqlx::query_scalar("SELECT leadBotId FROM roomState WHERE id=1")
                .fetch_optional(&mut *tx)
                .await?
                .flatten();
        if leads.as_ref() != Some(&lead.id) {
            return Ok(None);
        }
        let id = uuid::Uuid::new_v4().to_string();
        let from = handoff.bot_name.as_ref().unwrap_or(&handoff.title);
        // Without an author ID, an answer of the user goes to the lead and not
        // back to where this came from.
        sqlx::query("INSERT INTO roomMessages(id,projectId,workspaceId,author,authorName,text,targetKind,targetId,targetName,delivery,createdAt) VALUES(?,?,?,'bot',?,?,?,?,?,?,?)")
            .bind(&id)
            .bind(project_id)
            .bind(workspace_id)
            .bind(from)
            .bind(shorten(text))
            .bind(to_column(RoomTargetKind::Bot)?)
            .bind(&lead.id)
            .bind(&lead.name)
            .bind(to_column(RoomDelivery::Queued)?)
            .bind(format_timestamp(now))
            .execute(&mut *tx)
            .await?;
        sqlx::query("INSERT INTO roomHandoffs(messageId,sessionId,turnId,handoff) VALUES(?,?,?,?)")
            .bind(&id)
            .bind(&handoff.management_session_id)
            .bind(turn)
            .bind(serde_json::to_string(handoff)?)
            .execute(&mut *tx)
            .await?;
        prune(&mut tx, project_id).await?;
        let message = find(&mut tx, &id).await?;
        let message = message.context("The message of the handoff was not stored")?;
        tx.commit().await?;
        Ok(Some(HandedOver {
            message,
            known: false,
        }))
    }

    pub async fn room_handoffs(&self, ids: &[&str]) -> Result<HashMap<String, RoomHandoff>> {
        if ids.is_empty() {
            return Ok(HashMap::new());
        }
        let rows: Vec<(String, String)> = sqlx::query_as("SELECT messageId,handoff FROM roomHandoffs WHERE messageId IN (SELECT value FROM json_each(?))")
            .bind(serde_json::to_string(ids)?)
            .fetch_all(self.pool())
            .await?;
        rows.into_iter()
            .map(|(id, handoff)| Ok((id, serde_json::from_str(&handoff)?)))
            .collect()
    }
}

#[cfg(test)]
#[path = "room_handoff_store_tests.rs"]
mod tests;
