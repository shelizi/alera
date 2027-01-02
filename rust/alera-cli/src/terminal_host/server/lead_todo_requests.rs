//! Host RPCs and reminder hooks for the ordered lead todo list.
use super::room_requests::stored;
use super::ServerActor;
use crate::terminal_host::host_error::{HostError, HostResult};
use alera_core::runtime::{
    lead_todo_batch_has_actionable_todo, lead_todo_batch_key_from_dedupe_key,
    lead_todo_batch_reminder_key, lead_todo_dedupe_key, lead_todo_listed, lead_todo_reminder_key,
    lead_todo_stale_due, lead_todo_standing, lead_todo_work_ended, next_lead_todo_stale_at,
    plan_lead_todo_reminders, BotAssignment, BotReminderKind, LeadTodo, LeadTodoPatch,
    LeadTodoReminderBatch, LeadTodoStatus, LEAD_TODO_BATCH_REMINDER_REF_ID,
};
use anyhow::Result;
use chrono::{DateTime, Utc};
use serde_json::{json, Value};
use std::collections::HashMap;

pub(super) fn is_lead_todo_request(method: &str) -> bool {
    matches!(
        method,
        "managementAgent.leadTodos"
            | "managementAgent.saveLeadTodo"
            | "managementAgent.deleteLeadTodo"
    )
}

fn parse_optional_id(
    object: &serde_json::Map<String, Value>,
    key: &str,
) -> HostResult<Option<Option<String>>> {
    match object.get(key) {
        None => Ok(None),
        Some(Value::Null) => Ok(Some(None)),
        Some(Value::String(value)) => {
            let trimmed = value.trim();
            if trimmed.is_empty() {
                Ok(Some(None))
            } else {
                Ok(Some(Some(trimmed.to_owned())))
            }
        }
        Some(_) => Err(HostError::format("Invalid todo assignment reference.")),
    }
}

pub(super) fn parse_todo_patch(
    payload: &Value,
    allow_bot_id: bool,
) -> HostResult<(Option<String>, LeadTodoPatch)> {
    let object = payload
        .as_object()
        .ok_or_else(|| HostError::format("Invalid todo request."))?;
    for key in object.keys() {
        let allowed = matches!(
            key.as_str(),
            "id" | "content"
                | "status"
                | "order"
                | "assignmentId"
                | "waitForAssignmentId"
                | "keepOpenOnAcceptance"
        ) || (allow_bot_id && key == "botId");
        if !allowed {
            return Err(HostError::format("Invalid todo request field."));
        }
    }
    let bot_id = object
        .get("botId")
        .and_then(Value::as_str)
        .map(str::to_owned);
    let id = match object.get("id") {
        None => None,
        Some(Value::String(value)) => Some(value.clone()),
        Some(_) => return Err(HostError::format("Invalid todo id.")),
    };
    let content = match object.get("content") {
        None => None,
        Some(Value::String(value)) => Some(value.clone()),
        Some(_) => return Err(HostError::format("Invalid todo content.")),
    };
    let status = match object.get("status") {
        None => None,
        Some(value) => Some(
            serde_json::from_value::<LeadTodoStatus>(value.clone())
                .map_err(|_| HostError::format("Invalid todo status."))?,
        ),
    };
    let order = match object.get("order") {
        None => None,
        Some(value) => Some(
            value
                .as_i64()
                .ok_or_else(|| HostError::format("Invalid todo order."))?,
        ),
    };
    Ok((
        bot_id,
        LeadTodoPatch {
            id,
            title: None,
            content,
            status,
            order,
            assignment_id: parse_optional_id(object, "assignmentId")?,
            wait_for_assignment_id: parse_optional_id(object, "waitForAssignmentId")?,
            keep_open_on_acceptance: object
                .get("keepOpenOnAcceptance")
                .map(|value| {
                    value
                        .as_bool()
                        .ok_or_else(|| HostError::format("Invalid keepOpenOnAcceptance."))
                })
                .transpose()?,
        },
    ))
}

