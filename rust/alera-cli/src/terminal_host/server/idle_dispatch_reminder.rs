//! Reminds the group-chat lead to dispatch open todos while an Agent is idle.
//! The once-only todo reminder is left alone. This one repeats every 10
//! minutes, the same gap as a report that still waits to be accepted, and it
//! rides the shared reminder queue so it joins a message already going out.
use super::ServerActor;
use crate::terminal_host::orchestration::agent_presence::AgentPresenceState;
use alera_core::runtime::{
    BotAssignment, BotAssignmentState, BotReminderKind, LeadTodo, LeadTodoStatus,
};
use anyhow::Result;
use chrono::{DateTime, Duration, Utc};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};

const CLOCK_KEY: &str = "room.idleDispatchReminder.v1";
/// Same 10 minute gap used when a report is still waiting to be accepted.
pub(super) const EVERY: Duration = Duration::minutes(10);
const MAX_NAMED: usize = 5;
const LINE_CHARS: usize = 80;

#[derive(Serialize, Deserialize)]
struct Clock {
    bot_id: String,
    last_sent: DateTime<Utc>,
}

struct Prepared {
    chat_id: String,
    title: String,
    body: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct NamedAgent {
    pub name: String,
    pub agent_type: String,
    pub project: String,
    pub workspace: String,
}

/// What the terminal shows, apart from the assignment row.
#[derive(Clone, Copy, Debug)]
pub(super) struct IdleSignals {
    pub running: bool,
    pub same_instance: bool,
    pub presence_done: bool,
    pub interrupted: bool,
    pub asks_user: bool,
    pub quota_menu: bool,
    pub quota_pause: bool,
}

pub(super) fn signals_are_idle(signals: IdleSignals) -> bool {
    signals.running
        && signals.same_instance
        && signals.presence_done
        && !signals.interrupted
        && !signals.asks_user
        && !signals.quota_menu
        && !signals.quota_pause
}

/// Pending todos that can start. In-progress items were already dispatched.
/// A running `waitForAssignmentId` or a running linked assignment is a wait
/// for other work, so it does not count.
pub(super) fn undispatched_todos<'a>(
    todos: &'a [LeadTodo],
    assignments: &HashMap<String, BotAssignment>,
) -> Vec<&'a LeadTodo> {
    let active = |id: &Option<String>| {
        id.as_deref()
            .and_then(|aid| assignments.get(aid))
            .is_some_and(|item| item.state.is_active())
    };
    todos
        .iter()
        .filter(|todo| {
            todo.status == LeadTodoStatus::Pending
                && !active(&todo.wait_for_assignment_id)
                && !active(&todo.assignment_id)
        })
        .collect()
}

fn newer(left: &BotAssignment, right: &BotAssignment) -> bool {
    (left.updated_at, left.created_at, &left.id) > (right.updated_at, right.created_at, &right.id)
}

/// Newest reported or accepted assignment for each live terminal. A later
/// run on the same session hides an older accepted row.
pub(super) fn settled_terminals(assignments: &[BotAssignment]) -> Vec<&BotAssignment> {
    let mut best: HashMap<(String, u64), &BotAssignment> = HashMap::new();
    for item in assignments {
        let Some(session) = item.session_id.as_deref() else {
            continue;
        };
        let Some(instance) = item.session_instance else {
            continue;
        };
        let key = (session.to_owned(), instance);
        match best.get(&key) {
            Some(old) if newer(old, item) => {}
            _ => {
                best.insert(key, item);
            }
        }
    }
    let mut idle: Vec<&BotAssignment> = best
        .into_values()
        .filter(|item| {
            matches!(
                item.state,
                BotAssignmentState::Reported | BotAssignmentState::Accepted
            )
        })
        .collect();
    idle.sort_by(|left, right| {
        left.updated_at
            .cmp(&right.updated_at)
            .then_with(|| left.id.cmp(&right.id))
    });
    idle
}

pub(super) fn idle_reminder_due(last_sent: Option<DateTime<Utc>>, now: DateTime<Utc>) -> bool {
    last_sent.is_none_or(|sent| sent + EVERY <= now)
}

fn short_line(text: &str) -> String {
    let clean: String = text.chars().filter(|c| !c.is_control()).collect();
    let clean = clean.trim();
    let mut out: String = clean.chars().take(LINE_CHARS).collect();
    if clean.chars().count() > LINE_CHARS {
        out.push_str("...");
    }
    out
}

