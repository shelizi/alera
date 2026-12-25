//! Follows the workers of Bots through the status their Agents already report.
//! A failure here is only logged: it must never affect Agent status, titles or
//! notifications.
use super::{ServerActor, ServerCommand};
use crate::terminal_host::orchestration::agent_presence::AgentPresenceState;
use alera_core::runtime::{BotAssignment, BotAssignmentEvent, BotAssignmentState};
use anyhow::Result;
use chrono::{DateTime, Utc};
use std::time::Duration;

/// Many approvals are answered within seconds, and each notice costs a turn.
const ASK_AFTER: Duration = Duration::from_secs(60);

/// One status an Agent reported from its own Terminal.
pub(super) struct WorkerStatus<'a> {
    pub session: &'a str,
    pub conversation: Option<&'a str>,
    pub state: AgentPresenceState,
    pub interrupted: bool,
    /// Whether the Agent was busy before this status. Some Agents report that
    /// they are idle before they have received their task.
    pub was_busy: bool,
    pub report: Option<String>,
}

impl ServerActor {
    pub(super) async fn track_bot_worker(&self, status: WorkerStatus<'_>, now: DateTime<Utc>) {
        if let Err(error) = self.follow_bot_worker(status, now).await {
            tracing::warn!("the status of a worker was not recorded: {error}");
        }
    }

    pub(super) async fn bot_worker(&self, session: &str) -> Result<Option<BotAssignment>> {
        let Some(instance) = self.sessions.get(session).map(|live| live.instance_id()) else {
            return Ok(None);
        };
        self.runtime_store
            .bot_assignment_of_session(session, instance)
            .await
    }

    async fn follow_bot_worker(&self, status: WorkerStatus<'_>, now: DateTime<Utc>) -> Result<()> {
        let Some(item) = self.bot_worker(status.session).await? else {
            return Ok(());
        };
        let store = &self.runtime_store;
        match (&item.conversation_id, status.conversation) {
            // Another conversation in the same Terminal is not this work.
            (Some(known), Some(other)) if known != other => return Ok(()),
            (None, Some(new)) => store.bind_bot_assignment(&item.id, new).await?,
            _ => {}
        }
        use BotAssignmentState as State;
        let under_way = matches!(item.state, State::Running | State::NeedsInput);
        let event = match status.state {
            AgentPresenceState::Working if item.state == State::Running => {
                if item.waiting_since.is_some() {
                    store.set_bot_assignment_waiting(&item.id, None).await?;
                }
                return Ok(());
            }
            AgentPresenceState::Working => BotAssignmentEvent::Resumed,
            AgentPresenceState::Waiting | AgentPresenceState::Blocked => {
                if item.state == State::Running && item.waiting_since.is_none() {
                    store
                        .set_bot_assignment_waiting(&item.id, Some(now))
                        .await?;
                    let (inbox, id) = (self.inbox.clone(), item.id);
                    tokio::spawn(async move {
                        tokio::time::sleep(ASK_AFTER).await;
                        let _ = inbox.send(ServerCommand::BotWorkerStillWaiting(id));
                    });
                }
                return Ok(());
            }
            AgentPresenceState::Done if !under_way => return Ok(()),
            AgentPresenceState::Done if status.interrupted => BotAssignmentEvent::Stopped,
            AgentPresenceState::Done if status.was_busy || status.report.is_some() => {
                BotAssignmentEvent::Reported {
                    report: status.report,
                }
            }
            AgentPresenceState::Done => return Ok(()),
        };
        store.advance_bot_assignment(&item.id, event, now).await?;
        self.notice_bot_work(&item.bot_id);
        Ok(())
    }

    pub(super) async fn handle_bot_worker_still_waiting(&self, id: &str, now: DateTime<Utc>) {
        let result: Result<()> = async {
            let Some(item) = self.runtime_store.bot_assignment(id).await? else {
                return Ok(());
            };
            let waited = item
                .waiting_since
                .and_then(|since| (now - since).to_std().ok())
                .is_some_and(|waited| waited >= ASK_AFTER);
            // A worker that went on and asked again has a later timer.
            if item.state == BotAssignmentState::Running && waited {
                self.runtime_store
                    .advance_bot_assignment(id, BotAssignmentEvent::NeedsInput, now)
                    .await?;
                self.notice_bot_work(&item.bot_id);
            }
            Ok(())
        }
        .await;
        if let Err(error) = result {
            tracing::warn!("a waiting worker was not recorded: {error}");
        }
    }

    /// Call while the Terminal is still known, before it is removed.
    pub(super) async fn lose_bot_worker(&self, session: &str, reason: &str) {
        let result: Result<()> = async {
            let Some(item) = self.bot_worker(session).await? else {
                return Ok(());
            };
            if matches!(
                item.state,
                BotAssignmentState::Running | BotAssignmentState::NeedsInput
            ) {
                let error = format!("The Terminal closed before the Agent reported: {reason}");
                self.runtime_store
                    .advance_bot_assignment(
                        &item.id,
                        BotAssignmentEvent::Lost { error },
                        Utc::now(),
                    )
                    .await?;
                self.notice_bot_work(&item.bot_id);
            }
            Ok(())
        }
        .await;
        if let Err(error) = result {
            tracing::warn!("a closed worker was not recorded: {error}");
        }
    }
}
