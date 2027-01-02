//! The group chat. There is one for everything; a message only remembers which
//! project it is about, so an app can show one project alone. The state of a
//! worker is never copied: an event names the assignment.
use super::room_delivery_states::{RoomDeliveryChange, RoomDeliveryEvent};
use super::{
    agent_activity_store::turn_end,
    bot_assignment_models::{BotAssignment, BotAssignmentState, USER_ASSIGNMENTS},
    bot_assignment_store::excerpt,
    bot_lead_work_store::{end_work_turn, works_of},
    bot_requirement_store::add_requirement,
    bot_wake_limit_store::BOT_WAKE_NOTICE_TABLE,
    bot_wake_store::{
        enqueue_answered, enqueue_progress, enqueue_undelivered, from_column, to_column,
    },
    keep_warm_store::KEEP_WARM_TABLE,
    lead_settings_store::SYNCED_BOTS_TABLE,
    room_attachment_store::{
        attach, RoomAttachment, ROOM_ATTACHMENT_TABLE, ROOM_REPORT_PICTURE_TABLE,
    },
    room_copy_store::{copy_for, keep_also_answered, ROOM_COPY_TABLES},
    room_handoff_store::ROOM_HANDOFF_TABLE,
    room_notice_store::{note, RoomNoticeKind, ROOM_NOTICE_TABLE},
    room_outline_store::ROOM_OUTLINE_TABLE,
    room_question_details_store::strip_details,
    room_question_store::{close, ROOM_QUESTION_COLUMNS, ROOM_QUESTION_TABLE},
    room_remote_store::settle_unsent,
    room_search_store::ROOM_PIN_TABLE,
    room_shown_store::SHOWN_WORKTREE_TABLE,
    room_terminal_store::ROOM_TERMINAL_TABLE,
    room_undo_store::{hold, ROOM_UNDO_SECONDS, ROOM_UNDO_TABLES},
    store::{begin_write_on, format_timestamp, parse_timestamp},
    work_place_store::WORK_PLACE_TABLE,
    RuntimeStore,
};
use anyhow::{bail, Context, Result};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize, Serializer};
use sqlx::{sqlite::SqliteRow, Row, SqliteConnection, SqlitePool};

pub const MAX_ROOM_TEXT_BYTES: usize = 16 * 1024;

macro_rules! message_columns {
    () => {
        "(
        sequence INTEGER PRIMARY KEY AUTOINCREMENT,
        id TEXT NOT NULL UNIQUE,
        projectId TEXT REFERENCES projects(id) ON DELETE CASCADE,
        workspaceId TEXT,
        author TEXT NOT NULL,
        authorId TEXT,
        authorName TEXT NOT NULL,
        text TEXT NOT NULL,
        replyTo TEXT,
        event TEXT,
        assignmentId TEXT,
        turnSequence INTEGER,
        targetKind TEXT,
        targetId TEXT,
        targetName TEXT,
        delivery TEXT,
        problem TEXT,
        createdAt TEXT NOT NULL,
        chatId TEXT,
        UNIQUE(assignmentId,event,turnSequence)
    );"
    };
}

/// Each project had a group of its own at first, so a message without a
/// project could not be stored. The Bot chat of that project may be in a turn.
const JOIN_ROOMS: &[&str] = &[
    concat!("CREATE TABLE roomMessagesJoined ", message_columns!()),
    "INSERT INTO roomMessagesJoined SELECT m.*,CASE WHEN m.delivery='answering' THEN (SELECT chatId FROM roomChats c WHERE c.projectId=m.projectId AND c.botId=m.targetId) END FROM roomMessages m;",
    "DROP TABLE roomMessages;",
    "ALTER TABLE roomMessagesJoined RENAME TO roomMessages;",
    "CREATE TABLE roomChatsJoined (
        chatId TEXT PRIMARY KEY,
        projectId TEXT REFERENCES projects(id) ON DELETE CASCADE,
        botId TEXT NOT NULL,
        postedSequence INTEGER NOT NULL DEFAULT 0,
        UNIQUE(projectId,botId)
    );",
    "INSERT INTO roomChatsJoined SELECT * FROM roomChats;",
    "DROP TABLE roomChats;",
    "ALTER TABLE roomChatsJoined RENAME TO roomChats;",
    "INSERT OR IGNORE INTO roomState(id,leadBotId) SELECT 1,CASE WHEN COUNT(DISTINCT leadBotId)=1 THEN MAX(leadBotId) END FROM rooms;",
];

/// Runs after the tables exist and before their indexes are made.
async fn join_rooms(pool: &SqlitePool) -> Result<()> {
    let mut tx = begin_write_on(pool).await?;
    let apart: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM pragma_table_info('roomMessages') WHERE name='projectId' AND \"notnull\"=1")
        .fetch_one(&mut *tx).await?;
    if apart > 0 {
        for statement in JOIN_ROOMS {
            sqlx::query(*statement).execute(&mut *tx).await?;
        }
    }
    // Checked in the same transaction, because two programs may open the
    // database at once.
    let asks: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM pragma_table_info('roomState') WHERE name='asksFirst'",
    )
    .fetch_one(&mut *tx)
    .await?;
    if asks == 0 {
        sqlx::query("ALTER TABLE roomState ADD COLUMN asksFirst INTEGER NOT NULL DEFAULT 0")
            .execute(&mut *tx)
            .await?;
    }
    let live: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM pragma_table_info('roomState') WHERE name='liveReplies'",
    )
    .fetch_one(&mut *tx)
    .await?;
    if live == 0 {
        sqlx::query("ALTER TABLE roomState ADD COLUMN liveReplies INTEGER NOT NULL DEFAULT 0")
            .execute(&mut *tx)
            .await?;
    }
    let undo: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM pragma_table_info('roomState') WHERE name='undoOff'",
    )
    .fetch_one(&mut *tx)
    .await?;
    if undo == 0 {
        sqlx::query("ALTER TABLE roomState ADD COLUMN undoOff INTEGER NOT NULL DEFAULT 0")
            .execute(&mut *tx)
            .await?;
    }
    tx.commit().await?;
    Ok(())
}

pub(super) async fn migrate_rooms(pool: &SqlitePool) -> Result<()> {
    for statement in ROOM_TABLES {
        sqlx::query(*statement).execute(pool).await?;
    }
    join_rooms(pool).await?;
    // Refers to the messages, so it is made when they have their final table.
    let mut tx = begin_write_on(pool).await?;
    sqlx::query(ROOM_QUESTION_TABLE).execute(&mut *tx).await?;
    for column in ROOM_QUESTION_COLUMNS {
        let known: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM pragma_table_info('roomQuestions') WHERE name=?",
        )
        .bind(column)
        .fetch_one(&mut *tx)
        .await?;
        if known == 0 {
            sqlx::query(sqlx::AssertSqlSafe(format!(
                "ALTER TABLE roomQuestions ADD COLUMN {column} TEXT"
            )))
            .execute(&mut *tx)
            .await?;
        }
    }
    tx.commit().await?;
    sqlx::query(ROOM_NOTICE_TABLE).execute(pool).await?;
    sqlx::query(ROOM_ATTACHMENT_TABLE).execute(pool).await?;
    sqlx::query(ROOM_REPORT_PICTURE_TABLE).execute(pool).await?;
    sqlx::query(ROOM_PIN_TABLE).execute(pool).await?;
    sqlx::query(ROOM_OUTLINE_TABLE).execute(pool).await?;
    sqlx::query(ROOM_TERMINAL_TABLE).execute(pool).await?;
    sqlx::query(SHOWN_WORKTREE_TABLE).execute(pool).await?;
    sqlx::query(ROOM_HANDOFF_TABLE).execute(pool).await?;
    sqlx::query(WORK_PLACE_TABLE).execute(pool).await?;
    sqlx::query(KEEP_WARM_TABLE).execute(pool).await?;
    sqlx::query(SYNCED_BOTS_TABLE).execute(pool).await?;
    sqlx::query(BOT_WAKE_NOTICE_TABLE).execute(pool).await?;
    for statement in ROOM_UNDO_TABLES.iter().chain(ROOM_COPY_TABLES) {
        sqlx::query(*statement).execute(pool).await?;
    }
    for statement in ROOM_INDEXES {
        sqlx::query(*statement).execute(pool).await?;
    }
    Ok(())
}