fn agent_name(item: &BotAssignment) -> String {
    let profile = item.profile_name.trim();
    if !profile.is_empty() {
        return profile.to_owned();
    }
    let title = item.title.trim();
    if title.is_empty() {
        "Agent".to_owned()
    } else {
        title.to_owned()
    }
}

pub(super) fn idle_dispatch_text(todos: &[&LeadTodo], agents: &[NamedAgent]) -> (String, String) {
    let mut body = String::from("These todos can start and have not been dispatched:\n");
    for todo in todos.iter().take(MAX_NAMED) {
        body.push_str(&format!("- {}\n", todo.title));
        if !todo.content.is_empty() {
            body.push_str("  Details:\n");
            for line in todo.content.lines() {
                body.push_str("    ");
                body.push_str(line);
                body.push('\n');
            }
        }
    }
    if todos.len() > MAX_NAMED {
        body.push_str(&format!(
            "And {} more. alera.list_todos shows them.\n",
            todos.len() - MAX_NAMED
        ));
    }
    body.push_str("Idle agents:\n");
    for agent in agents.iter().take(MAX_NAMED) {
        body.push_str(&format!(
            "- {} ({}) in {} / {}\n",
            short_line(&agent.name),
            short_line(&agent.agent_type),
            short_line(&agent.project),
            short_line(&agent.workspace),
        ));
    }
    if agents.len() > MAX_NAMED {
        body.push_str(&format!(
            "And {} more idle agents.\n",
            agents.len() - MAX_NAMED
        ));
    }
    body.push_str(
        "Give an idle agent the work with alera.message_worker, then link it to the todo with alera.upsert_todo. Set waitForAssignmentId on a todo that waits for a worker, and set one that waits for the user to inProgress. Alera does not start the work.\n",
    );
    ("Open todos, idle agents".to_owned(), body)
}

impl ServerActor {
    /// Returns when to look again. Nothing is timed when there is nothing to say.
    pub(super) async fn remind_idle_dispatch(&self, now: DateTime<Utc>) -> Option<DateTime<Utc>> {
        match self.queue_idle_dispatch(now).await {
            Ok(next) => next,
            Err(error) => {
                tracing::warn!("idle agents were not compared with open todos: {error}");
                Some(now + Duration::minutes(1))
            }
        }
    }

    /// Whether a queued idle-dispatch note is still worth sending.
    pub(super) async fn idle_dispatch_pending(&self, bot_id: &str) -> Result<bool> {
        Ok(self.prepare_idle_dispatch(bot_id).await?.is_some())
    }

    async fn queue_idle_dispatch(&self, now: DateTime<Utc>) -> Result<Option<DateTime<Utc>>> {
        let Some(bot_id) = self.runtime_store.room_state().await?.lead_bot_id else {
            self.stop_idle_dispatch(None).await?;
            return Ok(None);
        };
        let Some(prepared) = self.prepare_idle_dispatch(&bot_id).await? else {
            self.stop_idle_dispatch(Some(&bot_id)).await?;
            return Ok(None);
        };
        if self.bot_is_busy(&bot_id, &prepared.chat_id).await? {
            return Ok(Some(now + EVERY));
        }
        if self
            .runtime_store
            .has_inflight_bot_reminder(BotReminderKind::IdleDispatch, &bot_id)
            .await?
        {
            return Ok(Some(now + EVERY));
        }
        let last_sent = self.idle_clock(&bot_id).await?;
        if !idle_reminder_due(last_sent, now) {
            return Ok(last_sent.map(|sent| sent + EVERY));
        }
        let dedupe = format!("idle-dispatch:{bot_id}:{}", uuid::Uuid::new_v4());
        let inserted = self
            .runtime_store
            .enqueue_bot_reminder(
                BotReminderKind::IdleDispatch,
                &bot_id,
                &dedupe,
                &bot_id,
                &prepared.chat_id,
                &prepared.title,
                &prepared.body,
                now,
            )
            .await?;
        if inserted {
            self.remember_idle_clock(&bot_id, now).await?;
            self.notice_bot_work(&bot_id);
        }
        Ok(Some(now + EVERY))
    }

