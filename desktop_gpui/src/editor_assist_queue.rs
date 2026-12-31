//! The order of the editor assistant's requests in one worktree: one runs at a
//! time, each tab keeps what its last request brought, and nothing starts while
//! the conversation is being cleared.
use std::collections::{HashMap, VecDeque};

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum Clearing {
    #[default]
    No,
    /// The cancelled request has not ended yet.
    AfterRun,
    Archiving,
}

/// How a request ended.
pub enum AssistOutcome {
    Reply(String),
    Failed(String),
    Stopped,
}

pub struct AssistQueue<R> {
    waiting: VecDeque<R>,
    running: bool,
    clearing: Clearing,
    /// Per tab, with a number that changes with every reply.
    replies: HashMap<String, (String, u64)>,
    errors: HashMap<String, String>,
    count: u64,
}

impl<R> Default for AssistQueue<R> {
    fn default() -> Self {
        Self {
            waiting: VecDeque::new(),
            running: false,
            clearing: Clearing::No,
            replies: HashMap::new(),
            errors: HashMap::new(),
            count: 0,
        }
    }
}

impl<R> AssistQueue<R> {
    /// What an earlier request of `tab` brought goes away.
    pub fn push(&mut self, tab: &str, request: R) {
        self.replies.remove(tab);
        self.errors.remove(tab);
        self.waiting.push_back(request);
    }

    /// The request to run now, if any may.
    pub fn start(&mut self) -> Option<R> {
        if self.running || self.clearing != Clearing::No {
            return None;
        }
        let next = self.waiting.pop_front();
        self.running = next.is_some();
        next
    }

    /// True when the conversation is to be archived now.
    pub fn finish(&mut self, tab: &str, outcome: AssistOutcome) -> bool {
        self.running = false;
        if self.clearing == Clearing::AfterRun {
            self.clearing = Clearing::Archiving;
            return true;
        }
        match outcome {
            AssistOutcome::Reply(reply) => {
                self.count += 1;
                self.replies.insert(tab.to_owned(), (reply, self.count));
            }
            AssistOutcome::Failed(error) => {
                self.errors.insert(tab.to_owned(), error);
            }
            AssistOutcome::Stopped => {}
        }
        false
    }

    /// Drops everything. The caller cancels what runs. True when the
    /// conversation is to be archived now, otherwise `finish` says when.
    pub fn clear(&mut self) -> bool {
        self.waiting.clear();
        self.replies.clear();
        self.errors.clear();
        if self.clearing != Clearing::No {
            return false;
        }
        if self.running {
            self.clearing = Clearing::AfterRun;
            return false;
        }
        self.clearing = Clearing::Archiving;
        true
    }

    /// The conversation was archived, or that failed.
    pub fn cleared(&mut self) {
        self.clearing = Clearing::No;
    }

    pub fn waiting(&self) -> impl Iterator<Item = &R> {
        self.waiting.iter()
    }

    pub fn remove(&mut self, index: usize) {
        self.waiting.remove(index);
    }

    pub fn retain(&mut self, keep: impl FnMut(&R) -> bool) {
        self.waiting.retain(keep);
    }

    pub fn reply(&self, tab: &str) -> Option<(&str, u64)> {
        self.replies
            .get(tab)
            .map(|(reply, number)| (reply.as_str(), *number))
    }

    pub fn error(&self, tab: &str) -> Option<&str> {
        self.errors.get(tab).map(String::as_str)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_reply_stays_while_the_next_request_runs() {
        let mut queue = AssistQueue::default();
        queue.push("tab", 1);
        assert_eq!(queue.start(), Some(1));
        queue.push("tab", 2);
        assert_eq!(queue.start(), None);
        assert!(!queue.finish("tab", AssistOutcome::Reply("first".into())));
        assert_eq!(queue.start(), Some(2));
        assert_eq!(queue.reply("tab"), Some(("first", 1)));
        queue.finish("tab", AssistOutcome::Reply("second".into()));
        assert_eq!(queue.reply("tab"), Some(("second", 2)));
    }

    #[test]
    fn nothing_starts_until_the_conversation_is_cleared() {
        let mut queue = AssistQueue::default();
        queue.push("tab", 1);
        queue.start();
        assert!(!queue.clear());
        queue.push("tab", 2);
        assert_eq!(queue.start(), None);
        assert!(queue.finish("tab", AssistOutcome::Stopped));
        assert_eq!(queue.start(), None);
        queue.cleared();
        assert_eq!(queue.start(), Some(2));
    }

    #[test]
    fn an_idle_conversation_is_cleared_at_once() {
        let mut queue = AssistQueue::<u8>::default();
        assert!(queue.clear());
        assert!(!queue.clear());
    }
}
