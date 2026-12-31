//! Work the lead of the group chat gives to another Bot. It is an assignment
//! like that of an Agent, so it has the same card, report and check, but its
//! worker is a Bot: nothing runs in a Terminal, and how far it is follows from
//! the messages that carry it to the chat of that Bot.
use super::{
    bot_assignment_models::{
        BotAssignment, BotAssignmentEvent, BotAssignmentState, NewBotAssignment,
    },
    bot_assignment_store::{advance, excerpt, find, insert, refuse_dispatch},
    bot_wake_store::{enqueue_answered, from_column, to_column},
    management_bot_store::bots_in,
    room_question_store::close_of_work,
    room_store::{find as find_message, insert_step, prune, shorten, RoomDelivery, RoomMessage},
    store::format_timestamp,
    RuntimeStore,
};
use anyhow::{bail, Context, Result};
use chrono::{DateTime, Utc};
use sqlx::SqliteConnection;
use std::collections::HashMap;

/// The profile of an assignment whose worker is a Bot.
pub const BOT_WORKER: &str = "bot";
/// Only the lead gives work to Bots.
pub const NOT_THE_LEAD: &str = "not_the_lead";
/// It gets the next work once this one was reported.
pub const BOT_ALREADY_WORKS: &str = "bot_already_works";
const NO_BOT: &str = "Bot not found";

/// Where an assignment stands among others. Nothing is handed on yet, so each
/// one is the first of its own chain. It is recorded from the beginning, so
/// that work of now still has it when that changes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorkChain {
    /// Who gave the first work of the chain out.
    pub origin_bot_id: Option<String>,
    pub root_id: Option<String>,
    /// The work this one is a part of.
    pub parent_id: Option<String>,
    pub depth: i64,
    /// None is this Host.
    pub origin_host_id: Option<String>,
    pub host_id: Option<String>,
}

impl BotAssignment {
    pub fn is_of_a_bot(&self) -> bool {
        self.worker_bot_id.is_some()
    }
}

/// Messages of this work the Bot has not answered yet.
async fn unanswered(connection: &mut SqliteConnection, work: &str) -> Result<bool> {
    Ok(sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM roomMessages WHERE delivery='answering' AND targetKind='assignment' AND targetId=?)")
        .bind(work)
        .fetch_one(connection)
        .await?)
}

/// The work of Bots that these messages belong to.
pub(super) async fn works_of(
    connection: &mut SqliteConnection,
    messages: &[String],
) -> Result<Vec<String>> {
    if messages.is_empty() {
        return Ok(Vec::new());
    }
    Ok(sqlx::query_scalar("SELECT DISTINCT a.id FROM roomMessages m JOIN botAssignments a ON a.id=m.targetId AND a.workerBotId IS NOT NULL WHERE m.targetKind='assignment' AND m.id IN (SELECT value FROM json_each(?))")
        .bind(serde_json::to_string(messages)?)
        .fetch_all(connection)
        .await?)
}

/// A turn ended without its result, so the lead has to hear of it.
async fn end_unfinished(
    connection: &mut SqliteConnection,
    work: &str,
    said: &str,
    now: DateTime<Utc>,
) -> Result<()> {
    let (said, truncated) = excerpt(said);
    sqlx::query("UPDATE botAssignments SET report=?,reportTruncated=?,untold=1 WHERE id=?")
        .bind(Some(said).filter(|said| !said.is_empty()))
        .bind(truncated)
        .bind(work)
        .execute(&mut *connection)
        .await?;
    advance(connection, work, BotAssignmentEvent::Stopped, now).await?;
    Ok(())
}

/// Runs in the transaction that settles the messages a Bot answered with
/// `said`, so the report can neither be lost nor told twice. The work goes on
/// as long as the Bot still has to answer another message of it.
pub(super) async fn end_work_turn(
    connection: &mut SqliteConnection,
    work: &str,
    said: &str,
    complete: bool,
    now: DateTime<Utc>,
) -> Result<()> {
    use BotAssignmentState as State;
    let Some(mut item) = find(connection, work).await? else {
        return Ok(());
    };
    if item.state == State::Preparing {
        item = advance(connection, work, BotAssignmentEvent::Begun, now)
            .await?
            .0;
    }
    let goes_on = unanswered(connection, work).await?;
    let under_way = matches!(item.state, State::Running | State::NeedsInput);
    let asks: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM roomQuestions WHERE assignmentId=? AND closedAt IS NULL)",
    )
    .bind(work)
    .fetch_one(&mut *connection)
    .await?;
    if under_way && !goes_on && !complete {
        return end_unfinished(connection, work, said, now).await;
    }
    if under_way && !goes_on && !asks {
        let report = Some(said.to_owned()).filter(|said| !said.is_empty());
        advance(
            connection,
            work,
            BotAssignmentEvent::Reported { report },
            now,
        )
        .await?;
        return Ok(());
    }
    // Only an answer in between, or the words beside a question.
    let said = shorten(said);
    let step = match said.is_empty() {
        true => None,
        false => {
            let origin = super::room_store::origin_of(connection, work).await?;
            insert_step(connection, &item, None, &said, origin, now).await?
        }
    };
    if under_way && !goes_on {
        advance(connection, work, BotAssignmentEvent::NeedsInput, now).await?;
    } else if let Some(step) = step.filter(|_| under_way && complete) {
        enqueue_answered(connection, &item, &step, now).await?;
    }
    Ok(())
}

