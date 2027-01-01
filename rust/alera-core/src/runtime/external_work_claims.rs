//! Claims of external work. Every change of a claim is one transaction that
//! checks who asks, and every state change goes through `advance`.
use super::super::{
    bot_assignment_models::{BotAssignment, BotAssignmentEvent, BotAssignmentState},
    bot_assignment_store::{advance, find},
    store::format_timestamp,
    RuntimeStore,
};
use super::{
    add_message, messages_of, note_change, shared_project, work_of, ExternalMessage, ExternalWork,
};
use anyhow::{Context, Result};
use chrono::{DateTime, Duration, Utc};
use sqlx::SqliteConnection;

const LEASE: Duration = Duration::minutes(30);
/// A claim that was renewed more recently is not written again.
const RENEW_AFTER: Duration = Duration::minutes(1);
const LONGEST_CLAIM: Duration = Duration::hours(8);
const ABANDONED_AFTER: Duration = Duration::hours(24);
const MAX_HISTORY: usize = 40;
const MAX_HISTORY_BYTES: usize = 32 * 1024;
/// How often one piece of work may ask and report, counted anew each time the
/// lead sends it back. Each wakes the lead, whose turns a day are shared with all
/// other work.
pub const MAX_EXTERNAL_QUESTIONS: i64 = 10;
pub const MAX_EXTERNAL_REPORTS: i64 = 10;

/// Who calls, as the Host knows it.
#[derive(Clone, Copy, Debug)]
pub struct ExternalCaller<'a> {
    pub agent_id: &'a str,
    pub grant_id: &'a str,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExternalRefusal {
    NoSuchWork,
    ClaimInvalid,
    LeaseExpired,
    WaitingForAnswer,
    WorkClosed,
    ProjectNotShared,
    LimitReached,
}

#[derive(Clone, Debug)]
pub struct ExternalClaimed {
    pub assignment: BotAssignment,
    pub work: ExternalWork,
    /// The history, with `read` as it was before this claim.
    pub messages: Vec<ExternalMessage>,
}

/// A claim that holds, just renewed.
#[derive(Clone, Debug)]
pub struct ExternalUse {
    pub assignment: BotAssignment,
    pub work: ExternalWork,
    pub allow_write: bool,
}

type Answer<T> = Result<Result<T, ExternalRefusal>>;

fn lease_from(claimed_at: DateTime<Utc>, now: DateTime<Utc>) -> DateTime<Utc> {
    (now + LEASE).min(claimed_at + LONGEST_CLAIM)
}

/// Newest last. Old progress notes go first, then the oldest of the rest.
pub fn trim_history(mut messages: Vec<ExternalMessage>) -> Vec<ExternalMessage> {
    let mut bytes: usize = messages.iter().map(|message| message.text.len()).sum();
    while messages.len() > MAX_HISTORY || bytes > MAX_HISTORY_BYTES {
        let at = messages
            .iter()
            .position(|message| message.author == "agent" && message.kind == "note")
            .unwrap_or(0);
        bytes -= messages.remove(at).text.len();
    }
    messages
}

async fn mark_read(
    connection: &mut SqliteConnection,
    messages: &[ExternalMessage],
    now: DateTime<Utc>,
) -> Result<()> {
    for message in messages.iter().filter(|message| !message.read) {
        sqlx::query("UPDATE externalMessages SET readAt=? WHERE id=?")
            .bind(format_timestamp(now))
            .bind(&message.id)
            .execute(&mut *connection)
            .await?;
    }
    Ok(())
}

/// Whether the Agent wrote this kind as often as it may since the work was last
/// sent back.
async fn used_up(
    connection: &mut SqliteConnection,
    assignment: &str,
    kind: &str,
    most: i64,
) -> Result<bool> {
    let count: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM externalMessages WHERE assignmentId=?1 AND author='agent' AND kind=?2 AND rowid > COALESCE((SELECT MAX(rowid) FROM externalMessages WHERE assignmentId=?1 AND kind='feedback'),0)",
    )
    .bind(assignment)
    .bind(kind)
    .fetch_one(connection)
    .await?;
    Ok(count >= most)
}

/// Whether the newest message of this kind came after the newest of `after`.
fn follows(messages: &[ExternalMessage], kind: &str, after: &str) -> bool {
    let at = |kind: &str| messages.iter().rposition(|message| message.kind == kind);
    at(kind).is_some_and(|found| at(after).is_none_or(|before| found > before))
}

