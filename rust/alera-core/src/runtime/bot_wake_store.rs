//! Notices that wait until a Bot can be told about its worker. Rows are only
//! written with the state change that causes them, see `bot_assignment_store`.
use super::{
    bot_assignment_models::{BotAssignment, BotAssignmentState},
    store::{format_timestamp, parse_timestamp},
    unaccepted_work_store::TURN_MASK,
    RuntimeStore,
};
use anyhow::{bail, Result};
use chrono::{DateTime, Utc};
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use serde_json::Value;
use sqlx::{sqlite::SqliteRow, Row, SqliteConnection};
use uuid::Uuid;

/// The unique key lets one turn of a worker wake its Bot once per cause.
pub(super) const BOT_WAKE_SCHEMA: &[&str] = &[
    "CREATE TABLE IF NOT EXISTS botWakes (
        id TEXT PRIMARY KEY,
        assignmentId TEXT NOT NULL REFERENCES botAssignments(id) ON DELETE CASCADE,
        cause TEXT NOT NULL,
        turnSequence INTEGER NOT NULL,
        botId TEXT NOT NULL,
        chatId TEXT NOT NULL,
        state TEXT NOT NULL,
        batchId TEXT,
        blockedReason TEXT,
        createdAt TEXT NOT NULL,
        sentAt TEXT,
        UNIQUE(assignmentId,cause,turnSequence)
    );",
    "CREATE INDEX IF NOT EXISTS botWakeStateIdx ON botWakes(state,createdAt);",
    "CREATE INDEX IF NOT EXISTS botWakeBotIdx ON botWakes(botId,sentAt);",
    // Why the lead was woken, see `bot_wake_limit_store`.
    "CREATE TABLE IF NOT EXISTS leadWakeLog (
        batchId TEXT PRIMARY KEY,
        botId TEXT NOT NULL,
        sentAt TEXT NOT NULL,
        reason TEXT NOT NULL,
        notices INTEGER NOT NULL,
        causes TEXT NOT NULL
    );",
    "CREATE INDEX IF NOT EXISTS leadWakeLogIdx ON leadWakeLog(botId,sentAt);",
];

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum BotWakeCause {
    Reported,
    NeedsInput,
    Failed,
    Lost,
    Uncertain,
    /// It works, but nothing was heard from it for long. The turn is the
    /// number of this stall, so each one is told once.
    Stalled,
    /// Another Agent works in the same worktree. Told once per assignment.
    Shared,
    /// Its turn failed, or it was interrupted or closed after it had said
    /// something that nobody was woken by, because its work in the background
    /// still ran.
    Interrupted,
    /// It answered a message of the Bot while its work in the background still
    /// runs. The report comes later.
    Answered,
    /// A held worker turn posted progress without answering an instruction.
    Progress,
    /// Its report waits for long and nobody said why.
    Unaccepted,
    /// It has been working continuously for long without ending the turn.
    LongRunning,
    /// The user asks to check its report, see `lead_check_store`.
    CheckRequested,
    /// A queued message for the worker could not be delivered (or its outcome
    /// became unknown when the Terminal closed or Agent ended).
    Undelivered,
    /// The worker stopped because its quota or rate limit was reached.
    QuotaPaused,
    /// Reset time arrived, but a quota/upgrade menu is still open on screen.
    QuotaMenuOpen,
    /// The conversation of work that was handed over began to work again.
    HandedOverResumed,
    /// The user typed to its Agent in its Terminal.
    UserTyped,
    /// The user answered, in its Terminal, what its screen asked.
    TerminalAnswered,
    /// Somebody typed or answered in its Terminal, and Alera cannot tell the
    /// user from a program there.
    UnconfirmedInput,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum BotWakeState {
    Queued,
    Sending,
    Delivered,
    /// The Bot read the report itself before it could be told.
    Consumed,
    /// It is unknown whether the message arrived, so it is not sent again.
    Uncertain,
}

/// Columns hold the same names as the JSON an app reads.
pub(super) fn to_column(value: impl Serialize) -> Result<String> {
    match serde_json::to_value(value)? {
        Value::String(name) => Ok(name),
        _ => bail!("Not a plain name"),
    }
}

pub(super) fn from_column<T: DeserializeOwned>(name: String) -> Result<T> {
    Ok(serde_json::from_value(Value::String(name))?)
}

impl BotWakeCause {
    /// A worker the user stopped, or a result already accepted, is no news.
    pub(super) fn after(state: BotAssignmentState) -> Option<Self> {
        match state {
            BotAssignmentState::Reported => Some(Self::Reported),
            BotAssignmentState::NeedsInput => Some(Self::NeedsInput),
            BotAssignmentState::Failed => Some(Self::Failed),
            BotAssignmentState::Lost => Some(Self::Lost),
            BotAssignmentState::Uncertain => Some(Self::Uncertain),
            BotAssignmentState::Preparing
            | BotAssignmentState::Running
            | BotAssignmentState::Accepted
            | BotAssignmentState::Stopped => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BotWake {
    pub id: String,
    pub assignment_id: String,
    pub cause: BotWakeCause,
    pub turn_sequence: i64,
    pub bot_id: String,
    pub chat_id: String,
    pub state: BotWakeState,
    pub batch_id: Option<String>,
    pub blocked_reason: Option<String>,
    pub created_at: DateTime<Utc>,
    pub sent_at: Option<DateTime<Utc>>,
    /// The words of the worker it tells about, when these are no report.
    pub message_id: Option<String>,
    /// The user asked to hand it to the lead now instead of waiting.
    pub hurried: bool,
}

/// A notice written by a newer Host must not stop the whole queue.
fn known_cause(row: &SqliteRow) -> bool {
    row.try_get::<String, _>("cause")
        .is_ok_and(|name| from_column::<BotWakeCause>(name).is_ok())
}

fn wake(row: &SqliteRow) -> Result<BotWake> {
    Ok(BotWake {
        id: row.try_get("id")?,
        assignment_id: row.try_get("assignmentId")?,
        cause: from_column(row.try_get("cause")?)?,
        turn_sequence: row.try_get("turnSequence")?,
        bot_id: row.try_get("botId")?,
        chat_id: row.try_get("chatId")?,
        state: from_column(row.try_get("state")?)?,
        batch_id: row.try_get("batchId")?,
        blocked_reason: row.try_get("blockedReason")?,
        created_at: parse_timestamp(&row.try_get::<String, _>("createdAt")?),
        sent_at: row
            .try_get::<Option<String>, _>("sentAt")?
            .map(|value| parse_timestamp(&value)),
        message_id: row.try_get("messageId")?,
        hurried: row.try_get::<Option<String>, _>("hurriedAt")?.is_some(),
    })
}

pub(super) async fn enqueue(
    connection: &mut SqliteConnection,
    assignment: &BotAssignment,
    cause: BotWakeCause,
    now: DateTime<Utc>,
) -> Result<()> {
    sqlx::query("INSERT INTO botWakes(id,assignmentId,cause,turnSequence,botId,chatId,state,createdAt) VALUES(?,?,?,?,?,?,'queued',?) ON CONFLICT(assignmentId,cause,turnSequence) DO NOTHING")
        .bind(Uuid::new_v4().to_string())
        .bind(&assignment.id)
        .bind(to_column(cause)?)
        .bind(assignment.turn_sequence)
        .bind(&assignment.bot_id)
        .bind(&assignment.chat_id)
        .bind(format_timestamp(now))
        .execute(connection)
        .await?;
    Ok(())
}

/// One notice waits at a time. What happens until it leaves is told with it.
pub(super) async fn enqueue_once(
    connection: &mut SqliteConnection,
    assignment: &BotAssignment,
    cause: BotWakeCause,
    now: DateTime<Utc>,
) -> Result<()> {
    let waiting: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM botWakes WHERE assignmentId=? AND cause=? AND state='queued')",
    )
    .bind(&assignment.id)
    .bind(to_column(cause)?)
    .fetch_one(&mut *connection)
    .await?;
    if !waiting {
        enqueue_next(connection, assignment, cause, now).await?;
    }
    Ok(())
}

/// For what can happen several times within one turn sequence.
async fn enqueue_next(
    connection: &mut SqliteConnection,
    assignment: &BotAssignment,
    cause: BotWakeCause,
    now: DateTime<Utc>,
) -> Result<i64> {
    let count: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM botWakes WHERE assignmentId=? AND cause=?")
            .bind(&assignment.id)
            .bind(to_column(cause)?)
            .fetch_one(&mut *connection)
            .await?;
    let numbered = BotAssignment {
        turn_sequence: count + 1,
        ..assignment.clone()
    };
    enqueue(connection, &numbered, cause, now).await?;
    Ok(numbered.turn_sequence)
}

pub(super) async fn enqueue_interrupted(
    connection: &mut SqliteConnection,
    assignment: &BotAssignment,
    now: DateTime<Utc>,
) -> Result<()> {
    enqueue_next(connection, assignment, BotWakeCause::Interrupted, now).await?;
    Ok(())
}

/// `answer` is the message in the group chat.
pub(super) async fn enqueue_answered(
    connection: &mut SqliteConnection,
    assignment: &BotAssignment,
    answer: &str,
    now: DateTime<Utc>,
) -> Result<()> {
    let sequence = enqueue_next(connection, assignment, BotWakeCause::Answered, now).await?;
    sqlx::query(
        "UPDATE botWakes SET messageId=? WHERE assignmentId=? AND cause='answered' AND turnSequence=?",
    )
    .bind(answer)
    .bind(&assignment.id)
    .bind(sequence)
    .execute(connection)
    .await?;
    Ok(())
}

pub(super) async fn enqueue_progress(
    connection: &mut SqliteConnection,
    assignment: &BotAssignment,
    message: &str,
    now: DateTime<Utc>,
) -> Result<()> {
    let eligible: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM roomState WHERE id=1 AND leadBotId=?)
          AND NOT EXISTS(SELECT 1 FROM botWakes WHERE assignmentId=? AND cause IN ('answered','progress') AND messageId=?)"
    ).bind(&assignment.bot_id).bind(&assignment.id).bind(message)
        .fetch_one(&mut *connection).await?;
    if eligible {
        let sequence = enqueue_next(connection, assignment, BotWakeCause::Progress, now).await?;
        sqlx::query(
            "UPDATE botWakes SET messageId=? WHERE assignmentId=? AND cause='progress' AND turnSequence=?",
        ).bind(message).bind(&assignment.id).bind(sequence).execute(connection).await?;
    }
    Ok(())
}

