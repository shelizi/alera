//! Work that a Bot handed to an Agent. `advance` is the only
//! place that changes a state, so a state and the wake it causes always commit
//! together and finished work can never be left without a notice.
use super::{
    assignment_read_cache::AssignmentList,
    bot_assignment_models::*,
    bot_assignment_report_store::{delete_orphan_reports, delete_reports_for_bot, save_report},
    bot_followed_store::FOLLOWED_AGENT,
    bot_lead_work_store::WorkChain,
    bot_quota_pause_store::has_open_quota_pause,
    bot_requirement_store::add_requirement,
    bot_wake_store::{enqueue, enqueue_interrupted, from_column, to_column, BotWakeCause},
    bot_worker_limit_store::worker_limit,
    external_work_store::record_external_assignment,
    management_bot_store::bots_in,
    peer_control_store::begin_control,
    remote_lead_store::active_remote_work,
    room_store::{forget_bot, post_assignment_event, post_start, NewRoomMessage, Unanswered},
    store::{format_timestamp, parse_timestamp},
    work_usage_store::follow_turn,
    RuntimeStore,
};
use anyhow::{bail, Context, Result};
use chrono::{DateTime, Duration, Utc};
use sqlx::{sqlite::SqliteRow, Row, SqliteConnection};

pub const MAX_BOT_FAILURES_IN_A_ROW: i64 = 3;
/// Reasons an app or a Bot can tell apart without reading the sentence.
pub const BOT_ASSIGNMENT_LIMIT: &str = "bot_assignment_limit_reached";
pub const BOT_WORK_PAUSED: &str = "bot_work_paused";
/// The reason of a pause that only the user ends.
pub const BOT_PAUSED_BY_USER: &str = "user";
pub const BOT_WORKTREE_BUSY: &str = "bot_worktree_already_assigned";

const MAX_TITLE: usize = 80;
pub const MAX_TASK_BYTES: usize = 32 * 1024;
const MAX_REPORT_BYTES: usize = 4096;
const MAX_ERROR_CHARS: usize = 1000;
const MAX_EVIDENCE_CHARS: usize = 2000;
const KEEP_DAYS: i64 = 90;
const KEEP_PER_BOT: i64 = 500;
/// The states that hold a slot. An uncertain worker may well be running.
const ACTIVE: &str = "('preparing','running','needsInput','uncertain')";

pub(super) const BOT_ASSIGNMENT_SCHEMA: &[&str] = &[
    "CREATE TABLE IF NOT EXISTS botAssignments (
        id TEXT PRIMARY KEY,
        botId TEXT NOT NULL,
        chatId TEXT NOT NULL,
        title TEXT NOT NULL,
        task TEXT NOT NULL,
        projectId TEXT NOT NULL,
        workspaceId TEXT NOT NULL,
        workspaceInstanceId TEXT NOT NULL,
        workspaceName TEXT NOT NULL,
        profileId TEXT NOT NULL,
        profileName TEXT NOT NULL,
        agentType TEXT NOT NULL,
        tabId TEXT,
        sessionId TEXT,
        sessionInstance INTEGER,
        conversationId TEXT,
        state TEXT NOT NULL,
        waitingSince TEXT,
        turnSequence INTEGER NOT NULL DEFAULT 0,
        report TEXT,
        reportTruncated INTEGER NOT NULL DEFAULT 0,
        reportedAt TEXT,
        acceptedBy TEXT,
        acceptedEvidence TEXT,
        lastError TEXT,
        createdAt TEXT NOT NULL,
        updatedAt TEXT NOT NULL,
        endedAt TEXT
    );",
    "CREATE INDEX IF NOT EXISTS botAssignmentBotIdx ON botAssignments(botId,createdAt);",
    "CREATE INDEX IF NOT EXISTS botAssignmentStateIdx ON botAssignments(state);",
    "CREATE INDEX IF NOT EXISTS botAssignmentTabIdx ON botAssignments(tabId) WHERE tabId IS NOT NULL;",
    "CREATE INDEX IF NOT EXISTS botAssignmentSessionIdx ON botAssignments(sessionId) WHERE sessionId IS NOT NULL;",
    "CREATE TABLE IF NOT EXISTS assignmentDispatchNotes (
       assignmentId TEXT PRIMARY KEY REFERENCES botAssignments(id) ON DELETE CASCADE,
       messageId TEXT
    );",
    "CREATE TABLE IF NOT EXISTS botDispatchState (
        botId TEXT PRIMARY KEY,
        consecutiveFailures INTEGER NOT NULL DEFAULT 0,
        pausedReason TEXT,
        resetAt TEXT
    );",
];

