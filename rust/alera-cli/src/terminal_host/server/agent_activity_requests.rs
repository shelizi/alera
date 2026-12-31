//! The activity feed: the last finished turn of every Agent, whoever started
//! it. An app adds what the Agents do right now from their presence.
use super::ServerActor;
use crate::terminal_host::host_error::{HostError, HostResult};
use crate::terminal_host::orchestration::agent_presence::{AgentPresence, AgentPresenceState};
use crate::terminal_host::protocol::event;
use alera_core::runtime::{AgentActivityMark, FinishedAgentTurn};
use serde::Deserialize;
use serde_json::{json, Value};

const MAX_PREVIEW_CHARS: usize = 200;
const MAX_MARKED: usize = 1000;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Marked {
    items: Vec<Turn>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Turn {
    tab_id: String,
    finished_at: i64,
}

/// One line, because a list shows no more.
fn preview(presence: &AgentPresence) -> String {
    let text = presence
        .last_assistant_message
        .as_deref()
        .filter(|text| !text.trim().is_empty())
        .unwrap_or(&presence.prompt);
    let text = alera_core::chat_card::words(text);
    let mut line = String::new();
    let mut left = MAX_PREVIEW_CHARS;
    for word in text.split_whitespace() {
        let space = usize::from(!line.is_empty());
        if left <= space {
            break;
        }
        if space == 1 {
            line.push(' ');
        }
        left -= space;
        let taken: String = word.chars().take(left).collect();
        left -= taken.chars().count();
        line.push_str(&taken);
    }
    line
}

/// What the feed keeps of a presence, or nothing while the turn goes on.
pub(super) fn finished_turn(presence: &AgentPresence) -> Option<(i64, bool, String)> {
    (presence.state == AgentPresenceState::Done).then(|| {
        (
            presence.state_started_at.timestamp_micros(),
            presence.interrupted == Some(true),
            preview(presence),
        )
    })
}

impl ServerActor {
    /// Hooks arrive far more often than turns end, so the caller passes only
    /// a turn that differs from the presence before it. A failure never
    /// affects the status of the Agent.
    pub(super) async fn record_agent_activity(
        &self,
        handle: &str,
        agent_type: &str,
        (finished_at, interrupted, preview): (i64, bool, String),
    ) {
        let Some(session) = self.sessions.get(handle) else {
            return;
        };
        let turn = FinishedAgentTurn {
            tab_id: session.tab_id.clone(),
            session_id: handle.to_owned(),
            agent_type: agent_type.to_owned(),
            finished_at,
            interrupted,
            preview,
        };
        match self.runtime_store.record_finished_agent_turn(&turn).await {
            Ok(true) => self.notice_agent_activity(&[turn.tab_id]),
            Ok(false) => {}
            Err(error) => tracing::warn!(%error, "A finished Agent turn was not recorded"),
        }
    }

    /// The next Host reads from this whether the finished turn is the last one.
    pub(super) async fn note_agent_turn(&self, handle: &str, open: bool) {
        let Some(session) = self.sessions.get(handle) else {
            return;
        };
        let store = &self.runtime_store;
        if let Err(error) = store.mark_agent_turn_open(&session.tab_id, handle, open).await {
            tracing::warn!(%error, "The turn of an Agent was not recorded");
        }
    }

    fn notice_agent_activity(&self, tabs: &[String]) {
        let changed = event("agentActivityChanged", json!({"tabIds":tabs}));
        self.broadcast_authenticated_local(changed.clone());
        self.broadcast_authenticated_mobile(changed);
    }

    pub(super) async fn agent_activity_request(
        &self,
        client_id: u64,
        method: &str,
        payload: &Value,
    ) -> HostResult<Value> {
        self.require_auth(client_id)?;
        let failed = |error: anyhow::Error| HostError::state(error.to_string());
        let mark = match method {
            "agentActivity.list" => {
                let items = self.runtime_store.agent_activity().await.map_err(failed)?;
                return Ok(json!({"items":items}));
            }
            "agentActivity.markRead" => AgentActivityMark::Read,
            "agentActivity.markUnread" => AgentActivityMark::Unread,
            "agentActivity.clear" => AgentActivityMark::Cleared,
            _ => return Err(HostError::format("Unknown agent activity request.")),
        };
        let request: Marked = serde_json::from_value(payload.clone())
            .map_err(|_| HostError::format("Invalid agent activity request field."))?;
        if request.items.len() > MAX_MARKED {
            return Err(HostError::format("Too many agent activity items."));
        }
        let turns: Vec<_> = request
            .items
            .into_iter()
            .map(|turn| (turn.tab_id, turn.finished_at))
            .collect();
        let changed = self
            .runtime_store
            .mark_agent_activity(mark, &turns)
            .await
            .map_err(failed)?;
        if !changed.is_empty() {
            self.notice_agent_activity(&changed);
        }
        Ok(json!({"changed":changed.len()}))
    }
}

#[cfg(test)]
#[path = "agent_activity_requests_tests.rs"]
mod agent_activity_requests_tests;
