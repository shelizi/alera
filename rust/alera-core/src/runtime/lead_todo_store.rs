//! Ordered todo list owned by a Bot (primarily the group chat lead).
//! Kept separate from `live.plan`, which is an in-memory Agent scratchpad, and
//! persisted in the Host runtime store so every app sees the same order.
use super::{
    bot_assignment_models::BotAssignment,
    bot_assignment_store::find as find_assignment,
    lead_todo_standing::lead_todo_stale_due,
    store::{begin_write_on, format_timestamp, parse_timestamp},
    RuntimeStore,
};
use anyhow::{bail, ensure, Context, Result};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use sqlx::{sqlite::SqliteRow, Row, SqliteConnection, SqlitePool};
use std::collections::HashMap;
use uuid::Uuid;

pub const MAX_LEAD_TODOS: usize = 100;
pub const MAX_LEAD_TODO_TITLE_CHARS: usize = 80;
pub const MAX_LEAD_TODO_CONTENT_CHARS: usize = 500;
pub const LEAD_TODO_BATCH_REMINDER_REF_ID: &str = "lead-todo-list";

pub(super) const LEAD_TODO_SCHEMA: &[&str] = &[
    "CREATE TABLE IF NOT EXISTS leadTodos (
        id TEXT PRIMARY KEY,
        botId TEXT NOT NULL,
        sortOrder INTEGER NOT NULL,
        title TEXT NOT NULL DEFAULT '',
        content TEXT NOT NULL,
        status TEXT NOT NULL,
        assignmentId TEXT,
        waitForAssignmentId TEXT,
        version INTEGER NOT NULL DEFAULT 1,
        remindedKey TEXT,
        lastRemindedAt TEXT,
        staleRemindedAt TEXT,
        createdAt TEXT NOT NULL,
        updatedAt TEXT NOT NULL
    );",
    "CREATE INDEX IF NOT EXISTS leadTodoBotOrderIdx ON leadTodos(botId,sortOrder);",
];

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum LeadTodoStatus {
    Pending,
    InProgress,
    Completed,
}