use BotAssignmentState as State;

pub(super) fn assignment(row: &SqliteRow) -> Result<BotAssignment> {
    let time = |name: &str| -> Result<Option<DateTime<Utc>>> {
        Ok(row
            .try_get::<Option<String>, _>(name)?
            .map(|value| parse_timestamp(&value)))
    };
    let required = |name: &str| -> Result<DateTime<Utc>> {
        Ok(parse_timestamp(&row.try_get::<String, _>(name)?))
    };
    Ok(BotAssignment {
        id: row.try_get("id")?,
        bot_id: row.try_get("botId")?,
        chat_id: row.try_get("chatId")?,
        title: row.try_get("title")?,
        task: row.try_get("task")?,
        project_id: row.try_get("projectId")?,
        workspace_id: row.try_get("workspaceId")?,
        workspace_instance_id: row.try_get("workspaceInstanceId")?,
        workspace_name: row.try_get("workspaceName")?,
        profile_id: row.try_get("profileId")?,
        profile_name: row.try_get("profileName")?,
        agent_type: row.try_get("agentType")?,
        tab_id: row.try_get("tabId")?,
        session_id: row.try_get("sessionId")?,
        session_instance: row
            .try_get::<Option<i64>, _>("sessionInstance")?
            .map(|value| value as u64),
        conversation_id: row.try_get("conversationId")?,
        state: from_column(row.try_get("state")?)?,
        waiting_since: time("waitingSince")?,
        turn_sequence: row.try_get("turnSequence")?,
        report: row.try_get("report")?,
        report_truncated: row.try_get("reportTruncated")?,
        reported_at: time("reportedAt")?,
        accepted_by: row
            .try_get::<Option<String>, _>("acceptedBy")?
            .map(from_column)
            .transpose()?,
        accepted_evidence: row.try_get("acceptedEvidence")?,
        last_error: row.try_get("lastError")?,
        created_at: required("createdAt")?,
        updated_at: required("updatedAt")?,
        ended_at: time("endedAt")?,
        background: row
            .try_get::<Option<String>, _>("background")?
            .map(|tasks| serde_json::from_str(&tasks))
            .transpose()?
            .unwrap_or_default(),
        background_until: time("backgroundUntil")?,
        untold: row.try_get("untold")?,
        worker_bot_id: row.try_get("workerBotId")?,
        chain: WorkChain {
            origin_bot_id: row.try_get("originBotId")?,
            root_id: row.try_get("rootId")?,
            parent_id: row.try_get("parentId")?,
            depth: row.try_get("depth")?,
            origin_host_id: row.try_get("originHostId")?,
            host_id: row.try_get("hostId")?,
        },
    })
}

pub(super) async fn find(
    connection: &mut SqliteConnection,
    id: &str,
) -> Result<Option<BotAssignment>> {
    sqlx::query("SELECT * FROM botAssignments WHERE id=?")
        .bind(id)
        .fetch_optional(connection)
        .await?
        .as_ref()
        .map(assignment)
        .transpose()
}

pub(super) fn title(given: Option<&str>, task: &str) -> String {
    let line = |text: &str| {
        text.lines()
            .map(str::trim)
            .find(|line| !line.is_empty())
            .map(|line| line.chars().filter(|c| !c.is_control()).collect::<String>())
    };
    let text = given
        .and_then(line)
        .or_else(|| line(task))
        .unwrap_or_default();
    text.chars().take(MAX_TITLE).collect()
}

/// Keeps the start and the end, where Agents put the result.
pub(super) fn excerpt(report: &str) -> (String, bool) {
    const GAP: &str = "\n[...]\n";
    let report = report.trim();
    if report.len() <= MAX_REPORT_BYTES {
        return (report.to_owned(), false);
    }
    let half = (MAX_REPORT_BYTES - GAP.len()) / 2;
    let mut head = half;
    while !report.is_char_boundary(head) {
        head -= 1;
    }
    let mut tail = report.len() - half;
    while !report.is_char_boundary(tail) {
        tail += 1;
    }
    (format!("{}{GAP}{}", &report[..head], &report[tail..]), true)
}

