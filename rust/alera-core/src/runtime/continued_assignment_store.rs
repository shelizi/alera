//! Work that went on after it was accepted. What was accepted stays as it is.
//! A further turn becomes an assignment of its own, so it is told, checked and
//! instructed like any other.
use super::{
    background_work_store::HeldTurn,
    bot_assignment_models::{
        BotAssignment, BotAssignmentState, NewBotAssignment, USER_ASSIGNMENTS,
    },
    bot_assignment_store::{excerpt, find, insert},
    bot_wake_store::{enqueue, to_column, BotWakeCause},
    room_store::{post_assignment_event, post_progress},
    store::format_timestamp,
    RuntimeStore,
};
use anyhow::{Context, Result};
use chrono::{DateTime, Utc};
use std::collections::HashMap;

pub(super) const ASSIGNMENT_CONTINUATION_TABLE: &str =
    "CREATE TABLE IF NOT EXISTS assignmentContinuations (
    assignmentId TEXT PRIMARY KEY REFERENCES botAssignments(id) ON DELETE CASCADE,
    previousId TEXT NOT NULL UNIQUE
);";

impl RuntimeStore {
    /// Records the first turn that ended after `previous` was accepted,
    /// together with the wake and the message that tell of it. None when it is
    /// not accepted any more or went on already, so no turn is told twice.
    /// With `held` its work still goes on, so the turn is only a step of it.
    pub async fn continue_accepted_assignment(
        &self,
        previous: &str,
        asked: Option<&str>,
        report: Option<&str>,
        held: Option<HeldTurn<'_>>,
        now: DateTime<Utc>,
    ) -> Result<Option<BotAssignment>> {
        let mut tx = self.pool().begin_with("BEGIN IMMEDIATE").await?;
        let Some(old) = find(&mut tx, previous)
            .await?
            .filter(|old| old.state == BotAssignmentState::Accepted)
        else {
            return Ok(None);
        };
        let known: i64 = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM assignmentContinuations WHERE previousId=?)",
        )
        .bind(previous)
        .fetch_one(&mut *tx)
        .await?;
        if known != 0 {
            return Ok(None);
        }
        let task = asked
            .map(str::trim)
            .filter(|asked| !asked.is_empty())
            .unwrap_or(&old.title);
        let id = uuid::Uuid::new_v4().to_string();
        let new = NewBotAssignment {
            id: id.clone(),
            bot_id: old.bot_id.clone(),
            chat_id: old.chat_id.clone(),
            title: Some(old.title.clone()),
            task: excerpt(task).0,
            project_id: old.project_id.clone(),
            workspace_id: old.workspace_id.clone(),
            workspace_instance_id: old.workspace_instance_id.clone(),
            workspace_name: old.workspace_name.clone(),
            profile_id: old.profile_id.clone(),
            profile_name: old.profile_name.clone(),
            agent_type: old.agent_type.clone(),
        };
        insert(&mut tx, &new, now).await?;
        let words = report.unwrap_or_default();
        let (report, truncated) = excerpt(words);
        let at = format_timestamp(now);
        sqlx::query("UPDATE botAssignments SET tabId=?,sessionId=?,sessionInstance=?,conversationId=?,state=?,turnSequence=?,report=?,reportTruncated=?,reportedAt=?,background=?,backgroundUntil=?,untold=? WHERE id=?")
            .bind(&old.tab_id).bind(&old.session_id)
            .bind(old.session_instance.map(|value| value as i64)).bind(&old.conversation_id)
            .bind(to_column(if held.is_some() { BotAssignmentState::Running } else { BotAssignmentState::Reported })?)
            .bind(i64::from(held.is_none()))
            .bind(Some(report).filter(|text| !text.is_empty())).bind(truncated)
            .bind(held.is_none().then_some(&at))
            .bind(held.map(|held| serde_json::to_string(held.tasks)).transpose()?)
            .bind(held.map(|held| format_timestamp(held.until))).bind(held.is_some()).bind(&id)
            .execute(&mut *tx).await?;
        for statement in [
            "INSERT INTO assignmentContinuations(assignmentId,previousId) VALUES(?1,?2)",
            "INSERT INTO assignmentConversations(assignmentId,nativeId) SELECT ?1,nativeId FROM assignmentConversations WHERE assignmentId=?2",
            "UPDATE workBaselines SET assignmentId=?1 WHERE assignmentId=?2",
            // It is the same place in the same chain.
            "UPDATE botAssignments SET (originBotId,rootId,parentId,depth,originHostId,hostId)=(SELECT originBotId,rootId,parentId,depth,originHostId,hostId FROM botAssignments WHERE id=?2) WHERE id=?1",
        ] {
            sqlx::query(statement).bind(&id).bind(previous).execute(&mut *tx).await?;
        }
        let item = find(&mut tx, &id).await?.context("Assignment not found")?;
        if let Some(held) = held {
            post_progress(&mut tx, &item, previous, words, held.waiting, now).await?;
        } else {
            if item.bot_id != USER_ASSIGNMENTS {
                enqueue(&mut tx, &item, BotWakeCause::Reported, now).await?;
            }
            post_assignment_event(&mut tx, &item, BotAssignmentState::Running, now).await?;
        }
        tx.commit().await?;
        Ok(Some(item))
    }

    /// The accepted work each of these goes on with.
    pub async fn continued_assignments(&self, ids: &[&str]) -> Result<HashMap<String, String>> {
        if ids.is_empty() {
            return Ok(HashMap::new());
        }
        let rows: Vec<(String, String)> = sqlx::query_as("SELECT assignmentId,previousId FROM assignmentContinuations WHERE assignmentId IN (SELECT value FROM json_each(?))")
            .bind(serde_json::to_string(ids)?)
            .fetch_all(self.pool())
            .await?;
        Ok(rows.into_iter().collect())
    }
}