/// `message_id` is the Bot's room message that was not delivered.
pub(super) async fn enqueue_undelivered(
    connection: &mut SqliteConnection,
    assignment: &BotAssignment,
    message_id: &str,
    now: DateTime<Utc>,
) -> Result<()> {
    let sequence = enqueue_next(connection, assignment, BotWakeCause::Undelivered, now).await?;
    sqlx::query(
        "UPDATE botWakes SET messageId=? WHERE assignmentId=? AND cause='undelivered' AND turnSequence=?",
    )
    .bind(message_id)
    .bind(&assignment.id)
    .bind(sequence)
    .execute(connection)
    .await?;
    Ok(())
}

impl BotWake {
    /// Whether the notice still says something new about the work. A worker
    /// that went on, or was already accepted, needs no message.
    pub fn is_current(&self, assignment: &BotAssignment) -> bool {
        if self.cause == BotWakeCause::Progress {
            return assignment.state == BotAssignmentState::Running;
        }
        if matches!(self.cause, BotWakeCause::Stalled | BotWakeCause::Shared) {
            // Whether it still holds is only seen in the live Terminals.
            // External work is also silent while nobody claims it.
            return assignment.state == BotAssignmentState::Running
                || (assignment.is_external()
                    && matches!(
                        assignment.state,
                        BotAssignmentState::Preparing
                            | BotAssignmentState::NeedsInput
                            | BotAssignmentState::Reported
                    ));
        }
        // An answer, an undelivered message and what the user did stay
        // relevant, whatever became of the work since.
        if matches!(
            self.cause,
            BotWakeCause::Answered
                | BotWakeCause::HandedOverResumed
                | BotWakeCause::Undelivered
                | BotWakeCause::UserTyped
                | BotWakeCause::TerminalAnswered
                | BotWakeCause::UnconfirmedInput
        ) {
            return true;
        }
        if matches!(
            self.cause,
            BotWakeCause::Interrupted | BotWakeCause::QuotaPaused | BotWakeCause::QuotaMenuOpen
        ) {
            return assignment.state == BotAssignmentState::Stopped;
        }
        if matches!(
            self.cause,
            BotWakeCause::Unaccepted | BotWakeCause::CheckRequested
        ) {
            return assignment.state == BotAssignmentState::Reported
                && assignment.turn_sequence == self.turn_sequence & TURN_MASK;
        }
        if self.cause == BotWakeCause::LongRunning {
            return assignment.state == BotAssignmentState::Running
                && assignment.waiting_since.is_none()
                && assignment.turn_sequence == self.turn_sequence & TURN_MASK;
        }
        BotWakeCause::after(assignment.state) == Some(self.cause)
            && assignment.turn_sequence == self.turn_sequence
    }
}

