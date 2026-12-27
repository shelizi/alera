//! Messages for an Agent that is still working. The program of the vendor
//! takes them at once and decides itself when it reads them: within the running
//! turn, or as the next one. ACP has no such thing, so other Agents wait.
use super::{json, state, Command, ManagementAgent, ManagerError, Phase, State};
use alera_core::management_acp::{ManagementConnection, MAX_PROMPT_BYTES};
use serde_json::Value;

const MAX_WAITING: usize = 8;

/// A message the program has, or is about to get, but did not read yet.
pub(super) struct Waiting {
    turn: String,
    text: String,
    message: String,
}

fn event(turn: Option<&str>, text: &str, message: &str) -> Value {
    json!({"kind":"userPrompt","turnId":turn,"text":text,"origin":"room","message":message})
}

impl State {
    fn takes_more(&self) -> bool {
        self.connection == Some(ManagementConnection::Native)
            && matches!(self.phase, Phase::Queued | Phase::Running)
            && self.turn.is_some()
            && self.waiting.len() < MAX_WAITING
    }

    /// The program read a waiting message without ending its turn.
    pub(super) fn joined(&mut self, at: usize) {
        if let Some(read) = self.waiting.remove(at) {
            let mut event = event(self.turn.as_deref(), &read.text, &read.message);
            event["joined"] = json!(true);
            self.push(event);
        }
    }

    /// Goes on with the oldest message that still waits. Call after a turn
    /// ended, in the same step, so nothing else can start in between.
    pub(super) fn next_turn(&mut self) {
        self.answers = None;
        if self.phase != Phase::Ready {
            return;
        }
        let Some(next) = self.waiting.pop_front() else {
            return;
        };
        self.push(event(Some(&next.turn), &next.text, &next.message));
        self.turn = Some(next.turn);
        self.answers = Some(next.message);
        self.turn_started = Some(tokio::time::Instant::now());
        self.phase = Phase::Running;
    }
}

impl ManagementAgent {
    #[cfg(test)]
    pub(crate) fn test_connect_native(&self, generation: &str) {
        let run = self.exact(generation).unwrap();
        state(&run.shared).connection = Some(ManagementConnection::Native);
    }

    /// The Agent reads the oldest waiting message in its running turn.
    #[cfg(test)]
    pub(crate) fn test_join(&self, generation: &str) {
        state(&self.exact(generation).unwrap().shared).joined(0);
    }

    #[cfg(test)]
    pub(crate) fn test_finish(&self, generation: &str) {
        let mut s = state(&self.exact(generation).unwrap().shared);
        s.finish_turn();
        s.next_turn();
    }

    pub(crate) fn takes_more(&self, id: &str) -> bool {
        self.named
            .get(id)
            .is_some_and(|run| state(&run.shared).takes_more())
    }

    /// The message of the group chat that began the current turn.
    pub(crate) fn answers(&self, id: &str) -> Option<String> {
        let run = self.named.get(id)?;
        let answers = state(&run.shared).answers.clone();
        answers
    }

    /// Sends a message of the group chat, also to an Agent that is working when
    /// `takes_more` allows it.
    pub(crate) fn tell_from_room(
        &self,
        generation: &str,
        text: String,
        message: &str,
    ) -> Result<(), ManagerError> {
        let run = self.exact(generation)?;
        if !state(&run.shared).takes_more() {
            let origin = Some("room");
            return self
                .prompt_from(generation, text, Vec::new(), origin, Some(message))
                .map(|_| ());
        }
        if text.trim().is_empty() || text.len() > MAX_PROMPT_BYTES {
            return Err(ManagerError::Input);
        }
        let mut s = state(&run.shared);
        if !s.takes_more() {
            return Err(ManagerError::State);
        }
        run.commands
            .try_send(Command::Join { text: text.clone() })
            .map_err(|_| ManagerError::Queue)?;
        // In the order of the commands, which is that of the program.
        s.waiting.push_back(Waiting {
            turn: uuid::Uuid::new_v4().to_string(),
            text,
            message: message.to_owned(),
        });
        Ok(())
    }
}
