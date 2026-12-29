//! Agents that were closed from the group chat. Their tab is kept, so the same
//! conversation can be opened again, and so is a question whether to close one.
use super::{
    bot_assignment_store::{assignment, find},
    room_question_store::RoomQuestion,
    room_store::RoomChat,
    store::{format_timestamp, tab_from_row},
    BotAssignment, RuntimeStore, WorkspaceTabRecord,
};
use anyhow::{bail, Context, Result};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use sqlx::{Row, SqliteConnection};
use std::collections::HashMap;

pub(super) const BOT_CLOSING_SCHEMA: &[&str] = &[
    "CREATE TABLE IF NOT EXISTS closedAssignmentTabs (
        assignmentId TEXT PRIMARY KEY REFERENCES botAssignments(id) ON DELETE CASCADE,
        tab TEXT NOT NULL,
        closedAt TEXT NOT NULL
    );",
    "CREATE TABLE IF NOT EXISTS roomCloseQuestions (
        messageId TEXT PRIMARY KEY REFERENCES roomMessages(id) ON DELETE CASCADE,
        agent TEXT NOT NULL
    );",
    super::resumed_assignment_store::ASSIGNMENT_CONVERSATION_TABLE,
    super::continued_assignment_store::ASSIGNMENT_CONTINUATION_TABLE,
];

/// The exact Terminal process a question is about, and what its Agent did.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ClosingAgent {
    pub workspace_id: String,
    pub tab_id: String,
    pub session_id: String,
    pub session_instance: u64,
    /// What it worked on, or None when it was idle.
    pub working_on: Option<String>,
}