const ROOM_INDEXES: &[&str] = &[
    "CREATE INDEX IF NOT EXISTS roomMessageProjectIdx ON roomMessages(projectId,sequence);",
    "CREATE INDEX IF NOT EXISTS roomMessageDeliveryIdx ON roomMessages(delivery) WHERE delivery IS NOT NULL;",
    // Read with each look at the Bots. Without it every message is read, texts included.
    "CREATE INDEX IF NOT EXISTS roomMessageUserIdx ON roomMessages(createdAt) WHERE author='user' AND targetKind IS NOT NULL;",
    // Messages stay for good, so whatever looks for a few of them needs one of
    // these. What was sent to each work:
    "CREATE INDEX IF NOT EXISTS roomMessageWorkIdx ON roomMessages(targetId,sequence) WHERE targetKind='assignment';",
    // What each Bot sent to its work.
    "CREATE INDEX IF NOT EXISTS roomMessageSentIdx ON roomMessages(authorId,sequence) WHERE author='bot' AND targetKind='assignment';",
    "CREATE INDEX IF NOT EXISTS roomMessageReplyIdx ON roomMessages(replyTo,sequence) WHERE replyTo IS NOT NULL;",
    "CREATE INDEX IF NOT EXISTS roomMessageWorkspaceIdx ON roomMessages(workspaceId,sequence) WHERE workspaceId IS NOT NULL;",
    "CREATE INDEX IF NOT EXISTS roomQuestionOpenIdx ON roomQuestions(messageId) WHERE closedAt IS NULL;",
    "CREATE INDEX IF NOT EXISTS roomQuestionUntoldIdx ON roomQuestions(messageId) WHERE ended IS NOT NULL AND toldAt IS NULL;",
];

const ROOM_TABLES: &[&str] = &[
    concat!(
        "CREATE TABLE IF NOT EXISTS roomMessages ",
        message_columns!()
    ),
    // What was read of one project alone. The lead moved to `roomState`.
    "CREATE TABLE IF NOT EXISTS rooms (
        projectId TEXT PRIMARY KEY REFERENCES projects(id) ON DELETE CASCADE,
        readSequence INTEGER NOT NULL DEFAULT 0,
        leadBotId TEXT
    );",
    "CREATE TABLE IF NOT EXISTS roomState (
        id INTEGER PRIMARY KEY CHECK(id=1),
        readSequence INTEGER NOT NULL DEFAULT 0,
        leadBotId TEXT
    );",
    // A chat with a project is one from before, whose workers may still report.
    "CREATE TABLE IF NOT EXISTS roomChats (
        chatId TEXT PRIMARY KEY,
        projectId TEXT REFERENCES projects(id) ON DELETE CASCADE,
        botId TEXT NOT NULL,
        postedSequence INTEGER NOT NULL DEFAULT 0,
        UNIQUE(projectId,botId)
    );",
];

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum RoomAuthor {
    User,
    Bot,
    Worker,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum RoomTargetKind {
    Bot,
    /// The worker of an assignment.
    Assignment,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RoomTarget {
    pub kind: RoomTargetKind,
    pub id: String,
    pub name: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum RoomDelivery {
    Queued,
    Sending,
    /// The Bot works on it.
    Answering,
    /// The worker received it.
    Delivered,
    Answered,
    /// It never arrived, so it may be sent again.
    Failed,
    /// It arrived, but the turn did not finish.
    Interrupted,
    /// It is unknown whether it arrived, so it is not sent again.
    Uncertain,
    Cancelled,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RoomMessage {
    pub sequence: i64,
    pub id: String,
    /// What it is about. Apps read an empty name when it is no project.
    #[serde(serialize_with = "or_empty")]
    pub project_id: Option<String>,
    pub workspace_id: Option<String>,
    pub author: RoomAuthor,
    pub author_id: Option<String>,
    pub author_name: String,
    pub text: String,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub search_matches: Vec<(usize, usize)>,
    pub reply_to: Option<String>,
    /// What happened to the assignment. It may be in another state by now.
    pub event: Option<BotAssignmentState>,
    pub assignment_id: Option<String>,
    pub target: Option<RoomTarget>,
    pub delivery: Option<RoomDelivery>,
    pub problem: Option<String>,
    pub created_at: DateTime<Utc>,
    /// The chat in which a Bot answers it.
    #[serde(skip)]
    pub chat_id: Option<String>,
}

fn or_empty<S: Serializer>(value: &Option<String>, to: S) -> Result<S::Ok, S::Error> {
    to.serialize_str(value.as_deref().unwrap_or_default())
}

#[derive(Clone, Debug, Default)]
pub struct NewRoomMessage {
    /// Chosen by the app, which makes a repeated request the same message.
    pub id: String,
    pub project_id: Option<String>,
    pub workspace_id: Option<String>,
    pub text: String,
    pub reply_to: Option<String>,
    pub target: Option<RoomTarget>,
    pub attachments: Vec<RoomAttachment>,
}

/// What an app shows about the messages of one project.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RoomSummary {
    pub project_id: String,
    pub name: String,
    pub lead_bot_id: Option<String>,
    pub unread: i64,
    pub read_sequence: i64,
    pub last_message: Option<RoomMessage>,
}

/// The group chat as a whole.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RoomState {
    /// The Bot that gets the messages which name nobody.
    pub lead_bot_id: Option<String>,
    /// The lead asks before it starts a worker.
    #[serde(skip)]
    pub asks_first: bool,
    /// Everything an Agent says shows while it works, not only its answer.
    pub live_replies: bool,
    /// How long a message can be taken back before it leaves. 0 is off.
    pub undo_seconds: i64,
    pub unread: i64,
    pub read_sequence: i64,
}

/// The chat in which a Bot takes part in the group chat.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RoomChat {
    pub chat_id: String,
    /// Only for a chat from when each project had its own group.
    pub project_id: Option<String>,
    pub bot_id: String,
    /// Up to where the history of the chat was posted.
    pub posted_sequence: i64,
}

/// A finished turn of a Bot, ready to be posted.
#[derive(Clone, Debug)]
pub struct RoomAnswer {
    pub bot_name: String,
    pub text: String,
    /// The worker whose news the turn was about.
    pub about: Option<String>,
}

#[derive(Clone, Copy, Debug)]
pub struct RoomAnswerPostOptions<'a> {
    pub state: RoomDelivery,
    pub step: Option<&'a str>,
    pub now: DateTime<Utc>,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct RoomPage<'a> {
    /// Without one, all messages.
    pub project: Option<&'a str>,
    pub workspace: Option<&'a str>,
    pub before: Option<i64>,
    pub limit: i64,
}

