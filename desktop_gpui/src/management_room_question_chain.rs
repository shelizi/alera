//! Several open questions are answered one after another in the list of what
//! waits for the user. Only the display joins them: each stays its own question
//! with its own buttons. The same as Classic.
use std::time::Duration;

/// A card that came by itself takes no press for this long, so a second click
/// meant for the card before does not answer this one.
pub const CHAIN_HOLD: Duration = Duration::from_millis(600);

#[derive(Clone, Debug, Default)]
pub struct QuestionChain {
    /// In the order they came while one was shown, the settled ones too.
    ids: Vec<String>,
    waited: bool,
}

impl QuestionChain {
    pub fn ids(&self) -> &[String] {
        &self.ids
    }

    /// Shows `id`, or closes the card when it is shown already.
    pub fn toggle(&mut self, current: &mut Option<String>, id: &str, waiting: &[String]) {
        if current.as_deref() == Some(id) {
            *current = None;
            self.ids.clear();
            return;
        }
        if current.is_none() {
            self.ids.clear();
        }
        self.add(waiting);
        *current = Some(id.to_owned());
        self.waited = true;
    }

    /// Looks back or ahead.
    pub fn show(&mut self, current: &mut Option<String>, id: &str, waiting: &[String]) {
        *current = Some(id.to_owned());
        self.waited = waiting.iter().any(|one| one == id);
    }

    /// True when it went on to another question by itself. New questions join
    /// at the end and leave the shown one alone.
    pub fn update(&mut self, current: &mut Option<String>, waiting: &[String]) -> bool {
        let Some(shown) = current.clone() else {
            return false;
        };
        self.add(waiting);
        // One that was looked back at stays.
        if !self.waited || waiting.contains(&shown) {
            self.waited = waiting.contains(&shown);
            return false;
        }
        let at = self.ids.iter().position(|id| *id == shown).unwrap_or(0);
        let mut after = self.ids.iter().skip(at + 1).chain(self.ids.iter().take(at));
        *current = after.find(|id| waiting.contains(id)).cloned();
        if current.is_none() {
            self.ids.clear();
        }
        current.is_some()
    }

    fn add(&mut self, waiting: &[String]) {
        for id in waiting {
            if !self.ids.contains(id) {
                self.ids.push(id.clone());
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::QuestionChain;

    fn ids(ids: &[&str]) -> Vec<String> {
        ids.iter().map(|id| (*id).to_owned()).collect()
    }

    #[test]
    fn the_next_one_shows_and_new_ones_join_at_the_end() {
        let (mut chain, mut current) = (QuestionChain::default(), None);
        chain.toggle(&mut current, "a", &ids(&["a", "b"]));
        assert!(!chain.update(&mut current, &ids(&["a", "b", "c"])));
        assert_eq!(current.as_deref(), Some("a"));
        assert!(chain.update(&mut current, &ids(&["b", "c"])));
        assert_eq!(current.as_deref(), Some("b"));
        assert_eq!(chain.ids(), ids(&["a", "b", "c"]));
    }

    #[test]
    fn a_card_looked_back_at_stays_and_the_last_one_closes() {
        let (mut chain, mut current) = (QuestionChain::default(), None);
        chain.toggle(&mut current, "a", &ids(&["a", "b"]));
        assert!(chain.update(&mut current, &ids(&["b"])));
        chain.show(&mut current, "a", &ids(&["b"]));
        assert!(!chain.update(&mut current, &ids(&["b"])));
        assert_eq!(current.as_deref(), Some("a"));
        chain.show(&mut current, "b", &ids(&["b"]));
        assert!(!chain.update(&mut current, &[]));
        assert_eq!(current, None);
        assert!(chain.ids().is_empty());
    }
}