/// How many stalls of this work were told, or None while one is on its way or
/// this silence was told.
async fn stalls_before(
    connection: &mut SqliteConnection,
    assignment_id: &str,
    progress: DateTime<Utc>,
) -> Result<Option<i64>> {
    let (count, open, last): (i64, i64, Option<String>) = sqlx::query_as("SELECT COUNT(*),COALESCE(SUM(state IN ('queued','sending')),0),MAX(createdAt) FROM botWakes WHERE assignmentId=? AND cause='stalled'")
        .bind(assignment_id)
        .fetch_one(connection)
        .await?;
    let told = open > 0 || last.is_some_and(|last| parse_timestamp(&last) >= progress);
    Ok((!told).then_some(count))
}

async fn told_of_sharing(
    connection: &mut SqliteConnection,
    running: &[&BotAssignment],
) -> Result<bool> {
    for item in running {
        let told: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM botWakes WHERE assignmentId=? AND cause='shared'",
        )
        .bind(&item.id)
        .fetch_one(&mut *connection)
        .await?;
        if told > 0 {
            return Ok(true);
        }
    }
    Ok(false)
}

impl RuntimeStore {
    /// Commits before the message is sent, so a crash in between can never
    /// send it twice. Fails when any of the notices is no longer waiting.
    pub async fn claim_bot_wakes(
        &self,
        ids: &[String],
        batch: &str,
        now: DateTime<Utc>,
    ) -> Result<()> {
        let mut tx = self.begin_write().await?;
        for id in ids {
            let changed = sqlx::query("UPDATE botWakes SET state='sending',batchId=?,sentAt=?,blockedReason=NULL WHERE id=? AND state='queued'")
                .bind(batch)
                .bind(format_timestamp(now))
                .bind(id)
                .execute(&mut *tx)
                .await?
                .rows_affected();
            if changed != 1 {
                bail!("A notice was already handled");
            }
        }
        tx.commit().await?;
        Ok(())
    }

