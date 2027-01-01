//! Tells what the user did in a Terminal from what Alera or an Agent did. Keys
//! count only from a window that shows the Terminal, and a Hook has to follow
//! them.
//!
//! A paired device (phone or web) is taken for the user, because the Host gives
//! that kind to a connection itself. Every program on this computer signs in
//! with the same token and names its own kind, so a local connection counts
//! only when the Host found a desktop app behind it (`desktop_peer.rs`, Windows
//! only). That raises the bar and proves nothing. Other local apps are input of
//! unknown source, which is never words of the user.
use super::bot_worker_tracking::WorkerStatus;
use super::{ClientKind, ServerActor};
use crate::terminal_host::orchestration::agent_presence::AgentPresenceState;
use anyhow::Result;
use chrono::{DateTime, Utc};
use std::collections::{HashMap, HashSet};
use std::time::{Duration, Instant};

/// A message typed while the Agent works is read when it gets there.
const READ_WITHIN: Duration = Duration::from_secs(30 * 60);

/// Who sent keys to a Terminal.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum KeySource {
    /// A paired phone or browser that shows the Terminal.
    Device,
    /// A window of a desktop app of Alera, as far as the Host can tell.
    Desktop,
    /// A local window that calls itself an app.
    Unconfirmed,
    /// A command line, or anything that does not show the Terminal.
    Program,
}

#[derive(Default)]
pub(super) struct TerminalTyping {
    /// The local connections that come from a desktop app.
    pub(super) desktops: HashSet<u64>,
    /// When something was submitted to an Agent that was not asking.
    submitted: HashMap<String, Keys>,
    /// When a key was pressed that answers what its screen asked.
    answered: HashMap<String, Keys>,
}

#[derive(Clone, Copy)]
struct Keys {
    at: Instant,
    source: KeySource,
}

/// Enter, a number or a letter of a choice, or Escape alone. Arrows, focus
/// reports and other sequences answer nothing.
fn answers(bytes: &[u8]) -> bool {
    matches!(bytes, [b'\r' | 0x1b | b'1'..=b'9' | b'y' | b'n' | b'a'])
}

/// Whether these bytes send something off, or answer a screen that asks.
pub(super) fn submits(bytes: &[u8], enter_follows: bool, asks: bool) -> bool {
    let pasted = bytes.windows(6).any(|part| part == b"\x1b[200~");
    let entered = enter_follows || (!pasted && bytes.contains(&b'\r'));
    entered || (asks && answers(bytes))
}

impl TerminalTyping {
    /// Only for keys that `submits`.
    pub(super) fn note(&mut self, session: &str, asks: bool, source: KeySource) {
        if source == KeySource::Program {
            return;
        }
        let keys = match asks {
            true => &mut self.answered,
            false => &mut self.submitted,
        };
        let at = Instant::now();
        keys.insert(session.to_owned(), Keys { at, source });
    }

    /// Whose keys are behind a prompt that a Hook reports. Each is used once.
    /// A screen can be taken for one that asks while it waits for a message, so
    /// an answer counts here too.
    fn take_submitted(&mut self, session: &str) -> Option<KeySource> {
        let submitted = self.submitted.remove(session);
        let answered = self.answered.remove(session);
        [submitted, answered]
            .into_iter()
            .flatten()
            .filter(|keys| keys.at.elapsed() < READ_WITHIN)
            .max_by_key(|keys| keys.at)
            .map(|keys| keys.source)
    }

    fn take_answered(&mut self, session: &str) -> Option<KeySource> {
        let keys = self.answered.remove(session)?;
        (keys.at.elapsed() < READ_WITHIN).then_some(keys.source)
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
            let source = self.take_submitted(session)?;
            return (!prompt.starts_with('/')).then(|| TerminalInput {
                words: Some(prompt.to_owned()),
                source,
                conversation,
            });
        }
        let went_on = matches!(
            status.state,
            AgentPresenceState::Working | AgentPresenceState::Done
        );
        if !went_on {
            return None;
        }
        self.take_answered(session).map(|source| TerminalInput {
            words: None,
            source,
            conversation,
        })
    }
}

pub(super) struct TerminalInput {
    /// What was typed. None for an answer to the screen of the Agent.
    pub words: Option<String>,
    pub source: KeySource,
    conversation: Option<String>,
}

impl ServerActor {
    pub(super) fn key_source(&self, client_id: u64, session: &str) -> KeySource {
        use super::client_delivery::LocalClientRole;
        let shows = self
            .sessions
            .get(session)
            .is_some_and(|live| live.clients.contains(&client_id));
        match self.clients.get(&client_id).filter(|_| shows) {
            Some(client) if client.kind == ClientKind::Mobile => KeySource::Device,
            Some(_) if self.rooms.typed.desktops.contains(&client_id) => KeySource::Desktop,
            Some(client) if client.local_role == LocalClientRole::App => KeySource::Unconfirmed,
            _ => KeySource::Program,
        }
    }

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
        // Alera or a program typed since, so the prompt may be theirs.
        if self
            .sessions
            .get(session)
            .is_some_and(|live| live.other_input)
        {
            return Ok(None);
        }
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
        let store = &self.runtime_store;
        match (typed.source, typed.words) {
            (KeySource::Device | KeySource::Desktop, Some(words)) => {
                store.record_typed_words(&item.id, &words, now).await?;
            }
            (KeySource::Device | KeySource::Desktop, None) => {
                store.record_terminal_answer(&item, now).await?
            }
            _ => store.record_unconfirmed_input(&item, now).await?,
        }
        self.notice_bot_work(&item.bot_id);
        self.notice_room(Some(&item.project_id));
        Ok(())
    }
}

#[cfg(test)]
#[path = "terminal_typing_tests.rs"]
mod terminal_typing_tests;
