//! Messages for an Agent that is still working. The program of the vendor
//! takes them at once and decides itself when it reads them: within the running
//! turn, or as the next one. ACP has no such thing, so for other Agents it
//! depends on what they announce (`management_acp_transport::steering`).
use super::{about_project::{words, AboutProject}, attachments::{listed, Attachment}, json, state, Command, ManagementAgent, ManagerError, Phase, turn_course::Start, said_at, State};
use alera_core::management_acp::{ManagementConnection, MAX_PROMPT_BYTES};
use serde::{Deserialize, Serialize};
use serde_json::Value;

const MAX_WAITING: usize = 8;
pub(super) const MAX_HELD: usize = 32;

/// A prompt queued in the Host because the conversation cannot accept it yet.
/// It has never been sent to the Agent wire, so Host restarts preserve it
/// without truncation by `open_prompts()` and `Survivor::heard()` excludes it.
#[derive(Clone, Serialize, Deserialize)]
pub(super) struct HeldPrompt {
    pub(super) turn: String,
    pub(super) text: String,
    pub(super) wire_text: String,
    #[serde(default)]
    pub(super) origin: Option<String>,
    #[serde(default)]
    pub(super) message: String,
    #[serde(default)]
    pub(super) attached: Vec<Attachment>,
    #[serde(default)]
    pub(super) files: Value,
    #[serde(default)]
    pub(super) project: Value,
    /// What a message of Alera is about.
    #[serde(default)]
    pub(super) wake: Value,
    /// When it was sent. An older Host did not keep that.
    #[serde(default)]
    pub(super) sent: Option<u64>,
}

impl HeldPrompt {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn new(
        turn: String,
        text: String,
        wire_text: String,
        origin: Option<&str>,
        message: Option<&str>,
        attached: Vec<Attachment>,
        project: Option<&AboutProject>,
        wake: Value,
    ) -> Self {
        let files = if attached.is_empty() {
            Value::Null
        } else {
            listed(&attached)
        };
        let project = project.map_or(Value::Null, AboutProject::event);
        Self {
            turn,
            text,
            wire_text,
            origin: origin.map(str::to_owned),
            message: message.unwrap_or_default().to_owned(),
            attached,
            files,
            project,
            wake,
            sent: Some(said_at::now()),
        }
    }

    fn event(&self) -> Value {
        let mut event = json!({"kind":"userPrompt","turnId":self.turn,"text":self.text});
        if let Some(origin) = &self.origin {
            event["origin"] = json!(origin);
        }
        if !self.message.is_empty() {
            event["message"] = json!(self.message);
        }
        if self.files.is_array() {
            event["attachments"] = self.files.clone();
        }
        if self.project.is_object() {
            event["project"] = self.project.clone();
        }
        if !self.wake.is_null() {
            event["wake"] = self.wake.clone();
        }
        if let Some(sent) = self.sent {
            event["at"] = json!(sent);
        }
        event
    }
}

/// A message the program has, or is about to get, but did not read yet.
#[derive(Clone, Serialize, Deserialize)]
pub(super) struct Waiting {
    pub(super) turn: String,
    text: String,
    /// Of the group chat. Empty for what the user wrote in this chat itself.
    pub(super) message: String,
    #[serde(default)]
    files: Value,
    #[serde(default)]
    project: Value,
    /// Its event, when the history has it already because a turn of the
    /// program itself came first (`own_turns`).
    #[serde(default)]
    pub(super) told: Value,
    #[serde(default)]
    pub(super) alone: bool,
    /// Stopped before the program read it. It ends as soon as its turn comes.
    #[serde(default)]
    pub(super) cancelled: bool,
    /// When it was sent. An older Host did not keep that.
    #[serde(default)]
    sent: Option<u64>,
}

impl Waiting {
    /// A message that began a turn and has to wait after all.
    pub(super) fn again(turn: String, answers: Option<String>, told: Value, alone: bool) -> Self {
        Self {
            turn,
            text: String::new(),
            message: answers.unwrap_or_default(),
            files: Value::Null,
            project: Value::Null,
            told,
            alone,
            cancelled: false,
            sent: None,
        }
    }

    fn event(&self, turn: Option<&str>) -> Value {
        if self.told.is_object() {
            let mut event = super::own_turns::resumed(&self.told);
            event["turnId"] = json!(turn);
            return event;
        }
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
        if let Some(sent) = self.sent {
            event["at"] = json!(sent);
        }
        event
    }
}