pub(super) fn message(row: &SqliteRow) -> Result<RoomMessage> {
    let target = row
        .try_get::<Option<String>, _>("targetKind")?
        .map(|kind| -> Result<_> {
            Ok(RoomTarget {
                kind: from_column(kind)?,
                id: row.try_get("targetId")?,
                name: row.try_get("targetName")?,
            })
        })
        .transpose()?;
    Ok(RoomMessage {
        sequence: row.try_get("sequence")?,
        id: row.try_get("id")?,
        project_id: row.try_get("projectId")?,
        workspace_id: row.try_get("workspaceId")?,
        author: from_column(row.try_get("author")?)?,
        author_id: row.try_get("authorId")?,
        author_name: row.try_get("authorName")?,
        text: row.try_get("text")?,
        search_matches: Vec::new(),
        reply_to: row.try_get("replyTo")?,
        event: row
            .try_get::<Option<String>, _>("event")?
            .map(from_column)
            .transpose()?,
        assignment_id: row.try_get("assignmentId")?,
        target,
        delivery: row
            .try_get::<Option<String>, _>("delivery")?
            .map(from_column)
            .transpose()?,
        problem: row.try_get("problem")?,
        created_at: parse_timestamp(&row.try_get::<String, _>("createdAt")?),
        chat_id: row.try_get("chatId")?,
    })
}

fn room_chat(row: &SqliteRow) -> Result<RoomChat> {
    Ok(RoomChat {
        chat_id: row.try_get("chatId")?,
        project_id: row.try_get("projectId")?,
        bot_id: row.try_get("botId")?,
        posted_sequence: row.try_get("postedSequence")?,
    })
}

pub(super) async fn find(
    connection: &mut SqliteConnection,
    id: &str,
) -> Result<Option<RoomMessage>> {
    sqlx::query("SELECT * FROM roomMessages WHERE id=?")
        .bind(id)
        .fetch_optional(connection)
        .await?
        .as_ref()
        .map(message)
        .transpose()
}

pub(super) fn shorten(text: &str) -> String {
    let text = text.trim();
    if text.len() <= MAX_ROOM_TEXT_BYTES {
        return text.to_owned();
    }
    let mut end = MAX_ROOM_TEXT_BYTES - 6;
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    format!("{}\n[...]", &text[..end])
}

pub(super) const LAST_TOLD: &str = "SELECT id FROM roomMessages WHERE targetKind='assignment' AND targetId=? AND (delivery IS NULL OR delivery NOT IN ('queued','failed','cancelled')) ORDER BY sequence DESC LIMIT 1";

/// What news about a worker belongs to: the last thing it was told, or else its
/// start.
pub(super) async fn origin_of(
    connection: &mut SqliteConnection,
    assignment: &str,
) -> Result<Option<String>> {
    let told: Option<String> = sqlx::query_scalar(LAST_TOLD)
        .bind(assignment)
        .fetch_optional(&mut *connection)
        .await?;
    if told.is_some() {
        return Ok(told);
    }
    Ok(sqlx::query_scalar(
        "SELECT id FROM roomMessages WHERE assignmentId=? AND event IS NOT NULL ORDER BY sequence LIMIT 1",
    )
    .bind(assignment)
    .fetch_optional(connection)
    .await?)
}

/// The messages an Agent has answered with the end of its turn.
#[derive(Default)]
struct Answered {
    last: Option<String>,
    /// Whether one of them came from a Bot.
    asked_by_bot: bool,
}

/// Which messages the end of a turn leaves as delivered, because nothing says
/// that the Agent answered them.
#[derive(Clone, Copy, Debug)]
pub enum Unanswered<'a> {
    /// Those with these IDs.
    Messages(&'a [String]),
    /// No turn ended just now.
    All,
}

/// A message its Agent got but did not answer for certain.
#[derive(Clone, Debug)]
pub struct DeliveredMessage {
    pub id: String,
    pub text: String,
    pub created_at: DateTime<Utc>,
}

async fn answer_delivered(
    connection: &mut SqliteConnection,
    assignment: &str,
    unanswered: Unanswered<'_>,
) -> Result<Answered> {
    let Unanswered::Messages(open) = unanswered else {
        return Ok(Answered::default());
    };
    let delivered: Vec<(String, String)> = sqlx::query_as("SELECT id,author FROM roomMessages WHERE targetKind='assignment' AND targetId=? AND +delivery='delivered' ORDER BY sequence")
        .bind(assignment)
        .fetch_all(&mut *connection)
        .await?;
    let mut answered = Answered::default();
    for (id, author) in delivered {
        if open.contains(&id) {
            continue;
        }
        RoomDeliveryEvent::ReportAnswered
            .change()
            .apply(&mut *connection, &id)
            .await?;
        answered.asked_by_bot |= author == "bot";
        answered.last = Some(id);
    }
    Ok(answered)
}

/// Without `id` it gets one of its own.
pub(super) async fn insert_step(
    connection: &mut SqliteConnection,
    item: &BotAssignment,
    id: Option<&str>,
    text: &str,
    origin: Option<String>,
    now: DateTime<Utc>,
) -> Result<Option<String>> {
    let id = id.map_or_else(|| uuid::Uuid::new_v4().to_string(), str::to_owned);
    let stored = sqlx::query("INSERT INTO roomMessages(id,projectId,workspaceId,author,authorId,authorName,text,replyTo,assignmentId,createdAt) SELECT ?1,NULLIF(?2,''),NULLIF(?3,''),'worker',?4,?5,?6,?7,?8,?9 WHERE ?10='' OR EXISTS(SELECT 1 FROM projects WHERE id=?10)")
        .bind(&id).bind(&item.project_id).bind(&item.workspace_id)
        .bind(&item.id).bind(&item.profile_name).bind(text).bind(origin).bind(&item.id)
        .bind(format_timestamp(now)).bind(&item.project_id)
        .execute(&mut *connection).await?;
    Ok((stored.rows_affected() == 1).then_some(id))
}

/// The last words of a turn whose work goes on in the background. A Bot that
/// asked something in it is told at once, and only then. `asked` is the
/// assignment its messages name, which was accepted since when it is another.
pub(super) async fn post_progress(
    connection: &mut SqliteConnection,
    item: &BotAssignment,
    asked: &str,
    text: &str,
    waiting: &[String],
    now: DateTime<Utc>,
) -> Result<()> {
    let text = shorten(text);
    if text.is_empty() {
        // Without words nothing was answered yet.
        return Ok(());
    }
    let answered = answer_delivered(connection, asked, Unanswered::Messages(waiting)).await?;
    let answered_nobody = answered.last.is_none();
    // They may already be there, read from the transcript of this turn.
    let last: Option<(String, String, String)> = sqlx::query_as("SELECT id,text,createdAt FROM roomMessages WHERE assignmentId=? AND author='worker' AND event IS NULL ORDER BY sequence DESC LIMIT 1")
        .bind(&item.id).fetch_optional(&mut *connection).await?;
    let began = match &item.tab_id {
        Some(tab) => turn_end(connection, tab).await?,
        None => None,
    };
    let known = last.filter(|(_, last, at)| {
        excerpt(last) == excerpt(&text) && began.is_none_or(|began| parse_timestamp(at) > began)
    });
    let step = match known {
        Some((id, _, _)) => Some(id),
        None => {
            let origin = match answered.last {
                Some(answered) => Some(answered),
                None => origin_of(connection, &item.id).await?,
            };
            insert_step(connection, item, None, &text, origin, now).await?
        }
    };
    if let Some(step) = step.filter(|_| item.bot_id != USER_ASSIGNMENTS) {
        if answered.asked_by_bot {
            enqueue_answered(connection, item, &step, now).await?;
        } else if answered_nobody && waiting.is_empty() {
            enqueue_progress(connection, item, &step, now).await?;
        }
    }
    Ok(())
}