fn legacy_todo_content(item: &LeadTodo) -> String {
    if item.content.is_empty() {
        return item.title.clone();
    }
    if item.content.starts_with(&item.title) {
        return item.content.clone();
    }
    format!("{}\n{}", item.title, item.content)
}

fn todo_json(item: &LeadTodo, assignments: &HashMap<String, BotAssignment>) -> Value {
    let mut value = json!({
        "id": item.id,
        "order": item.sort_order,
        "title": item.title,
        "details": item.content,
        "content": legacy_todo_content(item),
        "status": item.status,
        "keepOpenOnAcceptance": item.keep_open_on_acceptance,
        "standing": lead_todo_standing(item, assignments),
        "updatedAt": item.updated_at,
    });
    if let Some(aid) = &item.assignment_id {
        value["assignmentId"] = json!(aid);
        if let Some(work) = assignments.get(aid) {
            value["assignmentTitle"] = json!(work.title);
            value["assignmentState"] = json!(work.state);
        }
    }
    if let Some(wid) = &item.wait_for_assignment_id {
        value["waitForAssignmentId"] = json!(wid);
        if let Some(work) = assignments.get(wid) {
            value["waitTitle"] = json!(work.title);
            value["waitState"] = json!(work.state);
        }
    }
    value
}

/// The list as the apps get it, without what was completed long ago.
fn todo_list_json(items: &[LeadTodo], assignments: &HashMap<String, BotAssignment>) -> Vec<Value> {
    let now = Utc::now();
    items
        .iter()
        .filter(|item| lead_todo_listed(item, now))
        .map(|item| todo_json(item, assignments))
        .collect()
}

fn compact_todo_json(item: &LeadTodo) -> Value {
    let mut value = json!({
        "id": item.id,
        "order": item.sort_order,
        "title": item.title,
        "content": item.content,
        "status": item.status,
        "keepOpenOnAcceptance": item.keep_open_on_acceptance,
    });
    if let Some(aid) = &item.assignment_id {
        value["assignmentId"] = json!(aid);
    }
    if let Some(wid) = &item.wait_for_assignment_id {
        value["waitForAssignmentId"] = json!(wid);
    }
    value
}

