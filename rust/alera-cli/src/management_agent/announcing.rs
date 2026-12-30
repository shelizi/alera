//! Tells the Host that a conversation changed, so that apps need not ask again
//! and again while nothing happens. Everything `sessions` and `sessionStatus`
//! show has to end up here or at `notice_management_session`.
use super::*;

/// What is compared after every step of the Agent. It is looked at once for
/// each streamed word, so it stays small and copies nothing.
#[derive(Clone, Copy, PartialEq, Eq)]
struct Shape {
    phase: Phase,
    permissions: usize,
    unanswered: usize,
    held: usize,
    waiting: usize,
    config_change_pending: bool,
    history_error: bool,
    mcp_discovered: bool,
    shutdown_outcome: Option<&'static str>,
}

#[derive(Default)]
pub(super) struct Announced {
    shape: Option<Shape>,
    /// Something smaller changed. Told with the next checkpoint, so a burst
    /// becomes one notice.
    later: bool,
    /// The list is sorted by the last saved message, which is saved only after
    /// a turn began or ended.
    saved: bool,
}

impl State {
    fn shape(&self) -> Shape {
        Shape {
            // Both mean that it works, and nobody shows a difference.
            phase: match self.phase {
                Phase::Queued => Phase::Running,
                phase => phase,
            },
            permissions: self.pending.len(),
            unanswered: self.pending.iter().filter(|p| !p.claimed).count(),
            held: self.held.len(),
            waiting: self.waiting.len(),
            config_change_pending: self.config_change_pending,
            history_error: self.history_error,
            mcp_discovered: self.mcp_discovered,
            shutdown_outcome: self.shutdown_outcome,
        }
    }

    pub(super) fn notify_changed(&mut self) {
        self.announced = Announced {
            shape: Some(self.shape()),
            ..Announced::default()
        };
        if let (Some(id), Some(tell)) = (&self.management_session_id, &self.on_change) {
            tell(id.clone());
        }
    }

    /// Streamed words are not told: whoever shows a working Agent asks for
    /// them at its own pace.
    pub(super) fn announce(&mut self) {
        if self.announced.shape != Some(self.shape()) {
            self.notify_changed();
        }
    }

    pub(super) fn announce_later(&mut self) {
        self.announced.later = true;
    }

    /// Call after what an idle Agent reported was taken in.
    pub(super) fn announce_idle_report(&mut self) {
        if self.phase == Phase::Ready {
            self.announce_later();
        }
    }

    pub(super) fn announce_delayed(&mut self) {
        if self.announced.later {
            self.notify_changed();
        }
    }

    /// Call when messages were saved. Only the first ones after a change move
    /// the conversation in the list.
    pub(super) fn announce_saved(&mut self) {
        if !self.announced.saved {
            self.notify_changed();
            self.announced.saved = true;
        }
    }
}

#[cfg(test)]
#[path = "announcing_tests.rs"]
mod tests;
