//! Which use of a relay is current. Changing the server or turning it off ends
//! the generation, so that work begun under it sends and stores nothing more.
use std::sync::Arc;

use tokio::sync::watch;

#[derive(Clone, Copy)]
struct State {
    number: u64,
    open: bool,
    /// The server was replaced: this object never counts again.
    retired: bool,
}

#[derive(Clone)]
pub(crate) struct RelayGeneration(Arc<watch::Sender<State>>);

impl Default for RelayGeneration {
    fn default() -> Self {
        Self(Arc::new(watch::Sender::new(State {
            number: 0,
            open: true,
            retired: false,
        })))
    }
}

impl RelayGeneration {
    /// The relay was turned off.
    pub(crate) fn end(&self) {
        self.0.send_modify(|state| {
            state.number += 1;
            state.open = false;
        });
    }

    /// The same server may be used again. Earlier leases stay ended.
    pub(crate) fn reopen(&self) {
        self.0.send_modify(|state| state.open = !state.retired);
    }

    pub(crate) fn retire(&self) {
        self.0.send_modify(|state| {
            state.number += 1;
            state.open = false;
            state.retired = true;
        });
    }

    pub(crate) fn lease(&self) -> RelayLease {
        let state = self.0.subscribe();
        let number = state.borrow().number;
        RelayLease { state, number }
    }
}

/// The generation a piece of work began under.
#[derive(Clone, Debug)]
pub(crate) struct RelayLease {
    state: watch::Receiver<State>,
    number: u64,
}

impl std::fmt::Debug for State {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}:{}:{}", self.number, self.open, self.retired)
    }
}

impl RelayLease {
    /// Data may still go over the relay.
    pub(crate) fn is_current(&self) -> bool {
        let state = self.state.borrow();
        state.open && state.number == self.number
    }

    /// Nothing was changed or turned off since, so what came back may be stored.
    pub(crate) fn is_unchanged(&self) -> bool {
        let state = self.state.borrow();
        !state.retired && state.number == self.number
    }

    /// Returns once the generation is over.
    pub(crate) async fn ended(&self) {
        let mut state = self.state.clone();
        let number = self.number;
        // A dropped owner ends it as well.
        let _ = state
            .wait_for(|state| !state.open || state.number != number)
            .await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn turning_off_ends_earlier_leases_for_good() {
        let generation = RelayGeneration::default();
        let before = generation.lease();
        assert!(before.is_current() && before.is_unchanged());
        generation.end();
        before.ended().await;
        assert!(!before.is_current() && !before.is_unchanged());
        generation.reopen();
        assert!(!before.is_current());
        assert!(generation.lease().is_current());
        generation.retire();
        generation.reopen();
        assert!(!generation.lease().is_current());
        assert!(!generation.lease().is_unchanged());
    }
}