    pub async fn finish_bot_wakes(&self, batch: &str, delivered: bool) -> Result<()> {
        // A message that was refused was never sent, so it does not count.
        let change = if delivered {
            "state='delivered'"
        } else {
            "state='queued',batchId=NULL,sentAt=NULL"
        };
        sqlx::query(sqlx::AssertSqlSafe(format!(
            "UPDATE botWakes SET {change} WHERE batchId=? AND state='sending'"
        )))
        .bind(batch)
        .execute(self.pool())
        .await?;
        Ok(())
    }

    pub async fn sending_bot_wakes(&self) -> Result<Vec<BotWake>> {
        sqlx::query("SELECT * FROM botWakes WHERE state='sending' ORDER BY createdAt,rowid")
            .fetch_all(self.pool())
            .await?
            .iter()
            .filter(|row| known_cause(row))
            .map(wake)
            .collect()
    }

    /// A Host that ended while it sent a message cannot know whether it
    /// arrived.
    pub async fn settle_interrupted_bot_wakes(&self) -> Result<()> {
        sqlx::query("UPDATE botWakes SET state='uncertain' WHERE state='sending'")
            .execute(self.pool())
            .await?;
        Ok(())
    }

    /// Told once for each time nothing was heard since `progress`, also when
    /// it is unknown whether the last notice arrived.
    pub async fn note_stalled_bot_worker(
        &self,
        assignment: &BotAssignment,
        progress: DateTime<Utc>,
        now: DateTime<Utc>,
    ) -> Result<bool> {
        // A silence that was told is looked at again and again.
        {
            let mut connection = self.pool().acquire().await?;
            if stalls_before(&mut connection, &assignment.id, progress)
                .await?
                .is_none()
            {
                return Ok(false);
            }
        }
        let mut tx = self.begin_write().await?;
        let Some(count) = stalls_before(&mut tx, &assignment.id, progress).await? else {
            return Ok(false);
        };
        let stall = BotAssignment {
            turn_sequence: count + 1,
            ..assignment.clone()
        };
        enqueue(&mut tx, &stall, BotWakeCause::Stalled, now).await?;
        tx.commit().await?;
        Ok(true)
    }

