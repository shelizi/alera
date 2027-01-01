//! Tells what the user did in a Terminal from what Alera or an Agent did. Only
//! keys of a window that shows the Terminal count, and a Hook has to follow
//! them. Without both, nothing is claimed.
use super::bot_worker_tracking::WorkerStatus;
use super::ServerActor;
use crate::terminal_host::orchestration::agent_presence::AgentPresenceState;
use anyhow::Result;
use chrono::{DateTime, Utc};
use std::collections::HashMap;
use std::time::{Duration, Instant};

/// A message typed while the Agent works is read when it gets there.
const READ_WITHIN: Duration = Duration::from_secs(30 * 60);

#[derive(Default)]
pub(super) struct TerminalTyping {
    /// When the user submitted something to an Agent that was not asking.
    submitted: HashMap<String, Instant>,
    /// When they pressed a key that answers what its screen asked.
    answered: HashMap<String, Instant>,
}

/// Enter, a number or a letter of a choice, or Escape alone. Arrows, focus
/// reports and other sequences answer nothing.
fn answers(bytes: &[u8]) -> bool {
    matches!(bytes, [b'\r' | 0x1b | b'1'..=b'9' | b'y' | b'n' | b'a'])
}

impl TerminalTyping {
    pub(super) fn note(&mut self, session: &str, bytes: &[u8], enter_follows: bool, asks: bool) {
        let pasted = bytes.windows(6).any(|part| part == b"\x1b[200~");
        let entered = enter_follows || (!pasted && bytes.contains(&b'\r'));
        let keys = if asks {
            (entered || answers(bytes)).then_some(&mut self.answered)
        } else {
            entered.then_some(&mut self.submitted)
        };
        if let Some(keys) = keys {
            keys.insert(session.to_owned(), Instant::now());
        }
    }

    /// Whether keys of the user are behind a prompt that a Hook reports. Each
    /// is used once. A screen can be taken for one that asks while it waits for
    /// a message, so an answer counts here too.
    fn take_submitted(&mut self, session: &str) -> bool {
        let submitted = self.submitted.remove(session);
        let answered = self.answered.remove(session);
        [submitted, answered]
            .into_iter()
            .flatten()
            .any(|at| at.elapsed() < READ_WITHIN)
    }

    fn take_answered(&mut self, session: &str) -> bool {
        let at = self.answered.remove(session);
        at.is_some_and(|at| at.elapsed() < READ_WITHIN)
    }

    pub(super) fn of_status(&mut self, status: &WorkerStatus<'_>) -> Option<TerminalInput> {
        if status.beside {
            return None;
        }
        let session = status.session;
        let conversation = status.conversation.map(str::to_owned);
        if let Some(prompt) = status.prompt.map(str::trim) {
            // Claude Code writes these itself.
            if prompt.starts_with("<task-notification>") {
                return None;
            }
            // A command changes the Agent, not its work.
            let typed = self.take_submitted(session) && !prompt.starts_with('/');
            return typed.then(|| TerminalInput {
                words: Some(prompt.to_owned()),
                conversation,
            });
        }
        let went_on = matches!(
            status.state,
            AgentPresenceState::Working | AgentPresenceState::Done
        );
        (went_on && self.take_answered(session)).then_some(TerminalInput {
            words: None,
            conversation,
        })
    }
}

pub(super) struct TerminalInput {
    /// What the user typed. None for an answer to the screen of the Agent.
    pub words: Option<String>,
    conversation: Option<String>,
}

impl ServerActor {
    /// Before the status moves the work on: whether Alera sent these words.
    /// Work that begins with them has them as its task, so asking later would
    /// always say yes.
    pub(super) async fn only_typed(
        &self,
        session: &str,
        typed: Option<TerminalInput>,
    ) -> Result<Option<TerminalInput>> {
        let Some(typed) = typed else {
            return Ok(None);
        };
        let Some(item) = self.bot_worker(session).await? else {
            return Ok(None);
        };
        // Another conversation in the same Terminal is not this work.
        if matches!((&item.conversation_id, &typed.conversation), (Some(a), Some(b)) if a != b) {
            return Ok(None);
        }
        if let Some(words) = &typed.words {
            let told = self.runtime_store.was_told_through_alera(&item.id, words);
            if told.await? {
                return Ok(None);
            }
        }
        Ok(Some(typed))
    }

    pub(super) async fn record_terminal_input(
        &self,
        session: &str,
        typed: TerminalInput,
        now: DateTime<Utc>,
    ) -> Result<()> {
        let Some(item) = self.bot_worker(session).await? else {
            return Ok(());
        };
        match typed.words {
            Some(words) => {
                let store = &self.runtime_store;
                store.record_typed_words(&item.id, &words, now).await?;
            }
            None => {
                self.runtime_store
                    .record_terminal_answer(&item, now)
                    .await?
            }
        }
        self.notice_bot_work(&item.bot_id);
        self.notice_room(Some(&item.project_id));
        Ok(())
    }
}

#[cfg(test)]
#[path = "terminal_typing_tests.rs"]
mod terminal_typing_tests;
