//! The Agent a question of the group chat points to: the user has to do
//! something in its Terminal, or to send it words by pressing a button. The
//! question stays a question; this is stored beside it.
use super::{
    room_question_store::answer_room_question_in,
    room_store::{NewRoomMessage, RoomMessage},
    RuntimeStore,
};
use anyhow::{bail, Context, Result};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use sqlx::SqliteConnection;

pub const MAX_AGENT_WORDS_CHARS: usize = 4000;
pub const AGENT_WORDS_UNKNOWN: &str =
    "Alera cannot tell whether the Agent got these words. Open its Terminal and look before you send anything again.";

/// Frozen when it is asked, so the user reads what a press will do.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RoomQuestionAgent {
    pub project_id: String,
    pub project_name: String,
    pub workspace_id: String,
    pub workspace_name: String,
    pub tab_id: String,
    pub title: String,
    /// Which Agent program runs there, when it said so.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent_type: Option<String>,
    /// Typed as it is when the user presses the button.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub send: Option<String>,
    /// Which run of the Agent the Host saw when it was asked. Words go to no
    /// other one. Never taken from the caller of a tool.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub run: Option<RoomAgentRun>,
    /// Set by that press, once.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sent: Option<RoomSentWords>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RoomAgentRun {
    /// The Host that saw it, because its numbers start again with each one.
    pub host: String,
    pub instance: u64,
    /// How often an Agent program had left this Terminal.
    pub departures: u64,
    pub agent: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub conversation_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub native_id: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RoomSentWords {
    pub at: DateTime<Utc>,
    /// This computer, or the name of the phone or browser.
    pub by: String,
    pub state: RoomSendState,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub problem: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum RoomSendState {
    Sending,
    /// Written into the Terminal. What the Agent does with it is its own.
    Sent,
    /// Not written.
    Failed,
    /// In the input of the Agent, but Enter was never pressed.
    Pasted,
    /// Nobody can tell what arrived. Never sent again.
    Unknown,
}

/// Words are shown before they are sent, so nothing in them may be unseen.
pub fn check_agent_words(words: &str) -> Result<()> {
    let unseen = |c: char| {
        c.is_control() && c != '\n'
            || matches!(c, '\u{200B}'..='\u{200F}' | '\u{202A}'..='\u{202E}')
            || matches!(c, '\u{2060}'..='\u{2069}' | '\u{FEFF}' | '\u{E0000}'..='\u{E007F}')
    };
    if words.trim().is_empty()
        || words.chars().count() > MAX_AGENT_WORDS_CHARS
        || words.chars().any(unseen)
    {
        bail!("Words for an Agent have 1-{MAX_AGENT_WORDS_CHARS} visible characters");
    }
    Ok(())
}

pub(super) async fn keep_agent(
    connection: &mut SqliteConnection,
    question: &str,
    agent: Option<&RoomQuestionAgent>,
) -> Result<()> {
    if let Some(agent) = agent {
        sqlx::query("UPDATE roomQuestions SET agent=? WHERE messageId=?")
            .bind(serde_json::to_string(agent)?)
            .bind(question)
            .execute(connection)
            .await?;
    }
    Ok(())
}

async fn write_sent(
    connection: &mut SqliteConnection,
    question: &str,
    sent: &RoomSentWords,
) -> Result<()> {
    sqlx::query("UPDATE roomQuestions SET agent=json_set(agent,'$.sent',json(?)) WHERE messageId=? AND agent IS NOT NULL")
        .bind(serde_json::to_string(sent)?)
        .bind(question)
        .execute(connection)
        .await?;
    Ok(())
}

impl RuntimeStore {
    /// The tabs an open question points to.
    pub async fn open_question_tabs(&self) -> Result<Vec<String>> {
        Ok(sqlx::query_scalar(
            "SELECT DISTINCT json_extract(agent,'$.tabId') FROM roomQuestions
             WHERE closedAt IS NULL AND agent IS NOT NULL",
        )
        .fetch_all(self.pool())
        .await?)
    }

    /// Stores the agreement of the user and that the words are on their way, in
    /// one step. False when this press was stored before; the words are then
    /// never written again.
    pub async fn agree_to_send(
        &self,
        new: NewRoomMessage,
        by: &str,
        now: DateTime<Utc>,
    ) -> Result<(RoomMessage, bool)> {
        let question = new.reply_to.clone().context("Question not found")?;
        let mut tx = self.begin_write().await?;
        let (message, first) = answer_room_question_in(&mut tx, new, &[vec![0]], &[], now).await?;
        if first {
            let sent = RoomSentWords {
                at: now,
                by: by.to_owned(),
                state: RoomSendState::Sending,
                problem: None,
            };
            write_sent(&mut tx, &question, &sent).await?;
        }
        tx.commit().await?;
        Ok((message, first))
    }

    /// Only for words that are still on their way.
    pub async fn finish_question_send(
        &self,
        question: &str,
        state: RoomSendState,
        problem: Option<&str>,
    ) -> Result<bool> {
        let mut tx = self.begin_write().await?;
        let asked = self
            .question_agent(&mut tx, question)
            .await?
            .and_then(|agent| agent.sent);
        let Some(mut sent) = asked.filter(|sent| sent.state == RoomSendState::Sending) else {
            return Ok(false);
        };
        sent.state = state;
        sent.problem = problem.map(str::to_owned);
        write_sent(&mut tx, question, &sent).await?;
        tx.commit().await?;
        Ok(true)
    }

    /// A Host that ended cannot say whether it wrote them.
    pub async fn forget_unfinished_sends(&self) -> Result<()> {
        sqlx::query("UPDATE roomQuestions SET agent=json_set(agent,'$.sent.state','unknown','$.sent.problem',?) WHERE json_extract(agent,'$.sent.state')='sending'")
            .bind(AGENT_WORDS_UNKNOWN)
            .execute(self.pool())
            .await?;
        Ok(())
    }

    async fn question_agent(
        &self,
        connection: &mut SqliteConnection,
        question: &str,
    ) -> Result<Option<RoomQuestionAgent>> {
        let text: Option<Option<String>> =
            sqlx::query_scalar("SELECT agent FROM roomQuestions WHERE messageId=?")
                .bind(question)
                .fetch_optional(connection)
                .await?;
        Ok(text
            .flatten()
            .map(|text| serde_json::from_str(&text))
            .transpose()?)
    }
}

#[cfg(test)]
#[path = "room_question_agent_store_tests.rs"]
mod room_question_agent_store_tests;