fn reminder_body(
    batch: &LeadTodoReminderBatch,
    assignments: &HashMap<String, BotAssignment>,
    now: DateTime<Utc>,
) -> String {
    let mut lines = vec![
        "Todo order is only a reference; choose any item that fits the current situation. Alera starts none of them. Set waitForAssignmentId for one that waits for a worker, and inProgress for one that waits for the user."
            .to_owned(),
        "Unfinished todos:".to_owned(),
    ];
    let left: Vec<String> = batch
        .todos
        .iter()
        .enumerate()
        .filter(|(_, todo)| lead_todo_stale_due(todo, assignments, now))
        .map(|(index, _)| (index + 1).to_string())
        .collect();
    if !left.is_empty() {
        lines.insert(
            1,
            format!(
                "Not updated for over 24 hours: {}. Decide about each now: do it, merge it into another, delete it, or write in it what it waits for.",
                left.join(", ")
            ),
        );
    }
    for (index, todo) in batch.todos.iter().enumerate() {
        let waiting = todo
            .wait_for_assignment_id
            .as_deref()
            .and_then(|id| assignments.get(id))
            .filter(|work| work.state.is_active());
        let assigned = todo
            .assignment_id
            .as_deref()
            .and_then(|id| assignments.get(id))
            .filter(|work| work.state.is_active());
        let (state, note) = if let Some(work) = waiting {
            (
                "Waiting",
                Some(format!(
                    "Waiting for Agent: {} ({}, state: {:?}).",
                    work.title
                        .chars()
                        .filter(|c| !c.is_control())
                        .collect::<String>(),
                    work.id,
                    work.state
                )),
            )
        } else if let Some(work) = assigned {
            (
                "In progress",
                Some(format!(
                    "Assigned work: {} ({}, state: {:?}).",
                    work.title
                        .chars()
                        .filter(|c| !c.is_control())
                        .collect::<String>(),
                    work.id,
                    work.state
                )),
            )
        } else if lead_todo_work_ended(todo, assignments) {
            let work = todo
                .wait_for_assignment_id
                .as_deref()
                .or(todo.assignment_id.as_deref())
                .unwrap_or_default();
            (
                "Ready to start",
                Some(format!("The work it waited for has ended ({work}).")),
            )
        } else if let Some(wait_id) = &todo.wait_for_assignment_id {
            let note = assignments.get(wait_id).map_or_else(
                || format!("Wait condition resolved; assignment {wait_id} is no longer present."),
                |work| {
                    format!(
                        "Wait condition resolved: {} ({}, state: {:?}).",
                        work.title
                            .chars()
                            .filter(|c| !c.is_control())
                            .collect::<String>(),
                        work.id,
                        work.state
                    )
                },
            );
            (
                if todo.status == LeadTodoStatus::InProgress {
                    "In progress"
                } else {
                    "Ready to start"
                },
                Some(note),
            )
        } else if todo.status == LeadTodoStatus::InProgress {
            (
                "In progress",
                Some("Already marked in progress.".to_owned()),
            )
        } else {
            ("Ready to start", None)
        };
        let title: String = todo
            .title
            .chars()
            .filter(|character| !character.is_control())
            .collect();
        lines.push(format!("{}. [{state}] {title}", index + 1));
        if let Some(note) = note {
            lines.push(format!("   {note}"));
        }
        if !todo.content.is_empty() {
            lines.push("   Details:".to_owned());
            lines.extend(todo.content.lines().map(|line| format!("     {line}")));
        }
    }
    lines.push(
        "Use alera.upsert_todo to update the list; its order is only a reference.".to_owned(),
    );
    lines.join("\n")
}

impl ServerActor {
    async fn resolve_todo_bot(&self, requested: Option<&str>) -> HostResult<String> {
        if let Some(bot_id) = requested.filter(|id| !id.trim().is_empty()) {
            if self.bots().await?.bot(bot_id).is_none() {
                return Err(HostError::state("Bot not found."));
            }
            return Ok(bot_id.to_owned());
        }
        let state = self.runtime_store.room_state().await.map_err(stored)?;
        state
            .lead_bot_id
            .ok_or_else(|| HostError::state("The group chat has no lead yet."))
    }

    pub(super) async fn assignments_map(
        &self,
        bot_id: &str,
    ) -> Result<HashMap<String, BotAssignment>> {
        let all = self.runtime_store.bot_assignments(bot_id).await?;
        Ok(all
            .into_iter()
            .map(|item| (item.id.clone(), item))
            .collect())
    }

    pub(super) async fn room_todos_json(&self) -> HostResult<Vec<Value>> {
        let state = self.runtime_store.room_state().await.map_err(stored)?;
        let Some(lead_id) = state.lead_bot_id else {
            return Ok(Vec::new());
        };
        let items = self
            .runtime_store
            .lead_todos(&lead_id)
            .await
            .map_err(stored)?;
        if items.is_empty() {
            return Ok(Vec::new());
        }
        let assignments = self.assignments_map(&lead_id).await.map_err(stored)?;
        Ok(todo_list_json(&items, &assignments))
    }

