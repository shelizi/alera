//! Questions with choices in the group chat. The message itself holds the same
//! question as text, so an app that knows no choices still shows all of it.
use super::{
    bot_assignment_models::BotAssignment,
    bot_assignment_store::find as assignment_in,
    bot_lead_work_store::works_of,
    management_bot_store::{bots_in, save_bots, ManagementBot, MAX_MANAGEMENT_BOTS},
    room_notice_store::{note, RoomNoticeKind},
    room_question_agent_store::{check_agent_words, keep_agent, RoomQuestionAgent},
    room_question_details_store::{check_details, keep_details, with_details},
    room_question_end_store::{
        replace_earlier, replace_of_work, RoomAsk, RoomConfirm, RoomQuestionEnded,
    },
    room_store::{
        find, insert_step, origin_of, post, NewRoomMessage, RoomChat, RoomDelivery, RoomMessage,
    },
    store::format_timestamp,
    RuntimeStore,
};
use anyhow::{bail, Context, Result};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use sqlx::{sqlite::SqliteRow, Row, SqliteConnection};
use std::collections::BTreeSet;
use uuid::Uuid;

const MAX_QUESTIONS: usize = 4;
const MAX_OPTIONS: usize = 10;
const MAX_QUESTION_CHARS: usize = 1000;
const MAX_LABEL_CHARS: usize = 200;
const MAX_DESCRIPTION_CHARS: usize = 500;
const MAX_OWN_CHARS: usize = 2000;

/// `answers` holds the chosen positions of each question. A question that was
/// closed without one was answered in words or is no longer asked. `own` holds
/// what the user wrote for each question instead of or besides a choice.
/// `ended` says why nobody has to answer it, and `toldAt` when its Bot heard.
/// `details` explains it in the same card, above the question. `answeredBy` is
/// the stored answer message, and has text only for an answer in words.
pub(super) const ROOM_QUESTION_TABLE: &str = "CREATE TABLE IF NOT EXISTS roomQuestions (
    messageId TEXT PRIMARY KEY REFERENCES roomMessages(id) ON DELETE CASCADE,
    assignmentId TEXT,
    questions TEXT NOT NULL,
    answers TEXT,
    closedAt TEXT,
    own TEXT,
    confirm TEXT,
    ended TEXT,
    toldAt TEXT,
    details TEXT,
    answeredBy TEXT,
    waitsFor TEXT,
    agent TEXT
);";
/// Columns that came later, for a database from before.
pub(super) const ROOM_QUESTION_COLUMNS: &[&str] = &[
    "own",
    "confirm",
    "ended",
    "toldAt",
    "details",
    "answeredBy",
    "waitsFor",
    "agent",
];

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RoomQuestion {
    pub question: String,
    pub options: Vec<RoomOption>,
    #[serde(default)]
    pub multiple: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RoomOption {
    pub label: String,
    #[serde(default)]
    pub description: String,
}

/// The message of the user that answered a question without its card.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RoomAnsweredBy {
    pub id: String,
    /// How a reply outside the card begins. None for a card answer or when
    /// the message was deleted.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RoomQuestions {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub details: Option<String>,
    pub items: Vec<RoomQuestion>,
    pub answers: Option<Vec<Vec<usize>>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub own: Option<Vec<Option<String>>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub confirm: Option<RoomConfirm>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ended: Option<RoomQuestionEnded>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub answered_by: Option<RoomAnsweredBy>,
    /// The Agent this is about, and what a press would send it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub agent: Option<RoomQuestionAgent>,
    pub open: bool,
}

