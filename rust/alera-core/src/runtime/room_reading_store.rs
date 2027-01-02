//! Reads whole lists for the group chat at once. The apps ask every second,
//! and one query per row held up everything else the Host does.
use super::{
    bot_assignment_models::BotAssignment,
    bot_assignment_store::assignment,
    room_question_details_store::strip_details,
    room_question_store::{questions, RoomQuestions},
    room_store::{message, RoomMessage, RoomSummary},
    RuntimeStore,
};
use anyhow::Result;
use sqlx::Row;
use std::collections::HashMap;

/// A place where a new worker can start.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RoomWorktree {
    pub id: String,
    pub name: String,
    pub project_id: String,
}

fn list(ids: &[&str]) -> Result<String> {
    Ok(serde_json::to_string(ids)?)
}

impl RuntimeStore {
    /// Every worktree in use, in the order of the project list and of the
    /// worktrees in each project.
    pub async fn room_worktrees(&self, project: Option<&str>) -> Result<Vec<RoomWorktree>> {
        let rows = sqlx::query("SELECT w.id,w.name,w.projectId FROM workspaces w JOIN projects p ON p.id=w.projectId WHERE w.status='active' AND w.archivedAt IS NULL AND (?1 IS NULL OR p.id=?1) ORDER BY p.updatedAt DESC,p.name COLLATE NOCASE,p.rowid,CASE w.kind WHEN 'main' THEN 0 ELSE 1 END,w.createdAt,w.name COLLATE NOCASE,w.rowid")
            .bind(project).fetch_all(self.pool()).await?;
        rows.iter()
            .map(|row| {
                Ok(RoomWorktree {
                    id: row.try_get("id")?,
                    name: row.try_get("name")?,
                    project_id: row.try_get("projectId")?,
                })
            })
            .collect()
    }

    /// The messages of each project, in the order of the project list.
    pub async fn room_summaries(&self) -> Result<Vec<RoomSummary>> {
        let state = self.room_state().await?;
        // Each part of the subqueries is one step in the index of the project.
        let rows = sqlx::query("WITH place AS (
              SELECT p.id AS placeId,p.name AS placeName,p.updatedAt AS changed,p.rowid AS nr,MAX(COALESCE(r.readSequence,0),?1) AS seen
              FROM projects p LEFT JOIN rooms r ON r.projectId=p.id)
            SELECT place.*,(SELECT COUNT(*) FROM roomMessages n WHERE n.projectId=placeId AND n.sequence>seen AND n.author<>'user') AS unread,m.*
            FROM place LEFT JOIN roomMessages m ON m.sequence=(SELECT MAX(l.sequence) FROM roomMessages l WHERE l.projectId=placeId AND l.id NOT IN (SELECT messageId FROM roomMessageCopies))
            ORDER BY changed DESC,placeName COLLATE NOCASE,nr")
            .bind(state.read_sequence).fetch_all(self.pool()).await?;
        rows.iter()
            .map(|row| {
                let last: Option<i64> = row.try_get("sequence")?;
                Ok(RoomSummary {
                    project_id: row.try_get("placeId")?,
                    name: row.try_get("placeName")?,
                    lead_bot_id: state.lead_bot_id.clone(),
                    unread: row.try_get("unread")?,
                    read_sequence: row.try_get("seen")?,
                    last_message: last.map(|_| message(row)).transpose()?,
                })
            })
            .collect()
    }

    pub async fn room_messages_named(&self, ids: &[&str]) -> Result<HashMap<String, RoomMessage>> {
        if ids.is_empty() {
            return Ok(HashMap::new());
        }
        sqlx::query("SELECT * FROM roomMessages WHERE id IN (SELECT value FROM json_each(?))")
            .bind(list(ids)?)
            .fetch_all(self.pool())
            .await?
            .iter()
            .map(|row| message(row).map(|found| (found.id.clone(), found)))
            .collect()
    }

    pub async fn room_questions_of(&self, ids: &[&str]) -> Result<HashMap<String, RoomQuestions>> {
        if ids.is_empty() {
            return Ok(HashMap::new());
        }
        sqlx::query("SELECT messageId,questions,answers,own,confirm,ended,closedAt,details,answeredBy,agent,CASE WHEN answers IS NULL THEN (SELECT substr(m.text,1,300) FROM roomMessages m WHERE m.id=roomQuestions.answeredBy) END AS answerText FROM roomQuestions WHERE messageId IN (SELECT value FROM json_each(?))")
            .bind(list(ids)?).fetch_all(self.pool()).await?.iter()
            .map(|row| Ok((row.try_get("messageId")?, questions(row)?)))
            .collect()
    }

    /// The message with the last report of each of these workers.
    pub async fn latest_room_reports(&self, workers: &[&str]) -> Result<HashMap<String, String>> {
        if workers.is_empty() {
            return Ok(HashMap::new());
        }
        let rows: Vec<(String, String, i64)> = sqlx::query_as("SELECT assignmentId,id,MAX(sequence) FROM roomMessages WHERE event='reported' AND assignmentId IN (SELECT value FROM json_each(?)) GROUP BY assignmentId")
            .bind(list(workers)?)
            .fetch_all(self.pool())
            .await?;
        Ok(rows.into_iter().map(|(worker, message, _)| (worker, message)).collect())
    }

    /// The message that shows best how each work is: the question that waits
    /// for an answer, or else what happened last.
    pub async fn room_messages_of_work(
        &self,
        workers: &[&str],
    ) -> Result<HashMap<String, String>> {
        if workers.is_empty() {
            return Ok(HashMap::new());
        }
        let rows: Vec<(String, String)> = sqlx::query_as("SELECT m.assignmentId,m.id FROM roomMessages m LEFT JOIN roomQuestions q ON q.messageId=m.id AND q.closedAt IS NULL WHERE m.assignmentId IN (SELECT value FROM json_each(?)) AND (m.event IS NOT NULL OR q.messageId IS NOT NULL) ORDER BY q.messageId IS NOT NULL,m.sequence")
            .bind(list(workers)?)
            .fetch_all(self.pool())
            .await?;
        Ok(rows.into_iter().collect())
    }

    /// What a Bot asked in the group chat and nobody answered yet, the newest
    /// first. Without a Bot, those of all. Their text is the question alone.
    pub async fn open_room_questions(&self, bot: Option<&str>, limit: i64) -> Result<Vec<RoomMessage>> {
        let found: Result<Vec<RoomMessage>> = sqlx::query("SELECT m.* FROM roomMessages m WHERE m.id IN (SELECT messageId FROM roomQuestions WHERE closedAt IS NULL) AND m.author='bot' AND m.authorId=COALESCE(?,m.authorId) ORDER BY m.sequence DESC LIMIT ?")
            .bind(bot)
            .bind(limit)
            .fetch_all(self.pool())
            .await?
            .iter()
            .map(message)
            .collect();
        let mut found = found?;
        strip_details(&mut *self.pool().acquire().await?, found.iter_mut()).await?;
        Ok(found)
    }

    pub async fn bot_assignments_named(
        &self,
        ids: &[&str],
    ) -> Result<HashMap<String, BotAssignment>> {
        if ids.is_empty() {
            return Ok(HashMap::new());
        }
        sqlx::query("SELECT * FROM botAssignments WHERE id IN (SELECT value FROM json_each(?))")
            .bind(list(ids)?)
            .fetch_all(self.pool())
            .await?
            .iter()
            .map(|row| assignment(row).map(|found| (found.id.clone(), found)))
            .collect()
    }
}

#[cfg(test)]
#[path = "room_reading_store_tests.rs"]
mod room_reading_store_tests;