    pub(super) async fn handle_lead_todo_request(
        &mut self,
        method: &str,
        payload: &Value,
    ) -> HostResult<Value> {
        match method {
            "managementAgent.leadTodos" => {
                let object = payload
                    .as_object()
                    .ok_or_else(|| HostError::format("Invalid todo request."))?;
                if object.keys().any(|key| key != "botId") {
                    return Err(HostError::format("Invalid todo request field."));
                }
                let bot_id = self
                    .resolve_todo_bot(object.get("botId").and_then(Value::as_str))
                    .await?;
                let items = self
                    .runtime_store
                    .lead_todos(&bot_id)
                    .await
                    .map_err(stored)?;
                let assignments = self.assignments_map(&bot_id).await.map_err(stored)?;
                let items = todo_list_json(&items, &assignments);
                Ok(json!({ "botId": bot_id, "items": items }))
            }
            "managementAgent.saveLeadTodo" => {
                let (requested, patch) = parse_todo_patch(payload, true)?;
                let bot_id = self.resolve_todo_bot(requested.as_deref()).await?;
                let (_, items) = self
                    .runtime_store
                    .upsert_lead_todo(&bot_id, patch, Utc::now())
                    .await
                    .map_err(stored)?;
                self.notice_room(None);
                let assignments = self.assignments_map(&bot_id).await.map_err(stored)?;
                let items = todo_list_json(&items, &assignments);
                Ok(json!({ "botId": bot_id, "items": items }))
            }
            "managementAgent.deleteLeadTodo" => {
                let object = payload
                    .as_object()
                    .ok_or_else(|| HostError::format("Invalid todo request."))?;
                if object
                    .keys()
                    .any(|key| !matches!(key.as_str(), "botId" | "id"))
                {
                    return Err(HostError::format("Invalid todo request field."));
                }
                let id = object
                    .get("id")
                    .and_then(Value::as_str)
                    .ok_or_else(|| HostError::format("Invalid todo id."))?;
                let bot_id = self
                    .resolve_todo_bot(object.get("botId").and_then(Value::as_str))
                    .await?;
                let (_, items) = self
                    .runtime_store
                    .delete_lead_todo(&bot_id, id)
                    .await
                    .map_err(stored)?;
                self.notice_room(None);
                let assignments = self.assignments_map(&bot_id).await.map_err(stored)?;
                let items = todo_list_json(&items, &assignments);
                Ok(json!({ "botId": bot_id, "items": items }))
            }
            _ => Err(HostError::format("Unknown todo request.")),
        }
    }

    pub(super) async fn mcp_list_todos(&self, generation: &str) -> HostResult<Value> {
        let bot_id = self.calling_bot(generation).await?;
        let items = self
            .runtime_store
            .lead_todos(&bot_id)
            .await
            .map_err(stored)?;
        let assignments = self.assignments_map(&bot_id).await.map_err(stored)?;
        let now = Utc::now();
        let items: Vec<_> = items
            .iter()
            .filter(|item| lead_todo_listed(item, now))
            .map(|item| {
                let mut value = compact_todo_json(item);
                value["standing"] = json!(lead_todo_standing(item, &assignments));
                value["updatedAt"] = json!(item.updated_at);
                value
            })
            .collect();
        Ok(json!({ "kind": "todos", "items": items }))
    }

    pub(super) async fn mcp_upsert_todo(
        &mut self,
        generation: &str,
        patch: LeadTodoPatch,
    ) -> HostResult<Value> {
        let bot_id = self.calling_bot(generation).await?;
        let leads = self.tool_caller(generation).await?.leads();
        let added = patch.id.is_none();
        let (item, all) = self
            .runtime_store
            .upsert_lead_todo(&bot_id, patch, Utc::now())
            .await
            .map_err(stored)?;
        self.notice_room(None);
        let mut answer = json!({ "kind": "todo", "item": compact_todo_json(&item) });
        let open = item.status == LeadTodoStatus::Pending && item.wait_for_assignment_id.is_none();
        if leads && open {
            answer["note"] = json!(crate::management_lead_rules::OPEN_TODO);
        }
        if let Some(work) = item.wait_for_assignment_id.as_ref().filter(|_| added) {
            let same: Vec<_> = all
                .iter()
                .filter(|other| other.id != item.id && other.status != LeadTodoStatus::Completed)
                .filter(|other| other.wait_for_assignment_id.as_ref() == Some(work))
                .map(|other| json!({ "id": other.id, "title": other.title }))
                .collect();
            if !same.is_empty() {
                answer["sameWait"] = json!(same);
                answer["sameWaitNote"] = json!(
                    "These open todos wait for the same work. Consider merging the new one into one of them and deleting it."
                );
            }
        }
        Ok(answer)
    }

