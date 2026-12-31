//! Turns nobody asked for. A subagent that worked in the background came back,
//! and the program goes on by itself. Such a turn counts like one Alera began.
use super::{joining::Waiting, json, state, ManagementAgent, Phase, State};
use serde_json::Value;

/// A message whose turn had to wait for such a turn. It is in the history
/// already, so the apps do not show this event.
pub(crate) const RESUMED: &str = "turnResumed";
const WORDS: &str =
    "[Alera] Something you left running in the background has ended, so you went on by yourself.";

pub(super) fn resumed(told: &Value) -> Value {
    let mut event = told.clone();
    event["kind"] = json!(RESUMED);
    event
}

/// Whether the words of a turn that this event began are for the group chat.
fn is_for_room(event: &Value) -> bool {
    event["origin"].is_string() && event["private"] != true
}

impl State {
    /// What comes of a talk in the chat of the Bot itself stays there. Only
    /// the last message says where the background work came from.
    fn came_from_own_chat(&self, unread: Option<&str>) -> bool {
        let mut events = self.events.iter().rev().map(|event| &event.value);
        let last = events.find(|event| {
            event["kind"] == "userPrompt"
                && event["background"] != true
                && (unread.is_none() || event["turnId"].as_str() != unread)
        });
        last.is_some_and(|event| event["origin"].is_null())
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
        let private = self.came_from_own_chat(unread.as_deref());
        if let Some(unread) = unread {
            // Sent just before this began, and the program did not read it yet.
            let told = self
                .began
                .take()
                .unwrap_or_else(|| json!({"turnId":unread}));
            let answers = self.answers.take();
            self.waiting
                .push_front(Waiting::again(unread, answers, told, self.alone));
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
        if self.phase != Phase::Cancelling {
            self.phase = Phase::Running;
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
        let private = self.came_from_own_chat(self.turn.as_deref());
        event["private"] = json!(private);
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