fn short(error: &str) -> String {
    error.chars().take(MAX_ERROR_CHARS).collect()
}

async fn dispatch_state(connection: &mut SqliteConnection, bot: &str) -> Result<BotDispatchState> {
    let row =
        sqlx::query("SELECT consecutiveFailures,pausedReason FROM botDispatchState WHERE botId=?")
            .bind(bot)
            .fetch_optional(connection)
            .await?;
    row.map_or_else(
        || Ok(BotDispatchState::default()),
        |row| {
            Ok(BotDispatchState {
                consecutive_failures: row.try_get("consecutiveFailures")?,
                paused_reason: row.try_get("pausedReason")?,
            })
        },
    )
}

async fn count_failure(connection: &mut SqliteConnection, bot: &str) -> Result<()> {
    sqlx::query("INSERT INTO botDispatchState(botId,consecutiveFailures) VALUES(?,1) ON CONFLICT(botId) DO UPDATE SET consecutiveFailures=consecutiveFailures+1")
        .bind(bot).execute(&mut *connection).await?;
    sqlx::query("UPDATE botDispatchState SET pausedReason='consecutiveFailures' WHERE botId=? AND consecutiveFailures>=? AND pausedReason IS NULL")
        .bind(bot).bind(MAX_BOT_FAILURES_IN_A_ROW).execute(connection).await?;
    Ok(())
}

/// Takes back the count of a start that was Alera's own attempt, not the Bot's.
pub(super) async fn forget_one_failure(connection: &mut SqliteConnection, bot: &str) -> Result<()> {
    sqlx::query("UPDATE botDispatchState SET consecutiveFailures=MAX(consecutiveFailures-1,0),pausedReason=CASE WHEN pausedReason='consecutiveFailures' AND consecutiveFailures-1<? THEN NULL ELSE pausedReason END WHERE botId=?")
        .bind(MAX_BOT_FAILURES_IN_A_ROW)
        .bind(bot)
        .execute(connection)
        .await?;
    Ok(())
}

/// `all` also ends a pause the user asked for.
async fn forget_failures(
    connection: &mut SqliteConnection,
    bot: &str,
    all: bool,
    now: DateTime<Utc>,
) -> Result<()> {
    sqlx::query(
        "UPDATE botDispatchState SET consecutiveFailures=0,pausedReason=CASE WHEN pausedReason=? AND NOT ? THEN pausedReason END,resetAt=? WHERE botId=?",
    )
    .bind(BOT_PAUSED_BY_USER)
    .bind(all)
    .bind(format_timestamp(now))
    .bind(bot)
    .execute(connection)
    .await?;
    Ok(())
}

pub(super) async fn refuse_dispatch(
    connection: &mut SqliteConnection,
    bot: &str,
    workspace: &str,
) -> Result<()> {
    if dispatch_state(connection, bot)
        .await?
        .paused_reason
        .is_some()
    {
        bail!(BOT_WORK_PAUSED);
    }
    let active: i64 = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
        "SELECT COUNT(*) FROM botAssignments WHERE botId=? AND state IN {ACTIVE} AND profileId<>'{FOLLOWED_AGENT}'"
    )))
    .bind(bot)
    .fetch_one(&mut *connection)
    .await?;
    let active = active + active_remote_work(connection, bot).await?;
    if worker_limit(connection)
        .await?
        .is_some_and(|limit| active >= limit)
    {
        bail!(BOT_ASSIGNMENT_LIMIT);
    }
    refuse_busy_worktree(connection, workspace).await
}

/// Another worker would edit the same files just as well, whoever started it.
pub(super) async fn refuse_busy_worktree(
    connection: &mut SqliteConnection,
    workspace: &str,
) -> Result<()> {
    // Work of a Bot may be about no worktree at all.
    if workspace.is_empty() {
        return Ok(());
    }
    let busy: i64 = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
        "SELECT COUNT(*) FROM botAssignments WHERE workspaceId=? AND state IN {ACTIVE} AND profileId<>'{FOLLOWED_AGENT}'"
    )))
    .bind(workspace)
    .fetch_one(connection)
    .await?;
    if busy > 0 {
        bail!(BOT_WORKTREE_BUSY);
    }
    Ok(())
}