    async fn prepare_idle_dispatch(&self, bot_id: &str) -> Result<Option<Prepared>> {
        let state = self.runtime_store.room_state().await?;
        if state.lead_bot_id.as_deref() != Some(bot_id) {
            return Ok(None);
        }
        let chat_id = match self.lead_chat(bot_id).await {
            Ok(Some((chat, _, _))) => chat,
            Ok(None) => return Ok(None),
            Err(error) => return Err(anyhow::anyhow!("{error}")),
        };
        let todos = self.runtime_store.lead_todos(bot_id).await?;
        let assignments = self.assignments_map(bot_id).await?;
        let open = undispatched_todos(&todos, &assignments);
        if open.is_empty() {
            return Ok(None);
        }
        let agents = self.idle_agents().await?;
        if agents.is_empty() {
            return Ok(None);
        }
        let (title, body) = idle_dispatch_text(&open, &agents);
        Ok(Some(Prepared {
            chat_id,
            title,
            body,
        }))
    }

    async fn idle_agents(&self) -> Result<Vec<NamedAgent>> {
        let rows = self.runtime_store.terminal_bot_assignments().await?;
        let paused: HashSet<String> = self
            .runtime_store
            .open_bot_quota_pauses()
            .await?
            .into_iter()
            .map(|pause| pause.assignment_id)
            .collect();
        let projects: HashMap<String, String> = self
            .runtime_store
            .list_projects()
            .await?
            .into_iter()
            .map(|project| (project.id, project.name))
            .collect();
        let mut agents = Vec::new();
        for item in settled_terminals(&rows) {
            if !self.terminal_is_idle(item, &paused) {
                continue;
            }
            let project = projects
                .get(&item.project_id)
                .filter(|name| !name.trim().is_empty())
                .cloned()
                .unwrap_or_else(|| item.project_id.clone());
            agents.push(NamedAgent {
                name: agent_name(item),
                agent_type: item.agent_type.clone(),
                project,
                workspace: item.workspace_name.clone(),
            });
        }
        Ok(agents)
    }

    fn terminal_is_idle(&self, item: &BotAssignment, paused: &HashSet<String>) -> bool {
        let Some(session_id) = item.session_id.as_deref() else {
            return false;
        };
        let Some(instance) = item.session_instance else {
            return false;
        };
        let Some(session) = self.sessions.get(session_id) else {
            return false;
        };
        let presence = self.agent_presence.get(session_id);
        signals_are_idle(IdleSignals {
            running: session.running(),
            same_instance: session.instance_id() == instance,
            presence_done: presence.is_some_and(|entry| entry.state == AgentPresenceState::Done),
            interrupted: presence.is_some_and(|entry| entry.interrupted == Some(true)),
            asks_user: self.agent_presence.asks_the_user(session_id),
            quota_menu: self.session_has_quota_menu(session_id),
            quota_pause: paused.contains(&item.id),
        })
    }

    async fn idle_clock(&self, bot_id: &str) -> Result<Option<DateTime<Utc>>> {
        let Some(raw) = self.runtime_store.get_metadata(CLOCK_KEY).await? else {
            return Ok(None);
        };
        if raw.is_empty() {
            return Ok(None);
        }
        let Ok(clock) = serde_json::from_str::<Clock>(&raw) else {
            return Ok(None);
        };
        if clock.bot_id != bot_id {
            return Ok(None);
        }
        Ok(Some(clock.last_sent))
    }

    async fn remember_idle_clock(&self, bot_id: &str, sent: DateTime<Utc>) -> Result<()> {
        let clock = Clock {
            bot_id: bot_id.to_owned(),
            last_sent: sent,
        };
        self.runtime_store
            .set_metadata(CLOCK_KEY, &serde_json::to_string(&clock)?)
            .await
    }

    async fn stop_idle_dispatch(&self, bot_id: Option<&str>) -> Result<()> {
        self.runtime_store
            .consume_queued_bot_reminders(BotReminderKind::IdleDispatch, bot_id)
            .await?;
        let stored = self.runtime_store.get_metadata(CLOCK_KEY).await?;
        if stored.is_some_and(|raw| !raw.is_empty()) {
            self.runtime_store.set_metadata(CLOCK_KEY, "").await?;
        }
        Ok(())
    }
}

#[cfg(test)]
#[path = "idle_dispatch_reminder_tests.rs"]
mod idle_dispatch_reminder_tests;