impl LeadTodoStatus {
    fn as_str(self) -> &'static str {
        match self {
            Self::Pending => "pending",
            Self::InProgress => "inProgress",
            Self::Completed => "completed",
        }
    }

    fn from_str(value: &str) -> Result<Self> {
        match value {
            "pending" => Ok(Self::Pending),
            "inProgress" => Ok(Self::InProgress),
            "completed" => Ok(Self::Completed),
            _ => bail!("Invalid todo status"),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LeadTodo {
    pub id: String,
    pub bot_id: String,
    pub sort_order: i64,
    pub title: String,
    /// Optional detail text. The field name remains `content` for legacy callers.
    pub content: String,
    pub status: LeadTodoStatus,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub assignment_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wait_for_assignment_id: Option<String>,
    #[serde(default)]
    pub keep_open_on_acceptance: bool,
    pub version: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reminded_key: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_reminded_at: Option<DateTime<Utc>>,
    /// When the Bot was last asked to decide about it because it was left.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stale_reminded_at: Option<DateTime<Utc>>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

/// Optional fields are left unchanged when `None`. For nullable links,
/// `Some(None)` clears the stored link and `Some(Some(id))` sets it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LeadTodoPatch {
    pub id: Option<String>,
    pub title: Option<String>,
    pub content: Option<String>,
    pub status: Option<LeadTodoStatus>,
    pub order: Option<i64>,
    pub assignment_id: Option<Option<String>>,
    pub wait_for_assignment_id: Option<Option<String>>,
    pub keep_open_on_acceptance: Option<bool>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LeadTodoReminderBatch {
    pub todos: Vec<LeadTodo>,
    pub key: String,
}

fn todo_from_row(row: &SqliteRow) -> Result<LeadTodo> {
    Ok(LeadTodo {
        id: row.try_get("id")?,
        bot_id: row.try_get("botId")?,
        sort_order: row.try_get("sortOrder")?,
        title: row.try_get("title")?,
        content: row.try_get("content")?,
        status: LeadTodoStatus::from_str(&row.try_get::<String, _>("status")?)?,
        assignment_id: row.try_get("assignmentId")?,
        wait_for_assignment_id: row.try_get("waitForAssignmentId")?,
        keep_open_on_acceptance: row.try_get("keepOpenOnAcceptance")?,
        version: row.try_get("version")?,
        reminded_key: row.try_get("remindedKey")?,
        last_reminded_at: row
            .try_get::<Option<String>, _>("lastRemindedAt")?
            .map(|value| parse_timestamp(&value)),
        stale_reminded_at: row
            .try_get::<Option<String>, _>("staleRemindedAt")?
            .map(|value| parse_timestamp(&value)),
        created_at: parse_timestamp(&row.try_get::<String, _>("createdAt")?),
        updated_at: parse_timestamp(&row.try_get::<String, _>("updatedAt")?),
    })
}

fn validate_title(raw: &str) -> Result<String> {
    let trimmed = raw.trim();
    ensure!(
        !trimmed.is_empty()
            && trimmed.chars().count() <= MAX_LEAD_TODO_TITLE_CHARS
            && !trimmed
                .chars()
                .any(|c| c.is_control() && !matches!(c, '\t')),
        "Expected 1-{MAX_LEAD_TODO_TITLE_CHARS} characters on one line"
    );
    Ok(trimmed.to_owned())
}

fn validate_details(raw: &str) -> Result<String> {
    let trimmed = raw.trim();
    ensure!(
        trimmed.chars().count() <= MAX_LEAD_TODO_CONTENT_CHARS
            && !trimmed
                .chars()
                .any(|c| c.is_control() && !matches!(c, '\n' | '\r' | '\t')),
        "Expected at most {MAX_LEAD_TODO_CONTENT_CHARS} characters of details"
    );
    Ok(trimmed.to_owned())
}

fn legacy_title(raw: &str) -> Result<String> {
    let first_line = raw.trim().lines().next().unwrap_or_default().trim();
    let title: String = first_line.chars().take(MAX_LEAD_TODO_TITLE_CHARS).collect();
    validate_title(&title)
}

pub(super) async fn migrate_legacy_titles(pool: &SqlitePool) -> Result<()> {
    let mut tx = begin_write_on(pool).await?;
    let rows = sqlx::query("SELECT id,content FROM leadTodos WHERE trim(title)=''")
        .fetch_all(&mut *tx)
        .await?;
    for row in rows {
        let id: String = row.try_get("id")?;
        let content: String = row.try_get("content")?;
        let title = legacy_title(&content)?;
        sqlx::query("UPDATE leadTodos SET title=? WHERE id=? AND trim(title)=''")
            .bind(title)
            .bind(id)
            .execute(&mut *tx)
            .await?;
    }
    tx.commit().await?;
    Ok(())
}

fn validate_canonical_id(value: &str, label: &str) -> Result<String> {
    ensure!(
        Uuid::parse_str(value).is_ok_and(|parsed| parsed.to_string() == value),
        "Invalid {label}"
    );
    Ok(value.to_owned())
}

/// The open todos, when `batch` still describes them and was not told yet.
async fn todos_to_remind(
    connection: &mut SqliteConnection,
    bot_id: &str,
    batch: &LeadTodoReminderBatch,
    assignments: &HashMap<String, BotAssignment>,
    now: DateTime<Utc>,
) -> Result<Option<Vec<LeadTodo>>> {
    let open_todos: Vec<_> = load_todos(connection, bot_id)
        .await?
        .into_iter()
        .filter(|todo| todo.status != LeadTodoStatus::Completed)
        .collect();
    let same_items = open_todos.len() == batch.todos.len()
        && open_todos
            .iter()
            .zip(&batch.todos)
            .all(|(current, expected)| {
                current.id == expected.id
                    && current.version == expected.version
                    && current.sort_order == expected.sort_order
            });
    if !same_items
        || lead_todo_batch_reminder_key(&open_todos, assignments) != batch.key
        || !lead_todo_batch_has_actionable_todo(&open_todos, assignments)
    {
        return Ok(None);
    }
    let unchanged = open_todos.iter().all(|todo| {
        todo.reminded_key.as_deref() == Some(batch_marker(todo, &batch.key, assignments).as_str())
    });
    let due = open_todos
        .iter()
        .any(|todo| lead_todo_stale_due(todo, assignments, now));
    Ok((!unchanged || due).then_some(open_todos))
}

/// A changed list makes the queued reminder wrong. What it asked about left
/// todos was then never said, so it is asked again.
async fn drop_queued_reminder(connection: &mut SqliteConnection, bot_id: &str) -> Result<()> {
    let dropped = sqlx::query(
        "UPDATE botReminders SET state='consumed' WHERE kind='todo' AND botId=? AND state='queued'",
    )
    .bind(bot_id)
    .execute(&mut *connection)
    .await?
    .rows_affected();
    if dropped > 0 {
        sqlx::query("UPDATE leadTodos SET staleRemindedAt=NULL WHERE botId=?")
            .bind(bot_id)
            .execute(connection)
            .await?;
    }
    Ok(())
}

async fn load_todos(connection: &mut SqliteConnection, bot_id: &str) -> Result<Vec<LeadTodo>> {
    sqlx::query("SELECT * FROM leadTodos WHERE botId=? ORDER BY sortOrder,rowid")
        .bind(bot_id)
        .fetch_all(connection)
        .await?
        .iter()
        .map(todo_from_row)
        .collect()
}

async fn write_sort_orders(
    connection: &mut SqliteConnection,
    ordered_ids: &[String],
) -> Result<()> {
    for (index, id) in ordered_ids.iter().enumerate() {
        sqlx::query("UPDATE leadTodos SET sortOrder=? WHERE id=?")
            .bind(index as i64)
            .bind(id)
            .execute(&mut *connection)
            .await?;
    }
    Ok(())
}

pub(super) async fn update_linked_todos(
    connection: &mut SqliteConnection,
    assignment: &BotAssignment,
    now: DateTime<Utc>,
) -> Result<()> {
    use super::bot_assignment_models::BotAssignmentState;
    let sql = match assignment.state {
        BotAssignmentState::Accepted => {
            "UPDATE leadTodos SET status='completed',version=version+1,updatedAt=?,remindedKey=NULL
             WHERE botId=? AND assignmentId=? AND status<>'completed' AND keepOpenOnAcceptance=0"
        }
        BotAssignmentState::Reported => {
            "UPDATE leadTodos SET status='pending',version=version+1,updatedAt=?,remindedKey=NULL
             WHERE botId=? AND waitForAssignmentId=? AND status='inProgress'"
        }
        _ => return Ok(()),
    };
    let updated = sqlx::query(sql)
        .bind(format_timestamp(now))
        .bind(&assignment.bot_id)
        .bind(&assignment.id)
        .execute(&mut *connection)
        .await?;
    if updated.rows_affected() > 0 {
        drop_queued_reminder(connection, &assignment.bot_id).await?;
    }
    Ok(())
}

async fn verify_own_assignment(
    connection: &mut SqliteConnection,
    bot_id: &str,
    assignment_id: &str,
) -> Result<()> {
    let found = find_assignment(connection, assignment_id).await?;
    ensure!(
        found.is_some_and(|item| item.bot_id == bot_id),
        "This Bot has no such assignment."
    );
    Ok(())
}

/// Computes the dedupe key representing this todo's current content/state and
/// its waited-for assignment state so unchanged items are never re-reminded.
pub fn lead_todo_reminder_key(todo: &LeadTodo, wait_assignment: Option<&BotAssignment>) -> String {
    let wait_state = match &todo.wait_for_assignment_id {
        None => "none".to_owned(),
        Some(id) => match wait_assignment {
            Some(item) => format!("{id}:{:?}:{}", item.state, item.turn_sequence),
            None => format!("{id}:missing"),
        },
    };
    format!("v{}|w:{wait_state}", todo.version)
}

pub fn lead_todo_dedupe_key(todo_id: &str, key: &str) -> String {
    format!("todo:{todo_id}:{key}")
}

/// Fingerprints the visible ordered list and linked assignment state for batch deduplication.
pub fn lead_todo_batch_reminder_key(
    todos: &[LeadTodo],
    assignments: &HashMap<String, BotAssignment>,
) -> String {
    let mut snapshot = String::new();
    for todo in todos
        .iter()
        .filter(|todo| todo.status != LeadTodoStatus::Completed)
    {
        for field in [
            todo.id.as_str(),
            todo.title.as_str(),
            todo.content.as_str(),
            todo.status.as_str(),
            todo.assignment_id.as_deref().unwrap_or(""),
            todo.wait_for_assignment_id.as_deref().unwrap_or(""),
        ] {
            snapshot.push_str(&field.len().to_string());
            snapshot.push(':');
            snapshot.push_str(field);
            snapshot.push(';');
        }
        for assignment_id in [
            todo.assignment_id.as_deref(),
            todo.wait_for_assignment_id.as_deref(),
        ] {
            let assignment = match assignment_id {
                None => "none".to_owned(),
                Some(id) => assignments.get(id).map_or_else(
                    || format!("{id}:missing"),
                    |item| {
                        format!(
                            "{}:{:?}:{}:{}",
                            item.id, item.state, item.turn_sequence, item.title
                        )
                    },
                ),
            };
            snapshot.push_str(&assignment.len().to_string());
            snapshot.push(':');
            snapshot.push_str(&assignment);
            snapshot.push(';');
        }
    }
    let fingerprint = snapshot
        .bytes()
        .fold(0x6c62272e07bb014262b821756295c58du128, |hash, byte| {
            (hash ^ u128::from(byte)).wrapping_mul(0x0000000001000000000000000000013bu128)
        });
    format!("batch-v1:{fingerprint:032x}")
}

pub fn lead_todo_batch_dedupe_key(bot_id: &str, key: &str, now: DateTime<Utc>) -> String {
    format!(
        "todo-batch:{bot_id}#{key}#{}#{}",
        now.timestamp_micros(),
        Uuid::new_v4()
    )
}

pub fn lead_todo_batch_key_from_dedupe_key<'a>(
    bot_id: &str,
    dedupe_key: &'a str,
) -> Option<&'a str> {
    let prefix = format!("todo-batch:{bot_id}#");
    dedupe_key
        .strip_prefix(&prefix)?
        .split_once('#')
        .map(|(key, _)| key)
}

fn is_active_assignment(id: Option<&str>, assignments: &HashMap<String, BotAssignment>) -> bool {
    id.and_then(|id| assignments.get(id))
        .is_some_and(|item| item.state.is_active())
}

fn batch_marker(
    todo: &LeadTodo,
    batch_key: &str,
    assignments: &HashMap<String, BotAssignment>,
) -> String {
    let wait = todo
        .wait_for_assignment_id
        .as_deref()
        .and_then(|id| assignments.get(id));
    format!("{batch_key}#{}", lead_todo_reminder_key(todo, wait))
}

fn item_key_from_batch_marker(marker: Option<&str>) -> Option<&str> {
    marker?.split_once('#').map(|(_, item_key)| item_key)
}

/// Whether the Bot has not been told about this todo as it stands now.
pub fn lead_todo_changed_since_told(
    todo: &LeadTodo,
    assignments: &HashMap<String, BotAssignment>,
) -> bool {
    let wait = todo
        .wait_for_assignment_id
        .as_deref()
        .and_then(|id| assignments.get(id));
    item_key_from_batch_marker(todo.reminded_key.as_deref())
        != Some(lead_todo_reminder_key(todo, wait).as_str())
}

/// Whether the Bot has not been told about this todo as it stands now.
pub fn lead_todo_changed_since_told(
    todo: &LeadTodo,
    assignments: &HashMap<String, BotAssignment>,
) -> bool {
    let wait = todo
        .wait_for_assignment_id
        .as_deref()
        .and_then(|id| assignments.get(id));
    item_key_from_batch_marker(todo.reminded_key.as_deref())
        != Some(lead_todo_reminder_key(todo, wait).as_str())
}

pub fn lead_todo_batch_has_actionable_todo(
    todos: &[LeadTodo],
    assignments: &HashMap<String, BotAssignment>,
) -> bool {
    todos.iter().any(|todo| {
        todo.status != LeadTodoStatus::Completed
            && !is_active_assignment(todo.wait_for_assignment_id.as_deref(), assignments)
            && !is_active_assignment(todo.assignment_id.as_deref(), assignments)
    })
}

/// Plans one ordered reminder containing every unfinished todo.
/// Turn-end checks may remind any changed actionable list; event ticks only
/// trigger when a waited-for assignment has become inactive. Both also go out,
/// unchanged, when a todo was left for a day.
pub fn plan_lead_todo_reminders(
    todos: &[LeadTodo],
    assignments: &HashMap<String, BotAssignment>,
    after_lead_turn: bool,
    now: DateTime<Utc>,
) -> Option<LeadTodoReminderBatch> {
    let open_todos: Vec<_> = todos
        .iter()
        .filter(|todo| todo.status != LeadTodoStatus::Completed)
        .cloned()
        .collect();
    if open_todos.is_empty() || !lead_todo_batch_has_actionable_todo(&open_todos, assignments) {
        return None;
    }

    let key = lead_todo_batch_reminder_key(&open_todos, assignments);
    let unchanged = open_todos.iter().all(|todo| {
        todo.reminded_key.as_deref() == Some(batch_marker(todo, &key, assignments).as_str())
    });
    let due = open_todos
        .iter()
        .any(|todo| lead_todo_stale_due(todo, assignments, now));
    if unchanged && !due {
        return None;
    }

    if !after_lead_turn && !due {
        let wait_became_inactive = open_todos.iter().any(|todo| {
            let Some(wait_id) = todo.wait_for_assignment_id.as_deref() else {
                return false;
            };
            let wait = assignments.get(wait_id);
            if wait.is_some_and(|item| item.state.is_active()) {
                return false;
            }
            let current_item_key = lead_todo_reminder_key(todo, wait);
            item_key_from_batch_marker(todo.reminded_key.as_deref())
                != Some(current_item_key.as_str())
        });
        if !wait_became_inactive {
            return None;
        }
    }

    Some(LeadTodoReminderBatch {
        todos: open_todos,
        key,
    })
}

impl RuntimeStore {
    pub async fn lead_todos(&self, bot_id: &str) -> Result<Vec<LeadTodo>> {
        let mut conn = self.pool().acquire().await?;
        load_todos(&mut conn, bot_id).await
    }

    pub async fn lead_todo(&self, bot_id: &str, todo_id: &str) -> Result<Option<LeadTodo>> {
        let row = sqlx::query("SELECT * FROM leadTodos WHERE botId=? AND id=?")
            .bind(bot_id)
            .bind(todo_id)
            .fetch_optional(self.pool())
            .await?;
        row.as_ref().map(todo_from_row).transpose()
    }

    pub async fn upsert_lead_todo(
        &self,
        bot_id: &str,
        patch: LeadTodoPatch,
        now: DateTime<Utc>,
    ) -> Result<(LeadTodo, Vec<LeadTodo>)> {
        let explicit_title = patch.title.as_deref().map(validate_title).transpose()?;
        let content = patch.content.as_deref().map(validate_details).transpose()?;
        let mut tx = self.begin_write().await?;
        let mut items = load_todos(&mut tx, bot_id).await?;
        if let Some(Some(aid)) = &patch.assignment_id {
            verify_own_assignment(&mut tx, bot_id, aid).await?;
        }
        if let Some(Some(aid)) = &patch.wait_for_assignment_id {
            verify_own_assignment(&mut tx, bot_id, aid).await?;
        }
        let timestamp = format_timestamp(now);
        let existing_pos = match &patch.id {
            Some(id) => {
                validate_canonical_id(id, "todo id")?;
                items.iter().position(|item| item.id == *id)
            }
            None => None,
        };
        let mut list_changed = existing_pos.is_none();
        let target_id = if let Some(pos) = existing_pos {
            let current = items[pos].clone();
            let title = explicit_title
                .clone()
                .unwrap_or_else(|| current.title.clone());
            let content = content.unwrap_or_else(|| current.content.clone());
            let status = patch.status.unwrap_or(current.status);
            let assignment_id = match patch.assignment_id {
                Some(value) => value,
                None => current.assignment_id.clone(),
            };
            let wait_for_assignment_id = match patch.wait_for_assignment_id {
                Some(value) => value,
                None => current.wait_for_assignment_id.clone(),
            };
            let keep_open = patch
                .keep_open_on_acceptance
                .unwrap_or(current.keep_open_on_acceptance);
            let changed = keep_open != current.keep_open_on_acceptance
                || title != current.title
                || content != current.content
                || status != current.status
                || assignment_id != current.assignment_id
                || wait_for_assignment_id != current.wait_for_assignment_id;
            list_changed |= changed;
            let version = if changed {
                current.version + 1
            } else {
                current.version
            };
            let reminded_key = if changed { None } else { current.reminded_key };
            if changed {
                sqlx::query(
                    "UPDATE leadTodos SET title=?,content=?,status=?,assignmentId=?,waitForAssignmentId=?,keepOpenOnAcceptance=?,version=?,remindedKey=?,updatedAt=? WHERE id=? AND botId=?",
                )
                .bind(&title)
                .bind(&content)
                .bind(status.as_str())
                .bind(&assignment_id)
                .bind(&wait_for_assignment_id)
                .bind(keep_open)
                .bind(version)
                .bind(&reminded_key)
                .bind(&timestamp)
                .bind(&current.id)
                .bind(bot_id)
                .execute(&mut *tx)
                .await?;
            }
            current.id
        } else {
            // Completed ones are kept, so only open ones count.
            ensure!(
                items
                    .iter()
                    .filter(|item| item.status != LeadTodoStatus::Completed)
                    .count()
                    < MAX_LEAD_TODOS,
                "Too many todos (max {MAX_LEAD_TODOS})."
            );
            let id = match patch.id {
                Some(id) => validate_canonical_id(&id, "todo id")?,
                None => Uuid::new_v4().to_string(),
            };
            let other: Option<String> =
                sqlx::query_scalar("SELECT botId FROM leadTodos WHERE id=?")
                    .bind(&id)
                    .fetch_optional(&mut *tx)
                    .await?;
            if other.is_some() {
                bail!("This Bot has no such todo.");
            }
            let title = match explicit_title {
                Some(title) => title,
                None => {
                    let Some(content) = patch.content.as_deref() else {
                        bail!("Provide a short title or todo content.");
                    };
                    legacy_title(content)?
                }
            };
            let content = content.unwrap_or_default();
            let status = patch.status.unwrap_or(LeadTodoStatus::Pending);
            let assignment_id = patch.assignment_id.flatten();
            let wait_for_assignment_id = patch.wait_for_assignment_id.flatten();
            let sort_order = items.len() as i64;
            sqlx::query(
                "INSERT INTO leadTodos(id,botId,sortOrder,title,content,status,assignmentId,waitForAssignmentId,keepOpenOnAcceptance,version,createdAt,updatedAt) VALUES(?,?,?,?,?,?,?,?,?,1,?,?)",
            )
            .bind(&id)
            .bind(bot_id)
            .bind(sort_order)
            .bind(&title)
            .bind(&content)
            .bind(status.as_str())
            .bind(&assignment_id)
            .bind(&wait_for_assignment_id)
            .bind(patch.keep_open_on_acceptance.unwrap_or(false))
            .bind(&timestamp)
            .bind(&timestamp)
            .execute(&mut *tx)
            .await?;
            id
        };
        items = load_todos(&mut tx, bot_id).await?;
        let mut ids: Vec<String> = items.iter().map(|item| item.id.clone()).collect();
        let old_ids = ids.clone();
        if let Some(order) = patch.order {
            if let Some(from) = ids.iter().position(|id| *id == target_id) {
                let moved = ids.remove(from);
                let to = order.clamp(0, ids.len() as i64) as usize;
                ids.insert(to, moved);
            }
        }
        list_changed |= ids != old_ids;
        write_sort_orders(&mut tx, &ids).await?;
        if list_changed {
            drop_queued_reminder(&mut tx, bot_id).await?;
        }
        let items = load_todos(&mut tx, bot_id).await?;
        let item = items
            .iter()
            .find(|item| item.id == target_id)
            .cloned()
            .context("Saved todo missing")?;
        tx.commit().await?;
        Ok((item, items))
    }

    pub async fn delete_lead_todo(
        &self,
        bot_id: &str,
        todo_id: &str,
    ) -> Result<(bool, Vec<LeadTodo>)> {
        let mut tx = self.begin_write().await?;
        let removed = sqlx::query("DELETE FROM leadTodos WHERE botId=? AND id=?")
            .bind(bot_id)
            .bind(todo_id)
            .execute(&mut *tx)
            .await?
            .rows_affected()
            > 0;
        if removed {
            drop_queued_reminder(&mut tx, bot_id).await?;
            let items = load_todos(&mut tx, bot_id).await?;
            let ids: Vec<String> = items.iter().map(|item| item.id.clone()).collect();
            write_sort_orders(&mut tx, &ids).await?;
        }
        let items = load_todos(&mut tx, bot_id).await?;
        tx.commit().await?;
        Ok((removed, items))
    }

    pub async fn bot_ids_with_open_todos(&self) -> Result<Vec<String>> {
        sqlx::query_scalar("SELECT DISTINCT botId FROM leadTodos WHERE status<>'completed'")
            .fetch_all(self.pool())
            .await
            .map_err(Into::into)
    }

    /// Marks every unfinished todo with one batch snapshot and enqueues one
    /// reminder, so changes replace stale list reminders instead of multiplying them.
    pub async fn enqueue_todo_reminder_batch(
        &self,
        batch: &LeadTodoReminderBatch,
        assignments: &HashMap<String, BotAssignment>,
        chat_id: &str,
        title: &str,
        body: &str,
        now: DateTime<Utc>,
    ) -> Result<bool> {
        let Some(first) = batch.todos.first() else {
            return Ok(false);
        };
        let bot_id = &first.bot_id;
        ensure!(
            batch
                .todos
                .iter()
                .all(|todo| todo.bot_id.as_str() == bot_id.as_str()),
            "Todo reminder batch has multiple owners"
        );

        // Most looks find it told already, which must not wait for the writer.
        {
            let mut connection = self.pool().acquire().await?;
            if todos_to_remind(&mut connection, bot_id, batch, assignments, now)
                .await?
                .is_none()
            {
                return Ok(false);
            }
        }
        let mut tx = self.begin_write().await?;
        // Again under the lock: it may have changed in between.
        let Some(open_todos) = todos_to_remind(&mut tx, bot_id, batch, assignments, now).await?
        else {
            tx.rollback().await?;
            return Ok(false);
        };

        let timestamp = format_timestamp(now);
        for todo in &open_todos {
            let marker = batch_marker(todo, &batch.key, assignments);
            let changed = sqlx::query(
                "UPDATE leadTodos SET remindedKey=?,lastRemindedAt=? WHERE id=? AND botId=? AND version=? AND status<>'completed'",
            )
            .bind(marker)
            .bind(&timestamp)
            .bind(&todo.id)
            .bind(bot_id)
            .bind(todo.version)
            .execute(&mut *tx)
            .await?
            .rows_affected();
            if changed != 1 {
                tx.rollback().await?;
                return Ok(false);
            }
            if lead_todo_stale_due(todo, assignments, now) {
                sqlx::query("UPDATE leadTodos SET staleRemindedAt=? WHERE id=?")
                    .bind(&timestamp)
                    .bind(&todo.id)
                    .execute(&mut *tx)
                    .await?;
            }
        }
        sqlx::query(
            "UPDATE botReminders SET state='consumed' WHERE kind='todo' AND botId=? AND state='queued'",
        )
        .bind(bot_id)
        .execute(&mut *tx)
        .await?;
        let dedupe_key = lead_todo_batch_dedupe_key(bot_id, &batch.key, now);
        let inserted = super::bot_reminder_store::insert_reminder(
            &mut tx,
            super::bot_reminder_store::BotReminderKind::Todo,
            LEAD_TODO_BATCH_REMINDER_REF_ID,
            &dedupe_key,
            bot_id,
            chat_id,
            title,
            body,
            now,
        )
        .await?;
        if !inserted {
            tx.rollback().await?;
            return Ok(false);
        }
        tx.commit().await?;
        Ok(true)
    }
}

#[cfg(test)]
mod tests {
    use super::super::bot_assignment_store_tests::{id, reach, store};
    use super::*;
    use crate::runtime::{BotAssignmentEvent, BotAssignmentState as State};

    #[tokio::test]
    async fn todos_persist_in_order_and_only_bump_version_on_content_or_state_changes() {
        let (_dir, store) = store().await;
        let bot = id(1);
        let now = Utc::now();
        let (a, list) = store
            .upsert_lead_todo(
                &bot,
                LeadTodoPatch {
                    content: Some("First step".into()),
                    ..Default::default()
                },
                now,
            )
            .await
            .unwrap();
        assert_eq!(list.len(), 1);
        assert_eq!((a.sort_order, a.version), (0, 1));
        assert_eq!(
            (a.title.as_str(), a.content.as_str()),
            ("First step", "First step")
        );
        let (b, list) = store
            .upsert_lead_todo(
                &bot,
                LeadTodoPatch {
                    content: Some("Second step".into()),
                    ..Default::default()
                },
                now,
            )
            .await
            .unwrap();
        assert_eq!((b.sort_order, list.len()), (1, 2));
        // Reordering does not change version.
        let (b_moved, list) = store
            .upsert_lead_todo(
                &bot,
                LeadTodoPatch {
                    id: Some(b.id.clone()),
                    order: Some(0),
                    ..Default::default()
                },
                now,
            )
            .await
            .unwrap();
        assert_eq!(b_moved.version, 1);
        assert_eq!(
            list.iter().map(|item| item.id.as_str()).collect::<Vec<_>>(),
            vec![b.id.as_str(), a.id.as_str()]
        );
        // Deleting compacts sort_order densely.
        let (deleted, list) = store.delete_lead_todo(&bot, &b.id).await.unwrap();
        assert!(deleted);
        assert_eq!(list.len(), 1);
        assert_eq!(
            (list[0].id.as_str(), list[0].sort_order),
            (a.id.as_str(), 0)
        );
    }

    #[tokio::test]
    async fn titles_and_optional_details_are_stored_separately() {
        let (_dir, store) = store().await;
        let bot = id(1);
        let now = Utc::now();
        let (detailed, _) = store
            .upsert_lead_todo(
                &bot,
                LeadTodoPatch {
                    title: Some("Run release checks".into()),
                    content: Some("Verify the build and rollout.".into()),
                    ..Default::default()
                },
                now,
            )
            .await
            .unwrap();
        assert_eq!(detailed.title, "Run release checks");
        assert_eq!(detailed.content, "Verify the build and rollout.");

        let (updated_details, _) = store
            .upsert_lead_todo(
                &bot,
                LeadTodoPatch {
                    id: Some(detailed.id.clone()),
                    content: Some("Confirm signer\nCheck package metadata".into()),
                    ..Default::default()
                },
                now,
            )
            .await
            .unwrap();
        assert_eq!(updated_details.title, "Run release checks");
        assert_eq!(
            updated_details.content,
            "Confirm signer\nCheck package metadata"
        );

        let (cleared_details, _) = store
            .upsert_lead_todo(
                &bot,
                LeadTodoPatch {
                    id: Some(detailed.id.clone()),
                    content: Some(String::new()),
                    ..Default::default()
                },
                now,
            )
            .await
            .unwrap();
        assert_eq!(cleared_details.title, "Run release checks");
        assert!(cleared_details.content.is_empty());

        let (brief, _) = store
            .upsert_lead_todo(
                &bot,
                LeadTodoPatch {
                    title: Some("Review final report".into()),
                    ..Default::default()
                },
                now,
            )
            .await
            .unwrap();
        assert_eq!(brief.title, "Review final report");
        assert!(brief.content.is_empty());

        let (legacy, _) = store
            .upsert_lead_todo(
                &bot,
                LeadTodoPatch {
                    content: Some("Prepare rollout\nKeep the rollback steps".into()),
                    ..Default::default()
                },
                now,
            )
            .await
            .unwrap();
        assert_eq!(legacy.title, "Prepare rollout");
        assert_eq!(legacy.content, "Prepare rollout\nKeep the rollback steps");
    }

    #[tokio::test]
    async fn validates_short_single_line_titles_and_detail_size() {
        let (_dir, store) = store().await;
        let bot = id(1);
        let now = Utc::now();
        let long_title = store
            .upsert_lead_todo(
                &bot,
                LeadTodoPatch {
                    title: Some("x".repeat(MAX_LEAD_TODO_TITLE_CHARS + 1)),
                    ..Default::default()
                },
                now,
            )
            .await;
        assert!(long_title.is_err());

        let multiline_title = store
            .upsert_lead_todo(
                &bot,
                LeadTodoPatch {
                    title: Some("First line\nSecond line".into()),
                    ..Default::default()
                },
                now,
            )
            .await;
        assert!(multiline_title.is_err());

        let long_details = store
            .upsert_lead_todo(
                &bot,
                LeadTodoPatch {
                    title: Some("Review logs".into()),
                    content: Some("x".repeat(MAX_LEAD_TODO_CONTENT_CHARS + 1)),
                    ..Default::default()
                },
                now,
            )
            .await;
        assert!(long_details.is_err());
    }

    #[tokio::test]
    async fn migrates_legacy_todo_title_without_changing_full_content() {
        let dir = tempfile::tempdir().unwrap();
        let legacy = RuntimeStore::connect(dir.path()).await.unwrap();
        let todo_id = Uuid::from_u128(2).to_string();
        let bot_id = id(1);
        let now = Utc::now().to_rfc3339();
        sqlx::query(
            "CREATE TABLE leadTodos (
                id TEXT PRIMARY KEY,
                botId TEXT NOT NULL,
                sortOrder INTEGER NOT NULL,
                content TEXT NOT NULL,
                status TEXT NOT NULL,
                assignmentId TEXT,
                waitForAssignmentId TEXT,
                version INTEGER NOT NULL DEFAULT 1,
                remindedKey TEXT,
                lastRemindedAt TEXT,
                createdAt TEXT NOT NULL,
                updatedAt TEXT NOT NULL
            )",
        )
        .execute(legacy.pool())
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO leadTodos(id,botId,sortOrder,content,status,createdAt,updatedAt)
             VALUES(?,?,0,?,'pending',?,?)",
        )
        .bind(&todo_id)
        .bind(&bot_id)
        .bind("Collect logs\nPreserve the complete investigation notes")
        .bind(&now)
        .bind(&now)
        .execute(legacy.pool())
        .await
        .unwrap();
        legacy.pool().close().await;

        let migrated = RuntimeStore::open(dir.path()).await.unwrap();
        let todo = migrated
            .lead_todo(&bot_id, &todo_id)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(todo.title, "Collect logs");
        assert_eq!(
            todo.content,
            "Collect logs\nPreserve the complete investigation notes"
        );
        assert_eq!(todo.version, 1);
    }

    #[tokio::test]
    async fn reminder_planner_respects_order_waits_and_dedupe() {
        let (_dir, store) = store().await;
        let bot = id(1);
        let now = Utc::now();
        let worker = reach(&store, 1, 10, &[State::Running]).await;
        let (first, _) = store
            .upsert_lead_todo(
                &bot,
                LeadTodoPatch {
                    content: Some("Wait for worker".into()),
                    wait_for_assignment_id: Some(Some(worker.id.clone())),
                    ..Default::default()
                },
                now,
            )
            .await
            .unwrap();
        let (second, _) = store
            .upsert_lead_todo(
                &bot,
                LeadTodoPatch {
                    content: Some("After first".into()),
                    ..Default::default()
                },
                now,
            )
            .await
            .unwrap();
        let mut assignments = HashMap::from([(worker.id.clone(), worker.clone())]);
        let todos = store.lead_todos(&bot).await.unwrap();
        // The reminder keeps list order even when the first item is waiting.
        let planned = plan_lead_todo_reminders(&todos, &assignments, true, now).unwrap();
        assert_eq!(
            planned
                .todos
                .iter()
                .map(|todo| todo.id.as_str())
                .collect::<Vec<_>>(),
            vec![first.id.as_str(), second.id.as_str()]
        );
        assert!(plan_lead_todo_reminders(&todos, &assignments, false, now).is_none());

        // Once the worker reports, the waiting item becomes ready.
        let (reported, _) = store
            .advance_bot_assignment(
                &worker.id,
                BotAssignmentEvent::Reported {
                    report: Some("Done".into()),
                },
                now,
            )
            .await
            .unwrap();
        assignments.insert(worker.id.clone(), reported);
        let ready = plan_lead_todo_reminders(&todos, &assignments, false, now).unwrap();
        assert_eq!(
            ready
                .todos
                .iter()
                .map(|todo| todo.id.as_str())
                .collect::<Vec<_>>(),
            vec![first.id.as_str(), second.id.as_str()]
        );
        assert_ne!(ready.key, planned.key);

        // A changed snapshot is enqueued once for the whole list.
        assert!(store
            .enqueue_todo_reminder_batch(
                &ready,
                &assignments,
                "chat-1",
                "Open lead todos",
                "All unfinished items with details.",
                now
            )
            .await
            .unwrap());
        assert_eq!(store.queued_bot_reminders().await.unwrap().len(), 1);
        let todos = store.lead_todos(&bot).await.unwrap();
        assert!(plan_lead_todo_reminders(&todos, &assignments, true, now).is_none());
        assert!(plan_lead_todo_reminders(&todos, &assignments, false, now).is_none());

        // Completing the first item changes the reminder list to the remaining todo.
        store
            .upsert_lead_todo(
                &bot,
                LeadTodoPatch {
                    id: Some(first.id.clone()),
                    status: Some(LeadTodoStatus::Completed),
                    ..Default::default()
                },
                now,
            )
            .await
            .unwrap();
        let todos = store.lead_todos(&bot).await.unwrap();
        let remaining = plan_lead_todo_reminders(&todos, &assignments, true, now).unwrap();
        assert_eq!(
            remaining
                .todos
                .iter()
                .map(|todo| todo.id.as_str())
                .collect::<Vec<_>>(),
            vec![second.id.as_str()]
        );
    }

    #[tokio::test]
    async fn reminders_include_all_open_todos_and_stay_silent_when_unchanged() {
        let (_dir, store) = store().await;
        let bot = id(1);
        let now = Utc::now();
        let worker = reach(&store, 1, 20, &[State::Running]).await;
        store
            .upsert_lead_todo(
                &bot,
                LeadTodoPatch {
                    content: Some("Delegated and running".into()),
                    status: Some(LeadTodoStatus::InProgress),
                    assignment_id: Some(Some(worker.id.clone())),
                    ..Default::default()
                },
                now,
            )
            .await
            .unwrap();
        let (second, _) = store
            .upsert_lead_todo(
                &bot,
                LeadTodoPatch {
                    content: Some("Actionable second".into()),
                    ..Default::default()
                },
                now,
            )
            .await
            .unwrap();
        store
            .upsert_lead_todo(
                &bot,
                LeadTodoPatch {
                    content: Some("Later third".into()),
                    ..Default::default()
                },
                now,
            )
            .await
            .unwrap();
        let assignments = HashMap::from([(worker.id.clone(), worker)]);
        let todos = store.lead_todos(&bot).await.unwrap();
        let planned = plan_lead_todo_reminders(&todos, &assignments, true, now).unwrap();
        assert_eq!(
            planned
                .todos
                .iter()
                .map(|todo| todo.id.as_str())
                .collect::<Vec<_>>(),
            vec![
                todos[0].id.as_str(),
                second.id.as_str(),
                todos[2].id.as_str()
            ]
        );

        // A newly added item changes the snapshot and re-lists previously reminded items.
        assert!(store
            .enqueue_todo_reminder_batch(
                &planned,
                &assignments,
                "chat-1",
                "Open lead todos",
                "The complete unfinished list.",
                now
            )
            .await
            .unwrap());
        let todos = store.lead_todos(&bot).await.unwrap();
        assert!(plan_lead_todo_reminders(&todos, &assignments, true, now).is_none());

        store
            .upsert_lead_todo(
                &bot,
                LeadTodoPatch {
                    title: Some("New item".into()),
                    ..Default::default()
                },
                now,
            )
            .await
            .unwrap();
        let todos = store.lead_todos(&bot).await.unwrap();
        let updated = plan_lead_todo_reminders(&todos, &assignments, true, now).unwrap();
        assert_eq!(updated.todos.len(), 4);
        assert_eq!(updated.todos[0].id, todos[0].id);
        assert_eq!(updated.todos[1].id, second.id);
        assert_eq!(updated.todos[2].id, todos[2].id);
        assert_eq!(updated.todos[3].title, "New item");
    }

    #[tokio::test]
    async fn a_todo_left_for_a_day_is_asked_about_once_a_day() {
        let (_dir, store) = store().await;
        let bot = id(1);
        let now = Utc::now();
        store
            .upsert_lead_todo(
                &bot,
                LeadTodoPatch {
                    title: Some("Left".into()),
                    ..Default::default()
                },
                now,
            )
            .await
            .unwrap();
        let none = HashMap::new();
        let mut at = now;
        for expected in [true, false, false, true] {
            let todos = store.lead_todos(&bot).await.unwrap();
            let batch = plan_lead_todo_reminders(&todos, &none, true, at);
            assert_eq!(batch.is_some(), expected, "{at}");
            if let Some(batch) = batch {
                assert!(store
                    .enqueue_todo_reminder_batch(&batch, &none, "chat", "Todos", "Body", at)
                    .await
                    .unwrap());
            }
            at += chrono::Duration::hours(9);
        }
    }

    #[tokio::test]
    async fn only_waiting_or_in_progress_todos_do_not_create_a_reminder() {
        let (_dir, store) = store().await;
        let bot = id(1);
        let now = Utc::now();
        let worker = reach(&store, 1, 30, &[State::Running]).await;
        store
            .upsert_lead_todo(
                &bot,
                LeadTodoPatch {
                    title: Some("Waiting item".into()),
                    wait_for_assignment_id: Some(Some(worker.id.clone())),
                    ..Default::default()
                },
                now,
            )
            .await
            .unwrap();
        store
            .upsert_lead_todo(
                &bot,
                LeadTodoPatch {
                    title: Some("Running item".into()),
                    status: Some(LeadTodoStatus::InProgress),
                    assignment_id: Some(Some(worker.id.clone())),
                    ..Default::default()
                },
                now,
            )
            .await
            .unwrap();
        let todos = store.lead_todos(&bot).await.unwrap();
        let assignments = HashMap::from([(worker.id.clone(), worker)]);
        assert!(plan_lead_todo_reminders(&todos, &assignments, true, now).is_none());
        assert!(plan_lead_todo_reminders(&todos, &assignments, false, now).is_none());
    }

    #[tokio::test]
    async fn reported_wait_unblocks_in_progress_reminder_once_for_both_trigger_paths() {
        let (_dir, store) = store().await;
        let bot = id(1);
        let now = Utc::now();
        let worker = reach(&store, 1, 40, &[State::Running]).await;
        let (todo, _) = store
            .upsert_lead_todo(
                &bot,
                LeadTodoPatch {
                    title: Some("Review worker result".into()),
                    status: Some(LeadTodoStatus::InProgress),
                    assignment_id: Some(Some(worker.id.clone())),
                    wait_for_assignment_id: Some(Some(worker.id.clone())),
                    ..Default::default()
                },
                now,
            )
            .await
            .unwrap();
        let active_assignments = HashMap::from([(worker.id.clone(), worker.clone())]);
        let todos = store.lead_todos(&bot).await.unwrap();
        assert!(plan_lead_todo_reminders(&todos, &active_assignments, false, now).is_none());
        assert!(plan_lead_todo_reminders(&todos, &active_assignments, true, now).is_none());

        let (reported, _) = store
            .advance_bot_assignment(
                &worker.id,
                BotAssignmentEvent::Reported {
                    report: Some("Ready for review".into()),
                },
                now,
            )
            .await
            .unwrap();
        let assignments = HashMap::from([(worker.id.clone(), reported)]);
        let todos = store.lead_todos(&bot).await.unwrap();
        let event_batch = plan_lead_todo_reminders(&todos, &assignments, false, now).unwrap();
        let turn_batch = plan_lead_todo_reminders(&todos, &assignments, true, now).unwrap();
        assert_eq!(event_batch.todos[0].id, todo.id);
        assert_eq!(turn_batch.todos[0].id, todo.id);
        assert_eq!(event_batch.key, turn_batch.key);

        assert!(store
            .enqueue_todo_reminder_batch(
                &event_batch,
                &assignments,
                "chat-1",
                "Open lead todos",
                "Review worker result; wait condition resolved.",
                now,
            )
            .await
            .unwrap());
        let todos = store.lead_todos(&bot).await.unwrap();
        assert!(plan_lead_todo_reminders(&todos, &assignments, false, now).is_none());
        assert!(plan_lead_todo_reminders(&todos, &assignments, true, now).is_none());
    }
    #[tokio::test]
    async fn linked_todos_follow_report_and_acceptance_and_can_reopen() {
        let (_dir, store) = store().await;
        let bot = id(1);
        let now = Utc::now();
        let worker = reach(&store, 1, 10, &[State::Running]).await;
        let mut ids = Vec::new();
        for keep_open in [false, true] {
            let (todo, _) = store
                .upsert_lead_todo(
                    &bot,
                    LeadTodoPatch {
                        title: Some("Check worker output".into()),
                        status: Some(LeadTodoStatus::InProgress),
                        assignment_id: Some(Some(worker.id.clone())),
                        wait_for_assignment_id: Some(Some(worker.id.clone())),
                        keep_open_on_acceptance: Some(keep_open),
                        ..Default::default()
                    },
                    now,
                )
                .await
                .unwrap();
            ids.push(todo.id);
        }
        use super::super::bot_assignment_models::{BotAssignmentAccepter, BotAssignmentEvent};
        store
            .advance_bot_assignment(
                &worker.id,
                BotAssignmentEvent::Reported {
                    report: Some("Done".into()),
                },
                now,
            )
            .await
            .unwrap();
        for item in store.lead_todos(&bot).await.unwrap() {
            assert_eq!(item.status, LeadTodoStatus::Pending);
        }
        store
            .advance_bot_assignment(
                &worker.id,
                BotAssignmentEvent::Accepted {
                    by: BotAssignmentAccepter::User,
                    evidence: "Reviewed the result".into(),
                },
                now,
            )
            .await
            .unwrap();
        assert_eq!(
            store
                .lead_todo(&bot, &ids[0])
                .await
                .unwrap()
                .unwrap()
                .status,
            LeadTodoStatus::Completed
        );
        assert_eq!(
            store
                .lead_todo(&bot, &ids[1])
                .await
                .unwrap()
                .unwrap()
                .status,
            LeadTodoStatus::Pending
        );
        let (reopened, _) = store
            .upsert_lead_todo(
                &bot,
                LeadTodoPatch {
                    id: Some(ids[0].clone()),
                    status: Some(LeadTodoStatus::Pending),
                    ..Default::default()
                },
                now,
            )
            .await
            .unwrap();
        assert_eq!(reopened.assignment_id.as_deref(), Some(worker.id.as_str()));
        assert_eq!(reopened.status, LeadTodoStatus::Pending);
    }
}