pub(super) async fn insert(
    connection: &mut SqliteConnection,
    new: &NewBotAssignment,
    now: DateTime<Utc>,
) -> Result<BotAssignment> {
    let title = title(new.title.as_deref(), &new.task);
    if title.is_empty() || new.task.len() > MAX_TASK_BYTES {
        bail!("Invalid assignment task");
    }
    prune(connection, &new.bot_id, now).await?;
    let at = format_timestamp(now);
    sqlx::query("INSERT INTO botAssignments(id,botId,chatId,title,task,projectId,workspaceId,workspaceInstanceId,workspaceName,profileId,profileName,agentType,state,createdAt,updatedAt,originBotId,rootId) VALUES(?,?,?,?,?,?,?,?,?,?,?,?,'preparing',?,?,?,?)")
        .bind(&new.id).bind(&new.bot_id).bind(&new.chat_id).bind(title).bind(&new.task)
        .bind(&new.project_id).bind(&new.workspace_id).bind(&new.workspace_instance_id)
        .bind(&new.workspace_name).bind(&new.profile_id).bind(&new.profile_name)
        .bind(&new.agent_type).bind(&at).bind(&at).bind(&new.bot_id).bind(&new.id)
        .execute(&mut *connection).await?;
    add_requirement(connection, &new.id, &new.task, None, now).await?;
    find(connection, &new.id)
        .await?
        .context("Assignment was not stored")
}

/// Work that holds a slot, or whose wake has not been sent, always stays.
async fn prune(connection: &mut SqliteConnection, bot: &str, now: DateTime<Utc>) -> Result<()> {
    let removable = format!(
        "botId=? AND state NOT IN {ACTIVE} AND id NOT IN (SELECT assignmentId FROM botWakes WHERE state IN ('queued','sending')) AND id NOT IN (SELECT assignmentId FROM botQuotaPauses WHERE resumedAt IS NULL)"
    );
    sqlx::query(sqlx::AssertSqlSafe(format!(
        "DELETE FROM botAssignments WHERE {removable} AND updatedAt<?"
    )))
    .bind(bot)
    .bind(format_timestamp(now - Duration::days(KEEP_DAYS)))
    .execute(&mut *connection)
    .await?;
    let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM botAssignments WHERE botId=?")
        .bind(bot)
        .fetch_one(&mut *connection)
        .await?;
    // One place is needed for the assignment that is about to be added.
    let surplus = count + 1 - KEEP_PER_BOT;
    if surplus > 0 {
        sqlx::query(sqlx::AssertSqlSafe(format!(
            "DELETE FROM botAssignments WHERE id IN (SELECT id FROM botAssignments WHERE {removable} ORDER BY updatedAt,id LIMIT ?)"
        )))
        .bind(bot)
        .bind(surplus)
        .execute(&mut *connection)
        .await?;
    }
    delete_orphan_reports(connection).await?;
    Ok(())
}

/// Runs in the transaction that removes the Bots.
pub(super) async fn forget_bots(
    connection: &mut SqliteConnection,
    bots: impl IntoIterator<Item = &str>,
) -> Result<()> {
    for bot in bots {
        forget_bot(connection, bot).await?;
        delete_reports_for_bot(connection, bot).await?;
        for statement in [
            "DELETE FROM botWakes WHERE botId=?",
            "DELETE FROM botReminders WHERE botId=?",
            "DELETE FROM leadTodos WHERE botId=?",
            "DELETE FROM botAssignments WHERE botId=?",
            "DELETE FROM botDispatchState WHERE botId=?",
            "DELETE FROM syncedBots WHERE botId=?",
        ] {
            sqlx::query(statement)
                .bind(bot)
                .execute(&mut *connection)
                .await?;
        }
    }
    Ok(())
}

/// The only place that changes a state. Runs in the transaction that stores
/// what led to it.
pub(super) async fn advance(
    connection: &mut SqliteConnection,
    id: &str,
    event: BotAssignmentEvent,
    now: DateTime<Utc>,
) -> Result<(BotAssignment, bool)> {
    advance_leaving(connection, id, event, Unanswered::Messages(&[]), now).await
}

