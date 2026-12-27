//! What the main work area showed before, so that closing a tab leads back.

const MAX_PLACES: usize = 32;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Place<T> {
    Chat,
    /// A file of a message.
    Preview(u64),
    Tab(T),
}

/// Each place once, the newest at the end.
#[derive(Debug)]
pub struct ShownPlaces<T> {
    places: Vec<Place<T>>,
    /// Tabs that somebody asked to close. Closing may have to wait for an answer.
    closing: Vec<T>,
}

impl<T> Default for ShownPlaces<T> {
    fn default() -> Self {
        Self { places: Vec::new(), closing: Vec::new() }
    }
}

impl<T: Clone + PartialEq> ShownPlaces<T> {
    pub fn wish_close(&mut self, tab: &T) {
        if !self.closing.contains(tab) {
            self.closing.push(tab.clone());
        }
    }

    /// Called with what is about to be drawn. Gives the place to go back to
    /// when the tab that was shown has been closed. Among themselves tabs know
    /// their successor, so then it gives none.
    pub fn follow(
        &mut self,
        shown: Option<Place<T>>,
        exists: impl Fn(&T) -> bool,
    ) -> Option<Place<T>> {
        let left = match self.places.last() {
            Some(Place::Tab(tab)) => !exists(tab) && self.closing.contains(tab),
            _ => false,
        };
        self.places.retain(|place| !matches!(place, Place::Tab(tab) if !exists(tab)));
        self.closing.retain(|tab| exists(tab));
        if left {
            let back = self.places.last().filter(|place| !matches!(place, Place::Tab(_)));
            if back.is_some() {
                return back.cloned();
            }
        }
        if let Some(shown) = shown {
            self.places.retain(|place| *place != shown);
            self.places.push(shown);
            if self.places.len() > MAX_PLACES {
                self.places.remove(0);
            }
        }
        None
    }

    /// What was shown before a preview that closes.
    pub fn leave_preview(&mut self, id: u64) -> Option<Place<T>> {
        self.places.retain(|place| *place != Place::Preview(id));
        self.places.last().cloned()
    }
}

#[cfg(test)]
mod tests {
    use super::{Place::*, *};

    #[test]
    fn closing_a_tab_that_the_chat_opened_leads_back_to_the_chat() {
        let mut places = ShownPlaces::default();
        places.follow(Some(Tab(1)), |_| true);
        places.follow(Some(Chat), |_| true);
        places.follow(Some(Tab(2)), |_| true);
        places.wish_close(&2);
        // Still asking about unsaved text.
        assert_eq!(places.follow(Some(Tab(2)), |_| true), None);
        assert_eq!(places.follow(Some(Tab(1)), |tab| *tab != 2), Some(Chat));
        assert_eq!(places.follow(Some(Chat), |tab| *tab != 2), None);
    }

    #[test]
    fn tabs_choose_their_own_successor() {
        let mut places = ShownPlaces::default();
        for place in [Chat, Tab(1), Tab(2)] {
            places.follow(Some(place), |_| true);
        }
        places.wish_close(&2);
        assert_eq!(places.follow(Some(Tab(1)), |tab| *tab != 2), None);
        // Now the chat was before.
        places.wish_close(&1);
        assert_eq!(places.follow(None, |_| false), Some(Chat));
    }

    #[test]
    fn a_tab_that_is_not_shown_or_was_only_replaced_changes_nothing() {
        let mut places = ShownPlaces::default();
        for place in [Tab(1), Chat, Tab(2)] {
            places.follow(Some(place), |_| true);
        }
        places.wish_close(&1);
        assert_eq!(places.follow(Some(Tab(2)), |tab| *tab != 1), None);
        assert_eq!(places.follow(Some(Tab(3)), |tab| *tab == 3), None);
    }

    #[test]
    fn a_closed_preview_leads_to_what_was_there_before() {
        let mut places = ShownPlaces::<u8>::default();
        for place in [Chat, Preview(1), Preview(2)] {
            places.follow(Some(place), |_| true);
        }
        assert_eq!(places.leave_preview(1), Some(Preview(2)));
        assert_eq!(places.leave_preview(2), Some(Chat));
        assert_eq!(ShownPlaces::<u8>::default().leave_preview(1), None);
    }
}
