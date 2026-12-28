//! Finds work from before Alera kept the conversation of a worker. The only
//! trace is its task, which is the first message of that conversation. Anything
//! less than one exact match is left alone.
use alera_core::runtime::BotAssignment;
use anyhow::Result;
use chrono::{DateTime, Duration, Utc};

use super::agent_history_transcript::Message;
use super::ServerActor;
use crate::agent_status::AgentHookEvent;

/// What Alera has put behind a task when it started a worker.
const NOTE: &str = "\n\n[Alera] ";
/// From the record of the work to the first message of its Agent.
const STARTS_WITHIN: Duration = Duration::minutes(10);

fn plain(text: &str) -> String {
    text.replace("\r\n", "\n").trim().to_owned()
}

/// Whether this is how the conversation of `work` began.
fn began(work: &BotAssignment, first: &str, at: DateTime<Utc>) -> bool {
    let task = plain(&work.task);
    let same = first
        .strip_prefix(task.as_str())
        .is_some_and(|rest| rest.is_empty() || rest.starts_with(NOTE));
    let since = at - work.created_at;
    !task.is_empty() && same && since >= Duration::zero() && since <= STARTS_WITHIN
}

fn only_match(work: Vec<BotAssignment>, first: &Message) -> Option<BotAssignment> {
    let at = first.timestamp.as_deref()?.parse::<DateTime<Utc>>().ok()?;
    let text = plain(&first.text);
    let mut found = work.into_iter().filter(|item| began(item, &text, at));
    let one = found.next()?;
    found.next().is_none().then_some(one)
}

impl ServerActor {
    pub(super) async fn work_of_first_message(
        &mut self,
        event: &AgentHookEvent,
        conversation: &str,
    ) -> Result<Option<BotAssignment>> {
        let work = self
            .runtime_store
            .work_without_conversation(&event.agent_type, &event.workspace_id)
            .await?;
        // A conversation begins only once, so it is read only once.
        if work.is_empty() || self.rooms.read_beginnings.contains(conversation) {
            return Ok(None);
        }
        let first =
            super::agent_context_transcript::first_message(&self.runtime_store, event).await;
        let Some(first) = first else {
            return Ok(None);
        };
        self.rooms.read_beginnings.insert(conversation.to_owned());
        Ok(only_match(work, &first))
    }
}
