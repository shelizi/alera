//! Messages for an Agent that is still working. The program of the vendor
//! takes them at once and decides itself when it reads them: within the running
//! turn, or as the next one. ACP has no such thing, so for other Agents it
//! depends on what they announce (`management_acp_transport::steering`).
use super::{about_project::{words, AboutProject}, attachments::{listed, Attachment}, json, state, Command, ManagementAgent, ManagerError, Phase, State};
use alera_core::management_acp::{ManagementConnection, MAX_PROMPT_BYTES};
use serde::{Deserialize, Serialize};
use serde_json::Value;

const MAX_WAITING: usize = 8;

/// A message the program has, or is about to get, but did not read yet.
#[derive(Clone, Serialize, Deserialize)]
pub(super) struct Waiting {
    turn: String,
    text: String,
    /// Of the group chat. Empty for what the user wrote in this chat itself.
    pub(super) message: String,
    #[serde(default)]
    files: Value,
    #[serde(default)]
    project: Value,
}

impl Waiting {
    fn event(&self, turn: Option<&str>) -> Value {
        let mut event = json!({"kind":"userPrompt","turnId":turn,"text":self.text});
        if !self.message.is_empty() {
            event["origin"] = json!("room");
            event["message"] = json!(self.message);
        }
        if self.files.is_array() {
            event["attachments"] = self.files.clone();
        }
        if self.project.is_object() {
            event["project"] = self.project.clone();
        }
        event
    }
}

impl State {
    /// Why a message has to wait, when it does not start a turn of its own.
    fn takes_none(&self) -> Option<&'static str> {
        if self.takes_more() || self.phase == Phase::Ready {
            None
        } else if !self.joins(false) {
            Some("This Agent takes no message while it works. It is sent when the turn is done.")
        } else if self.alone {
            Some("The Agent runs a command. The message is sent when that is done.")
        } else if self.waiting.len() >= MAX_WAITING {
            Some("The Agent has not read the messages before this one yet.")
        } else if !self.joins(!self.pending.is_empty()) {
            Some("The Agent waits for an answer. The message is sent after that.")
        } else {
            None
        }
    }

    fn joins(&self, asking: bool) -> bool {
        self.connection == Some(ManagementConnection::Native) || self.steering.takes(asking)
    }

    /// What the user wrote in this chat and the Agent has not read yet.
    pub(super) fn unread(&self) -> Vec<Value> {
        let own = self.waiting.iter().filter(|waiting| waiting.message.is_empty());
        own.map(|waiting| {
            json!({"id":waiting.turn,"text":waiting.text,"attachments":waiting.files,
                "project":waiting.project})
        })
            .collect()
    }

    pub(super) fn takes_more(&self) -> bool {
        self.joins(!self.pending.is_empty())
            && matches!(self.phase, Phase::Queued | Phase::Running)
            && self.turn.is_some()
            && !self.alone
            && self.waiting.len() < MAX_WAITING
    }

    pub(super) fn follow_words(&mut self, event: &Value) {
        const MAX_WORDS: usize = 64 * 1024;
        if event["kind"] == "userPrompt" {
            self.reads = Some(event.clone());
            if event["joined"] != true {
                self.began = Some(event.clone());
            }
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
            self.end_reply(false, false);
            self.take_guess();
            let mut event = read.event(self.turn.as_deref());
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
        self.push(next.event(Some(&next.turn)));
        self.forget_suggestion();
        self.turn = Some(next.turn);
        self.answers = Some(next.message).filter(|message| !message.is_empty());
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

    pub(crate) fn takes_none(&self, id: &str) -> Option<&'static str> {
        state(&self.named.get(id)?.shared).takes_none()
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

    /// The message that began the turn it works on.
    pub(crate) fn began(&self, id: &str) -> Option<Value> {
        let run = state(&self.named.get(id)?.shared);
        run.began.clone().filter(|_| run.turn.is_some())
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
            self.prompt_from(generation, text, attached, origin, Some(message), None)?;
            state(&run.shared).alone = command;
            return Ok(());
        }
        // Among other messages the program would not see that it is a command.
        if command {
            return Err(ManagerError::State);
        }
        self.join(generation, text, attached, message, None).map(|_| ())
    }

    /// Hands over what the user wrote in this chat although the Agent works.
    pub(crate) fn tell_meanwhile(
        &self,
        generation: &str,
        text: String,
        attached: Vec<Attachment>,
        project: Option<AboutProject>,
    ) -> Result<Value, ManagerError> {
        let id = self.join(generation, text, attached, "", project)?;
        Ok(json!({"accepted":true,"waitingId":id}))
    }

    fn join(
        &self,
        generation: &str,
        text: String,
        attached: Vec<Attachment>,
        message: &str,
        project: Option<AboutProject>,
    ) -> Result<String, ManagerError> {
        let run = self.exact(generation)?;
        if text.trim().is_empty() && attached.is_empty() || text.len() > MAX_PROMPT_BYTES {
            return Err(ManagerError::Input);
        }
        let mut s = state(&run.shared);
        if !s.takes_more() {
            return Err(ManagerError::State);
        }
        run.commands
            .try_send(Command::Join {
                text: words(&text, project.as_ref()),
                attached: attached.clone(),
            })
            .map_err(|_| ManagerError::Queue)?;
        // In the order of the commands, which is that of the program.
        let turn = uuid::Uuid::new_v4().to_string();
        s.waiting.push_back(Waiting {
            turn: turn.clone(),
            text,
            message: message.to_owned(),
            files: match attached.is_empty() {
                true => Value::Null,
                false => listed(&attached),
            },
            project: project.map_or(Value::Null, |project| project.event()),
        });
        Ok(turn)
    }
}
