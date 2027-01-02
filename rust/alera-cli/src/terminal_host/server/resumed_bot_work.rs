//! Gives work back to an Agent whose conversation was opened again. Work is
//! bound to one Terminal process, and a resumed conversation runs in another
//! one, so without this nobody would hear when it finishes, asks or stops.
use alera_core::runtime::{BotAssignmentEvent, BotAssignmentState as State};
use anyhow::Result;
use chrono::{DateTime, Utc};

use super::{agent_title_state::AgentTitleState, ServerActor};
use crate::agent_status::AgentHookEvent;

impl ServerActor {
    /// Call when a Terminal names its conversation. Only work that came from a
    /// chat is found; an Agent the user opened and nobody follows stays private.
    /// Codex may name it only at the end of its first turn, so `mid_turn` says
    /// that there is news to tell. Returns whether work was found just now.
    pub(super) async fn take_up_bot_work(
        &mut self,
        event: &AgentHookEvent,
        conversation: &str,
        mid_turn: bool,
        now: DateTime<Utc>,
    ) -> bool {
        self.find_bot_work(event, conversation, mid_turn, now)
            .await
            .unwrap_or_else(|error| {
                tracing::warn!("the work of a resumed Agent was not found: {error}");
                false
            })
    }

    async fn find_bot_work(
        &mut self,
        event: &AgentHookEvent,
        conversation: &str,
        mid_turn: bool,
        now: DateTime<Utc>,
    ) -> Result<bool> {
        let session = event.terminal_session_id.as_str();
        let agent = event.agent_type.as_str();
        let Some(live) = self.sessions.get(session) else {
            return Ok(false);
        };
        let (workspace, tab, instance) = (
            live.workspace_id.clone(),
            live.tab_id.clone(),
            live.instance_id(),
        );
        let store = self.runtime_store.clone();
        if let Some(item) = self.bot_worker(session).await? {
            // A Terminal the Host resumed starts in the conversation it had.
            if item.conversation_id.is_none() && live.agent_identity.resumed.is_some() {
                store.bind_bot_assignment(&item.id, conversation).await?;
            }
            return Ok(false);
        }
        let Some(native) = self
            .native_conversation(session, agent, conversation)
            .await?
        else {
            return Ok(false);
        };
        let mut found = store
            .bot_assignment_of_conversation(agent, conversation, &native)
            .await?;
        if found.is_none() {
            found = self.work_of_first_message(event, conversation).await?;
        }
        let Some(item) = found.filter(|item| {
            matches!(
                item.state,
                State::Reported | State::Stopped | State::Lost | State::Accepted
            ) && item.workspace_id == workspace
                && !self.has_terminal(item)
        }) else {
            return Ok(false);
        };
        let moved = store
            .move_bot_assignment(&item.id, &tab, session, instance, conversation, now)
            .await?;
        if moved {
            let handed_over = store.quota_handover_of(&item.id).await?.is_some();
            if mid_turn && item.state != State::Accepted && !handed_over {
                let event = BotAssignmentEvent::Resumed;
                store.advance_bot_assignment(&item.id, event, now).await?;
            }
            self.notice_bot_work(&item.bot_id);
            self.notice_room(Some(&item.project_id));
        }
        Ok(moved)
    }

    /// Call after the work was bound, so that a later Terminal finds it.
    pub(super) async fn keep_work_conversation(
        &self,
        session: &str,
        agent: &str,
        conversation: &str,
    ) {
        let result: Result<()> = async {
            let Some(item) = self.bot_worker(session).await? else {
                return Ok(());
            };
            // Another conversation in the same Terminal is not this work.
            if item.agent_type != agent || item.conversation_id.as_deref() != Some(conversation) {
                return Ok(());
            }
            if let Some(native) = self
                .native_conversation(session, agent, conversation)
                .await?
            {
                self.runtime_store
                    .keep_native_conversation(&item.id, &native)
                    .await?;
            }
            Ok(())
        }
        .await;
        if let Err(error) = result {
            tracing::warn!("the conversation of a worker was not kept: {error}");
        }
    }

    pub(super) async fn native_conversation(
        &self,
        session: &str,
        agent: &str,
        conversation: &str,
    ) -> Result<Option<String>> {
        let Some(live) = self.sessions.get(session) else {
            return Ok(None);
        };
        let tab = self.runtime_store.find_workspace_tab(&live.tab_id).await?;
        Ok(tab
            .and_then(|tab| AgentTitleState::read(&tab))
            .filter(|state| {
                state.agent.as_deref() == Some(agent) && state.conversation_id == conversation
            })
            .and_then(|state| state.native_id)
            .filter(|native| !native.is_empty()))
    }
}
