//! What the chat panels know about diagrams, and which of them wait for one.
//! A diagram may be on several panels, and each has to hear when it arrives.

use alera_core::chat_diagram::{Failure, Retries};
use std::collections::HashMap;
use std::time::Instant;

const MAX_KNOWN: usize = 64;

struct Entry<D, W> {
    result: Option<Result<D, Failure>>,
    drawing: bool,
    retries: Option<Retries>,
    waiting: Vec<W>,
}

pub struct Diagrams<D, W> {
    known: HashMap<String, Entry<D, W>>,
}

impl<D, W> Default for Diagrams<D, W> {
    fn default() -> Self {
        Self {
            known: HashMap::new(),
        }
    }
}

/// What to show, and whether to begin drawing now.
pub struct Look<D> {
    /// `None` while the first try runs.
    pub result: Option<Result<D, Failure>>,
    pub draw: bool,
}

impl<D: Clone, W: PartialEq + Clone> Diagrams<D, W> {
    pub fn look(&mut self, source: &str, panel: W, now: Instant) -> Look<D> {
        if !self.known.contains_key(source) && self.known.len() >= MAX_KNOWN {
            self.known.retain(|_, entry| entry.drawing);
        }
        let entry = self.known.entry(source.to_owned()).or_insert(Entry {
            result: None,
            drawing: false,
            retries: None,
            waiting: Vec::new(),
        });
        let again = match &entry.result {
            None => true,
            Some(Err(failure)) => {
                failure.may_pass() && entry.retries.is_some_and(|retries| retries.due(now))
            }
            Some(Ok(_)) => false,
        };
        let draw = again && !entry.drawing;
        entry.drawing |= draw;
        // Only those who still miss the picture are told later.
        if !matches!(entry.result, Some(Ok(_))) && !entry.waiting.contains(&panel) {
            entry.waiting.push(panel);
        }
        Look {
            result: entry.result.clone(),
            draw,
        }
    }

    /// Keeps the answer. Returns the panels to tell, and whether one of them
    /// should look again after [`alera_core::chat_diagram::RETRY_AFTER`].
    pub fn finish(
        &mut self,
        source: &str,
        result: Result<D, Failure>,
        now: Instant,
    ) -> (Vec<W>, bool) {
        let Some(entry) = self.known.get_mut(source) else {
            return (Vec::new(), false);
        };
        let passing = matches!(&result, Err(failure) if failure.may_pass());
        entry.retries = passing.then(|| Retries::after(entry.retries, now));
        entry.drawing = false;
        entry.result = Some(result);
        let again = entry.retries.is_some_and(Retries::soon);
        (std::mem::take(&mut entry.waiting), again)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alera_core::chat_diagram::RETRY_AFTER;

    #[test]
    fn every_panel_that_waits_is_told() {
        let mut diagrams = Diagrams::<u8, u8>::default();
        let now = Instant::now();
        assert!(diagrams.look("a", 1, now).draw);
        assert!(!diagrams.look("a", 2, now).draw);
        assert!(!diagrams.look("a", 2, now).draw);
        assert_eq!(diagrams.finish("a", Ok(7), now), (vec![1, 2], false));
        assert_eq!(diagrams.look("a", 3, now).result, Some(Ok(7)));
    }

    #[test]
    fn passing_failures_are_tried_again_and_the_others_are_not() {
        let mut diagrams = Diagrams::<u8, u8>::default();
        let start = Instant::now();
        let later = start + RETRY_AFTER;
        diagrams.look("slow", 1, start);
        assert!(diagrams.finish("slow", Err(Failure::Timeout), start).1);
        assert!(!diagrams.look("slow", 1, start).draw);
        let again = diagrams.look("slow", 1, later);
        // The reason stays on screen while the next try runs.
        assert!(again.draw && again.result == Some(Err(Failure::Timeout)));

        diagrams.look("wrong", 1, start);
        assert!(!diagrams.finish("wrong", Err(Failure::Invalid), start).1);
        assert!(!diagrams.look("wrong", 1, later).draw);
    }
}