/// The claim of this caller, or why it may not be used any more.
async fn holder(
    connection: &mut SqliteConnection,
    caller: ExternalCaller<'_>,
    claim_hash: &str,
    now: DateTime<Utc>,
) -> Answer<ExternalUse> {
    use BotAssignmentState as State;
    use ExternalRefusal as No;
    let assignment: Option<String> =
        sqlx::query_scalar("SELECT assignmentId FROM externalWork WHERE claimHash=?")
            .bind(claim_hash)
            .fetch_optional(&mut *connection)
            .await?;
    let Some(assignment) = assignment else {
        return Ok(Err(No::ClaimInvalid));
    };
    let work = work_of(connection, &assignment)
        .await?
        .context("External work not found")?;
    if work.agent_id != caller.agent_id || work.claim_grant_id.as_deref() != Some(caller.grant_id) {
        return Ok(Err(No::ClaimInvalid));
    }
    let Some(item) = find(connection, &assignment).await? else {
        return Ok(Err(No::ClaimInvalid));
    };
    let refused = match item.state {
        State::Running => None,
        State::NeedsInput => Some(No::WaitingForAnswer),
        State::Preparing => Some(No::ClaimInvalid),
        State::Reported
        | State::Accepted
        | State::Failed
        | State::Stopped
        | State::Lost
        | State::Uncertain => Some(No::WorkClosed),
    };
    if let Some(refused) = refused {
        return Ok(Err(refused));
    }
    let Some(claimed_at) = work.claimed_at else {
        return Ok(Err(No::ClaimInvalid));
    };
    if work.lease_expires_at.is_none_or(|until| until <= now) {
        return Ok(Err(No::LeaseExpired));
    }
    let Some(allow_write) = shared_project(connection, &item.project_id).await? else {
        return Ok(Err(No::ProjectNotShared));
    };
    let renewed = work
        .last_contact_at
        .is_some_and(|last| now - last < RENEW_AFTER);
    let work = if renewed {
        work
    } else {
        sqlx::query(
            "UPDATE externalWork SET leaseExpiresAt=?,lastContactAt=? WHERE assignmentId=?",
        )
        .bind(format_timestamp(lease_from(claimed_at, now)))
        .bind(format_timestamp(now))
        .bind(&assignment)
        .execute(&mut *connection)
        .await?;
        work_of(connection, &assignment)
            .await?
            .context("External work not found")?
    };
    Ok(Ok(ExternalUse {
        assignment: item,
        work,
        allow_write,
    }))
}

impl RuntimeStore {
    /// Claims in the order they arrive, and only the last one stays valid.
    pub async fn claim_external_work(
        &self,
        caller: ExternalCaller<'_>,
        number: i64,
        claim_hash: &str,
        now: DateTime<Utc>,
    ) -> Answer<ExternalClaimed> {
        use BotAssignmentState as State;
        use ExternalRefusal as No;
        let mut tx = self.begin_write().await?;
        let found: Option<String> = sqlx::query_scalar(
            "SELECT assignmentId FROM externalWork WHERE number=? AND agentId=?",
        )
        .bind(number)
        .bind(caller.agent_id)
        .fetch_optional(&mut *tx)
        .await?;
        let Some(id) = found else {
            return Ok(Err(No::NoSuchWork));
        };
        let Some(item) = find(&mut tx, &id).await? else {
            return Ok(Err(No::NoSuchWork));
        };
        if shared_project(&mut tx, &item.project_id).await?.is_none() {
            return Ok(Err(No::ProjectNotShared));
        }
        let history = messages_of(&mut tx, &id).await?;
        let event = match item.state {
            State::Preparing => Some(BotAssignmentEvent::ExternalClaimed),
            State::Running => None,
            State::NeedsInput if follows(&history, "answer", "question") => {
                Some(BotAssignmentEvent::ExternalAnswered)
            }
            State::NeedsInput => return Ok(Err(No::WaitingForAnswer)),
            State::Reported if follows(&history, "feedback", "report") => {
                Some(BotAssignmentEvent::ExternalClaimed)
            }
            _ => return Ok(Err(No::WorkClosed)),
        };
        let item = match event {
            Some(event) => advance(&mut tx, &id, event, now).await?.0,
            None => item,
        };
        sqlx::query("UPDATE externalWork SET claimHash=?,claimGrantId=?,claimedAt=?,leaseExpiresAt=?,lastContactAt=?,notifiedStalledAt=NULL WHERE assignmentId=?")
            .bind(claim_hash)
            .bind(caller.grant_id)
            .bind(format_timestamp(now))
            .bind(format_timestamp(lease_from(now, now)))
            .bind(format_timestamp(now))
            .bind(&id)
            .execute(&mut *tx)
            .await?;
        let work = work_of(&mut tx, &id)
            .await?
            .context("External work not found")?;
        let messages = trim_history(history);
        mark_read(&mut tx, &messages, now).await?;
        tx.commit().await?;
        note_change(&item.bot_id);
        Ok(Ok(ExternalClaimed {
            assignment: item,
            work,
            messages,
        }))
    }

    /// For a tool that reads or writes files. A success renews the lease.
    pub async fn use_external_claim(
        &self,
        caller: ExternalCaller<'_>,
        claim_hash: &str,
        now: DateTime<Utc>,
    ) -> Answer<ExternalUse> {
        let mut tx = self.begin_write().await?;
        let held = holder(&mut tx, caller, claim_hash, now).await?;
        if held.is_ok() {
            tx.commit().await?;
        }
        Ok(held)
    }