    pub(super) async fn mcp_delete_todo(
        &mut self,
        generation: &str,
        todo_id: &str,
    ) -> HostResult<Value> {
        let bot_id = self.calling_bot(generation).await?;
        let (deleted, _) = self
            .runtime_store
            .delete_lead_todo(&bot_id, todo_id)
            .await
            .map_err(stored)?;
        if deleted {
            self.notice_room(None);
        }
        Ok(json!({ "kind": "todoDeleted", "id": todo_id, "deleted": deleted }))
    }

    /// Evaluates todos right after a Bot's group-chat turn finishes so the
    /// next unblocked item is reminded once without looping.
    pub(super) async fn check_todos_after_turn(
        &mut self,
        bot_id: &str,
        chat_id: &str,
        now: DateTime<Utc>,
    ) {
        if let Err(error) = self
            .enqueue_todos_for(bot_id, Some(chat_id), true, now)
            .await
        {
            tracing::warn!("todos could not be checked after turn: {error}");
        }
    }

    /// Evaluates wait conditions on open todos during `BotWakeTick`.
    pub(super) async fn queue_ready_todo_reminders(
        &mut self,
        now: DateTime<Utc>,
    ) -> Option<DateTime<Utc>> {
        let bot_ids = match self.runtime_store.bot_ids_with_open_todos().await {
            Ok(ids) => ids,
            Err(error) => {
                tracing::warn!("open todos could not be loaded: {error}");
                return None;
            }
        };
        let mut next: Option<DateTime<Utc>> = None;
        for bot_id in bot_ids {
            match self.enqueue_todos_for(&bot_id, None, false, now).await {
                Ok(at) => next = next.into_iter().chain(at).min(),
                Err(error) => tracing::warn!("todo wait conditions could not be checked: {error}"),
            }
        }
        next
    }

    async fn enqueue_todos_for(
        &mut self,
        bot_id: &str,
        known_chat: Option<&str>,
        after_lead_turn: bool,
        now: DateTime<Utc>,
    ) -> Result<Option<DateTime<Utc>>> {
        let store = self.runtime_store.clone();
        let todos = store.lead_todos(bot_id).await?;
        if todos.is_empty() {
            return Ok(None);
        }
        let assignments = self.assignments_map(bot_id).await?;
        let next = next_lead_todo_stale_at(&todos, &assignments, now);
        let Some(batch) = plan_lead_todo_reminders(&todos, &assignments, after_lead_turn, now)
        else {
            return Ok(next);
        };
        let chat_id = match known_chat {
            Some(chat) => chat.to_owned(),
            None => {
                let Some((chat, _, _)) = self
                    .lead_chat(bot_id)
                    .await
                    .map_err(|error| anyhow::anyhow!("{error}"))?
                else {
                    return Ok(next);
                };
                chat
            }
        };
        let body = reminder_body(&batch, &assignments, now);
        if store
            .enqueue_todo_reminder_batch(
                &batch,
                &assignments,
                &chat_id,
                "Open lead todos",
                &body,
                now,
            )
            .await?
        {
            self.notice_bot_work(bot_id);
        }
        Ok(next)
    }

    pub(super) async fn is_todo_reminder_current(
        &self,
        ref_id: &str,
        bot_id: &str,
        dedupe_key: &str,
    ) -> Result<bool> {
        if ref_id == LEAD_TODO_BATCH_REMINDER_REF_ID {
            let Some(expected_key) = lead_todo_batch_key_from_dedupe_key(bot_id, dedupe_key) else {
                return Ok(false);
            };
            let todos = self.runtime_store.lead_todos(bot_id).await?;
            let assignments = self.assignments_map(bot_id).await?;
            return Ok(
                lead_todo_batch_reminder_key(&todos, &assignments) == expected_key
                    && lead_todo_batch_has_actionable_todo(&todos, &assignments),
            );
        }
        let Some(todo) = self.runtime_store.lead_todo(bot_id, ref_id).await? else {
            return Ok(false);
        };
        if todo.status == LeadTodoStatus::Completed {
            return Ok(false);
        }
        let wait = match &todo.wait_for_assignment_id {
            Some(aid) => self.runtime_store.bot_assignment(aid).await?,
            None => None,
        };
        let key = lead_todo_reminder_key(&todo, wait.as_ref());
        Ok(lead_todo_dedupe_key(&todo.id, &key) == dedupe_key)
    }