async fn advance_leaving(
    connection: &mut SqliteConnection,
    id: &str,
    event: BotAssignmentEvent,
    unanswered: Unanswered<'_>,
    now: DateTime<Utc>,
) -> Result<(BotAssignment, bool)> {
    let mut item = find(connection, id)
        .await?
        .context("Assignment not found")?;
    let next = event.state();
    if item.state == next {
        return Ok((item, false));
    }
    let start = matches!(
        event,
        BotAssignmentEvent::Started { .. } | BotAssignmentEvent::Begun
    ) || (matches!(event, BotAssignmentEvent::ExternalClaimed)
        && item.state == State::Preparing);
    // Only an external Agent says itself that its work failed.
    let gave_up = matches!(
        event,
        BotAssignmentEvent::ExternalReported { failed: true, .. }
    ) && item.state == State::Running;
    if !(item.state.may_become(next) || gave_up)
        || (next == State::Running && start != (item.state == State::Preparing))
    {
        bail!(
            "An assignment cannot go from {} to {}",
            to_column(item.state)?,
            to_column(next)?
        );
    }
    match event {
        BotAssignmentEvent::Started {
            tab_id,
            session_id,
            session_instance,
        } => {
            item.tab_id = Some(tab_id);
            item.session_id = Some(session_id);
            item.session_instance = Some(session_instance);
        }
        BotAssignmentEvent::Reported { report } => {
            let raw_report = report.as_deref().unwrap_or_default();
            let (text, truncated) = excerpt(raw_report);
            // What was held back may be shortened already.
            let held = item.report_truncated && item.report.as_ref() == Some(&text);
            let truncated = truncated || held;
            item.report = Some(text).filter(|text| !text.is_empty());
            item.report_truncated = truncated;
            item.reported_at = Some(now);
            item.turn_sequence += 1;
            if !held {
                save_report(connection, id, item.turn_sequence, raw_report, now).await?;
            }
        }
        BotAssignmentEvent::ExternalReported { report, failed } => {
            let (text, truncated) = excerpt(&report);
            item.report = Some(text).filter(|text| !text.is_empty());
            item.report_truncated = truncated;
            item.reported_at = Some(now);
            item.turn_sequence += 1;
            save_report(connection, id, item.turn_sequence, &report, now).await?;
            // Not one of the failures that pause the lead: an outside Agent
            // saying so must not be able to stop its work.
            if failed {
                item.last_error = item.report.as_deref().map(short);
            }
        }
        // Each question is news of its own, also without a report between.
        BotAssignmentEvent::ExternalAsked => item.turn_sequence += 1,
        BotAssignmentEvent::Accepted { by, evidence } => {
            let evidence = evidence.trim();
            if evidence.is_empty() || evidence.chars().count() > MAX_EVIDENCE_CHARS {
                bail!("Accepting needs a reason of up to {MAX_EVIDENCE_CHARS} characters");
            }
            item.accepted_by = Some(by);
            item.accepted_evidence = Some(evidence.to_owned());
            if item.bot_id != USER_ASSIGNMENTS {
                forget_failures(connection, &item.bot_id, false, now).await?;
            }
        }
        BotAssignmentEvent::Failed { error }
        | BotAssignmentEvent::Lost { error }
        | BotAssignmentEvent::ExternalAbandoned { error }
        | BotAssignmentEvent::Uncertain { error } => {
            item.last_error = Some(short(&error));
            if item.bot_id != USER_ASSIGNMENTS {
                count_failure(connection, &item.bot_id).await?;
            }
        }
        BotAssignmentEvent::NeedsInput
        | BotAssignmentEvent::Begun
        | BotAssignmentEvent::Resumed
        | BotAssignmentEvent::ExternalClaimed
        | BotAssignmentEvent::ExternalAnswered
        | BotAssignmentEvent::Stopped => {}
    }
    let untold = item.untold;
    // An answer it waits for in between does not end its work.
    if !matches!(next, State::Running | State::NeedsInput) {
        item.background_until = None;
        item.untold = false;
    }
    item.waiting_since = (next == State::NeedsInput).then(|| item.waiting_since.unwrap_or(now));
    let before = item.state;
    item.state = next;
    item.updated_at = now;
    item.ended_at = next.has_ended().then_some(now);
    sqlx::query("UPDATE botAssignments SET tabId=?,sessionId=?,sessionInstance=?,state=?,waitingSince=?,turnSequence=?,report=?,reportTruncated=?,reportedAt=?,acceptedBy=?,acceptedEvidence=?,lastError=?,updatedAt=?,endedAt=?,backgroundUntil=?,untold=? WHERE id=?")
        .bind(&item.tab_id).bind(&item.session_id)
        .bind(item.session_instance.map(|value| value as i64))
        .bind(to_column(next)?).bind(item.waiting_since.map(format_timestamp))
        .bind(item.turn_sequence).bind(&item.report).bind(item.report_truncated)
        .bind(item.reported_at.map(format_timestamp))
        .bind(item.accepted_by.map(to_column).transpose()?)
        .bind(&item.accepted_evidence).bind(&item.last_error)
        .bind(format_timestamp(now)).bind(item.ended_at.map(format_timestamp))
        .bind(item.background_until.map(format_timestamp)).bind(item.untold).bind(id)
        .execute(&mut *connection).await?;
    follow_turn(connection, &item, before, now).await?;
    if let Some(cause) = BotWakeCause::after(next).filter(|_| item.bot_id != USER_ASSIGNMENTS) {
        enqueue(connection, &item, cause, now).await?;
    }
    if next == State::Stopped
        && untold
        && item.bot_id != USER_ASSIGNMENTS
        && !has_open_quota_pause(&mut *connection, id).await?
    {
        enqueue_interrupted(connection, &item, now).await?;
    }
    post_assignment_event(connection, &item, before, unanswered, now).await?;
    super::lead_todo_store::update_linked_todos(connection, &item, now).await?;
    // Stored times keep milliseconds, so return what a later read shows.
    let stored = find(connection, id)
        .await?
        .context("Assignment not found")?;
    Ok((stored, true))
}