    /// Returns what the Agent had not read yet.
    pub async fn add_external_progress(
        &self,
        caller: ExternalCaller<'_>,
        claim_hash: &str,
        note: &str,
        now: DateTime<Utc>,
    ) -> Answer<(ExternalUse, Vec<ExternalMessage>)> {
        let mut tx = self.begin_write().await?;
        let held = match holder(&mut tx, caller, claim_hash, now).await? {
            Ok(held) => held,
            Err(refusal) => return Ok(Err(refusal)),
        };
        let id = &held.assignment.id;
        let mut unread = messages_of(&mut tx, id).await?;
        unread.retain(|message| !message.read && message.author != "agent");
        let unread = trim_history(unread);
        mark_read(&mut tx, &unread, now).await?;
        add_message(&mut tx, id, "agent", "note", note, now).await?;
        // The history an Agent or the lead is shown is no longer than this.
        sqlx::query("DELETE FROM externalMessages WHERE assignmentId=?1 AND author='agent' AND kind='note' AND id NOT IN (SELECT id FROM externalMessages WHERE assignmentId=?1 AND author='agent' AND kind='note' ORDER BY createdAt DESC,rowid DESC LIMIT ?2)")
            .bind(id)
            .bind(MAX_HISTORY as i64)
            .execute(&mut *tx)
            .await?;
        tx.commit().await?;
        note_change(&held.assignment.bot_id);
        Ok(Ok((held, unread)))
    }

    /// The lease pauses until the work is claimed again with the answer.
    pub async fn ask_external_question(
        &self,
        caller: ExternalCaller<'_>,
        claim_hash: &str,
        question: &str,
        now: DateTime<Utc>,
    ) -> Answer<BotAssignment> {
        let mut tx = self.begin_write().await?;
        let held = match holder(&mut tx, caller, claim_hash, now).await? {
            Ok(held) => held,
            Err(refusal) => return Ok(Err(refusal)),
        };
        let id = &held.assignment.id;
        if used_up(&mut tx, id, "question", MAX_EXTERNAL_QUESTIONS).await? {
            return Ok(Err(ExternalRefusal::LimitReached));
        }
        add_message(&mut tx, id, "agent", "question", question, now).await?;
        sqlx::query("UPDATE externalWork SET leaseExpiresAt=NULL,notifiedUnclaimedAt=NULL WHERE assignmentId=?")
            .bind(id)
            .execute(&mut *tx)
            .await?;
        let (item, _) = advance(&mut tx, id, BotAssignmentEvent::ExternalAsked, now).await?;
        tx.commit().await?;
        note_change(&item.bot_id);
        Ok(Ok(item))
    }

    /// The claim ends with the report. Its hash stays, so that a later use is
    /// told that the work is closed and not that the claim is unknown.
    pub async fn report_external_work(
        &self,
        caller: ExternalCaller<'_>,
        claim_hash: &str,
        summary: &str,
        report: String,
        failed: bool,
        now: DateTime<Utc>,
    ) -> Answer<BotAssignment> {
        let mut tx = self.begin_write().await?;
        let held = match holder(&mut tx, caller, claim_hash, now).await? {
            Ok(held) => held,
            Err(refusal) => return Ok(Err(refusal)),
        };
        let id = &held.assignment.id;
        if used_up(&mut tx, id, "report", MAX_EXTERNAL_REPORTS).await? {
            return Ok(Err(ExternalRefusal::LimitReached));
        }
        add_message(&mut tx, id, "agent", "report", summary, now).await?;
        sqlx::query("UPDATE externalWork SET leaseExpiresAt=NULL WHERE assignmentId=?")
            .bind(id)
            .execute(&mut *tx)
            .await?;
        let event = BotAssignmentEvent::ExternalReported { report, failed };
        let (item, _) = advance(&mut tx, id, event, now).await?;
        tx.commit().await?;
        note_change(&item.bot_id);
        Ok(Ok(item))
    }

    /// Marks work as lost whose lease ran out a day ago and that was not
    /// claimed again. False when that is not so any more.
    pub async fn abandon_external_work(&self, id: &str, now: DateTime<Utc>) -> Result<bool> {
        let mut tx = self.begin_write().await?;
        let (Some(item), Some(work)) = (find(&mut tx, id).await?, work_of(&mut tx, id).await?)
        else {
            return Ok(false);
        };
        let overdue = work
            .lease_expires_at
            .is_some_and(|until| until + ABANDONED_AFTER <= now);
        if item.state != BotAssignmentState::Running || !overdue {
            return Ok(false);
        }
        let event = BotAssignmentEvent::ExternalAbandoned {
            error: "The external Agent did not claim this work again within a day.".into(),
        };
        advance(&mut tx, id, event, now).await?;
        tx.commit().await?;
        note_change(&item.bot_id);
        Ok(true)
    }
}
