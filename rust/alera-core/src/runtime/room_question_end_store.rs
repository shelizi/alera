//! Questions of the group chat that nobody has to answer any more, and those
//! that still wait for the user.
use super::{
    room_question_agent_store::RoomQuestionAgent,
    room_question_details_store::strip_details,
    room_question_store::RoomQuestion,
    room_store::{message, RoomMessage},
    store::format_timestamp,
    RuntimeStore,
};
use anyhow::{bail, Result};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use sqlx::SqliteConnection;

pub const MAX_WITHDRAW_REASON_CHARS: usize = 300;
/// The two choices of a confirmation. The apps show them in their language.
const AGREE: &str = "Agree";
const REFUSE: &str = "Don't";

/// What the user is asked to agree to. Kept beside the question, because an
/// older Host refuses a question with a field it does not know.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RoomConfirm {
    /// What it changes, or who notices it.
    pub affects: String,
    /// Present only when the Host must apply a Bot creation after an explicit
    /// user action in a supported room card.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bot_creation: Option<RoomBotCreationProposal>,
}

/// A frozen Bot draft and the two IDs used to make its confirmation retryable.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RoomBotCreationProposal {
    pub bot_id: String,
    pub home_session_id: String,
    pub name: String,
    pub purpose: String,
    pub avatar: String,
    pub provider: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub effort: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum RoomQuestionEnd {
    /// Its Bot or the lead took it back.
    Withdrawn,
    /// The user does not want to decide it.
    NotNeeded,
    /// The same matter was asked again.
    Replaced,
    /// The user did in the Terminal of that work what the card waited for.
    /// `reason` holds their words, when they typed any.
    Terminal,
}

/// Why a question was closed without an answer.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RoomQuestionEnded {
    pub how: RoomQuestionEnd,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    /// The Bot that withdrew it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub by: Option<String>,
}

/// What a Bot asks in one message.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RoomAsk {
    pub items: Vec<RoomQuestion>,
    pub confirm: Option<RoomConfirm>,
    /// An earlier question about the same matter.
    pub replaces: Option<String>,
    /// What the user needs to know to decide, shown above the question.
    pub details: Option<String>,
    /// Work whose Terminal this waits for the user to type or allow in.
    pub waits_for: Option<String>,
    /// The Agent this is about, and what a press would send it.
    pub agent: Option<RoomQuestionAgent>,
}

impl RoomAsk {
    /// Something the user agrees to or not.
    pub fn confirmation(action: &str, affects: &str) -> Self {
        let option = |label: &str| super::RoomOption {
            label: label.to_owned(),
            description: String::new(),
        };
        Self {
            items: vec![RoomQuestion {
                question: action.trim().to_owned(),
                options: vec![option(AGREE), option(REFUSE)],
                multiple: false,
            }],
            confirm: Some(RoomConfirm {
                affects: affects.trim().to_owned(),
                bot_creation: None,
            }),
            replaces: None,
            details: None,
            waits_for: None,
            agent: None,
        }
    }
}

/// False when it was closed before.
pub(super) async fn end_question(
    connection: &mut SqliteConnection,
    question: &str,
    ended: &RoomQuestionEnded,
    now: DateTime<Utc>,
) -> Result<bool> {
    let changed = sqlx::query(
        "UPDATE roomQuestions SET closedAt=?,ended=? WHERE messageId=? AND closedAt IS NULL",
    )
    .bind(format_timestamp(now))
    .bind(serde_json::to_string(ended)?)
    .bind(question)
    .execute(connection)
    .await?;
    Ok(changed.rows_affected() == 1)
}

fn replaced() -> RoomQuestionEnded {
    RoomQuestionEnded {
        how: RoomQuestionEnd::Replaced,
        reason: None,
        by: None,
    }
}

/// Only the newest question about the same matter stays. `named` was asked by
/// the same Bot, and so was one with the very same words about the project.
pub(super) async fn replace_earlier(
    connection: &mut SqliteConnection,
    bot: &str,
    new: &str,
    named: Option<&str>,
    now: DateTime<Utc>,
) -> Result<()> {
    if let Some(named) = named {
        let own: bool = sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM roomMessages m JOIN roomQuestions q ON q.messageId=m.id WHERE m.id=? AND m.author='bot' AND m.authorId=? AND q.messageId NOT IN (SELECT messageId FROM roomCloseQuestions) AND q.messageId NOT IN (SELECT messageId FROM roomPeerStopQuestions))")
            .bind(named)
            .bind(bot)
            .fetch_one(&mut *connection)
            .await?;
        if !own {
            bail!("replaces has to name a question of your own");
        }
        // An answered one stays as it is.
        end_question(connection, named, &replaced(), now).await?;
    }
    sqlx::query("UPDATE roomQuestions SET closedAt=?1,ended=?2 WHERE closedAt IS NULL AND assignmentId IS NULL AND messageId<>?3 AND questions=(SELECT questions FROM roomQuestions WHERE messageId=?3) AND messageId NOT IN (SELECT messageId FROM roomCloseQuestions) AND messageId NOT IN (SELECT messageId FROM roomPeerStopQuestions) AND messageId IN (SELECT m.id FROM roomMessages m JOIN roomMessages n ON n.id=?3 WHERE m.author='bot' AND m.authorId=?4 AND m.projectId IS n.projectId)")
        .bind(format_timestamp(now))
        .bind(serde_json::to_string(&replaced())?)
        .bind(new)
        .bind(bot)
        .execute(connection)
        .await?;
    Ok(())
}

