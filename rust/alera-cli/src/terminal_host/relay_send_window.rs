//! How much a phone or browser behind the Relay has not received yet.
//!
//! The Relay keeps 16 frames per client and closes the connection when one more
//! arrives. Writing to the Relay proves nothing about the client, so the Host
//! asks the client itself: `outputResyncRequired` for a session that does not
//! exist makes every client that can use the Relay answer with
//! `setOutputPaused` for the same name. That name holds the position in the
//! stream, and the answer proves that everything before it left the Relay.

use super::relay_wire;
use serde_json::{json, Value};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;
use tokio::sync::Notify;
use tokio::time::Instant;

/// `QUEUE` in `cloud/src/mobile_relay.rs`.
const RELAY_QUEUE_FRAMES: usize = 16;
/// Output leaves the rest of the queue to replies and events.
const MAX_OUTPUT_FRAMES: usize = 10;
const MIN_OUTPUT_FRAMES: usize = 3;
const INITIAL_OUTPUT_FRAMES: usize = 6;
const ASK_AFTER_FRAMES: usize = 4;
/// Replies wait behind the output that is on its way, so a slow line gets less
/// of it at once.
const FAST_ANSWER: Duration = Duration::from_millis(500);
const SLOW_ANSWER: Duration = Duration::from_millis(1500);
/// A client that never answers is served without a limit, as before.
const FIRST_ANSWER_WAIT: Duration = Duration::from_secs(30);
/// Envelope header and authentication tag, rounded up.
const SEAL_BYTES: usize = 64;
const RECEIPT_SESSION: &str = "~relay-receipt/";

/// One piece of missed output. As base64 in JSON it still fits one frame.
pub const RELAY_OUTPUT_PIECE_BYTES: usize = 32 * 1024;

#[derive(Debug)]
struct State {
    sent: u64,
    received: u64,
    /// Output frames that were accepted and are not written yet.
    queued: usize,
    limit: usize,
    asked: Option<(u64, Instant)>,
    /// Something waits for room, so ask even after a few frames.
    wanted: bool,
    answers: bool,
    unlimited: bool,
}

impl State {
    fn on_the_way(&self) -> usize {
        (self.sent - self.received) as usize
    }

    fn should_ask(&self) -> bool {
        let least = if self.wanted { 1 } else { ASK_AFTER_FRAMES };
        !self.unlimited && self.asked.is_none() && self.on_the_way() >= least
    }

    fn fits(&mut self, frames: usize) -> bool {
        // One frame may stay: the reply to an answer is a frame itself. One
        // place is left for the next question.
        let on_the_way = self.on_the_way();
        let fits = self.unlimited || on_the_way <= 1 || on_the_way + frames < RELAY_QUEUE_FRAMES;
        self.wanted |= !fits;
        fits
    }

    fn stop_waiting_for_a_first_answer(&mut self) {
        if !self.answers
            && self
                .asked
                .is_some_and(|(_, at)| at.elapsed() >= FIRST_ANSWER_WAIT)
        {
            self.asked = None;
            self.unlimited = true;
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum NextStep {
    Write,
    Ask,
}

#[derive(Debug)]
pub struct RelaySendWindow {
    state: Mutex<State>,
    changed: Notify,
}

impl Default for RelaySendWindow {
    fn default() -> Self {
        Self {
            state: Mutex::new(State {
                sent: 0,
                received: 0,
                queued: 0,
                limit: INITIAL_OUTPUT_FRAMES,
                asked: None,
                wanted: false,
                answers: false,
                unlimited: false,
            }),
            changed: Notify::new(),
        }
    }
}

/// Places of one accepted output frame, given back once it was written.
#[derive(Debug)]
pub struct OutputPlaces {
    window: Arc<RelaySendWindow>,
    frames: usize,
}

impl Drop for OutputPlaces {
    fn drop(&mut self) {
        self.window.lock().queued -= self.frames;
    }
}

impl RelaySendWindow {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// Relay frames that a message of this size becomes.
    pub fn frames(message_bytes: usize) -> usize {
        relay_wire::fragment_count(message_bytes + SEAL_BYTES)
    }

    pub fn accept_output(self: &Arc<Self>, message_bytes: usize) -> Option<OutputPlaces> {
        let frames = Self::frames(message_bytes);
        let mut state = self.lock();
        if !state.unlimited && state.on_the_way() + state.queued + frames > state.limit {
            state.wanted = true;
            drop(state);
            self.changed.notify_one();
            return None;
        }
        state.queued += frames;
        Some(OutputPlaces {
            window: self.clone(),
            frames,
        })
    }

    pub fn has_output_room(&self) -> bool {
        let mut state = self.lock();
        if state.unlimited || state.on_the_way() + state.queued < state.limit {
            return true;
        }
        // Whoever looks for room waits for it, and only an answer makes some.
        if !std::mem::replace(&mut state.wanted, true) {
            self.changed.notify_one();
        }
        false
    }

    pub fn should_ask(&self) -> bool {
        self.lock().should_ask()
    }

    /// Waits until `frames` can be written, or until the client has to be asked
    /// what it received. Without `frames` only the question ends the wait.
    pub async fn next_step(&self, frames: Option<usize>) -> NextStep {
        loop {
            let give_up = {
                let mut state = self.lock();
                state.stop_waiting_for_a_first_answer();
                if frames.is_some_and(|frames| state.fits(frames)) {
                    return NextStep::Write;
                }
                if state.should_ask() {
                    return NextStep::Ask;
                }
                state
                    .asked
                    .filter(|_| !state.answers)
                    .map(|(_, at)| at + FIRST_ANSWER_WAIT)
            };
            match give_up {
                Some(at) => tokio::select! {
                    _ = self.changed.notified() => {}
                    _ = tokio::time::sleep_until(at) => {}
                },
                None => self.changed.notified().await,
            }
        }
    }

    pub fn sent(&self, frames: usize) {
        self.lock().sent += frames as u64;
    }

    /// The question to send now. It counts as sent.
    pub fn ask(&self) -> Value {
        let mut state = self.lock();
        state.sent += 1;
        state.asked = Some((state.sent, Instant::now()));
        state.wanted = false;
        crate::terminal_host::protocol::event(
            "outputResyncRequired",
            json!({ "sessionId": format!("{RECEIPT_SESSION}{}", state.sent) }),
        )
    }

    /// Whether the request is the answer to such a question. It must not reach
    /// the server, which knows no such session.
    pub fn take_answer(&self, request: &Value) -> bool {
        if request["type"] != "setOutputPaused" {
            return false;
        }
        let Some(position) = request["payload"]["sessionId"]
            .as_str()
            .and_then(|session| session.strip_prefix(RECEIPT_SESSION))
        else {
            return false;
        };
        if let Ok(position) = position.parse::<u64>() {
            self.received(position);
        }
        true
    }

    fn received(&self, position: u64) {
        let mut state = self.lock();
        if position <= state.received || position > state.sent {
            return;
        }
        state.received = position;
        state.answers = true;
        state.unlimited = false;
        state.wanted = false;
        if let Some((_, at)) = state.asked.take_if(|(asked, _)| *asked <= position) {
            let took = at.elapsed();
            if took <= FAST_ANSWER {
                state.limit = (state.limit + 2).min(MAX_OUTPUT_FRAMES);
            } else if took >= SLOW_ANSWER {
                state.limit = (state.limit / 2).max(MIN_OUTPUT_FRAMES);
            }
        }
        drop(state);
        self.changed.notify_one();
    }
}

#[cfg(test)]
#[path = "relay_send_window_tests.rs"]
mod tests;
