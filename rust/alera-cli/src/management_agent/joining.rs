//! Messages for an Agent that is still working. The program of the vendor
//! takes them at once and decides itself when it reads them: within the running
//! turn, or as the next one. ACP has no such thing, so other Agents wait.
use super::{attachments::Attachment, json, state, Command, ManagementAgent, ManagerError, Phase, State};
use alera_core::management_acp::{ManagementConnection, MAX_PROMPT_BYTES};
use serde::{Deserialize, Serialize};
use serde_json::Value;

const MAX_WAITING: usize = 8;

/// A message the program has, or is about to get, but did not read yet.
#[derive(Clone, Serialize, Deserialize)]
pub(super) struct Waiting {
    turn: String,
    text: String,
    pub(super) message: String,
}

fn event(turn: Option<&str>, text: &str, message: &str) -> Value {
    json!({"kind":"userPrompt","turnId":turn,"text":text,"origin":"room","message":message})
}

impl State {
    fn takes_more(&self) -> bool {
        self.connection == Some(ManagementConnection::Native)
            && matches!(self.phase, Phase::Queued | Phase::Running)
            && self.turn.is_some()
            && !self.alone
            && self.waiting.len() < MAX_WAITING
    }

    pub(super) fn follow_words(&mut self, event: &Value) {
        const MAX_WORDS: usize = 64 * 1024;
        if event["kind"] == "userPrompt" {
            self.reads = Some(event.clone());
            self.words.clear();
            self.tool = None;
        }
        let update = &event["update"];
        match update["sessionUpdate"].as_str() {
            Some("tool_call") => {
                self.words.clear();
                self.tool = update["title"].as_str().map(str::to_owned);
            }
            Some("agent_message_chunk") if self.words.len() < MAX_WORDS => {
                self.tool = None;
                self.words
                    .push_str(update["content"]["text"].as_str().unwrap_or_default());
            }
            _ => {}
        }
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
        self.alone = false;
        if self.phase != Phase::Ready {
            return;
        }
        let Some(next) = self.waiting.pop_front() else {
            return;
        };
        self.push(event(Some(&next.turn), &next.text, &next.message));
        self.forget_suggestion();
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

    /// What the Agent offers, once it said so. None while it does not run.
    pub(crate) fn commands(&self, id: &str) -> Option<Vec<Value>> {
        let run = state(&self.named.get(id)?.shared);
        let ready = matches!(
            run.phase,
            Phase::Ready | Phase::Queued | Phase::Running | Phase::Cancelling
        );
        run.offered().filter(|_| ready)
    }

    #[cfg(test)]
    pub(crate) fn test_commands(&self, generation: &str, names: &[&str]) {
        let names: Vec<_> = names.iter().map(|name| json!({"name":name})).collect();
        let update =
            json!({"sessionUpdate":"available_commands_update","availableCommands":names});
        let run = self.exact(generation).unwrap();
        assert!(state(&run.shared).digest(update, false).is_none());
    }

    /// The message of the group chat that began the current turn.
    pub(crate) fn answers(&self, id: &str) -> Option<String> {
        let run = self.named.get(id)?;
        let answers = state(&run.shared).answers.clone();
        answers
    }

    /// Whether a turn that Alera began was running and ends now.
    pub(crate) fn stop_answer(&self, id: &str) -> bool {
        // The user began a turn that has no origin.
        let ours = self.reads(id).is_some_and(|read| read["origin"].is_string());
        let Some(run) = self.named.get(id).filter(|_| ours) else {
            return false;
        };
        let (generation, turn) = {
            let run = state(&run.shared);
            (run.generation.clone(), run.turn.clone())
        };
        turn.is_some_and(|turn| self.cancel(&generation, &turn).is_ok())
    }

    /// What it says and does right now in a turn that Alera began.
    pub(crate) fn live_words(&self, id: &str) -> Option<(String, Option<String>)> {
        self.reads(id)?["origin"].as_str()?;
        let run = state(&self.named.get(id)?.shared);
        Some((run.words.clone(), run.tool.clone()))
    }

    /// The message the Agent read last, while it works on it.
    pub(crate) fn reads(&self, id: &str) -> Option<Value> {
        let run = self.named.get(id)?;
        let run = state(&run.shared);
        let reads = run.reads.clone();
        reads.filter(|_| run.turn.is_some())
    }

    /// Sends a message of the group chat, also to an Agent that is working when
    /// `takes_more` allows it.
    pub(crate) fn tell_from_room(
        &self,
        generation: &str,
        text: String,
        attached: Vec<Attachment>,
        command: bool,
        message: &str,
    ) -> Result<(), ManagerError> {
        let run = self.exact(generation)?;
        if !state(&run.shared).takes_more() {
            let origin = Some("room");
            self.prompt_from(generation, text, attached, origin, Some(message))?;
            state(&run.shared).alone = command;
            return Ok(());
        }
        // The program takes only words while it works.
        if command || !attached.is_empty() {
            return Err(ManagerError::State);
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