/// The work was asked about something new.
pub(super) async fn replace_of_work(
    connection: &mut SqliteConnection,
    assignment: &str,
    now: DateTime<Utc>,
) -> Result<()> {
    sqlx::query(
        "UPDATE roomQuestions SET closedAt=?,ended=? WHERE assignmentId=? AND closedAt IS NULL",
    )
    .bind(format_timestamp(now))
    .bind(serde_json::to_string(&replaced())?)
    .bind(assignment)
    .execute(connection)
    .await?;
    Ok(())
}

impl RuntimeStore {
    /// Everything that waits for an answer of the user, the oldest first.
    pub async fn waiting_room_questions(&self, limit: i64) -> Result<Vec<RoomMessage>> {
        sqlx::query("SELECT m.* FROM roomMessages m WHERE m.id IN (SELECT messageId FROM roomQuestions WHERE closedAt IS NULL) ORDER BY m.sequence LIMIT ?")
            .bind(limit)
            .fetch_all(self.pool())
            .await?
            .iter()
            .map(message)
            .collect()
    }

    /// Closes a question without an answer. False when it was closed before.
    pub async fn end_room_question(
        &self,
        question: &str,
        ended: &RoomQuestionEnded,
        now: DateTime<Utc>,
    ) -> Result<bool> {
        end_question(&mut *self.pool().acquire().await?, question, ended, now).await
    }

    /// An answer that was taken back before it left does not count. The same
    /// moment tells that this message closed the question.
    pub async fn reopen_room_question(&self, answer: &str) -> Result<()> {
        sqlx::query("UPDATE roomQuestions SET closedAt=NULL,answers=NULL,own=NULL,answeredBy=NULL WHERE ended IS NULL AND (messageId,closedAt)=(SELECT replyTo,createdAt FROM roomMessages WHERE id=? AND delivery='cancelled')")
            .bind(answer)
            .execute(self.pool())
            .await?;
        Ok(())
    }

    /// Questions of a Bot that others closed and it does not know about.
    pub async fn untold_question_ends(
        &self,
        bot: &str,
        limit: i64,
    ) -> Result<Vec<(RoomMessage, RoomQuestionEnded)>> {
        let rows = sqlx::query("SELECT m.*,q.ended FROM roomQuestions q CROSS JOIN roomMessages m ON m.id=q.messageId WHERE m.author='bot' AND m.authorId=? AND q.ended IS NOT NULL AND q.toldAt IS NULL AND json_extract(q.ended,'$.how')<>'replaced' ORDER BY q.closedAt DESC LIMIT ?")
            .bind(bot)
            .bind(limit)
            .fetch_all(self.pool())
            .await?;
        let found: Result<Vec<(RoomMessage, RoomQuestionEnded)>> = rows
            .iter()
            .map(|row| {
                let ended: String = sqlx::Row::try_get(row, "ended")?;
                Ok((message(row)?, serde_json::from_str(&ended)?))
            })
            .collect();
        let mut found = found?;
        let messages = found.iter_mut().map(|(message, _)| message);
        strip_details(&mut *self.pool().acquire().await?, messages).await?;
        Ok(found)
    }

    /// Call once the Bot has read it, and never before.
    pub async fn mark_question_ends_told(
        &self,
        questions: &[String],
        now: DateTime<Utc>,
    ) -> Result<()> {
        if questions.is_empty() {
            return Ok(());
        }
        sqlx::query(
            "UPDATE roomQuestions SET toldAt=? WHERE messageId IN (SELECT value FROM json_each(?))",
        )
        .bind(format_timestamp(now))
        .bind(serde_json::to_string(questions)?)
        .execute(self.pool())
        .await?;
        Ok(())
    }
}

#[cfg(test)]
#[path = "room_question_end_store_tests.rs"]
mod room_question_end_store_tests;
