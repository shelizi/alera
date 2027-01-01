//! One queued look at the Bots covers every change made before it begins, so
//! no second one is queued behind it.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use tokio::sync::mpsc::UnboundedSender;

use super::{ServerActor, ServerCommand};

/// Whether a `BotWakeTick` waits in the inbox and has not begun.
#[derive(Clone, Default)]
pub(super) struct TickRequest(Arc<AtomicBool>);

impl TickRequest {
    pub(super) fn ask(&self, inbox: &UnboundedSender<ServerCommand>) {
        if self.0.swap(true, Ordering::SeqCst) {
            return;
        }
        if inbox.send(ServerCommand::BotWakeTick).is_err() {
            self.0.store(false, Ordering::SeqCst);
        }
    }

    /// Call before a look reads anything: a change made from here on needs
    /// another one.
    pub(super) fn began(&self) {
        self.0.store(false, Ordering::SeqCst);
    }
}

impl ServerActor {
    pub(super) fn ask_for_bot_wake_tick(&self) {
        self.bot_wakes.tick.ask(&self.inbox);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::sync::mpsc::UnboundedReceiver;

    fn ticks(commands: &mut UnboundedReceiver<ServerCommand>) -> usize {
        std::iter::from_fn(|| commands.try_recv().ok())
            .filter(|command| matches!(command, ServerCommand::BotWakeTick))
            .count()
    }

    #[test]
    fn a_change_while_a_look_runs_is_looked_at_again() {
        let (inbox, mut commands) = tokio::sync::mpsc::unbounded_channel();
        let tick = TickRequest::default();
        tick.ask(&inbox);
        tick.ask(&inbox);
        tick.clone().ask(&inbox);
        assert_eq!(ticks(&mut commands), 1);
        // Taken from the inbox, but not begun.
        tick.ask(&inbox);
        assert_eq!(ticks(&mut commands), 0);
        tick.began();
        tick.ask(&inbox);
        tick.ask(&inbox);
        assert_eq!(ticks(&mut commands), 1);
    }
}