impl RuntimeStore {
    pub(super) async fn migrate_bot_work(&self) -> Result<()> {
        for (column, definition) in [
            ("workerBotId", "TEXT"),
            ("originBotId", "TEXT"),
            ("rootId", "TEXT"),
            ("parentId", "TEXT"),
            ("depth", "INTEGER NOT NULL DEFAULT 1"),
            ("originHostId", "TEXT"),
            ("hostId", "TEXT"),
        ] {
            self.ensure_column("botAssignments", column, definition)
                .await?;
        }
        Ok(())
    }

    /// Records work for a Bot together with the message that carries it. All
    /// limits are checked in the same transaction.
    pub async fn create_bot_work(
        &self,
        new: NewBotAssignment,
        worker: &str,
        about: Option<&str>,
        now: DateTime<Utc>,
    ) -> Result<(BotAssignment, RoomMessage)> {
        let mut tx = self.pool().begin_with("BEGIN IMMEDIATE").await?;
        let lead: Option<Option<String>> = sqlx::query_scalar("SELECT leadBotId FROM roomState")
            .fetch_optional(&mut *tx)
            .await?;
        if lead.flatten().as_ref() != Some(&new.bot_id) || worker == new.bot_id {
            bail!(NOT_THE_LEAD);
        }
        let bots = bots_in(&mut tx).await?;
        let lead = bots
            .bot(&new.bot_id)
            .filter(|bot| !bot.archived && bot.session_ids.contains(&new.chat_id));
        let known = bots.bot(worker).filter(|bot| !bot.archived);
        let (Some(lead), Some(known)) = (lead, known) else {
            bail!(NO_BOT);
        };
        let busy: bool = sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM botAssignments WHERE workerBotId=? AND state IN ('preparing','running','needsInput','uncertain'))")
            .bind(worker)
            .fetch_one(&mut *tx)
            .await?;
        if busy {
            bail!(BOT_ALREADY_WORKS);
        }
        refuse_dispatch(&mut tx, &new.bot_id, &new.workspace_id).await?;
        let new = NewBotAssignment {
            profile_id: BOT_WORKER.into(),
            profile_name: known.name.clone(),
            ..new
        };
        let id = insert(&mut tx, &new, now).await?.id;
        sqlx::query("UPDATE botAssignments SET workerBotId=? WHERE id=?")
            .bind(worker)
            .bind(&id)
            .execute(&mut *tx)
            .await?;
        let message = uuid::Uuid::new_v4().to_string();
        sqlx::query("INSERT INTO roomMessages(id,projectId,workspaceId,author,authorId,authorName,text,replyTo,targetKind,targetId,targetName,delivery,createdAt) VALUES(?,NULLIF(?,''),NULLIF(?,''),'bot',?,?,?,?,'assignment',?,?,?,?)")
            .bind(&message).bind(&new.project_id).bind(&new.workspace_id).bind(&new.bot_id)
            .bind(&lead.name).bind(&new.task).bind(about).bind(&id).bind(&known.name)
            .bind(to_column(RoomDelivery::Queued)?).bind(format_timestamp(now))
            .execute(&mut *tx).await?;
        prune(
            &mut tx,
            Some(&new.project_id)
                .filter(|id| !id.is_empty())
                .map(String::as_str),
        )
        .await?;
        let item = find(&mut tx, &id).await?.context("Assignment not found")?;
        let message = find_message(&mut tx, &message)
            .await?
            .context("Room message was not stored")?;
        tx.commit().await?;
        Ok((item, message))
    }

    /// Brings the work of Bots to where its messages are. Asking again changes
    /// nothing, so it also settles what a Host left behind that ended in
    /// between. Returns what changed.
    pub async fn follow_bot_work(&self, now: DateTime<Utc>) -> Result<Vec<BotAssignment>> {
        use BotAssignmentState as State;
        // The last two: a message is read right now, one is still on its way.
        let all: Vec<(String, String, bool, bool)> = sqlx::query_as("SELECT a.id,a.state,EXISTS(SELECT 1 FROM roomMessages m WHERE m.delivery='answering' AND m.targetKind='assignment' AND m.targetId=a.id) AS reads,EXISTS(SELECT 1 FROM roomMessages m WHERE m.delivery IN ('queued','sending') AND m.targetKind='assignment' AND m.targetId=a.id) AS waits FROM botAssignments a WHERE a.workerBotId IS NOT NULL AND a.state IN ('preparing','running','needsInput','reported','stopped')")
            .fetch_all(self.pool())
            .await?;
        let mut changed = Vec::new();
        for (id, state, reads, waits) in all {
            let state: State = from_column(state)?;
            let moves = match state {
                State::Preparing => reads || !waits,
                State::Running => !reads && !waits,
                _ => reads,
            };
            if !moves {
                continue;
            }
            let mut tx = self.pool().begin_with("BEGIN IMMEDIATE").await?;
            // An end may have been stored since the look above.
            if find(&mut tx, &id)
                .await?
                .is_none_or(|item| item.state != state)
                || unanswered(&mut tx, &id).await? != reads
            {
                continue;
            }
            let last: Option<(Option<String>, Option<String>)> = sqlx::query_as("SELECT delivery,problem FROM roomMessages WHERE targetKind='assignment' AND targetId=? ORDER BY sequence DESC LIMIT 1")
                .bind(&id)
                .fetch_optional(&mut *tx)
                .await?;
            let (delivery, problem) = last.unwrap_or_default();
            let delivery: Option<RoomDelivery> = delivery.map(from_column).transpose()?;
            let error = problem.unwrap_or_else(|| "The Bot did not get the work.".into());
            let event = match (state, reads) {
                (State::Preparing, true) => BotAssignmentEvent::Begun,
                (State::Preparing, false) => match delivery {
                    Some(RoomDelivery::Cancelled) => BotAssignmentEvent::Stopped,
                    Some(RoomDelivery::Failed) | None => BotAssignmentEvent::Failed { error },
                    Some(_) => BotAssignmentEvent::Uncertain { error },
                },
                (State::Running, _) => {
                    end_unfinished(&mut tx, &id, "", now).await?;
                    changed.extend(find(&mut tx, &id).await?);
                    tx.commit().await?;
                    continue;
                }
                _ => {
                    close_of_work(&mut tx, &id, now).await?;
                    BotAssignmentEvent::Resumed
                }
            };
            changed.push(advance(&mut tx, &id, event, now).await?.0);
            tx.commit().await?;
        }
        Ok(changed)
    }

    /// The user or the lead calls it off. What the Bot still says in that turn
    /// is no report any more.
    pub async fn stop_bot_work(&self, id: &str, now: DateTime<Utc>) -> Result<BotAssignment> {
        let mut tx = self.pool().begin_with("BEGIN IMMEDIATE").await?;
        sqlx::query("UPDATE roomMessages SET delivery=CASE delivery WHEN 'queued' THEN 'cancelled' ELSE 'interrupted' END,problem=NULL WHERE targetKind='assignment' AND targetId=? AND delivery IN ('queued','sending','answering')")
            .bind(id)
            .execute(&mut *tx)
            .await?;
        close_of_work(&mut tx, id, now).await?;
        let (item, _) = advance(&mut tx, id, BotAssignmentEvent::Stopped, now).await?;
        tx.commit().await?;
        Ok(item)
    }

    /// The work of Bots that messages on their way belong to, by its ID.
    pub async fn bot_work_with_messages(&self) -> Result<HashMap<String, BotAssignment>> {
        sqlx::query("SELECT * FROM botAssignments WHERE workerBotId IS NOT NULL AND id IN (SELECT targetId FROM roomMessages WHERE targetKind='assignment' AND delivery IN ('queued','sending','answering'))")
            .fetch_all(self.pool())
            .await?
            .iter()
            .map(|row| super::bot_assignment_store::assignment(row).map(|item| (item.id.clone(), item)))
            .collect()
    }

    /// Whether the lead still waits for work of this Bot or has to check it.
    pub async fn has_open_bot_work(&self, worker_bot: &str) -> Result<bool> {
        let found = sqlx::query("SELECT 1 FROM botAssignments WHERE workerBotId=? AND state IN ('preparing','running','needsInput','uncertain','reported') LIMIT 1")
            .bind(worker_bot)
            .fetch_optional(self.pool())
            .await?;
        Ok(found.is_some())
    }

    /// What each Bot works on for the lead right now, by Bot.
    pub async fn bot_work_under_way(&self) -> Result<Vec<BotAssignment>> {
        sqlx::query("SELECT * FROM botAssignments WHERE workerBotId IS NOT NULL AND state IN ('preparing','running','needsInput','uncertain') ORDER BY createdAt,rowid")
            .fetch_all(self.pool())
            .await?
            .iter()
            .map(super::bot_assignment_store::assignment)
            .collect()
    }
}

#[cfg(test)]
#[path = "bot_lead_work_store_tests.rs"]
mod tests;