/// A question that does not fit is refused, because part of one misleads.
pub fn check_room_questions(items: &[RoomQuestion]) -> Result<()> {
    let fits = |text: &str, most: usize| {
        text.chars().count() <= most && !text.chars().any(|c| c.is_control() && c != '\n')
    };
    let asks = |item: &RoomQuestion| {
        let labels: BTreeSet<_> = item.options.iter().map(|o| o.label.trim()).collect();
        !item.question.trim().is_empty()
            && fits(&item.question, MAX_QUESTION_CHARS)
            && (2..=MAX_OPTIONS).contains(&item.options.len())
            && labels.len() == item.options.len()
            && item.options.iter().all(|option| {
                !option.label.trim().is_empty()
                    && !option.label.contains('\n')
                    && fits(&option.label, MAX_LABEL_CHARS)
                    && fits(&option.description, MAX_DESCRIPTION_CHARS)
            })
    };
    if !(1..=MAX_QUESTIONS).contains(&items.len()) || !items.iter().all(asks) {
        bail!("Expected 1-{MAX_QUESTIONS} questions, each with 2-{MAX_OPTIONS} different options");
    }
    Ok(())
}

pub fn check_room_ask(ask: &RoomAsk) -> Result<()> {
    check_room_questions(&ask.items)?;
    check_details(ask.details.as_deref())?;
    let fits = |text: &str| {
        let allowed = |c: char| !c.is_control() || c == '\n';
        !text.trim().is_empty()
            && text.chars().count() <= MAX_QUESTION_CHARS
            && text.chars().all(allowed)
    };
    if let Some(words) = ask.agent.as_ref().and_then(|agent| agent.send.as_deref()) {
        // A button that sends has to be a thing to agree to.
        if ask.confirm.is_none() {
            bail!("Words for an Agent are sent only after a confirmation");
        }
        check_agent_words(words)?;
    }
    if ask.confirm.as_ref().is_some_and(|it| !fits(&it.affects)) {
        bail!("Say in 1-{MAX_QUESTION_CHARS} characters what it affects");
    }
    Ok(())
}

fn written(items: &[RoomQuestion], confirm: Option<&RoomConfirm>) -> String {
    let mut text = String::new();
    for item in items {
        if !text.is_empty() {
            text.push_str("\n\n");
        }
        text.push_str(item.question.trim());
        if let Some(confirm) = confirm {
            text.push_str(&format!("\n\n{}", confirm.affects.trim()));
        }
        text.push('\n');
        for option in &item.options {
            text.push_str(&format!("\n- {}", option.label.trim()));
            if !option.description.trim().is_empty() {
                text.push_str(&format!(": {}", option.description.trim()));
            }
        }
    }
    text
}

/// The words of the user, and nothing for a question that has none. A blank
/// one is refused, because the user chose to write and did not.
fn written_by_user(count: usize, own: &[Option<String>]) -> Result<Vec<Option<String>>> {
    if own.is_empty() {
        return Ok(vec![None; count]);
    }
    if own.len() != count {
        bail!("Every question needs an answer");
    }
    let check = |text: &Option<String>| {
        let Some(text) = text else { return Ok(None) };
        let text = text.replace("\r\n", "\n");
        let text = text.trim();
        let allowed = |c: char| !c.is_control() || matches!(c, '\n' | '\t');
        if text.is_empty() || text.chars().count() > MAX_OWN_CHARS || !text.chars().all(allowed) {
            bail!("An own answer has 1-{MAX_OWN_CHARS} characters");
        }
        Ok(Some(text.to_owned()))
    };
    own.iter().map(check).collect()
}

/// What the author of the question reads.
fn chosen(
    items: &[RoomQuestion],
    answers: &[Vec<usize>],
    own: &[Option<String>],
) -> Result<String> {
    if items.len() != answers.len() || items.len() != own.len() {
        bail!("Every question needs an answer");
    }
    let mut lines = Vec::new();
    for ((item, picked), own) in items.iter().zip(answers).zip(own) {
        let different: BTreeSet<_> = picked.iter().collect();
        let given = picked.len() + usize::from(own.is_some());
        if given == 0 || different.len() != picked.len() || (given > 1 && !item.multiple) {
            bail!("Every question needs an answer");
        }
        let labels: Option<Vec<_>> = different
            .into_iter()
            .map(|at| Some(item.options.get(*at)?.label.trim().to_owned()))
            .collect();
        let mut labels = labels.context("Unknown choice")?;
        // Further lines are indented, so each still belongs to its question.
        labels.extend(
            own.as_ref()
                .map(|text| format!("Other (typed by the user): {}", text.replace('\n', "\n  "))),
        );
        let labels = labels.join(", ");
        lines.push(if items.len() == 1 {
            labels
        } else {
            format!("{} {labels}", item.question.trim())
        });
    }
    Ok(lines.join("\n"))
}