impl State {
    /// Why a message has to wait, when it does not start a turn of its own.
    pub(super) fn takes_none(&self) -> Option<&'static str> {
        if self.phase == Phase::Starting {
            Some("The Agent is still starting. The message is sent when it is ready.")
        } else if self.phase == Phase::Cancelling {
            Some("The current turn is being stopped. The message is sent once it ends.")
        } else if self.config_change_pending {
            Some("A configuration change is in progress. The message is sent once it finishes.")
        } else if !self.held.is_empty() {
            Some("Earlier messages are queued and will be sent in order first.")
        } else if self.takes_more() || self.phase == Phase::Ready {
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
        let waiting = self
            .waiting
            .iter()
            .filter(|waiting| waiting.message.is_empty() && waiting.told.is_null())
            .map(|waiting| {
                json!({"id":waiting.turn,"text":waiting.text,"attachments":waiting.files,
                    "project":waiting.project})
            });
        let held = self
            .held
            .iter()
            .filter(|held| held.message.is_empty())
            .map(|held| {
                json!({"id":held.turn,"text":held.text,"attachments":held.files,
                    "project":held.project})
            });
        waiting.chain(held).collect()
    }

    pub(super) fn takes_more(&self) -> bool {
        self.joins(!self.pending.is_empty())
            && matches!(self.phase, Phase::Queued | Phase::Running)
            && self.turn.is_some()
            && !self.alone
            && !self.config_change_pending
            && self.held.is_empty()
            && self.waiting.len() < MAX_WAITING
    }

    /// Pops and activates the next Host-queued prompt once the session is
    /// completely idle with no wire-sent steering prompts ahead of it.
    pub(super) fn take_next_held(&mut self) -> Option<HeldPrompt> {
        if self.phase != Phase::Ready
            || self.turn.is_some()
            || !self.waiting.is_empty()
            || self.config_change_pending
            || !self.pending.is_empty()
        {
            return None;
        }
        let next = self.held.pop_front()?;
        let message = Some(next.message.clone());
        self.start_turn(Start::Asked, next.turn.clone(), message, next.event());
        Some(next)
    }

    pub(super) fn follow_words(&mut self, event: &Value) {
        const MAX_WORDS: usize = 64 * 1024;
        if event["kind"] == "userPrompt" || event["kind"] == super::own_turns::RESUMED {
            self.reads = Some(event.clone());
            if event["joined"] != true {
                self.began = Some(event.clone());
            }
            self.background.told(event);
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
            if read.cancelled {
                self.stop_what_began();
            }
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
        let event = next.event(Some(&next.turn));
        let start = Start::Waited { alone: next.alone };
        self.start_turn(start, next.turn, Some(next.message), event);
        if next.cancelled {
            self.stop_what_began();
        }
    }

    fn stop_what_began(&mut self) {
        if self.phase == Phase::Running {
            self.stop_turn();
            self.stop_now = true;
        }
    }
}

impl ManagementAgent {
    #[cfg(test)]
    pub(crate) fn test_connect_native(&self, generation: &str) {
        let run = self.exact(generation).unwrap();
        let mut run = state(&run.shared);
        run.connection = Some(ManagementConnection::Native);
        run.echoes = true;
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
        let ours = self.reads_for_room(id).is_some();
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
        self.reads_for_room(id)?;
        let run = state(&self.named.get(id)?.shared);
        if run.is_unsure() {
            return Some((String::new(), None));
        }
        Some((run.words.clone(), run.tool.clone()))
    }

    /// The message the Agent read last, while it works on it.
    pub(crate) fn reads(&self, id: &str) -> Option<Value> {
        let run = self.named.get(id)?;
        let run = state(&run.shared);
        let reads = run.reads.clone();
        reads.filter(|_| run.turn.is_some())
    }

    /// What it was told since its program started, as far as that is still in
    /// memory, oldest first, with the generation the cursors belong to.
    pub(crate) fn recent_prompts(&self, id: &str) -> Option<(String, Vec<(u64, Value)>)> {
        let run = state(&self.named.get(id)?.shared);
        let prompts = run.events.iter();
        // A turn of its own that is over says nothing about the one that runs.
        let now = json!(run.turn);
        let prompts = prompts.filter(|event| {
            event.value["kind"] == "userPrompt"
                && (event.value["background"] != true || event.value["turnId"] == now)
        });
        let prompts = prompts.map(|event| (event.cursor, event.value.clone()));
        Some((run.generation.clone(), prompts.collect()))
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
        let (takes_more, can_start) = {
            let s = state(&run.shared);
            (
                s.takes_more(),
                s.phase == Phase::Ready && !s.config_change_pending && s.held.is_empty(),
            )
        };
        if !takes_more {
            // Keep room messages in SQLite while the session is busy so they
            // stay visible and cancellable instead of double-queueing here.
            if !can_start {
                return Err(ManagerError::State);
            }
            let origin = Some("room");
            self.prompt_from(
                generation,
                text,
                attached,
                origin,
                Some(message),
                None,
                Value::Null,
                "",
            )?;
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
            told: Value::Null,
            alone: false,
            cancelled: false,
            sent: Some(said_at::now()),
        });
        Ok(turn)
    }
}
