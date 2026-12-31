//! Turns nobody asked for. A subagent that worked in the background came back,
//! and the program goes on by itself. Such a turn counts like one Alera began.
use super::{joining::Waiting, json, state, ManagementAgent, Phase, State};
use alera_core::management_acp::{ManagementConnection, ManagementProvider};
use serde_json::Value;

/// A message whose turn had to wait for such a turn. It is in the history
/// already, so the apps do not show this event.
pub(crate) const RESUMED: &str = "turnResumed";
/// The program does say when it reads a message, so the words of the turn that
/// runs answer it. Told once, and not shown either.
pub(crate) const CERTAIN: &str = "turnCertain";
const WORDS: &str =
    "[Alera] Something you left running in the background has ended, so you went on by yourself.";

pub(super) fn resumed(told: &Value) -> Value {
    let mut event = told.clone();
    event["kind"] = json!(RESUMED);
    if let Some(fields) = event.as_object_mut() {
        fields.remove("beforePrivate");
    }
    event
}

/// Whether the words of a turn that this event began are for the group chat.
fn is_for_room(event: &Value) -> bool {
    event["origin"].is_string() && event["private"] != true
}

impl State {
    /// Whether the words so far may belong to something nobody asked for.
    pub(super) fn is_unsure(&self) -> bool {
        let began = self.began.as_ref().filter(|_| self.turn.is_some());
        !self.echoes && began.is_some_and(|began| began["unsure"] == true)
    }

    pub(super) fn mark_unsure(&self, event: &mut Value) {
        let begins = (event["kind"] == "userPrompt" || event["kind"] == RESUMED)
            && event["joined"] != true
            && event["background"] != true;
        if !begins {
            return;
        }
        let unsure = !self.echoes
            && self.provider == ManagementProvider::Claude
            && self.connection == Some(ManagementConnection::Native);
        if unsure {
            event["unsure"] = json!(true);
        } else if let Some(fields) = event.as_object_mut() {
            fields.remove("unsure");
        }
    }

    pub(super) fn heard_about_own_turns(&mut self, what: &Value) {
        if what["state"] != "echoes" {
            let unsure = self.is_unsure();
            return self.background.heard(what, unsure);
        }
        let tell = self.is_unsure();
        self.echoes = true;
        if tell {
            self.push(json!({"kind":CERTAIN,"turnId":self.turn}));
        }
    }

    pub(super) fn is_postponed(&self, turn: &str) -> bool {
        self.waiting
            .iter()
            .any(|waiting| waiting.told.is_object() && waiting.turn == turn)
    }

    pub(super) fn begin_own_turn(&mut self) {
        if self.phase == Phase::Stopping {
            return;
        }
        self.end_reply(false, false);
        self.prompted();
        let unread = self.turn.take();
        let private = self.background.comes_back();
        // The user stopped the message, not what begins now.
        let stopped = std::mem::replace(&mut self.phase, Phase::Running) == Phase::Cancelling;
        if let Some(unread) = unread {
            // Sent just before this began, and the program did not read it yet.
            let told = self
                .began
                .take()
                .unwrap_or_else(|| json!({"turnId":unread}));
            let answers = self.answers.take();
            let mut waiting = Waiting::again(unread, answers, told, self.alone);
            waiting.cancelled = stopped;
            self.waiting.push_front(waiting);
        }
        let turn = uuid::Uuid::new_v4().to_string();
        let mut event = json!({"kind":"userPrompt","turnId":turn,"text":WORDS,
            "origin":"wake","background":true});
        if private {
            event["private"] = json!(true);
        }
        self.turn = Some(turn);
        self.turn_started = Some(tokio::time::Instant::now());
        self.answers = None;
        self.alone = false;
        self.tool_reviews.clear();
        // The change did not leave yet, and it is not made during a turn.
        if std::mem::take(&mut self.config_change_pending) {
            self.config_change_error =
                Some("The Agent went on by itself, so nothing was changed.".into());
        }
        self.push(event);
        self.notify_changed();
    }

    /// The turn that ended was of that kind, which nobody knew before. The
    /// message that seemed to have begun it is only read now.
    pub(super) fn was_own_turn(&mut self) {
        let Some(told) = self.began.as_ref().filter(|_| self.turn.is_some()) else {
            return;
        };
        let mut event = resumed(told);
        event["beforePrivate"] = json!(self.background.comes_back());
        self.end_reply(false, false);
        self.take_guess();
        self.push(event);
    }
}

impl ManagementAgent {
    /// Whether this turn still waits for one the program began by itself.
    pub(crate) fn is_postponed(&self, id: &str, turn: &str) -> bool {
        self.named
            .get(id)
            .is_some_and(|run| state(&run.shared).is_postponed(turn))
    }

    /// Whether this message of the group chat was stopped and not read yet.
    pub(crate) fn is_withdrawn(&self, id: &str, message: &str) -> bool {
        self.named.get(id).is_some_and(|run| {
            let run = state(&run.shared);
            let mut waiting = run.waiting.iter();
            waiting.any(|waiting| waiting.message == message && waiting.cancelled)
        })
    }

    /// The messages of the group chat it has not read yet, with their turns.
    pub(crate) fn waiting_messages(&self, id: &str) -> Vec<(String, String)> {
        let Some(run) = self.named.get(id) else {
            return Vec::new();
        };
        let run = state(&run.shared);
        let waiting = run.waiting.iter().filter(|w| !w.message.is_empty());
        let waiting = waiting.map(|w| (w.turn.clone(), w.message.clone()));
        waiting.collect()
    }

    /// Stops a turn that did not begin yet. What runs meanwhile goes on.
    pub(crate) fn withdraw(&self, id: &str, turn: &str) -> bool {
        let Some(run) = self.named.get(id) else {
            return false;
        };
        let generation = state(&run.shared).generation.clone();
        self.cancel(&generation, turn).is_ok()
    }

    /// Whether it works on something nobody asked for.
    pub(crate) fn is_on_its_own(&self, id: &str) -> bool {
        self.began(id)
            .is_some_and(|began| began["background"] == true)
    }

    /// The message it read last, when Alera shows what comes of it.
    pub(super) fn reads_for_room(&self, id: &str) -> Option<Value> {
        self.reads(id).filter(is_for_room)
    }

    #[cfg(test)]
    pub(crate) fn test_begin_own_turn(&self, generation: &str) {
        state(&self.exact(generation).unwrap().shared).begin_own_turn();
    }
}

#[cfg(test)]
#[path = "own_turns_tests.rs"]
mod tests;