impl RuntimeStore {
    /// Whether a worker could start now, so a Bot hears about a limit before
    /// anyone reviews its proposal. `create_bot_assignment` checks again.
    pub async fn check_bot_dispatch(&self, bot: &str, workspace: &str) -> Result<()> {
        let mut connection = self.pool().acquire().await?;
        refuse_dispatch(&mut connection, bot, workspace).await
    }

    /// Must commit before the worker starts. The limits are checked in the
    /// same transaction, so two approvals cannot both take the last slot.
    pub async fn create_bot_assignment(
        &self,
        new: NewBotAssignment,
        now: DateTime<Utc>,
    ) -> Result<BotAssignment> {
        self.create_bot_assignment_with_dispatch_note(new, false, now)
            .await
    }

    pub async fn create_bot_assignment_with_dispatch_note(
        &self,
        new: NewBotAssignment,
        includes_dispatch_note: bool,
        now: DateTime<Utc>,
    ) -> Result<BotAssignment> {
        let mut tx = self.begin_write().await?;
        if find(&mut tx, &new.id).await?.is_some() {
            bail!("The assignment already exists");
        }
        let bots = bots_in(&mut tx).await?;
        if !bots
            .bot(&new.bot_id)
            .is_some_and(|bot| !bot.archived && bot.session_ids.contains(&new.chat_id))
        {
            bail!("Bot not found");
        }
        refuse_dispatch(&mut tx, &new.bot_id, &new.workspace_id).await?;
        record_external_assignment(&mut tx, &new).await?;
        let created = insert(&mut tx, &new, now).await?;
        if includes_dispatch_note {
            sqlx::query("INSERT INTO assignmentDispatchNotes (assignmentId) VALUES (?)")
                .bind(&created.id)
                .execute(&mut *tx)
                .await?;
        }
        if created.is_external() {
            let from = created.state;
            post_assignment_event(&mut tx, &created, from, Unanswered::All, now).await?;
        }
        tx.commit().await?;
        Ok(created)
    }

    /// Records a worker a person starts from a group chat, together with the
    /// message that asks for it. Must commit before the worker starts. None
    /// when the message is already stored, so its worker never starts twice.
    pub async fn create_user_assignment(
        &self,
        new: NewBotAssignment,
        message: NewRoomMessage,
        now: DateTime<Utc>,
    ) -> Result<Option<BotAssignment>> {
        self.create_scoped_assignment(new, message, now, None).await
    }