/// Runs in the transaction that changes the state, so the room can neither
/// miss a report nor announce one that was not stored.
pub(super) async fn post_assignment_event(
    connection: &mut SqliteConnection,
    item: &BotAssignment,
    from: BotAssignmentState,
    unanswered: Unanswered<'_>,
    now: DateTime<Utc>,
) -> Result<()> {
    use BotAssignmentState as State;
    let text = match item.state {
        State::Running if from == State::Preparing => item.title.clone(),
        // Nothing starts on this computer, so the card is there from the
        // moment the work is given.
        State::Preparing if item.is_external() => item.title.clone(),
        State::Reported => item.report.clone().unwrap_or_default(),
        State::Accepted => item.accepted_evidence.clone().unwrap_or_default(),
        State::Failed | State::Lost | State::Uncertain => {
            item.last_error.clone().unwrap_or_default()
        }
        State::NeedsInput | State::Stopped => String::new(),
        // Going on after a report is no news of its own.
        State::Preparing | State::Running => return Ok(()),
    };
    let answered = match item.state {
        State::Reported => {
            answer_delivered(connection, &item.id, unanswered)
                .await?
                .last
        }
        _ => None,
    };
    // Claiming external work changes the card it already has.
    if item.is_external() && item.state == State::Running && from == State::Preparing {
        let claimed = sqlx::query(
            "UPDATE roomMessages SET event=?,turnSequence=? WHERE assignmentId=? AND event=?",
        )
        .bind(to_column(State::Running)?)
        .bind(item.turn_sequence)
        .bind(&item.id)
        .bind(to_column(State::Preparing)?)
        .execute(&mut *connection)
        .await?;
        if claimed.rows_affected() > 0 {
            return Ok(());
        }
    }
    // What it said last may already be there as one of its steps.
    if item.state == State::Reported && !text.trim().is_empty() {
        let last: Option<(String, String)> = sqlx::query_as("SELECT id,text FROM roomMessages WHERE event IS NULL AND sequence=(SELECT MAX(sequence) FROM roomMessages WHERE assignmentId=? AND author='worker') AND id NOT IN (SELECT messageId FROM roomQuestions) AND id NOT IN (SELECT messageId FROM roomPins)")
            .bind(&item.id).fetch_optional(&mut *connection).await?;
        // A long report keeps less of the text than a step does.
        if let Some((id, _)) = last.filter(|(_, step)| excerpt(step).0 == text.trim()) {
            sqlx::query("DELETE FROM roomMessages WHERE id=?")
                .bind(id)
                .execute(&mut *connection)
                .await?;
        }
    }
    let origin = match answered {
        Some(answered) => Some(answered),
        None => origin_of(connection, &item.id).await?,
    };
    let id = uuid::Uuid::new_v4().to_string();
    // The project may be gone while its worker still ends.
    let stored = sqlx::query("INSERT INTO roomMessages(id,projectId,workspaceId,author,authorId,authorName,text,replyTo,event,assignmentId,turnSequence,createdAt) SELECT ?1,NULLIF(?2,''),NULLIF(?3,''),'worker',?4,?5,?6,?7,?8,?9,?10,?11 WHERE ?12='' OR EXISTS(SELECT 1 FROM projects WHERE id=?12) ON CONFLICT(assignmentId,event,turnSequence) DO NOTHING")
        .bind(&id)
        .bind(&item.project_id).bind(&item.workspace_id).bind(&item.id).bind(&item.profile_name)
        .bind(shorten(&text)).bind(origin).bind(to_column(item.state)?).bind(&item.id)
        .bind(item.turn_sequence).bind(format_timestamp(now)).bind(&item.project_id)
        .execute(&mut *connection).await?;
    if let Some(kind) = RoomNoticeKind::of_event(item.state).filter(|_| stored.rows_affected() == 1)
    {
        note(connection, &id, kind).await?;
    }
    Ok(())
}

/// Stores what the user wrote. False when it was stored before.
pub(super) async fn post(
    connection: &mut SqliteConnection,
    new: &NewRoomMessage,
    delivery: Option<RoomDelivery>,
    now: DateTime<Utc>,
) -> Result<(RoomMessage, bool)> {
    if let Some(known) = find(connection, &new.id).await? {
        if known.author == RoomAuthor::User
            && known.project_id == new.project_id
            && known.text == new.text
        {
            return Ok((known, false));
        }
        bail!("The message ID is already used");
    }
    if let Some(reply) = &new.reply_to {
        if find(connection, reply).await?.is_none() {
            bail!("The answered message is gone");
        }
        close(connection, reply, &new.id, now).await?;
    }
    let target = new.target.as_ref();
    sqlx::query("INSERT INTO roomMessages(id,projectId,workspaceId,author,authorName,text,replyTo,targetKind,targetId,targetName,delivery,createdAt) VALUES(?,?,?,'user','You',?,?,?,?,?,?,?)")
        .bind(&new.id).bind(&new.project_id).bind(&new.workspace_id).bind(&new.text)
        .bind(&new.reply_to)
        .bind(target.map(|target| to_column(target.kind)).transpose()?)
        .bind(target.map(|target| &target.id)).bind(target.map(|target| &target.name))
        .bind(delivery.map(to_column).transpose()?).bind(format_timestamp(now))
        .execute(&mut *connection).await?;
    attach(connection, &new.id, &new.attachments).await?;
    let stored = find(connection, &new.id)
        .await?
        .context("Room message was not stored")?;
    Ok((stored, true))
}

/// Runs in the transaction that records the worker the message starts. The
/// worker gets it at launch, so it is on its way from the beginning.
pub(super) async fn post_start(
    connection: &mut SqliteConnection,
    new: &NewRoomMessage,
    now: DateTime<Utc>,
) -> Result<bool> {
    Ok(post(connection, new, Some(RoomDelivery::Sending), now)
        .await?
        .1)
}

/// Runs in the transaction that removes the Bots. What they said stays.
/// The newest of these messages that was still waiting for its answer.
async fn settle_answered<'a>(
    connection: &mut SqliteConnection,
    questions: &'a [String],
    state: RoomDelivery,
) -> Result<Option<&'a String>> {
    let mut last = None;
    for id in questions {
        let event = match state {
            RoomDelivery::Answered => RoomDeliveryEvent::TurnAnswered,
            RoomDelivery::Interrupted => RoomDeliveryEvent::TurnBroke,
            _ => bail!("A turn cannot leave a message like this"),
        };
        if event
            .change()
            .problem(None)
            .apply(&mut *connection, id)
            .await?
        {
            last = Some(id);
        }
    }
    Ok(last)
}

/// An answer belongs to the project of what it quotes.
async fn latest_event(
    connection: &mut SqliteConnection,
    assignment: &str,
) -> Result<Option<RoomMessage>> {
    sqlx::query("SELECT * FROM roomMessages WHERE assignmentId=? AND event IS NOT NULL AND event<>'accepted' ORDER BY sequence DESC LIMIT 1")
        .bind(assignment).fetch_optional(connection).await?.as_ref().map(message).transpose()
}

async fn insert_answer(
    connection: &mut SqliteConnection,
    id: &str,
    chat: &RoomChat,
    answer: RoomAnswer,
    quoted: Option<RoomMessage>,
    now: DateTime<Utc>,
) -> Result<()> {
    let project = match &quoted {
        Some(quoted) => quoted.project_id.clone(),
        None => chat.project_id.clone(),
    };
    sqlx::query("INSERT INTO roomMessages(id,projectId,workspaceId,author,authorId,authorName,text,replyTo,createdAt) VALUES(?,?,?,'bot',?,?,?,?,?)")
        .bind(id).bind(&project)
        .bind(quoted.as_ref().and_then(|quoted| quoted.workspace_id.as_ref()))
        .bind(&chat.bot_id).bind(answer.bot_name).bind(shorten(&answer.text))
        .bind(quoted.as_ref().map(|quoted| &quoted.id)).bind(format_timestamp(now))
        .execute(&mut *connection).await?;
    Ok(())
}