    pub(super) async fn enqueue_schedule_group_reminder(
        &mut self,
        item: &alera_core::runtime::ManagementBotSchedule,
        dedupe_key: &str,
        now: DateTime<Utc>,
    ) -> Result<bool> {
        let all = self
            .bots()
            .await
            .map_err(|error| anyhow::anyhow!("{error}"))?;
        let Some(bot) = all.bot(&item.bot_id).filter(|bot| !bot.archived).cloned() else {
            return Ok(false);
        };
        let chat_id = self.room_chat(&bot.id, &bot.name).await?;
        let title = if item.name.trim().is_empty() {
            "Timer"
        } else {
            &item.name
        };
        let enqueued = self
            .runtime_store
            .enqueue_bot_reminder(
                BotReminderKind::Schedule,
                &item.id,
                dedupe_key,
                &bot.id,
                &chat_id,
                title,
                &item.prompt,
                now,
            )
            .await?;
        if enqueued {
            self.notice_bot_work(&bot.id);
        }
        Ok(enqueued)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::Utc;

    fn todo(title: &str, content: &str) -> LeadTodo {
        let now = Utc::now();
        LeadTodo {
            id: "todo".into(),
            bot_id: "bot".into(),
            sort_order: 0,
            title: title.into(),
            content: content.into(),
            status: LeadTodoStatus::Pending,
            assignment_id: None,
            wait_for_assignment_id: None,
            keep_open_on_acceptance: false,
            version: 1,
            reminded_key: None,
            last_reminded_at: None,
            stale_reminded_at: None,
            created_at: now,
            updated_at: now,
        }
    }

    #[test]
    fn room_payload_keeps_legacy_content_and_adds_title_and_details() {
        let item = todo("Run checks", "Review the build\nKeep the report");
        let payload = todo_json(&item, &HashMap::new());
        assert_eq!(payload["title"], "Run checks");
        assert_eq!(payload["details"], "Review the build\nKeep the report");
        assert_eq!(
            payload["content"],
            "Run checks\nReview the build\nKeep the report"
        );

        let legacy = todo("Run checks", "Run checks\nKeep the report");
        let payload = todo_json(&legacy, &HashMap::new());
        assert_eq!(payload["content"], legacy.content);
    }

    #[test]
    fn old_mobile_save_payloads_without_title_remain_valid() {
        let payload = json!({"content":"Review build\nPreserve full findings"});
        let (_, patch) = parse_todo_patch(&payload, false).unwrap();
        assert!(patch.title.is_none());
        assert_eq!(
            patch.content.as_deref(),
            Some("Review build\nPreserve full findings")
        );
    }

    #[test]
    fn todo_reminders_include_full_details() {
        let item = todo("Review build", "Check every target\nRecord the full report");
        let batch = LeadTodoReminderBatch {
            todos: vec![item],
            key: "batch-v1:1234".into(),
        };
        let body = reminder_body(&batch, &HashMap::new(), Utc::now());
        assert!(
            body.contains("order is only a reference; choose any item"),
            "{body}"
        );
        assert!(body.contains("Alera starts none of them"), "{body}");
        assert!(body.contains("waitForAssignmentId for one"), "{body}");
        assert!(body.contains("inProgress for one"), "{body}");
        assert!(body.contains("1. [Ready to start] Review build"), "{body}");
        assert!(
            body.contains("Details:\n     Check every target\n     Record the full report"),
            "{body}"
        );
    }
}