    pub async fn create_scoped_assignment(
        &self,
        new: NewBotAssignment,
        message: NewRoomMessage,
        now: DateTime<Utc>,
        peer: Option<(&str, &str, &str)>,
    ) -> Result<Option<BotAssignment>> {
        if new.bot_id != USER_ASSIGNMENTS {
            bail!("The assignment belongs to a Bot");
        }
        let mut tx = self.begin_write().await?;
        if let Some((source, command, body)) = peer {
            sqlx::query("INSERT INTO peerCommands(source,command,body,assignment,day) VALUES(?,?,?,?,date('now'))")
            .bind(source).bind(command).bind(body).bind(&new.id).execute(&mut *tx).await?;
            begin_control(&mut tx, &new.id, body, now).await?;
        }
        if !post_start(&mut tx, &message, now).await? {
            return Ok(None);
        }
        refuse_busy_worktree(&mut tx, &new.workspace_id).await?;
        let created = insert(&mut tx, &new, now).await?;
        tx.commit().await?;
        Ok(Some(created))
    }

    /// Applies one event, together with the wake it causes. The flag is false
    /// when the assignment was already in that state, as after a repeated Hook.
    pub async fn advance_bot_assignment(
        &self,
        id: &str,
        event: BotAssignmentEvent,
        now: DateTime<Utc>,
    ) -> Result<(BotAssignment, bool)> {
        let answered = Unanswered::Messages(&[]);
        self.advance_leaving_unanswered(id, event, answered, now)
            .await
    }

    /// The same for a report that does not answer all its Agent was sent.
    pub async fn advance_leaving_unanswered(
        &self,
        id: &str,
        event: BotAssignmentEvent,
        unanswered: Unanswered<'_>,
        now: DateTime<Utc>,
    ) -> Result<(BotAssignment, bool)> {
        let mut tx = self.begin_write().await?;
        let advanced = advance_leaving(&mut tx, id, event, unanswered, now).await?;
        tx.commit().await?;
        Ok(advanced)
    }

