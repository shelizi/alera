//! What a Bot says around a question: the explanation in the same card, and
//! which messages of the user the card answers.
use super::{
    bot_lead_work_store::works_of, room_copy_store::keep_also_answered, room_store::RoomMessage,
    RuntimeStore,
};
use anyhow::{bail, Result};
use sqlx::SqliteConnection;
use std::collections::HashMap;

pub const MAX_QUESTION_DETAILS_CHARS: usize = 4000;

pub(super) fn check_details(details: Option<&str>) -> Result<()> {
    let fits = |text: &str| {
        !text.trim().is_empty()
            && text.chars().count() <= MAX_QUESTION_DETAILS_CHARS
            && text.chars().all(|c| !c.is_control() || c == '\n')
    };
    if !details.is_none_or(fits) {
        bail!("The details have 1-{MAX_QUESTION_DETAILS_CHARS} characters");
    }
    Ok(())
}

/// For an app that shows only text: first what it is about, then the question.
pub(super) fn with_details(details: Option<&str>, question: String) -> String {
    match details {
        Some(details) => format!("{}\n\n{question}", details.trim()),
        None => question,
    }
}

/// The words of the question alone, for wherever only their beginning shows.
pub fn without_question_details<'a>(text: &'a str, details: Option<&str>) -> &'a str {
    details
        .and_then(|details| text.strip_prefix(details.trim()))
        .map_or(text, str::trim_start)
}

pub(super) async fn keep_details(
    connection: &mut SqliteConnection,
    message: &str,
    details: Option<&str>,
) -> Result<()> {
    if let Some(details) = details {
        sqlx::query("UPDATE roomQuestions SET details=? WHERE messageId=?")
            .bind(details.trim())
            .bind(message)
            .execute(connection)
            .await?;
    }
    Ok(())
}

pub(super) async fn strip_details<'a>(
    connection: &mut SqliteConnection,
    messages: impl Iterator<Item = &'a mut RoomMessage>,
) -> Result<()> {
    let mut messages: Vec<_> = messages.collect();
    let ids: Vec<&str> = messages.iter().map(|message| message.id.as_str()).collect();
    let rows: Vec<(String, String)> = sqlx::query_as("SELECT messageId,details FROM roomQuestions WHERE details IS NOT NULL AND messageId IN (SELECT value FROM json_each(?))")
        .bind(serde_json::to_string(&ids)?)
        .fetch_all(connection)
        .await?;
    let details: HashMap<_, _> = rows.into_iter().collect();
    for message in &mut messages {
        let own = details.get(&message.id).map(String::as_str);
        message.text = without_question_details(&message.text, own).to_owned();
    }
    Ok(())
}

impl RuntimeStore {
    /// Lets what a Bot asked in a turn answer the messages of that turn, and
    /// returns those that came after its last question and are still without an
    /// answer. None for work of the lead, whose last words are its report.
    pub async fn answer_with_questions(
        &self,
        bot: &str,
        answered: &[String],
    ) -> Result<Option<Vec<String>>> {
        let mut tx = self.pool().begin_with("BEGIN IMMEDIATE").await?;
        if !works_of(&mut tx, answered).await?.is_empty() {
            return Ok(None);
        }
        let asked: Option<(String, i64, String)> = sqlx::query_as("SELECT m.id,m.sequence,m.replyTo FROM roomQuestions q JOIN roomMessages m ON m.id=q.messageId WHERE m.author='bot' AND m.authorId=? AND q.assignmentId IS NULL AND q.ended IS NULL AND m.replyTo IN (SELECT value FROM json_each(?)) ORDER BY m.sequence DESC LIMIT 1")
            .bind(bot)
            .bind(serde_json::to_string(answered)?)
            .fetch_optional(&mut *tx)
            .await?;
        let Some((question, sequence, to)) = asked else {
            return Ok(Some(answered.to_vec()));
        };
        let (mut before, mut after) = (Vec::new(), Vec::new());
        for id in answered {
            let own: Option<i64> =
                sqlx::query_scalar("SELECT sequence FROM roomMessages WHERE id=?")
                    .bind(id)
                    .fetch_optional(&mut *tx)
                    .await?;
            match own {
                Some(own) if own > sequence => after.push(id.clone()),
                _ => before.push(id.clone()),
            }
        }
        keep_also_answered(&mut tx, &question, &before, Some(&to)).await?;
        tx.commit().await?;
        Ok(Some(after))
    }
}

#[cfg(test)]
#[path = "room_question_details_store_tests.rs"]
mod tests;
