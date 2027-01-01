//! Where an open todo stands, and when one was left lying.

use std::collections::HashMap;

use chrono::{DateTime, Duration, Utc};
use serde::Serialize;

use super::bot_assignment_models::BotAssignment;
use super::lead_todo_store::{LeadTodo, LeadTodoStatus};

/// How long an open todo may stay unchanged before the Bot is asked about it,
/// and how often it is asked about the same one.
pub fn lead_todo_stale_after() -> Duration {
    Duration::hours(24)
}

/// How long a completed todo is still listed. It stays stored.
fn shown_when_done() -> Duration {
    Duration::days(1)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum LeadTodoStanding {
    Ready,
    WaitingWork,
    /// In progress with no work behind it, which is how the Bot says that it
    /// waits for the user.
    WaitingUser,
    InProgress,
    Completed,
}

fn linked<'a>(
    id: &Option<String>,
    assignments: &'a HashMap<String, BotAssignment>,
) -> Option<&'a BotAssignment> {
    id.as_deref().and_then(|id| assignments.get(id))
}

fn active(id: &Option<String>, assignments: &HashMap<String, BotAssignment>) -> bool {
    linked(id, assignments).is_some_and(|item| item.state.is_active())
}

/// The work a todo names was accepted or stopped, or is no longer there.
pub fn lead_todo_work_ended(todo: &LeadTodo, assignments: &HashMap<String, BotAssignment>) -> bool {
    let id = match &todo.wait_for_assignment_id {
        Some(_) => &todo.wait_for_assignment_id,
        None => &todo.assignment_id,
    };
    id.is_some() && linked(id, assignments).is_none_or(|item| item.state.has_ended())
}

pub fn lead_todo_standing(
    todo: &LeadTodo,
    assignments: &HashMap<String, BotAssignment>,
) -> LeadTodoStanding {
    if todo.status == LeadTodoStatus::Completed {
        LeadTodoStanding::Completed
    } else if active(&todo.wait_for_assignment_id, assignments) {
        LeadTodoStanding::WaitingWork
    } else if active(&todo.assignment_id, assignments) {
        LeadTodoStanding::InProgress
    } else if todo.status != LeadTodoStatus::InProgress || lead_todo_work_ended(todo, assignments) {
        LeadTodoStanding::Ready
    } else if todo.wait_for_assignment_id.is_none() && todo.assignment_id.is_none() {
        LeadTodoStanding::WaitingUser
    } else {
        LeadTodoStanding::InProgress
    }
}

/// Open, not waiting on running work and unchanged for a day.
pub fn lead_todo_is_stale(
    todo: &LeadTodo,
    assignments: &HashMap<String, BotAssignment>,
    now: DateTime<Utc>,
) -> bool {
    todo.status != LeadTodoStatus::Completed
        && !active(&todo.wait_for_assignment_id, assignments)
        && !active(&todo.assignment_id, assignments)
        && now - todo.updated_at >= lead_todo_stale_after()
}

/// Stale, and not asked about within the last day.
pub fn lead_todo_stale_due(
    todo: &LeadTodo,
    assignments: &HashMap<String, BotAssignment>,
    now: DateTime<Utc>,
) -> bool {
    lead_todo_is_stale(todo, assignments, now)
        && todo
            .stale_reminded_at
            .is_none_or(|told| now - told >= lead_todo_stale_after())
}

/// When the next open todo turns due, for the timer of the Host.
pub fn next_lead_todo_stale_at(
    todos: &[LeadTodo],
    assignments: &HashMap<String, BotAssignment>,
    now: DateTime<Utc>,
) -> Option<DateTime<Utc>> {
    todos
        .iter()
        .filter(|todo| {
            todo.status != LeadTodoStatus::Completed
                && !active(&todo.wait_for_assignment_id, assignments)
                && !active(&todo.assignment_id, assignments)
        })
        .map(|todo| {
            let told = todo.stale_reminded_at.unwrap_or(todo.updated_at);
            todo.updated_at.max(told) + lead_todo_stale_after()
        })
        .filter(|at| *at > now)
        .min()
}

/// Whether a list still shows it.
pub fn lead_todo_listed(todo: &LeadTodo, now: DateTime<Utc>) -> bool {
    todo.status != LeadTodoStatus::Completed || now - todo.updated_at < shown_when_done()
}