    /// Worktrees in which a new worker is refused.
    pub async fn busy_assignment_workspaces(&self) -> Result<Vec<String>> {
        Ok(sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
            "SELECT DISTINCT workspaceId FROM botAssignments WHERE state IN {ACTIVE} AND profileId<>'{FOLLOWED_AGENT}'"
        )))
        .fetch_all(self.pool())
        .await?)
    }

    pub async fn bot_assignment(&self, id: &str) -> Result<Option<BotAssignment>> {
        let mut connection = self.pool().acquire().await?;
        find(&mut connection, id).await
    }

    /// The work of one exact Terminal process. A later process may reuse the
    /// session ID, so the instance has to match as well.
    /// All work that was done in this tab, ended work too.
    pub async fn assignments_of_tab(&self, tab: &str) -> Result<Vec<BotAssignment>> {
        sqlx::query("SELECT * FROM botAssignments WHERE tabId=?")
            .bind(tab)
            .fetch_all(self.pool())
            .await?
            .iter()
            .map(assignment)
            .collect()
    }

    pub async fn bot_assignment_of_session(
        &self,
        session: &str,
        instance: u64,
    ) -> Result<Option<BotAssignment>> {
        sqlx::query("SELECT * FROM botAssignments WHERE sessionId=? AND sessionInstance=? ORDER BY createdAt DESC,rowid DESC LIMIT 1")
            .bind(session)
            .bind(instance as i64)
            .fetch_optional(self.pool())
            .await?
            .as_ref()
            .map(assignment)
            .transpose()
    }

    /// The first conversation stays, because later ones are other work.
    pub async fn bind_bot_assignment(&self, id: &str, conversation: &str) -> Result<()> {
        sqlx::query(
            "UPDATE botAssignments SET conversationId=? WHERE id=? AND conversationId IS NULL",
        )
        .bind(conversation)
        .bind(id)
        .execute(self.pool())
        .await?;
        Ok(())
    }

    /// Since when a running worker waits for an answer. It only needs input
    /// once that has lasted a while.
    pub async fn set_bot_assignment_waiting(
        &self,
        id: &str,
        since: Option<DateTime<Utc>>,
    ) -> Result<()> {
        sqlx::query("UPDATE botAssignments SET waitingSince=? WHERE id=? AND state='running'")
            .bind(since.map(format_timestamp))
            .bind(id)
            .execute(self.pool())
            .await?;
        Ok(())
    }

    /// Newest first.
    pub async fn bot_assignments(&self, bot: &str) -> Result<Vec<BotAssignment>> {
        self.kept_assignments(AssignmentList::OfBot(bot.to_owned()), async {
            sqlx::query(
                "SELECT * FROM botAssignments WHERE botId=? ORDER BY createdAt DESC,id DESC",
            )
            .bind(bot)
            .fetch_all(self.pool())
            .await?
            .iter()
            .map(assignment)
            .collect()
        })
        .await
    }

    pub async fn bot_dispatch_state(&self, bot: &str) -> Result<BotDispatchState> {
        let mut connection = self.pool().acquire().await?;
        dispatch_state(&mut connection, bot).await
    }

    /// The user allows a paused Bot to work again.
    pub async fn resume_bot_dispatch(&self, bot: &str, now: DateTime<Utc>) -> Result<()> {
        let mut connection = self.pool().acquire().await?;
        forget_failures(&mut connection, bot, true, now).await
    }

    /// The user stops a Bot from handing out work and from waking up.
    pub async fn pause_bot_dispatch(&self, bot: &str) -> Result<()> {
        sqlx::query("INSERT INTO botDispatchState(botId,pausedReason) VALUES(?,?) ON CONFLICT(botId) DO UPDATE SET pausedReason=excluded.pausedReason")
            .bind(bot)
            .bind(BOT_PAUSED_BY_USER)
            .execute(self.pool())
            .await?;
        Ok(())
    }

    /// Work of every Bot whose Terminal may still be there.
    pub async fn open_bot_assignments(&self) -> Result<Vec<BotAssignment>> {
        self.kept_assignments(AssignmentList::Open, async {
            sqlx::query("SELECT * FROM botAssignments WHERE state IN ('preparing','running','needsInput','reported','stopped')")
                .fetch_all(self.pool())
                .await?
                .iter()
                .map(assignment)
                .collect()
        })
        .await
    }

    /// Every assignment that names a terminal, including ones that already
    /// ended. The newest row for a session is the one that decides whether
    /// that Agent is idle; an older accepted row must not hide a later run.
    pub async fn terminal_bot_assignments(&self) -> Result<Vec<BotAssignment>> {
        self.kept_assignments(AssignmentList::WithTerminal, async {
            sqlx::query(
                "SELECT * FROM botAssignments WHERE sessionId IS NOT NULL ORDER BY updatedAt DESC,rowid DESC",
            )
            .fetch_all(self.pool())
            .await?
            .iter()
            .map(assignment)
            .collect()
        })
        .await
    }

    /// The newest changes first, of a project or of everything.
    pub async fn latest_bot_assignments(
        &self,
        project: Option<&str>,
        limit: i64,
    ) -> Result<Vec<BotAssignment>> {
        sqlx::query("SELECT * FROM botAssignments WHERE ?1 IS NULL OR projectId=?1 ORDER BY updatedAt DESC,rowid DESC LIMIT ?2")
            .bind(project)
            .bind(limit)
            .fetch_all(self.pool())
            .await?
            .iter()
            .map(assignment)
            .collect()
    }

    /// Whether any worker is under way. An uncertain one may never end.
    pub async fn has_bot_work_under_way(&self) -> Result<bool> {
        Ok(sqlx::query_scalar::<_, i64>(
            "SELECT EXISTS(SELECT 1 FROM botAssignments WHERE state IN ('preparing','running','needsInput'))",
        )
        .fetch_one(self.pool())
        .await?
            != 0)
    }

    /// Accepted work whose Terminal is still there, so that it is told when the
    /// Agent goes on. Unlike open work it keeps its conversation: another one in
    /// the same Terminal is no progress of it.
    pub async fn keep_accepted_terminal(&self, session: &str, instance: u64) -> Result<()> {
        sqlx::query("UPDATE botAssignments SET sessionInstance=? WHERE state='accepted' AND id=(SELECT id FROM botAssignments WHERE sessionId=? ORDER BY createdAt DESC,rowid DESC LIMIT 1)")
            .bind(instance as i64)
            .bind(session)
            .execute(self.pool())
            .await?;
        Ok(())
    }

    /// A new Host took over the same running Terminal process. Its next
    /// status names the conversation again.
    pub async fn rebind_bot_assignment(&self, id: &str, instance: u64) -> Result<()> {
        sqlx::query("UPDATE botAssignments SET sessionInstance=?,conversationId=NULL,waitingSince=CASE state WHEN 'needsInput' THEN waitingSince END WHERE id=?")
            .bind(instance as i64)
            .bind(id)
            .execute(self.pool())
            .await?;
        Ok(())
    }
}