/// Runs in the transaction that stores an answer in words.
pub(super) async fn close(
    connection: &mut SqliteConnection,
    message: &str,
    answer: &str,
    now: DateTime<Utc>,
) -> Result<()> {
    sqlx::query(
        "UPDATE roomQuestions SET closedAt=?,answeredBy=? WHERE messageId=? AND closedAt IS NULL",
    )
    .bind(format_timestamp(now))
    .bind(answer)
    .bind(message)
    .execute(connection)
    .await?;
    Ok(())
}

pub(super) fn questions(row: &SqliteRow) -> Result<RoomQuestions> {
    Ok(RoomQuestions {
        details: row.try_get("details")?,
        items: serde_json::from_str(&row.try_get::<String, _>("questions")?)?,
        answers: row
            .try_get::<Option<String>, _>("answers")?
            .map(|text| serde_json::from_str(&text))
            .transpose()?,
        own: row
            .try_get::<Option<String>, _>("own")?
            .map(|text| serde_json::from_str(&text))
            .transpose()?,
        confirm: row
            .try_get::<Option<String>, _>("confirm")?
            .map(|text| serde_json::from_str(&text))
            .transpose()?,
        ended: row
            .try_get::<Option<String>, _>("ended")?
            .map(|text| serde_json::from_str(&text))
            .transpose()?,
        answered_by: match row.try_get::<Option<String>, _>("answeredBy")? {
            Some(id) => Some(RoomAnsweredBy {
                id,
                text: row.try_get("answerText")?,
            }),
            None => None,
        },
        agent: row
            .try_get::<Option<String>, _>("agent")?
            .map(|text| serde_json::from_str(&text))
            .transpose()?,
        open: row.try_get::<Option<String>, _>("closedAt")?.is_none(),
    })
}

async fn read(connection: &mut SqliteConnection, message: &str) -> Result<Option<RoomQuestions>> {
    sqlx::query(
        "SELECT questions,answers,own,confirm,ended,closedAt,details,answeredBy,agent,CASE WHEN answers IS NULL THEN (SELECT substr(m.text,1,300) FROM roomMessages m WHERE m.id=roomQuestions.answeredBy) END AS answerText FROM roomQuestions WHERE messageId=?",
    )
    .bind(message)
    .fetch_optional(connection)
    .await?
    .as_ref()
    .map(questions)
    .transpose()
}

pub(super) fn written_text(items: &[RoomQuestion], confirm: Option<&RoomConfirm>) -> String {
    written(items, confirm)
}

pub(super) async fn keep(
    connection: &mut SqliteConnection,
    message: &str,
    assignment: Option<&str>,
    items: &[RoomQuestion],
    confirm: Option<&RoomConfirm>,
) -> Result<()> {
    sqlx::query(
        "INSERT INTO roomQuestions(messageId,assignmentId,questions,confirm) VALUES(?,?,?,?)",
    )
    .bind(message)
    .bind(assignment)
    .bind(serde_json::to_string(items)?)
    .bind(confirm.map(serde_json::to_string).transpose()?)
    .execute(&mut *connection)
    .await?;
    note(connection, message, RoomNoticeKind::Question).await
}