pub(super) async fn forget_bot(connection: &mut SqliteConnection, bot: &str) -> Result<()> {
    // Rows of `room_delivery_states`, "the Bot is removed". Several messages
    // at once, so the states are named here.
    for statement in [
        "DELETE FROM roomChats WHERE botId=?",
        "UPDATE roomState SET leadBotId=NULL WHERE leadBotId=?",
        "UPDATE roomMessages SET delivery='failed',problem='The Bot was removed.' WHERE targetKind='bot' AND targetId=? AND delivery='queued'",
        "UPDATE roomMessages SET delivery='interrupted',problem='The Bot was removed.' WHERE targetKind='bot' AND targetId=? AND delivery='answering'",
        "UPDATE roomMessages SET delivery='uncertain',problem='The Bot was removed.' WHERE targetKind='bot' AND targetId=? AND delivery='sending'",
        "UPDATE roomMessages SET delivery=CASE delivery WHEN 'queued' THEN 'failed' WHEN 'sending' THEN 'uncertain' ELSE 'interrupted' END,problem='The Bot was removed.' WHERE delivery IN ('queued','sending','answering') AND targetKind='assignment' AND targetId IN (SELECT id FROM botAssignments WHERE workerBotId=?)",
    ] {
        sqlx::query(statement)
            .bind(bot)
            .execute(&mut *connection)
            .await?;
    }
    Ok(())
}

impl RuntimeStore {
    pub async fn room_state(&self) -> Result<RoomState> {
        let row = sqlx::query(
            "SELECT readSequence,leadBotId,asksFirst,liveReplies,undoOff FROM roomState",
        )
        .fetch_optional(self.pool())
        .await?;
        let (read_sequence, lead_bot_id, asks_first, live_replies, undo_off) = match row {
            Some(row) => (
                row.try_get("readSequence")?,
                row.try_get("leadBotId")?,
                row.try_get("asksFirst")?,
                row.try_get("liveReplies")?,
                row.try_get("undoOff")?,
            ),
            None => (0, None, false, false, false),
        };
        // What was read in one project alone is not new in the whole either.
        let unread = sqlx::query_scalar("SELECT COUNT(*) FROM roomMessages m LEFT JOIN rooms r ON r.projectId=m.projectId WHERE m.sequence>? AND m.sequence>COALESCE(r.readSequence,0) AND m.author<>'user'")
            .bind(read_sequence).fetch_one(self.pool()).await?;
        Ok(RoomState {
            lead_bot_id,
            asks_first,
            live_replies,
            undo_seconds: if undo_off { 0 } else { ROOM_UNDO_SECONDS },
            unread,
            read_sequence,
        })
    }