/// The tabs that are about to be removed.
pub(super) enum LeavingTabs<'a> {
    One(&'a str),
    OfWorkspace(&'a str),
}

/// Keeps the tabs in which somebody's work was done, whoever closes them. Call
/// it in the transaction that removes them.
pub(super) async fn keep_tabs_of_work(
    tx: &mut SqliteConnection,
    leaving: LeavingTabs<'_>,
) -> Result<()> {
    let (condition, id) = match leaving {
        LeavingTabs::One(id) => ("t.id=?", id),
        LeavingTabs::OfWorkspace(id) => ("t.workspaceId=?", id),
    };
    let rows = sqlx::query(sqlx::AssertSqlSafe(format!(
        "SELECT a.id AS assignmentId,t.* FROM botAssignments a JOIN workspaceTabs t ON t.id=a.tabId AND t.workspaceId=a.workspaceId WHERE {condition}"
    )))
    .bind(id)
    .fetch_all(&mut *tx)
    .await?;
    let now = format_timestamp(Utc::now());
    for row in rows {
        let assignment: String = row.try_get("assignmentId")?;
        sqlx::query("INSERT INTO closedAssignmentTabs(assignmentId,tab,closedAt) VALUES(?,?,?) ON CONFLICT(assignmentId) DO UPDATE SET tab=excluded.tab,closedAt=excluded.closedAt")
            .bind(assignment)
            .bind(serde_json::to_string(&tab_from_row(row)?)?)
            .bind(&now)
            .execute(&mut *tx)
            .await?;
    }
    Ok(())
}

impl RuntimeStore {
    /// Everybody's work in one exact Terminal process, whatever its state.
    pub async fn bot_assignments_of_terminal(
        &self,
        session: &str,
        instance: u64,
    ) -> Result<Vec<BotAssignment>> {
        sqlx::query("SELECT * FROM botAssignments WHERE sessionId=? AND sessionInstance=? ORDER BY createdAt DESC,rowid DESC")
            .bind(session)
            .bind(instance as i64)
            .fetch_all(self.pool())
            .await?
            .iter()
            .map(assignment)
            .collect()
    }

    pub async fn closed_tabs(
        &self,
        assignments: &[&str],
    ) -> Result<HashMap<String, WorkspaceTabRecord>> {
        if assignments.is_empty() {
            return Ok(HashMap::new());
        }
        let rows: Vec<(String, String)> = sqlx::query_as("SELECT assignmentId,tab FROM closedAssignmentTabs WHERE assignmentId IN (SELECT value FROM json_each(?))")
            .bind(serde_json::to_string(assignments)?)
            .fetch_all(self.pool())
            .await?;
        rows.into_iter()
            .map(|(id, tab)| Ok((id, serde_json::from_str(&tab)?)))
            .collect()
    }

    /// The work goes on in the new process of the same tab. Its Agent is idle
    /// until somebody writes to it.
    pub async fn reopen_bot_assignment(
        &self,
        id: &str,
        session: &str,
        instance: u64,
        now: DateTime<Utc>,
    ) -> Result<BotAssignment> {
        let mut tx = self.pool().begin_with("BEGIN IMMEDIATE").await?;
        let changed = sqlx::query("UPDATE botAssignments SET sessionId=?,sessionInstance=?,state='stopped',conversationId=NULL,waitingSince=NULL,updatedAt=?,endedAt=? WHERE id=?")
            .bind(session)
            .bind(instance as i64)
            .bind(format_timestamp(now))
            .bind(format_timestamp(now))
            .bind(id)
            .execute(&mut *tx)
            .await?;
        if changed.rows_affected() != 1 {
            bail!("Assignment not found");
        }
        sqlx::query("DELETE FROM closedAssignmentTabs WHERE assignmentId=?")
            .bind(id)
            .execute(&mut *tx)
            .await?;
        let item = find(&mut tx, id).await?.context("Assignment not found")?;
        tx.commit().await?;
        Ok(item)
    }

    /// The same for accepted work, which only learns where its Agent runs now.
    /// What the Agent does next becomes work of its own.
    pub async fn reopen_accepted_assignment(
        &self,
        id: &str,
        session: &str,
        instance: u64,
    ) -> Result<BotAssignment> {
        let mut tx = self.pool().begin_with("BEGIN IMMEDIATE").await?;
        let changed = sqlx::query("UPDATE botAssignments SET sessionId=?,sessionInstance=?,conversationId=NULL WHERE id=? AND state='accepted'")
            .bind(session)
            .bind(instance as i64)
            .bind(id)
            .execute(&mut *tx)
            .await?;
        if changed.rows_affected() != 1 {
            bail!("Assignment not found");
        }
        sqlx::query("DELETE FROM closedAssignmentTabs WHERE assignmentId=?")
            .bind(id)
            .execute(&mut *tx)
            .await?;
        let item = find(&mut tx, id).await?.context("Assignment not found")?;
        tx.commit().await?;
        Ok(item)
    }

    /// Asks once about one process, however often the lead wants it closed.
    /// The flag is false when the question is there already.
    pub async fn ask_to_close(
        &self,
        chat: &RoomChat,
        bot_name: &str,
        item: &RoomQuestion,
        agent: &ClosingAgent,
        now: DateTime<Utc>,
    ) -> Result<(String, bool)> {
        let open: Option<String> = sqlx::query_scalar("SELECT q.messageId FROM roomCloseQuestions c JOIN roomQuestions q ON q.messageId=c.messageId WHERE q.closedAt IS NULL AND json_extract(c.agent,'$.sessionId')=? AND json_extract(c.agent,'$.sessionInstance')=? LIMIT 1")
            .bind(&agent.session_id)
            .bind(agent.session_instance as i64)
            .fetch_optional(self.pool())
            .await?;
        if let Some(open) = open {
            return Ok((open, false));
        }
        let id = self
            .ask_in_room(chat, bot_name, std::slice::from_ref(item), now)
            .await?;
        // A crash before this line leaves a question that only answers the Bot,
        // which cannot close anything itself.
        sqlx::query("INSERT INTO roomCloseQuestions(messageId,agent) VALUES(?,?)")
            .bind(&id)
            .bind(serde_json::to_string(agent)?)
            .execute(self.pool())
            .await?;
        // It is about that Agent, whatever the lead was asked before.
        sqlx::query("UPDATE roomMessages SET projectId=(SELECT projectId FROM workspaces WHERE id=?1),workspaceId=?1 WHERE id=?2 AND EXISTS(SELECT 1 FROM workspaces WHERE id=?1)")
            .bind(&agent.workspace_id)
            .bind(&id)
            .execute(self.pool())
            .await?;
        Ok((id, true))
    }

    pub async fn closing_agent(&self, question: &str) -> Result<Option<ClosingAgent>> {
        let found: Option<String> =
            sqlx::query_scalar("SELECT agent FROM roomCloseQuestions WHERE messageId=?")
                .bind(question)
                .fetch_optional(self.pool())
                .await?;
        Ok(found.map(|text| serde_json::from_str(&text)).transpose()?)
    }

    /// Nobody can answer it any more. False when it was not open.
    pub async fn close_room_question(&self, question: &str, now: DateTime<Utc>) -> Result<bool> {
        let closed = sqlx::query(
            "UPDATE roomQuestions SET closedAt=? WHERE messageId=? AND closedAt IS NULL",
        )
        .bind(format_timestamp(now))
        .bind(question)
        .execute(self.pool())
        .await?;
        Ok(closed.rows_affected() == 1)
    }
}