    /// `running` is what one Bot has under way in one worktree. It is told
    /// about the other Agent there once.
    pub async fn note_shared_worktree(
        &self,
        running: &[&BotAssignment],
        now: DateTime<Utc>,
    ) -> Result<bool> {
        let Some(first) = running.first() else {
            return Ok(false);
        };
        {
            let mut connection = self.pool().acquire().await?;
            if told_of_sharing(&mut connection, running).await? {
                return Ok(false);
            }
        }
        let mut tx = self.begin_write().await?;
        if told_of_sharing(&mut tx, running).await? {
            return Ok(false);
        }
        enqueue(&mut tx, first, BotWakeCause::Shared, now).await?;
        tx.commit().await?;
        Ok(true)
    }

    /// It passed before anyone was told, so it may be told another time.
    pub async fn drop_bot_wake(&self, id: &str) -> Result<()> {
        sqlx::query("DELETE FROM botWakes WHERE id=? AND state='queued'")
            .bind(id)
            .execute(self.pool())
            .await?;
        Ok(())
    }

    pub async fn consume_bot_wake(&self, id: &str) -> Result<()> {
        sqlx::query("UPDATE botWakes SET state='consumed' WHERE id=? AND state='queued'")
            .bind(id)
            .execute(self.pool())
            .await?;
        Ok(())
    }

    /// The Bot has seen the state of this work in its own turn.
    pub async fn consume_bot_assignment_wakes(&self, assignment: &str) -> Result<()> {
        sqlx::query("UPDATE botWakes SET state='consumed' WHERE assignmentId=? AND state='queued'")
            .bind(assignment)
            .execute(self.pool())
            .await?;
        Ok(())
    }

    /// The same after someone ended the work on purpose. What its Agent had
    /// said before is still news.
    pub async fn consume_ended_bot_wakes(&self, assignment: &str) -> Result<()> {
        sqlx::query("UPDATE botWakes SET state='consumed' WHERE assignmentId=? AND state='queued' AND cause NOT IN ('interrupted','answered')")
            .bind(assignment)
            .execute(self.pool())
            .await?;
        Ok(())
    }

    /// A report that waits to be merged leaves at the next look. Says whether
    /// one was waiting.
    pub async fn hurry_bot_report(&self, assignment: &str, now: DateTime<Utc>) -> Result<bool> {
        let changed = sqlx::query("UPDATE botWakes SET hurriedAt=? WHERE assignmentId=? AND cause='reported' AND state='queued'")
            .bind(format_timestamp(now))
            .bind(assignment)
            .execute(self.pool())
            .await?
            .rows_affected();
        Ok(changed > 0)
    }

    /// Every call is news of its own: a notice that was already delivered must
    /// not swallow a later one. The callers make sure each thing is told once.
    pub async fn enqueue_quota_pause_wake(
        &self,
        assignment: &BotAssignment,
        cause: BotWakeCause,
        now: DateTime<Utc>,
    ) -> Result<()> {
        let mut tx = self.begin_write().await?;
        enqueue_once(&mut tx, assignment, cause, now).await?;
        tx.commit().await?;
        Ok(())
    }

    /// Told once for each handed over assignment.
    pub async fn note_handed_over_resumed(
        &self,
        assignment: &BotAssignment,
        now: DateTime<Utc>,
    ) -> Result<()> {
        let once = BotAssignment {
            turn_sequence: 1,
            ..assignment.clone()
        };
        let mut tx = self.begin_write().await?;
        enqueue(&mut tx, &once, BotWakeCause::HandedOverResumed, now).await?;
        tx.commit().await?;
        Ok(())
    }