    /// The newest messages before a point, oldest first.
    pub async fn room_messages(&self, page: RoomPage<'_>) -> Result<Vec<RoomMessage>> {
        // Each part ends after one page, however few messages of all fit.
        const PART: &str = "(?2 IS NULL OR workspaceId=?2) AND sequence<COALESCE(?3,9223372036854775807) AND id NOT IN (SELECT messageId FROM roomMessageCopies) ORDER BY sequence DESC LIMIT ?4";
        const REMOTE: &str = "(SELECT command FROM roomRemoteWork WHERE project=?1)";
        let query = match (page.project, page.workspace) {
            (Some(_), _) => format!(
                "SELECT * FROM roomMessages WHERE sequence IN (
                   SELECT * FROM (SELECT sequence FROM roomMessages WHERE projectId=?1 AND {PART})
                   UNION SELECT * FROM (SELECT sequence FROM roomMessages WHERE assignmentId IN {REMOTE} AND {PART})
                   UNION SELECT * FROM (SELECT sequence FROM roomMessages WHERE id IN {REMOTE} AND +assignmentId IS NULL AND {PART})
                   UNION SELECT * FROM (SELECT sequence FROM roomMessages WHERE id IN (SELECT id FROM remoteMessages WHERE command IN {REMOTE}) AND {PART}))
                 ORDER BY sequence DESC LIMIT ?4"
            ),
            (None, Some(_)) => {
                format!("SELECT * FROM roomMessages WHERE ?1 IS NULL AND workspaceId=?2 AND {PART}")
            }
            (None, None) => format!("SELECT * FROM roomMessages WHERE ?1 IS NULL AND {PART}"),
        };
        let mut messages = sqlx::query(sqlx::AssertSqlSafe(query))
            .bind(page.project)
            .bind(page.workspace)
            .bind(page.before)
            .bind(page.limit)
            .fetch_all(self.pool())
            .await?
            .iter()
            .map(message)
            .collect::<Result<Vec<_>>>()?;
        messages.reverse();
        self.read_tally.note(
            "roomMessages.page",
            messages.iter().map(|message| message.text.len()).sum(),
        );
        Ok(messages)
    }

    pub async fn room_message(&self, id: &str) -> Result<Option<RoomMessage>> {
        let mut connection = self.pool().acquire().await?;
        find(&mut connection, id).await
    }

    /// The message and what it answers, oldest first.
    pub async fn room_thread(&self, id: &str, limit: usize) -> Result<Vec<RoomMessage>> {
        let mut connection = self.pool().acquire().await?;
        let mut thread: Vec<RoomMessage> = Vec::new();
        let mut next = Some(id.to_owned());
        while let Some(id) = next.filter(|_| thread.len() < limit) {
            let Some(found) = find(&mut connection, &id).await? else {
                break;
            };
            // Older messages only, so a broken chain always ends.
            if thread
                .last()
                .is_some_and(|newer| newer.sequence <= found.sequence)
            {
                break;
            }
            next = found.reply_to.clone();
            thread.push(found);
        }
        thread.reverse();
        // A Bot knows what it explained, and a long quote is cut at its end.
        strip_details(&mut connection, thread.iter_mut()).await?;
        Ok(thread)
    }

    /// Everything that led to this message and that came of it or of what led
    /// to it, oldest first. Of a long story the part around it.
    pub async fn room_relations(&self, id: &str, limit: usize) -> Result<Vec<RoomMessage>> {
        let mut story: Vec<RoomMessage> = sqlx::query(
            // The copies for further Bots join their answers to the message.
            // Every step goes from one message to the next by an index, which
            // `CROSS JOIN` keeps in this order.
            "WITH RECURSIVE before(id,sequence) AS (
               SELECT id,sequence FROM roomMessages WHERE id=?1
               UNION SELECT p.id,p.sequence FROM before b CROSS JOIN roomMessages m ON m.id=b.id CROSS JOIN roomMessages p ON p.id=m.replyTo WHERE p.sequence<b.sequence
               UNION SELECT p.id,p.sequence FROM before b CROSS JOIN roomMessageCopies c ON c.messageId=b.id CROSS JOIN roomMessages p ON p.id=c.originalId WHERE p.sequence<b.sequence
               UNION SELECT p.id,p.sequence FROM before b CROSS JOIN roomAlsoAnswered a ON a.messageId=b.id CROSS JOIN roomMessages p ON p.id=a.answeredId WHERE p.sequence<b.sequence),
             story(id,sequence) AS (
               SELECT id,sequence FROM before
               UNION SELECT n.id,n.sequence FROM story s CROSS JOIN roomMessages n ON n.replyTo=s.id WHERE n.sequence>s.sequence
               UNION SELECT n.id,n.sequence FROM story s CROSS JOIN roomMessageCopies c ON c.originalId=s.id CROSS JOIN roomMessages n ON n.id=c.messageId WHERE n.sequence>s.sequence
               UNION SELECT n.id,n.sequence FROM story s CROSS JOIN roomAlsoAnswered a ON a.answeredId=s.id CROSS JOIN roomMessages n ON n.id=a.messageId WHERE n.sequence>s.sequence)
             SELECT * FROM roomMessages WHERE id IN (SELECT id FROM story) AND id NOT IN (SELECT messageId FROM roomMessageCopies) ORDER BY sequence",
        )
        .bind(id)
        .fetch_all(self.pool())
        .await?
        .iter()
        .map(message)
        .collect::<Result<_>>()?;
        if story.len() > limit {
            let at = story.iter().position(|item| item.id == id).unwrap_or(0);
            let start = at.saturating_sub(limit / 2).min(story.len() - limit);
            story = story.split_off(start);
            story.truncate(limit);
        }
        Ok(story)
    }

    /// The last thing that happened to a worker, as the room shows it.
    pub async fn last_room_event(&self, assignment: &str) -> Result<Option<String>> {
        Ok(sqlx::query_scalar("SELECT id FROM roomMessages WHERE assignmentId=? AND event IS NOT NULL ORDER BY sequence DESC LIMIT 1")
            .bind(assignment).fetch_optional(self.pool()).await?)
    }

    /// Names the message for which a Bot started this worker.
    pub async fn link_room_start(&self, assignment: &str, about: &str) -> Result<()> {
        sqlx::query("UPDATE roomMessages SET replyTo=?2 WHERE assignmentId=?1 AND replyTo IS NULL AND event IS NOT NULL AND sequence>(SELECT sequence FROM roomMessages WHERE id=?2)")
            .bind(assignment).bind(about).execute(self.pool()).await?;
        Ok(())
    }

    pub async fn post_room_message(
        &self,
        new: NewRoomMessage,
        now: DateTime<Utc>,
    ) -> Result<RoomMessage> {
        self.post_message(new, &[], false, now).await
    }

    /// The message stays for the time in which the user may undo it.
    pub async fn post_held_room_message(
        &self,
        new: NewRoomMessage,
        now: DateTime<Utc>,
    ) -> Result<RoomMessage> {
        self.post_message(new, &[], true, now).await
    }

    /// The same message for more Bots, each of which gets and answers it on its
    /// own. Repeating the request changes nothing.
    pub async fn post_room_message_to_all(
        &self,
        new: NewRoomMessage,
        others: &[RoomTarget],
        held: bool,
        now: DateTime<Utc>,
    ) -> Result<RoomMessage> {
        self.post_message(new, others, held, now).await
    }

    async fn post_message(
        &self,
        new: NewRoomMessage,
        others: &[RoomTarget],
        held: bool,
        now: DateTime<Utc>,
    ) -> Result<RoomMessage> {
        let mut tx = self.begin_write().await?;
        let delivery = new.target.as_ref().map(|_| RoomDelivery::Queued);
        let (stored, added) = post(&mut tx, &new, delivery, now).await?;
        if added && held {
            hold(&mut tx, &new.id, now).await?;
        }
        if added {
            copy_for(&mut tx, &new, others, held, now).await?;
        }
        // What the user tells a worker counts like its task.
        if let Some(target) = new
            .target
            .as_ref()
            .filter(|target| added && target.kind == RoomTargetKind::Assignment)
        {
            add_requirement(&mut tx, &target.id, &new.text, Some(&new.id), now).await?;
        }
        tx.commit().await?;
        Ok(stored)
    }

    /// Messages that are waiting or on their way, in the order they leave.
    pub async fn open_room_messages(&self) -> Result<Vec<RoomMessage>> {
        sqlx::query("SELECT m.* FROM roomMessages m LEFT JOIN roomMessageOrder o ON o.messageId=m.id WHERE m.delivery IN ('queued','sending','answering') ORDER BY COALESCE(o.place,m.sequence)")
            .fetch_all(self.pool()).await?.iter().map(message).collect()
    }

    /// The oldest first.
    pub async fn delivered_assignment_messages(
        &self,
        assignment: &str,
    ) -> Result<Vec<DeliveredMessage>> {
        let rows: Vec<(String, String, String)> = sqlx::query_as("SELECT id,text,createdAt FROM roomMessages WHERE targetKind='assignment' AND targetId=? AND +delivery='delivered' ORDER BY sequence")
            .bind(assignment)
            .fetch_all(self.pool())
            .await?;
        Ok(rows
            .into_iter()
            .map(|(id, text, at)| DeliveredMessage {
                id,
                text,
                created_at: parse_timestamp(&at),
            })
            .collect())
    }

    /// False when the message was in another state by then.
    pub async fn change_room_delivery(
        &self,
        id: &str,
        change: RoomDeliveryChange<'_>,
    ) -> Result<bool> {
        change.apply(self.pool(), id).await
    }

    /// Puts a message into any state. Only for tests; the Host names an event.
    pub async fn move_room_message(
        &self,
        id: &str,
        from: RoomDelivery,
        to: RoomDelivery,
        problem: Option<&str>,
    ) -> Result<bool> {
        let changed =
            sqlx::query("UPDATE roomMessages SET delivery=?,problem=? WHERE id=? AND delivery=?")
                .bind(to_column(to)?)
                .bind(problem)
                .bind(id)
                .bind(to_column(from)?)
                .execute(self.pool())
                .await?;
        Ok(changed.rows_affected() == 1)
    }

    /// Marks one open assignment message as failed or uncertain and wakes its
    /// owning Bot when the message came from that Bot.
    pub async fn settle_unsent_assignment_message(
        &self,
        id: &str,
        event: RoomDeliveryEvent,
        problem: &str,
        now: DateTime<Utc>,
    ) -> Result<bool> {
        let mut tx = self.begin_write().await?;
        let changed = event
            .change()
            .problem(Some(problem).filter(|text| !text.is_empty()))
            .apply(&mut *tx, id)
            .await?;
        if !changed {
            return Ok(false);
        }
        let to = event.rule().1;
        if matches!(to, Some(RoomDelivery::Failed | RoomDelivery::Uncertain)) {
            if let Some(msg) = find(&mut tx, id).await? {
                if msg.author == RoomAuthor::Bot {
                    if let Some(target) = msg
                        .target
                        .as_ref()
                        .filter(|target| target.kind == RoomTargetKind::Assignment)
                    {
                        if let Some(item) =
                            super::bot_assignment_store::find(&mut tx, &target.id).await?
                        {
                            if item.bot_id != USER_ASSIGNMENTS {
                                enqueue_undelivered(&mut tx, &item, &msg.id, now).await?;
                            }
                        }
                    }
                }
            }
        }
        tx.commit().await?;
        Ok(true)
    }

    /// Marks every queued/sending message to `assignment` as failed/uncertain
    /// (for a closed Terminal or ended Agent) and notifies its owning Bot for
    /// Bot-authored messages so nothing silently disappears.
    pub async fn fail_unsent_assignment_messages(
        &self,
        assignment: &str,
        queued_reason: &str,
        sending_reason: &str,
        now: DateTime<Utc>,
    ) -> Result<usize> {
        let mut tx = self.begin_write().await?;
        let rows = sqlx::query(
            "SELECT m.* FROM roomMessages m LEFT JOIN roomMessageOrder o ON o.messageId=m.id \
             WHERE m.targetKind='assignment' AND m.targetId=? AND m.delivery IN ('queued','sending') \
             ORDER BY COALESCE(o.place,m.sequence)",
        )
        .bind(assignment)
        .fetch_all(&mut *tx)
        .await?;
        if rows.is_empty() {
            return Ok(0);
        }
        let item = super::bot_assignment_store::find(&mut tx, assignment).await?;
        let mut count = 0usize;
        for row in &rows {
            let msg = message(row)?;
            let (event, reason) = match msg.delivery {
                Some(RoomDelivery::Queued) => (RoomDeliveryEvent::Unreachable, queued_reason),
                Some(RoomDelivery::Sending) => (RoomDeliveryEvent::SendUnknown, sending_reason),
                _ => continue,
            };
            let changed = event
                .change()
                .problem(Some(reason))
                .apply(&mut *tx, &msg.id)
                .await?;
            if !changed {
                continue;
            }
            count += 1;
            if msg.author == RoomAuthor::Bot {
                if let Some(item) = item.as_ref().filter(|item| item.bot_id != USER_ASSIGNMENTS) {
                    enqueue_undelivered(&mut tx, item, &msg.id, now).await?;
                }
            }
        }
        tx.commit().await?;
        Ok(count)
    }

    /// A Host that ended while it sent a message cannot know whether it
    /// arrived. One for another computer goes again under the same ID.
    pub async fn settle_interrupted_room_messages(&self) -> Result<()> {
        let mut tx = self.begin_write().await?;
        settle_unsent(&mut tx).await?;
        // "Any other message that was being sent here", all of them at once.
        sqlx::query("UPDATE roomMessages SET delivery='uncertain',problem='Alera closed while it was sent.' WHERE delivery='sending' AND id NOT IN (SELECT id FROM remoteMessages)")
            .execute(&mut *tx).await?;
        tx.commit().await?;
        sqlx::query("UPDATE roomRecalls SET delivery='uncertain' WHERE delivery='sending'")
            .execute(self.pool())
            .await?;
        Ok(())
    }

    /// Without a project, everything up to there was seen.
    pub async fn mark_room_read(&self, project: Option<&str>, sequence: i64) -> Result<()> {
        // Two apps may report what they showed in any order.
        match project {
            Some(project) => {
                sqlx::query("INSERT INTO rooms(projectId,readSequence) VALUES(?,?) ON CONFLICT(projectId) DO UPDATE SET readSequence=MAX(readSequence,excluded.readSequence)")
                    .bind(project).bind(sequence).execute(self.pool()).await?
            }
            None => {
                sqlx::query("INSERT INTO roomState(id,readSequence) VALUES(1,?) ON CONFLICT(id) DO UPDATE SET readSequence=MAX(readSequence,excluded.readSequence)")
                    .bind(sequence).execute(self.pool()).await?
            }
        };
        Ok(())
    }

    /// The Bot that gets the messages which name nobody.
    pub async fn set_room_lead(&self, bot: Option<&str>) -> Result<()> {
        sqlx::query("INSERT INTO roomState(id,leadBotId) VALUES(1,?) ON CONFLICT(id) DO UPDATE SET leadBotId=excluded.leadBotId")
            .bind(bot).execute(self.pool()).await?;
        Ok(())
    }

    pub async fn set_room_live_replies(&self, live: bool) -> Result<()> {
        sqlx::query("INSERT INTO roomState(id,liveReplies) VALUES(1,?) ON CONFLICT(id) DO UPDATE SET liveReplies=excluded.liveReplies")
            .bind(live).execute(self.pool()).await?;
        Ok(())
    }

    /// Posts what a Bot said before the end of its turn. The same `id` is
    /// stored once, because a turn is read again until it ends.
    pub async fn post_room_step(
        &self,
        chat: &RoomChat,
        id: &str,
        step: RoomAnswer,
        question: Option<&str>,
        now: DateTime<Utc>,
    ) -> Result<bool> {
        let mut tx = self.begin_write().await?;
        if find(&mut tx, id).await?.is_some() {
            return Ok(false);
        }
        let quoted = match (question, &step.about) {
            (Some(id), _) => find(&mut tx, id).await?,
            (None, Some(work)) => latest_event(&mut tx, work).await?,
            (None, None) => None,
        };
        let asked: Vec<String> = question.map(str::to_owned).into_iter().collect();
        match works_of(&mut tx, &asked).await?.first() {
            Some(work) => {
                let item = super::bot_assignment_store::find(&mut tx, work)
                    .await?
                    .context("Assignment not found")?;
                insert_step(
                    &mut tx,
                    &item,
                    Some(id),
                    &shorten(&step.text),
                    question.map(str::to_owned),
                    now,
                )
                .await?;
            }
            None => insert_answer(&mut tx, id, chat, step, quoted, now).await?,
        }
        tx.commit().await?;
        Ok(true)
    }

    /// Posts what a worker says while it works. False when it is not new.
    /// `said_at` tells the words of this turn from those of the one before,
    /// which the transcript still ends with when a turn begins.
    pub async fn post_worker_step(
        &self,
        item: &BotAssignment,
        text: &str,
        said_at: DateTime<Utc>,
        now: DateTime<Utc>,
    ) -> Result<bool> {
        Ok(self
            .post_worker_step_id(item, text, said_at, now)
            .await?
            .is_some())
    }

    pub async fn post_worker_step_id(
        &self,
        item: &BotAssignment,
        text: &str,
        said_at: DateTime<Utc>,
        now: DateTime<Utc>,
    ) -> Result<Option<String>> {
        let text = shorten(text);
        let mut tx = self.begin_write().await?;
        let ended = match &item.tab_id {
            Some(tab) => turn_end(&mut tx, tab).await?,
            None => None,
        };
        // Older words may already be there as a part of other work.
        if said_at <= item.created_at || ended.is_some_and(|ended| said_at <= ended) {
            return Ok(None);
        }
        let last: Option<(String, String)> = sqlx::query_as("SELECT text,createdAt FROM roomMessages WHERE assignmentId=? AND author='worker' AND text<>'' ORDER BY sequence DESC LIMIT 1")
            .bind(&item.id).fetch_optional(&mut *tx).await?;
        // The same words are read again and again. Said once more after they
        // were posted, they are new.
        let known = last.is_some_and(|(last, at)| last == text && said_at <= parse_timestamp(&at));
        if text.is_empty() || known {
            return Ok(None);
        }
        let origin = origin_of(&mut tx, &item.id).await?;
        let stored = insert_step(&mut tx, item, None, &text, origin, now).await?;
        tx.commit().await?;
        Ok(stored)
    }

    pub async fn save_room_lead(&self, bot: &str, asks_first: bool) -> Result<()> {
        sqlx::query("INSERT INTO roomState(id,leadBotId,asksFirst) VALUES(1,?,?) ON CONFLICT(id) DO UPDATE SET leadBotId=excluded.leadBotId,asksFirst=excluded.asksFirst")
            .bind(bot).bind(asks_first).execute(self.pool()).await?;
        Ok(())
    }

    /// Something that happened to a Bot, which it did not say itself.
    pub async fn post_room_bot_note(
        &self,
        bot: &str,
        name: &str,
        text: &str,
        now: DateTime<Utc>,
    ) -> Result<()> {
        let mut tx = self.begin_write().await?;
        sqlx::query("INSERT INTO roomMessages(id,author,authorId,authorName,text,createdAt) VALUES(?,'bot',?,?,?,?)")
            .bind(uuid::Uuid::new_v4().to_string()).bind(bot).bind(name).bind(text)
            .bind(format_timestamp(now)).execute(&mut *tx).await?;
        tx.commit().await?;
        Ok(())
    }

    /// Posts a Bot-authored status note for one assignment without creating a
    /// requirement or mimicking a worker report.
    #[allow(clippy::too_many_arguments)]
    pub async fn post_room_assignment_note(
        &self,
        bot: &str,
        name: &str,
        project_id: Option<&str>,
        workspace_id: Option<&str>,
        assignment_id: &str,
        text: &str,
        now: DateTime<Utc>,
    ) -> Result<()> {
        let mut tx = self.begin_write().await?;
        sqlx::query("INSERT INTO roomMessages(id,projectId,workspaceId,author,authorId,authorName,text,assignmentId,createdAt) VALUES(?,NULLIF(?,''),NULLIF(?,''),'bot',?,?,?,?,?)")
            .bind(uuid::Uuid::new_v4().to_string())
            .bind(project_id.unwrap_or_default())
            .bind(workspace_id.unwrap_or_default())
            .bind(bot)
            .bind(name)
            .bind(text)
            .bind(assignment_id)
            .bind(format_timestamp(now))
            .execute(&mut *tx)
            .await?;
        tx.commit().await?;
        Ok(())
    }

    pub async fn room_chats(&self) -> Result<Vec<RoomChat>> {
        sqlx::query("SELECT * FROM roomChats")
            .fetch_all(self.pool())
            .await?
            .iter()
            .map(room_chat)
            .collect()
    }

    /// Room chats whose history goes on after what was posted.
    pub async fn room_chats_with_news(&self) -> Result<Vec<RoomChat>> {
        sqlx::query("SELECT * FROM roomChats WHERE EXISTS(SELECT 1 FROM managementSessionHistory WHERE sessionId=chatId AND sequence>postedSequence)")
            .fetch_all(self.pool()).await?.iter().map(room_chat).collect()
    }

    /// Replaces a chat that can no longer continue.
    pub async fn set_room_chat(&self, bot: &str, chat: &str) -> Result<()> {
        let mut tx = self.begin_write().await?;
        sqlx::query("DELETE FROM roomChats WHERE botId=? AND projectId IS NULL")
            .bind(bot)
            .execute(&mut *tx)
            .await?;
        sqlx::query("INSERT INTO roomChats(chatId,botId) VALUES(?,?)")
            .bind(chat)
            .bind(bot)
            .execute(&mut *tx)
            .await?;
        tx.commit().await?;
        Ok(())
    }

    /// Remembers where the Bot answers, before the message leaves.
    pub async fn send_room_message_to(&self, id: &str, chat: &str) -> Result<bool> {
        let change = RoomDeliveryEvent::Taken.change().problem(None);
        change.to_chat(chat).apply(self.pool(), id).await
    }

    /// Posts what a turn said and remembers how far the chat was read, both or
    /// neither. `questions` are the messages the turn answered, oldest first.
    pub async fn post_room_answer(
        &self,
        chat: &RoomChat,
        until: i64,
        answer: Option<RoomAnswer>,
        questions: &[String],
        state: RoomDelivery,
        step: Option<&str>,
        now: DateTime<Utc>,
    ) -> Result<bool> {
        Ok(self
            .post_room_answer_ids(
                chat,
                until,
                answer,
                questions,
                RoomAnswerPostOptions { state, step, now },
            )
            .await?
            .is_some())
    }

    pub async fn post_room_answer_ids(
        &self,
        chat: &RoomChat,
        until: i64,
        answer: Option<RoomAnswer>,
        questions: &[String],
        options: RoomAnswerPostOptions<'_>,
    ) -> Result<Option<Vec<String>>> {
        let mut tx = self.begin_write().await?;
        let moved = sqlx::query(
            "UPDATE roomChats SET postedSequence=? WHERE chatId=? AND postedSequence=?",
        )
        .bind(until)
        .bind(&chat.chat_id)
        .bind(chat.posted_sequence)
        .execute(&mut *tx)
        .await?;
        if moved.rows_affected() != 1 {
            return Ok(None);
        }
        let pinned: Option<String> =
            sqlx::query_scalar("SELECT pinnedAt FROM roomPins WHERE messageId=?")
                .bind(options.step)
                .fetch_optional(&mut *tx)
                .await?;
        // The last thing it said turned out to be its answer.
        sqlx::query("DELETE FROM roomMessages WHERE id=?")
            .bind(options.step)
            .execute(&mut *tx)
            .await?;
        let last = settle_answered(&mut tx, questions, options.state).await?;
        let work = works_of(&mut tx, questions).await?;
        if !work.is_empty() {
            // The end of work is its report, and is not said a second time.
            let said = answer.as_ref().map_or("", |answer| answer.text.as_str());
            let mut ids = Vec::new();
            for work in &work {
                end_work_turn(
                    &mut tx,
                    work,
                    said,
                    options.state == RoomDelivery::Answered,
                    options.now,
                )
                .await?;
                if pinned.is_some() {
                    sqlx::query("INSERT OR IGNORE INTO roomPins(messageId,pinnedAt) SELECT id,?1 FROM roomMessages WHERE assignmentId=?2 ORDER BY sequence DESC LIMIT 1")
                        .bind(&pinned)
                        .bind(work)
                        .execute(&mut *tx)
                        .await?;
                }
                if let Some(msg_id) = sqlx::query_scalar::<_, String>(
                    "SELECT id FROM roomMessages WHERE assignmentId=? AND author='worker' ORDER BY sequence DESC LIMIT 1",
                )
                .bind(work)
                .fetch_optional(&mut *tx)
                .await?
                {
                    ids.push(msg_id);
                }
            }
            tx.commit().await?;
            return Ok(Some(ids));
        }
        let mut ids = Vec::new();
        if let Some(answer) = answer {
            // An answer about a worker quotes what the worker did last. That the
            // Bot accepted it is not news from the worker.
            let quoted = match (last.or(questions.last()), &answer.about) {
                (Some(id), _) => find(&mut tx, id).await?,
                (None, Some(work)) => latest_event(&mut tx, work).await?,
                (None, None) => None,
            };
            let id = uuid::Uuid::new_v4().to_string();
            let to = quoted.as_ref().map(|quoted| quoted.id.clone());
            insert_answer(&mut tx, &id, chat, answer, quoted, options.now).await?;
            note(&mut tx, &id, RoomNoticeKind::Reply).await?;
            keep_also_answered(&mut tx, &id, questions, to.as_deref()).await?;
            if pinned.is_some() {
                sqlx::query("INSERT INTO roomPins(messageId,pinnedAt) VALUES(?,?)")
                    .bind(&id)
                    .bind(pinned)
                    .execute(&mut *tx)
                    .await?;
            }
            ids.push(id);
        }
        tx.commit().await?;
        Ok(Some(ids))
    }

    /// Posts what an Agent said about messages while its turn goes on. Does
    /// nothing when they were answered before.
    pub async fn post_early_room_answer(
        &self,
        chat: &RoomChat,
        answer: RoomAnswer,
        questions: &[String],
        now: DateTime<Utc>,
    ) -> Result<bool> {
        Ok(self
            .post_early_room_answer_ids(chat, answer, questions, now)
            .await?
            .is_some())
    }

    pub async fn post_early_room_answer_ids(
        &self,
        chat: &RoomChat,
        answer: RoomAnswer,
        questions: &[String],
        now: DateTime<Utc>,
    ) -> Result<Option<Vec<String>>> {
        let mut tx = self.begin_write().await?;
        let Some(last) = settle_answered(&mut tx, questions, RoomDelivery::Answered).await? else {
            return Ok(None);
        };
        let work = works_of(&mut tx, questions).await?;
        if !work.is_empty() {
            let mut ids = Vec::new();
            for work in &work {
                end_work_turn(&mut tx, work, &answer.text, true, now).await?;
                if let Some(msg_id) = sqlx::query_scalar::<_, String>(
                    "SELECT id FROM roomMessages WHERE assignmentId=? AND author='worker' ORDER BY sequence DESC LIMIT 1",
                )
                .bind(work)
                .fetch_optional(&mut *tx)
                .await?
                {
                    ids.push(msg_id);
                }
            }
            tx.commit().await?;
            return Ok(Some(ids));
        }
        let quoted = find(&mut tx, last).await?;
        let id = uuid::Uuid::new_v4().to_string();
        insert_answer(&mut tx, &id, chat, answer, quoted, now).await?;
        note(&mut tx, &id, RoomNoticeKind::Reply).await?;
        keep_also_answered(&mut tx, &id, questions, Some(last)).await?;
        tx.commit().await?;
        Ok(Some(vec![id]))
    }
}
