//! Work that went on after it was accepted. What was accepted stays as it is.
//! A further turn becomes an assignment of its own, so it is told, checked and
//! instructed like any other.
use super::{
    background_work_store::HeldTurn,
    bot_assignment_models::{
        BotAssignment, BotAssignmentState, NewBotAssignment, USER_ASSIGNMENTS,
    },
    bot_assignment_report_store::save_report,
    bot_assignment_store::{excerpt, find, insert},
    bot_wake_store::{enqueue, to_column, BotWakeCause},
    continued_title::continued_title,
    room_store::{post_assignment_event, post_progress, Unanswered},
    store::format_timestamp,
    work_usage_store::begin_turn,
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

/// How far the first turn after an acceptance is when it is recorded.
#[derive(Clone, Copy, Debug)]
pub enum ContinuedTurn<'a> {
    /// It has just begun. That is shown and told to nobody. The messages with
    /// these IDs were read in a turn before it.
    Begun(&'a [String]),
    /// It ended while its work still goes on, so it is only a step.
    Held(Option<&'a str>, HeldTurn<'a>),
    /// It ended and nobody saw it begin.
    Ended(Option<&'a str>),
    /// Nothing of it was seen, but a message was sent and the Agent finished
    /// afterwards. The report answers the messages except these IDs.
    Missed(&'a str, &'a [String]),
}

impl RuntimeStore {
    /// Records the first turn after `previous` was accepted, together with
    /// the wake and the message that tell of it. None when it is not accepted
    /// any more or went on already, so no turn is told twice.
    pub async fn continue_accepted_assignment(
        &self,
        previous: &str,
        asked: Option<&str>,
        turn: ContinuedTurn<'_>,
        now: DateTime<Utc>,
    ) -> Result<Option<BotAssignment>> {
        let mut tx = self.begin_write().await?;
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
            title: Some(continued_title(task).unwrap_or_else(|| old.title.clone())),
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
        let (report, held, ended) = match turn {
            ContinuedTurn::Begun(_) => (None, None, false),
            ContinuedTurn::Held(report, held) => (report, Some(held), false),
            ContinuedTurn::Ended(report) => (report, None, true),
            ContinuedTurn::Missed(report, _) => (Some(report), None, true),
        };
        let words = report.unwrap_or_default();
        let (report, truncated) = excerpt(words);
        if held.is_some() || ended {
            save_report(&mut tx, &id, 1, words, now).await?;
        }
        let at = format_timestamp(now);
        sqlx::query("UPDATE botAssignments SET tabId=?,sessionId=?,sessionInstance=?,conversationId=?,state=?,turnSequence=?,report=?,reportTruncated=?,reportedAt=?,background=?,backgroundUntil=?,untold=? WHERE id=?")
            .bind(&old.tab_id).bind(&old.session_id)
            .bind(old.session_instance.map(|value| value as i64)).bind(&old.conversation_id)
            .bind(to_column(if ended { BotAssignmentState::Reported } else { BotAssignmentState::Running })?)
            .bind(i64::from(ended))
            .bind(Some(report).filter(|text| !text.is_empty())).bind(truncated)
            .bind(ended.then_some(&at))
            .bind(held.map(|held| serde_json::to_string(held.tasks)).transpose()?)
            .bind(held.map(|held| format_timestamp(held.until))).bind(held.is_some()).bind(&id)
            .execute(&mut *tx).await?;
        for statement in [
            "INSERT INTO assignmentContinuations(assignmentId,previousId) VALUES(?1,?2)",
            "INSERT INTO assignmentConversations(assignmentId,nativeId) SELECT ?1,nativeId FROM assignmentConversations WHERE assignmentId=?2",
            "UPDATE workBaselines SET assignmentId=?1 WHERE assignmentId=?2",
            // It is the same place in the same chain.
            "UPDATE botAssignments SET (originBotId,rootId,parentId,depth,originHostId,hostId,userNamed,workType)=(SELECT originBotId,rootId,parentId,depth,originHostId,hostId,userNamed,workType FROM botAssignments WHERE id=?2) WHERE id=?1",
        ] {
            sqlx::query(statement).bind(&id).bind(previous).execute(&mut *tx).await?;
        }
        if let ContinuedTurn::Begun(read_before) | ContinuedTurn::Missed(_, read_before) = turn {
            let read_before = serde_json::to_string(read_before)?;
            // What its Agent was sent just before is answered by this turn.
            // What it read before that belongs to the accepted work, even when
            // nobody knows whether it was answered.
            for statement in [
                "UPDATE roomMessages SET targetId=?1 WHERE targetKind='assignment' AND targetId=?2 AND +delivery IN ('queued','sending','delivered') AND NOT (delivery='delivered' AND id IN (SELECT value FROM json_each(?3)))",
                "UPDATE botRequirements SET assignmentId=?1,position=position+1 WHERE assignmentId=?2 AND messageId IN (SELECT id FROM roomMessages WHERE targetKind='assignment' AND targetId=?1 AND id NOT IN (SELECT value FROM json_each(?3)))",
            ] {
                sqlx::query(statement)
                    .bind(&id)
                    .bind(previous)
                    .bind(&read_before)
                    .execute(&mut *tx)
                    .await?;
            }
            // The task is one of these messages, and counts once.
            sqlx::query("DELETE FROM botRequirements WHERE assignmentId=?1 AND messageId IS NULL AND EXISTS(SELECT 1 FROM botRequirements sent WHERE sent.assignmentId=?1 AND sent.messageId IS NOT NULL AND trim(sent.text)=trim(botRequirements.text))")
                .bind(&id).execute(&mut *tx).await?;
        }
        let item = find(&mut tx, &id).await?.context("Assignment not found")?;
        // Of a turn that ended already nobody saw the beginning.
        if !ended {
            begin_turn(&mut tx, &item, now).await?;
        }
        if let Some(held) = held {
            post_progress(&mut tx, &item, previous, words, held.waiting, now).await?;
        } else if ended {
            if item.bot_id != USER_ASSIGNMENTS {
                enqueue(&mut tx, &item, BotWakeCause::Reported, now).await?;
            }
            // Without the messages, what was sent names the work before, so
            // nothing is answered here.
            let running = BotAssignmentState::Running;
            let unanswered = match turn {
                ContinuedTurn::Missed(..) => Unanswered::Messages(&[]),
                _ => Unanswered::All,
            };
            post_assignment_event(&mut tx, &item, running, unanswered, now).await?;
        }
        tx.commit().await?;
        Ok(Some(item))
    }

    /// What an Agent said about work that stays accepted. It is shown as one
    /// more step and told to nobody.
    pub async fn post_accepted_words(
        &self,
        id: &str,
        text: &str,
        now: DateTime<Utc>,
    ) -> Result<()> {
        let mut tx = self.begin_write().await?;
        let item = find(&mut tx, id).await?.context("Assignment not found")?;
        post_progress(&mut tx, &item, id, text, &[], now).await?;
        tx.commit().await?;
        Ok(())
    }

    /// What the work goes on as by now, or the work itself.
    pub async fn newest_continuation(&self, id: &str) -> Result<String> {
        let newest: Option<String> = sqlx::query_scalar("WITH RECURSIVE chain(id,step) AS (SELECT ?,0 UNION ALL SELECT c.assignmentId,step+1 FROM assignmentContinuations c JOIN chain ON c.previousId=chain.id) SELECT id FROM chain ORDER BY step DESC LIMIT 1")
            .bind(id)
            .fetch_optional(self.pool())
            .await?;
        Ok(newest.unwrap_or_else(|| id.to_owned()))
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