/// What a Bot shows while it works on a message, as an answer to it.
pub(super) async fn post_in_turn(
    connection: &mut SqliteConnection,
    chat: &RoomChat,
    bot_name: &str,
    text: &str,
    now: DateTime<Utc>,
) -> Result<String> {
    let about: Option<String> = sqlx::query_scalar("SELECT id FROM roomMessages WHERE chatId=? AND delivery IN ('sending','answering') ORDER BY sequence DESC LIMIT 1")
        .bind(&chat.chat_id).fetch_optional(&mut *connection).await?;
    let about = match about {
        Some(id) => find(connection, &id).await?,
        None => None,
    };
    let project = match &about {
        Some(about) => about.project_id.clone(),
        None => chat.project_id.clone(),
    };
    let id = Uuid::new_v4().to_string();
    sqlx::query("INSERT INTO roomMessages(id,projectId,workspaceId,author,authorId,authorName,text,replyTo,createdAt) VALUES(?,?,?,'bot',?,?,?,?,?)")
        .bind(&id).bind(&project)
        .bind(about.as_ref().and_then(|about| about.workspace_id.as_ref()))
        .bind(&chat.bot_id).bind(bot_name).bind(text)
        .bind(about.as_ref().map(|about| &about.id)).bind(format_timestamp(now))
        .execute(&mut *connection).await?;
    Ok(id)
}

/// Nobody can answer what was asked in this work any more. False when nothing
/// was open.
pub(super) async fn close_of_work(
    connection: &mut SqliteConnection,
    assignment: &str,
    now: DateTime<Utc>,
) -> Result<bool> {
    let closed = sqlx::query(
        "UPDATE roomQuestions SET closedAt=? WHERE assignmentId=? AND closedAt IS NULL",
    )
    .bind(format_timestamp(now))
    .bind(assignment)
    .execute(connection)
    .await?;
    Ok(closed.rows_affected() > 0)
}

/// Shows the question as one of the worker, in place of an earlier one.
async fn ask_of_work(
    connection: &mut SqliteConnection,
    item: &BotAssignment,
    ask: &RoomAsk,
    now: DateTime<Utc>,
) -> Result<Option<String>> {
    let (items, confirm) = (ask.items.as_slice(), ask.confirm.as_ref());
    let details = ask.details.as_deref();
    replace_of_work(connection, &item.id, now).await?;
    let origin = origin_of(connection, &item.id).await?;
    let id = insert_step(
        connection,
        item,
        None,
        &with_details(details, written(items, confirm)),
        origin,
        now,
    )
    .await?;
    if let Some(id) = &id {
        keep(connection, id, Some(&item.id), items, confirm).await?;
        keep_details(connection, id, details).await?;
        keep_agent(connection, id, ask.agent.as_ref()).await?;
    }
    Ok(id)
}

impl RuntimeStore {
    pub async fn room_questions(&self, message: &str) -> Result<Option<RoomQuestions>> {
        read(&mut *self.pool().acquire().await?, message).await
    }

    /// A Bot asks in its turn. The question belongs to the message it answers.
    pub async fn ask_in_room(
        &self,
        chat: &RoomChat,
        bot_name: &str,
        items: &[RoomQuestion],
        now: DateTime<Utc>,
    ) -> Result<String> {
        let ask = RoomAsk {
            items: items.to_vec(),
            ..Default::default()
        };
        self.ask_the_user(chat, bot_name, &ask, now).await
    }

