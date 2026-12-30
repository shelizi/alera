//! Ordered todo list owned by a Bot (primarily the group chat lead).
//! Kept separate from `live.plan`, which is an in-memory Agent scratchpad, and
//! persisted in the Host runtime store so every app sees the same order.
use super::{
    bot_assignment_models::BotAssignment,
    bot_assignment_store::find as find_assignment,
    store::{format_timestamp, parse_timestamp},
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
    pub version: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reminded_key: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_reminded_at: Option<DateTime<Utc>>,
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
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LeadTodoReminderCandidate {
    pub todo: LeadTodo,
    pub reason: &'static str,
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
        version: row.try_get("version")?,
        reminded_key: row.try_get("remindedKey")?,
        last_reminded_at: row
            .try_get::<Option<String>, _>("lastRemindedAt")?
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
    let title: String = first_line
        .chars()
        .take(MAX_LEAD_TODO_TITLE_CHARS)
        .collect();
    validate_title(&title)
}

pub(super) async fn migrate_legacy_titles(pool: &SqlitePool) -> Result<()> {
    let mut tx = pool.begin_with("BEGIN IMMEDIATE").await?;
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

/// Picks todos eligible for reminder without repeating an unchanged item.
/// `include_head` is true at the end of a lead turn to nudge the first
/// actionable item; event ticks pass false so only newly satisfied waits fire.
pub fn plan_lead_todo_reminders(
    todos: &[LeadTodo],
    assignments: &HashMap<String, BotAssignment>,
    include_head: bool,
) -> Vec<LeadTodoReminderCandidate> {
    let mut selected = Vec::new();
    let is_active = |id: &Option<String>| {
        id.as_deref()
            .and_then(|aid| assignments.get(aid))
            .is_some_and(|item| item.state.is_active())
    };
    if include_head {
        if let Some(next) = todos.iter().find(|item| {
            if item.status == LeadTodoStatus::Completed {
                return false;
            }
            let blocked = is_active(&item.wait_for_assignment_id);
            let delegated_running =
                item.status == LeadTodoStatus::InProgress && is_active(&item.assignment_id);
            !blocked && !delegated_running
        }) {
            let wait = next
                .wait_for_assignment_id
                .as_deref()
                .and_then(|aid| assignments.get(aid));
            let key = lead_todo_reminder_key(next, wait);
            if next.reminded_key.as_deref() != Some(key.as_str()) {
                let reason = if next.wait_for_assignment_id.is_some() {
                    "ready"
                } else {
                    "next"
                };
                selected.push(LeadTodoReminderCandidate {
                    todo: next.clone(),
                    reason,
                    key,
                });
            }
        }
    }
    for todo in todos {
        if todo.status == LeadTodoStatus::Completed {
            continue;
        }
        let Some(wait_id) = todo.wait_for_assignment_id.as_deref() else {
            continue;
        };
        if is_active(&todo.wait_for_assignment_id) {
            continue;
        }
        if selected.iter().any(|item| item.todo.id == todo.id) {
            continue;
        }
        let wait = assignments.get(wait_id);
        let key = lead_todo_reminder_key(todo, wait);
        if todo.reminded_key.as_deref() != Some(key.as_str()) {
            selected.push(LeadTodoReminderCandidate {
                todo: todo.clone(),
                reason: "ready",
                key,
            });
        }
    }
    selected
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
        let title = match patch.title.as_deref() {
            Some(raw) => Some(validate_title(raw)?),
            None => patch.content.as_deref().map(legacy_title).transpose()?,
        };
        let content = patch
            .content
            .as_deref()
            .map(validate_details)
            .transpose()?;
        let mut tx = self.pool().begin_with("BEGIN IMMEDIATE").await?;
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
        let target_id = if let Some(pos) = existing_pos {
            let current = items[pos].clone();
            let title = title.unwrap_or_else(|| current.title.clone());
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
            let changed = title != current.title
                || content != current.content
                || status != current.status
                || assignment_id != current.assignment_id
                || wait_for_assignment_id != current.wait_for_assignment_id;
            let version = if changed {
                current.version + 1
            } else {
                current.version
            };
            let reminded_key = if changed { None } else { current.reminded_key };
            if changed {
                sqlx::query(
                    "UPDATE leadTodos SET title=?,content=?,status=?,assignmentId=?,waitForAssignmentId=?,version=?,remindedKey=?,updatedAt=? WHERE id=? AND botId=?",
                )
                .bind(&title)
                .bind(&content)
                .bind(status.as_str())
                .bind(&assignment_id)
                .bind(&wait_for_assignment_id)
                .bind(version)
                .bind(&reminded_key)
                .bind(&timestamp)
                .bind(&current.id)
                .bind(bot_id)
                .execute(&mut *tx)
                .await?;
                sqlx::query(
                    "UPDATE botReminders SET state='consumed' WHERE kind='todo' AND refId=? AND state='queued'",
                )
                .bind(&current.id)
                .execute(&mut *tx)
                .await?;
            }
            current.id
        } else {
            ensure!(
                items.len() < MAX_LEAD_TODOS,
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
            let title = title.context("Provide a short title or todo content.")?;
            let content = content.unwrap_or_default();
            let status = patch.status.unwrap_or(LeadTodoStatus::Pending);
            let assignment_id = patch.assignment_id.flatten();
            let wait_for_assignment_id = patch.wait_for_assignment_id.flatten();
            let sort_order = items.len() as i64;
            sqlx::query(
                "INSERT INTO leadTodos(id,botId,sortOrder,title,content,status,assignmentId,waitForAssignmentId,version,createdAt,updatedAt) VALUES(?,?,?,?,?,?,?,?,1,?,?)",
            )
            .bind(&id)
            .bind(bot_id)
            .bind(sort_order)
            .bind(&title)
            .bind(&content)
            .bind(status.as_str())
            .bind(&assignment_id)
            .bind(&wait_for_assignment_id)
            .bind(&timestamp)
            .bind(&timestamp)
            .execute(&mut *tx)
            .await?;
            id
        };
        items = load_todos(&mut tx, bot_id).await?;
        let mut ids: Vec<String> = items.iter().map(|item| item.id.clone()).collect();
        if let Some(order) = patch.order {
            if let Some(from) = ids.iter().position(|id| *id == target_id) {
                let moved = ids.remove(from);
                let to = order.clamp(0, ids.len() as i64) as usize;
                ids.insert(to, moved);
            }
        }
        write_sort_orders(&mut tx, &ids).await?;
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
        let mut tx = self.pool().begin_with("BEGIN IMMEDIATE").await?;
        let removed = sqlx::query("DELETE FROM leadTodos WHERE botId=? AND id=?")
            .bind(bot_id)
            .bind(todo_id)
            .execute(&mut *tx)
            .await?
            .rows_affected()
            > 0;
        if removed {
            sqlx::query(
                "UPDATE botReminders SET state='consumed' WHERE kind='todo' AND refId=? AND state='queued'",
            )
            .bind(todo_id)
            .execute(&mut *tx)
            .await?;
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

    /// Marks `todo` as reminded for `key` and enqueues its reminder row in one
    /// transaction so the same unchanged item is never reminded twice.
    pub async fn enqueue_todo_reminder(
        &self,
        todo: &LeadTodo,
        chat_id: &str,
        key: &str,
        title: &str,
        body: &str,
        now: DateTime<Utc>,
    ) -> Result<bool> {
        let dedupe_key = lead_todo_dedupe_key(&todo.id, key);
        let mut tx = self.pool().begin_with("BEGIN IMMEDIATE").await?;
        let changed = sqlx::query(
            "UPDATE leadTodos SET remindedKey=?,lastRemindedAt=? WHERE id=? AND botId=? AND version=? AND status<>'completed' AND (remindedKey IS NULL OR remindedKey<>?)",
        )
        .bind(key)
        .bind(format_timestamp(now))
        .bind(&todo.id)
        .bind(&todo.bot_id)
        .bind(todo.version)
        .bind(key)
        .execute(&mut *tx)
        .await?
        .rows_affected();
        if changed != 1 {
            return Ok(false);
        }
        let inserted = super::bot_reminder_store::insert_reminder(
            &mut tx,
            super::bot_reminder_store::BotReminderKind::Todo,
            &todo.id,
            &dedupe_key,
            &todo.bot_id,
            chat_id,
            title,
            body,
            now,
        )
        .await?;
        tx.commit().await?;
        Ok(inserted)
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
        assert_eq!(
            legacy.content,
            "Prepare rollout\nKeep the rollback steps"
        );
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
        // While head waits on an active worker, turn end skips to the first actionable item.
        let planned = plan_lead_todo_reminders(&todos, &assignments, true);
        assert_eq!(planned.len(), 1);
        assert_eq!(
            (planned[0].todo.id.as_str(), planned[0].reason),
            (second.id.as_str(), "next")
        );
        assert!(plan_lead_todo_reminders(&todos, &assignments, false).is_empty());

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
        let planned = plan_lead_todo_reminders(&todos, &assignments, false);
        assert_eq!(planned.len(), 1);
        assert_eq!(
            (planned[0].todo.id.as_str(), planned[0].reason),
            (first.id.as_str(), "ready")
        );

        // Enqueuing marks remindedKey, so neither event tick nor turn end repeats it.
        assert!(store
            .enqueue_todo_reminder(
                &first,
                "chat-1",
                &planned[0].key,
                &first.content,
                "ready",
                now
            )
            .await
            .unwrap());
        let todos = store.lead_todos(&bot).await.unwrap();
        assert!(plan_lead_todo_reminders(&todos, &assignments, true).is_empty());
        assert!(plan_lead_todo_reminders(&todos, &assignments, false).is_empty());

        // Completing the first item unlocks the second on turn end.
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
        let planned = plan_lead_todo_reminders(&todos, &assignments, true);
        assert_eq!(planned.len(), 1);
        assert_eq!(
            (planned[0].todo.id.as_str(), planned[0].reason),
            (second.id.as_str(), "next")
        );
    }

    #[tokio::test]
    async fn skips_running_delegated_todo_and_stays_silent_when_next_unchanged() {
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
        let planned = plan_lead_todo_reminders(&todos, &assignments, true);
        assert_eq!(planned.len(), 1);
        assert_eq!(
            (planned[0].todo.id.as_str(), planned[0].reason),
            (second.id.as_str(), "next")
        );

        // After the second item is reminded without changing, turn end stays silent
        // instead of advancing to the third item.
        assert!(store
            .enqueue_todo_reminder(
                &second,
                "chat-1",
                &planned[0].key,
                &second.content,
                "next",
                now
            )
            .await
            .unwrap());
        let todos = store.lead_todos(&bot).await.unwrap();
        assert!(plan_lead_todo_reminders(&todos, &assignments, true).is_empty());
    }
}
