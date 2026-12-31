//! The course of a turn: how it begins, whose it is and how it ends.
//!
//! | Begins with | Phase | Answers | Takes joins | As new input (1) |
//! | --- | --- | --- | --- | --- |
//! | `Asked`: a message for an Agent that waits | queued | its message | yes | yes |
//! | `Waited`: a message the program already had | running (2) | its message | unless a command | no (3) |
//! | `Own`: the program goes on by itself | running | nothing | yes | yes |
//!
//! Every beginning expires the proposals nobody decided. Only the turn that made one can take the decision, so it would stay on screen with buttons that always fail.
//! 1. Held words of the last answer are written out, the guess and suggestion are forgotten and the tool reviews cleared.
//! 2. Cancelling when it was stopped while it waited.
//! 3. Only the suggestion is forgotten. The end of the turn before cleared the tool reviews.
//!
//! | Ends because | Event | Turn | Questions | Phase |
//! | --- | --- | --- | --- | --- |
//! | the Agent answered or refused (`finish_turn`) | by the caller | over | dropped | ready, unless stopping |
//! | its program ended (`abandon_turn`) | `turnInterrupted` | over | by the caller | by the caller |
//! | it never reached the Agent (`lose_turn`) | `turnInterrupted`, `unsent` | over | dropped | ready |
//! | stopped before it reached the Agent (`end_stopped_turn`) | `promptFinished`, `cancelled` | over | dropped | ready |
//!
//! Whose turn it is stands in the event that began it: without `origin` the user wrote it in this chat, `room` is the group chat and `wake` is Alera or the program itself. `private` marks a turn of the program itself that is only about talk of this chat.
use super::{joining::Waiting, json, Phase, State};
use serde_json::Value;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Start {
    Asked,
    Waited { alone: bool },
    Own,
}

/// Whether the words of a turn that this event began are for the group chat.
pub(super) fn is_for_room(event: &Value) -> bool {
    event["origin"].is_string() && event["private"] != true
}

/// Whether what was read with this event is only talk of the chat itself, so
/// that work it leaves in the background comes back there.
pub(super) fn stays_in_chat(event: &Value) -> bool {
    event["origin"].is_null() || event["private"] == true
}

impl State {
    /// The only way a turn begins. `message` is the one of the group chat that
    /// it answers, and `event` says in the history what began it.
    pub(super) fn start_turn(
        &mut self,
        start: Start,
        turn: String,
        message: Option<String>,
        event: Value,
    ) {
        self.turn = Some(turn);
        self.turn_started = Some(tokio::time::Instant::now());
        self.answers = message.filter(|message| !message.is_empty());
        self.alone = matches!(start, Start::Waited { alone: true });
        match start {
            Start::Waited { .. } => self.forget_suggestion(),
            Start::Asked | Start::Own => {
                self.tool_reviews.clear();
                self.end_reply(false, false);
                self.prompted();
            }
        }
        self.actions.invalidate_pending();
        self.phase = if start == Start::Asked {
            Phase::Queued
        } else {
            Phase::Running
        };
        self.push(event);
    }

    /// The program goes on by itself. A message that was on its way to it and
    /// is not read yet gets its turn after this one.
    pub(super) fn begin_own_turn(&mut self) {
        if self.phase == Phase::Stopping {
            return;
        }
        let unread = self.turn.take();
        let private = self.background.comes_back();
        // The user stopped the message, not what begins now.
        let stopped = self.phase == Phase::Cancelling;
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
        let mut event = json!({"kind":"userPrompt","turnId":turn,"text":OWN_WORDS,
            "origin":"wake","background":true});
        if private {
            event["private"] = json!(true);
        }
        // The change did not leave yet, and it is not made during a turn.
        if std::mem::take(&mut self.config_change_pending) {
            self.config_change_error =
                Some("The Agent went on by itself, so nothing was changed.".into());
        }
        self.start_turn(Start::Own, turn, None, event);
        self.notify_changed();
    }

    /// The turn is being stopped. It ends when the Agent says so.
    pub(super) fn stop_turn(&mut self) {
        self.phase = Phase::Cancelling;
        self.actions.invalidate_pending();
    }

    pub(super) fn finish_turn(&mut self) {
        if self.phase == Phase::Cancelling || self.phase == Phase::Stopping {
            self.actions.invalidate_pending();
        }
        if self.phase != Phase::Stopping {
            self.phase = Phase::Ready;
        }
        self.turn = None;
        self.stop_now = false;
        self.background.turn_ended();
        self.pending.clear();
        self.tool_reviews.clear();
    }

    /// Nobody knows how far the turn got when its program ended.
    pub(super) fn abandon_turn(&mut self) {
        if let Some(turn) = self.turn.take() {
            self.push(interrupted(&turn));
        }
    }

    /// The user stopped it before the Agent got it. It ends like any stopped
    /// turn, and its message is not sent again.
    pub(super) fn end_stopped_turn(&mut self) {
        let Some(turn) = self.turn.clone() else {
            return;
        };
        self.phase = Phase::Cancelling;
        self.push(json!({"kind":"promptFinished","turnId":turn,"stopReason":"cancelled"}));
        self.answers = None;
        self.finish_turn();
    }

    /// The turn was accepted, but the Agent never got it, so the group chat
    /// sends its message again.
    pub(super) fn lose_turn(&mut self) {
        let Some(turn) = self.turn.clone() else {
            return;
        };
        let mut event = interrupted(&turn);
        event["unsent"] = json!(true);
        if let Some(message) = self.answers.take() {
            event["message"] = json!(message);
            self.unsent.push(message);
        }
        self.push(event);
        self.finish_turn();
    }
}

const OWN_WORDS: &str =
    "[Alera] Something you left running in the background has ended, so you went on by yourself.";

fn interrupted(turn: &str) -> Value {
    json!({"kind":"turnInterrupted","turnId":turn,"outcome":"unknown"})
}

#[cfg(test)]
#[path = "turn_course_tests.rs"]
mod tests;