    /// The same, also for something to agree to and in place of an earlier
    /// question about the same matter.
    pub async fn ask_the_user(
        &self,
        chat: &RoomChat,
        bot_name: &str,
        ask: &RoomAsk,
        now: DateTime<Utc>,
    ) -> Result<String> {
        let (items, confirm) = (ask.items.as_slice(), ask.confirm.as_ref());
        check_room_ask(ask)?;
        let mut tx = self.begin_write().await?;
        // What it asks about work of the lead belongs to that work.
        let asked: Option<String> = sqlx::query_scalar("SELECT id FROM roomMessages WHERE chatId=? AND delivery IN ('sending','answering') ORDER BY sequence DESC LIMIT 1")
            .bind(&chat.chat_id).fetch_optional(&mut *tx).await?;
        let asked: Vec<String> = asked.into_iter().collect();
        if let Some(work) = works_of(&mut tx, &asked).await?.first() {
            let item = assignment_in(&mut tx, work)
                .await?
                .context("Assignment not found")?;
            let id = ask_of_work(&mut tx, &item, ask, now).await?;
            tx.commit().await?;
            return id.context("The project of this work was removed");
        }
        let details = ask.details.as_deref();
        let text = with_details(details, written(items, confirm));
        let id = post_in_turn(&mut tx, chat, bot_name, &text, now).await?;
        keep(&mut tx, &id, None, items, confirm).await?;
        keep_details(&mut tx, &id, details).await?;
        keep_agent(&mut tx, &id, ask.agent.as_ref()).await?;
        let named = ask.replaces.as_deref();
        replace_earlier(&mut tx, &chat.bot_id, &id, named, now).await?;
        tx.commit().await?;
        Ok(id)
    }

    /// The question a worker shows in its Terminal. Several Hooks may announce
    /// the same one, which is posted once.
    pub async fn post_worker_question(
        &self,
        item: &BotAssignment,
        items: &[RoomQuestion],
        now: DateTime<Utc>,
    ) -> Result<bool> {
        check_room_questions(items)?;
        let mut tx = self.begin_write().await?;
        let shown: Option<String> = sqlx::query_scalar(
            "SELECT questions FROM roomQuestions WHERE assignmentId=? AND closedAt IS NULL",
        )
        .bind(&item.id)
        .fetch_optional(&mut *tx)
        .await?;
        if shown.as_deref() == Some(&serde_json::to_string(items)?) {
            return Ok(false);
        }
        // The project may be gone while its worker still asks.
        let ask = RoomAsk {
            items: items.to_vec(),
            ..Default::default()
        };
        let added = ask_of_work(&mut tx, item, &ask, now).await?;
        tx.commit().await?;
        Ok(added.is_some())
    }

    /// The worker went on, so nobody can answer it here any more.
    pub async fn close_worker_question(
        &self,
        assignment: &str,
        now: DateTime<Utc>,
    ) -> Result<bool> {
        close_of_work(&mut *self.pool().acquire().await?, assignment, now).await
    }

    /// What the answer will say, for a check before it is stored.
    pub async fn room_answer_text(
        &self,
        question: &str,
        answers: &[Vec<usize>],
        own: &[Option<String>],
    ) -> Result<String> {
        let asked = self.room_questions(question).await?;
        let items = asked.context("Question not found")?.items;
        chosen(&items, answers, &written_by_user(items.len(), own)?)
    }

    /// Stores the choices together with the message that carries them. The
    /// same message ID is stored once, and a question is answered once.
    pub async fn answer_room_question(
        &self,
        new: NewRoomMessage,
        answers: &[Vec<usize>],
        own: &[Option<String>],
        now: DateTime<Utc>,
    ) -> Result<(RoomMessage, bool)> {
        let mut tx = self.pool().begin().await?;
        let stored = answer_room_question_in(&mut tx, new, answers, own, now).await?;
        tx.commit().await?;
        Ok(stored)
    }

