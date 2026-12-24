//! Follow-ups written while a turn runs, and recall of earlier prompts.

pub(super) const QUEUE_LIMIT: usize = 20;

/// Sent one by one after normal turn ends. Any other end waits for a person.
#[derive(Default)]
pub(super) struct PromptQueue {
    items: std::collections::VecDeque<String>,
    pub paused: bool,
}

impl PromptQueue {
    pub fn items(&self) -> impl ExactSizeIterator<Item = &String> {
        self.items.iter()
    }
    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }
    pub fn is_full(&self) -> bool {
        self.items.len() >= QUEUE_LIMIT
    }
    pub fn push(&mut self, text: String) -> bool {
        if self.is_full() {
            return false;
        }
        self.items.push_back(text);
        true
    }
    /// Puts a message that could not be sent back at the front.
    pub fn restore(&mut self, text: String) {
        self.items.push_front(text);
        self.paused = true;
    }
    pub fn remove(&mut self, index: usize) -> Option<String> {
        let text = self.items.remove(index);
        if self.items.is_empty() {
            self.paused = false;
        }
        text
    }
    pub fn pause(&mut self) {
        self.paused = !self.items.is_empty();
    }
    /// The next message, once the last turn ended for `reason`.
    pub fn after_turn(&mut self, reason: Option<&str>) -> Option<String> {
        if self.paused || self.items.is_empty() {
            return None;
        }
        if reason != Some("end_turn") {
            self.pause();
            return None;
        }
        self.remove(0)
    }
}

/// Steps through earlier prompts from an empty draft. An edited recall is a
/// new draft and is left alone.
#[derive(Default)]
pub(super) struct PromptRecall {
    /// Distance from the newest prompt, and its text.
    current: Option<(usize, String)>,
}

impl PromptRecall {
    /// `prompts` runs from newest to oldest. Returns the new draft.
    pub fn step(&mut self, prompts: &[&str], draft: &str, older: bool) -> Option<String> {
        if self.current.as_ref().is_some_and(|(_, text)| text != draft) {
            self.current = None;
        }
        let next = match (&self.current, older) {
            (None, true) if draft.is_empty() => 0,
            (None, _) => return None,
            (Some((at, _)), true) => at + 1,
            (Some((0, _)), false) => {
                self.current = None;
                return Some(String::new());
            }
            (Some((at, _)), false) => at - 1,
        };
        // The oldest prompt stays put.
        let text = (*prompts.get(next)?).to_owned();
        self.current = Some((next, text.clone()));
        Some(text)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn management_bot_chat_queue_pauses_after_any_abnormal_end() {
        let mut queue = PromptQueue::default();
        assert_eq!(queue.after_turn(Some("end_turn")), None);
        for text in ["one", "two", "three"] {
            assert!(queue.push(text.into()));
        }
        assert_eq!(queue.after_turn(Some("end_turn")).as_deref(), Some("one"));
        for reason in [Some("cancelled"), Some("interrupted"), None] {
            queue.paused = false;
            assert_eq!(queue.after_turn(reason), None);
            assert!(queue.paused);
        }
        assert_eq!(
            queue.after_turn(Some("end_turn")),
            None,
            "paused stays paused"
        );
        queue.restore("one".into());
        assert_eq!(queue.items().collect::<Vec<_>>(), ["one", "two", "three"]);
        for _ in 0..3 {
            queue.remove(0);
        }
        assert!(queue.is_empty() && !queue.paused && queue.remove(0).is_none());
        for i in 0..QUEUE_LIMIT {
            assert!(queue.push(i.to_string()));
        }
        assert!(!queue.push("too many".into()));
    }

    #[test]
    fn management_bot_chat_recall_walks_prompts_and_keeps_edits() {
        let prompts = ["newest", "older"];
        let mut recall = PromptRecall::default();
        assert_eq!(recall.step(&prompts, "typing", true), None);
        assert_eq!(recall.step(&prompts, "", false), None);
        assert_eq!(recall.step(&prompts, "", true).as_deref(), Some("newest"));
        assert_eq!(
            recall.step(&prompts, "newest", true).as_deref(),
            Some("older")
        );
        assert_eq!(recall.step(&prompts, "older", true), None);
        assert_eq!(
            recall.step(&prompts, "older", false).as_deref(),
            Some("newest")
        );
        assert_eq!(recall.step(&prompts, "newest", false).as_deref(), Some(""));
        recall.step(&prompts, "", true);
        assert_eq!(recall.step(&prompts, "newest but edited", true), None);
    }
}