    pub async fn block_bot_wakes(&self, chat: &str, reason: &str) -> Result<()> {
        // The reason is mostly the one that is saved already. A change takes
        // the write lock as a transaction, so that the wait for it is counted.
        let news: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM botWakes WHERE chatId=?1 AND state='queued' AND blockedReason IS NOT ?2)",
        )
        .bind(chat)
        .bind(reason)
        .fetch_one(self.pool())
        .await?;
        if !news {
            return Ok(());
        }
        let mut tx = self.begin_write().await?;
        sqlx::query("UPDATE botWakes SET blockedReason=?1 WHERE chatId=?2 AND state='queued' AND blockedReason IS NOT ?1")
            .bind(reason)
            .bind(chat)
            .execute(&mut *tx)
            .await?;
        tx.commit().await?;
        Ok(())
    }

    /// Oldest first, which is the order a Bot should hear about them.
    pub async fn queued_bot_wakes(&self) -> Result<Vec<BotWake>> {
        sqlx::query("SELECT * FROM botWakes WHERE state='queued' ORDER BY createdAt,rowid")
            .fetch_all(self.pool())
            .await?
            .iter()
            .filter(|row| known_cause(row))
            .map(wake)
            .collect()
    }

    /// Batches sent to a Bot since `since`. Several notices in one message
    /// cost one turn, so they count once.
    pub async fn bot_wake_batches_since(&self, bot: &str, since: DateTime<Utc>) -> Result<i64> {
        Ok(sqlx::query_scalar(
            "SELECT COUNT(DISTINCT batchId) FROM botWakes WHERE botId=? AND sentAt>=?",
        )
        .bind(bot)
        .bind(format_timestamp(since))
        .fetch_one(self.pool())
        .await?)
    }
}

#[cfg(test)]
mod newer_host_tests {
    use super::*;

    #[tokio::test]
    async fn a_cause_of_a_newer_host_does_not_stop_the_queue() {
        let dir = tempfile::tempdir().unwrap();
        let store = RuntimeStore::open_for_test(dir.path()).await.unwrap();
        let now = Utc::now();
        let bots = crate::runtime::ManagementBots {
            revision: 1,
            bots: vec![crate::runtime::ManagementBot {
                id: "bot".into(),
                name: "Bot".into(),
                session_ids: vec!["chat".into()],
                ..Default::default()
            }],
            ..Default::default()
        };
        store
            .set_metadata("management.bots.v1", &serde_json::to_string(&bots).unwrap())
            .await
            .unwrap();
        let item = store
            .create_bot_assignment(
                crate::runtime::NewBotAssignment {
                    id: "a".into(),
                    bot_id: "bot".into(),
                    chat_id: "chat".into(),
                    title: Some("a".into()),
                    task: "Work".into(),
                    project_id: "project".into(),
                    workspace_id: "w".into(),
                    workspace_instance_id: "i".into(),
                    workspace_name: "Main".into(),
                    profile_id: "codex".into(),
                    profile_name: "Codex".into(),
                    agent_type: "codex".into(),
                },
                now,
            )
            .await
            .unwrap();
        drop(item);
        let item = store.bot_assignment("a").await.unwrap().unwrap();
        store.note_handed_over_resumed(&item, now).await.unwrap();
        store.note_handed_over_resumed(&item, now).await.unwrap();
        assert_eq!(store.queued_bot_wakes().await.unwrap().len(), 1);
        sqlx::query("UPDATE botWakes SET cause='somethingNewer'")
            .execute(store.pool())
            .await
            .unwrap();
        assert!(store.queued_bot_wakes().await.unwrap().is_empty());

        // A delivered notice does not swallow a later one.
        for _ in 0..2 {
            store
                .enqueue_quota_pause_wake(&item, BotWakeCause::QuotaPaused, now)
                .await
                .unwrap();
            assert_eq!(store.queued_bot_wakes().await.unwrap().len(), 1);
            sqlx::query("UPDATE botWakes SET state='consumed'")
                .execute(store.pool())
                .await
                .unwrap();
        }
    }
}
