//! What the Agent of the selected chat is doing.
use super::{
    chat_sending::{turn_active, ChatState, SendStage},
    tool_sentences::tool_unfinished,
    transcript_rows::live_thoughts,
    *,
};

/// The line at the end of a chat whose Agent is busy.
pub(super) struct Activity {
    pub label: String,
    /// A person has to act, so nothing appears to move.
    pub waiting: bool,
    /// Thoughts at the end of the transcript, which this line stands for.
    pub thoughts: std::ops::Range<usize>,
}

impl NativeManagementPanel {
    pub(super) fn phase(&self) -> &str {
        self.view["live"]["phase"].as_str().unwrap_or("loading")
    }

    pub(super) fn selected_chat(&self) -> Option<&ChatState> {
        Some(&self.local.get(self.selected.as_ref()?)?.chat)
    }

    /// Something is moving that a person watches.
    pub(super) fn turn_live(&self) -> bool {
        self.open
            && self.mode == Mode::Chat
            && self.selected.is_some()
            && (turn_active(self.phase())
                || matches!(self.phase(), "starting")
                || self
                    .selected_chat()
                    .is_some_and(|chat| chat.outgoing.is_some()))
    }

    /// A page behind another tab keeps going until its messages are out.
    pub(super) fn has_unsent_messages(&self) -> bool {
        self.pending_send.is_some()
            || self.selected_chat().is_some_and(|chat| {
                chat.outgoing.is_some() || !chat.queue.is_empty() && !chat.queue.paused
            })
    }

    pub(super) fn turn_elapsed_ms(&self) -> Option<u64> {
        let (at, base, _) = self.turn_clock.as_ref()?;
        Some(base.saturating_add(at.elapsed().as_millis() as u64))
    }

    /// Ticks locally between polls. Poll latency alone never moves it.
    pub(super) fn set_turn_clock(&mut self) {
        let live = &self.view["live"];
        let turn = field(live, "turnId");
        let Some(reported) = live["turnElapsedMs"].as_u64() else {
            self.turn_clock = None;
            return;
        };
        let same = self
            .turn_clock
            .as_ref()
            .is_some_and(|(_, _, id)| *id == turn);
        let steady = self
            .turn_elapsed_ms()
            .is_some_and(|shown| shown.abs_diff(reported) < 1000);
        if !same || !steady {
            self.turn_clock = Some((Instant::now(), reported, turn));
        }
    }

    pub(super) fn activity(&self) -> Option<Activity> {
        let live = &self.view["live"];
        let stage = self
            .selected_chat()
            .and_then(|chat| chat.outgoing.as_ref())
            .map(|outgoing| outgoing.stage);
        let phase = self.phase();
        let mut activity = Activity {
            label: String::new(),
            waiting: false,
            thoughts: live_thoughts(&self.messages)..self.messages.len(),
        };
        let source = match phase {
            "cancelling" | "stopping" => "Stopping…",
            "running" | "queued" => {
                let asks = live["permissions"]
                    .as_array()
                    .is_some_and(|rows| rows.iter().any(|row| row["submitted"] != true))
                    || live["actions"].as_array().is_some_and(|rows| {
                        rows.iter().any(|row| row["status"] == "pendingApproval")
                    });
                activity.waiting = asks;
                if asks {
                    "Waiting for your approval"
                } else if let Some(running) = self
                    .messages
                    .last()
                    .filter(|message| message.tool.as_ref().is_some_and(tool_unfinished))
                {
                    activity.label = running.text.clone();
                    return Some(activity);
                } else if !activity.thoughts.is_empty() {
                    "Thinking"
                } else {
                    "Working…"
                }
            }
            "starting" => "Starting Agent…",
            _ if stage == Some(SendStage::Starting) => "Starting Agent…",
            _ if stage == Some(SendStage::Accepted) => "Working…",
            _ => return None,
        };
        activity.label = chat_text(self.locale, source);
        Some(activity)
    }
}