    /// Applies the exact Bot draft stored on a confirmation card and records
    /// the user's answer in the same transaction. A closed card can never add
    /// a second Bot, even if a client retries with a different message ID.
    pub async fn answer_bot_creation_question(
        &self,
        new: NewRoomMessage,
        approved: bool,
        now: DateTime<Utc>,
    ) -> Result<(RoomMessage, bool)> {
        let question = new.reply_to.clone().context("Question not found")?;
        let mut tx = self.begin_write().await?;
        let asked = read(&mut tx, &question)
            .await?
            .context("Question not found")?;
        let proposal = asked
            .confirm
            .as_ref()
            .and_then(|confirm| confirm.bot_creation.as_ref())
            .context("This is not a Bot creation question")?;
        if !asked.open {
            if let Some(id) = sqlx::query_scalar::<_, String>(
                "SELECT id FROM roomMessages WHERE replyTo=? ORDER BY sequence LIMIT 1",
            )
            .bind(&question)
            .fetch_optional(&mut *tx)
            .await?
            {
                let previous = find(&mut tx, &id).await?.context("Answer not found")?;
                return Ok((previous, false));
            }
            bail!("The Bot creation question is no longer open");
        }
        if find(&mut tx, &new.id).await?.is_some() {
            bail!("The answer message ID is already in use");
        }

        if approved {
            let current = bots_in(&mut tx).await?;
            let normalized = proposal.name.trim().to_lowercase();
            if current
                .bots
                .iter()
                .any(|bot| bot.name.trim().to_lowercase() == normalized)
            {
                bail!("A Bot with this name already exists");
            }
            if current.bots.len() >= MAX_MANAGEMENT_BOTS {
                bail!("The Bot limit has been reached");
            }
            if current.bot(&proposal.bot_id).is_some() {
                bail!("This Bot creation proposal was already applied");
            }
            let mut next = current.clone();
            next.bots.push(ManagementBot {
                id: proposal.bot_id.clone(),
                name: proposal.name.clone(),
                purpose: proposal.purpose.clone(),
                session_ids: vec![proposal.home_session_id.clone()],
                home_session_id: Some(proposal.home_session_id.clone()),
                avatar: Some(proposal.avatar.clone()),
                provider: Some(proposal.provider.clone()),
                model: proposal.model.clone(),
                effort: proposal.effort.clone(),
                own_session_ids: vec![proposal.home_session_id.clone()],
                shares_purpose: Some(true),
                ..Default::default()
            });
            save_bots(&mut tx, &current, next).await?;
        }

        let choices = if approved {
            vec![vec![0]]
        } else {
            vec![vec![1]]
        };
        let (mut result, inserted) =
            answer_room_question_in(&mut tx, new, &choices, &[], now).await?;
        if inserted {
            result.text = if approved {
                format!("Bot \"{}\" was created.", proposal.name)
            } else {
                format!("Bot creation for \"{}\" was cancelled.", proposal.name)
            };
            sqlx::query("UPDATE roomMessages SET text=? WHERE id=?")
                .bind(&result.text)
                .bind(&result.id)
                .execute(&mut *tx)
                .await?;
        }
        tx.commit().await?;
        Ok((result, inserted))
    }
}

pub(super) async fn answer_room_question_in(
    tx: &mut SqliteConnection,
    mut new: NewRoomMessage,
    answers: &[Vec<usize>],
    own: &[Option<String>],
    now: DateTime<Utc>,
) -> Result<(RoomMessage, bool)> {
    let question = new.reply_to.clone().context("Question not found")?;
    let asked = read(&mut *tx, &question)
        .await?
        .context("Question not found")?;
    let own = written_by_user(asked.items.len(), own)?;
    new.text = chosen(&asked.items, answers, &own)?;
    let own = own.iter().any(Option::is_some).then_some(own);
    let own = own.map(|own| serde_json::to_string(&own)).transpose()?;
    if find(&mut *tx, &new.id).await?.is_none() {
        let closed = sqlx::query("UPDATE roomQuestions SET answers=?,own=?,closedAt=?,answeredBy=? WHERE messageId=? AND closedAt IS NULL")
            .bind(serde_json::to_string(answers)?).bind(own).bind(format_timestamp(now)).bind(&new.id).bind(&question)
            .execute(&mut *tx).await?;
        if closed.rows_affected() != 1 {
            bail!("The question is no longer open");
        }
    }
    let delivery = new.target.as_ref().map(|_| RoomDelivery::Queued);
    let stored = post(tx, &new, delivery, now).await?;
    Ok(stored)
}

#[cfg(test)]
#[path = "room_question_store_tests.rs"]
mod room_question_store_tests;
