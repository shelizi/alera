//! Follow-ups written while a turn runs, and recall of earlier prompts.
use super::{chat_project::ChatProject, management_center::ManagementAttachment};

pub(super) const QUEUE_LIMIT: usize = 20;

/// Everything one message consists of.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Prompt {
    pub text: String,
    pub files: Vec<ManagementAttachment>,
    /// What it is about.
    pub project: Option<ChatProject>,
}

impl Prompt {
    pub fn is_empty(&self) -> bool {
        self.text.trim().is_empty() && self.files.is_empty()
    }
    pub fn request(&self) -> serde_json::Value {
        let mut payload = serde_json::json!({"text":self.text});
        if !self.files.is_empty() {
            let files = self.files.iter().filter_map(ManagementAttachment::request);
            payload["attachments"] = files.collect();
        }
        if let Some(project) = &self.project {
            payload["projectId"] = project.id.as_str().into();
        }
        payload
    }
    /// One line is enough to recognize it.
    pub fn preview(&self) -> &str {
        let text = self.text.trim().lines().next().unwrap_or_default();
        match self.files.first() {
            Some(file) if text.is_empty() => &file.name,
            _ => text,
        }
    }
}

/// Sent one by one after normal turn ends. Any other end waits for a person.
#[derive(Default)]
pub(super) struct PromptQueue {
    items: std::collections::VecDeque<Prompt>,
    pub paused: bool,
    /// The turn that makes way for the first message.
    steering: Option<String>,
}

impl PromptQueue {
    pub fn items(&self) -> impl ExactSizeIterator<Item = &Prompt> {
        self.items.iter()
    }
    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }
    pub fn is_full(&self) -> bool {
        self.items.len() >= QUEUE_LIMIT
    }
    pub fn push(&mut self, prompt: Prompt) -> bool {
        if self.is_full() {
            return false;
        }
        self.items.push_back(prompt);
        true
    }
    /// Puts a message that could not be sent back at the front.
    pub fn restore(&mut self, prompt: Prompt) {
        self.items.push_front(prompt);
        self.steering = None;
        self.paused = true;
    }
    pub fn remove(&mut self, index: usize) -> Option<Prompt> {
        let prompt = self.items.remove(index);
        if index == 0 {
            self.steering = None;
        }
        if self.items.is_empty() {
            self.paused = false;
        }
        prompt
    }
    /// Puts a message first and lets it replace the running `turn`.
    pub fn steer(&mut self, index: usize, turn: String) {
        if let Some(prompt) = self.items.remove(index) {
            self.items.push_front(prompt);
            self.steering = Some(turn);
        }
    }
    /// What a working Agent can get right now. A command has to wait, because
    /// among other messages the Agent would not see that it is one.
    pub fn take_for_now(&mut self) -> Option<Prompt> {
        if self.paused || self.steering.is_some() {
            return None;
        }
        let at = self.items.iter().position(|item| !item.text.starts_with('/'))?;
        self.remove(at)
    }
    /// It was refused before it was sent, so the order goes on.
    pub fn refused(&mut self, prompt: Prompt) {
        self.items.push_front(prompt);
    }
    pub fn steering(&self) -> Option<&str> {
        self.steering.as_deref()
    }
    pub fn pause(&mut self) {
        self.steering = None;
        self.paused = !self.items.is_empty();
    }
    /// The next message, once the last turn ended for `reason`.
    pub fn after_turn(&mut self, reason: Option<&str>) -> Option<Prompt> {
        if self.steering.is_some() && reason.is_some() {
            return self.remove(0);
        }
        self.steering = None;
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

    fn prompt(text: &str) -> Prompt {
        Prompt {
            text: text.into(),
            ..Default::default()
        }
    }
    fn texts(queue: &PromptQueue) -> Vec<&str> {
        queue.items().map(|prompt| prompt.text.as_str()).collect()
    }

    #[test]
    fn management_bot_chat_queue_pauses_after_any_abnormal_end() {
        let mut queue = PromptQueue::default();
        assert_eq!(queue.after_turn(Some("end_turn")), None);
        for text in ["one", "two", "three"] {
            assert!(queue.push(prompt(text)));
        }
        assert_eq!(queue.after_turn(Some("end_turn")), Some(prompt("one")));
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
        queue.restore(prompt("one"));
        assert_eq!(texts(&queue), ["one", "two", "three"]);
        for _ in 0..3 {
            queue.remove(0);
        }
        assert!(queue.is_empty() && !queue.paused && queue.remove(0).is_none());
        for i in 0..QUEUE_LIMIT {
            assert!(queue.push(prompt(&i.to_string())));
        }
        assert!(!queue.push(prompt("too many")));
    }

    #[test]
    fn management_bot_chat_steering_sends_one_first_and_keeps_the_rest_moving() {
        let mut queue = PromptQueue::default();
        for text in ["one", "two", "three"] {
            queue.push(prompt(text));
        }
        queue.steer(2, "turn".into());
        assert_eq!(texts(&queue), ["three", "one", "two"]);
        assert_eq!(queue.steering(), Some("turn"));
        assert_eq!(queue.after_turn(Some("cancelled")), Some(prompt("three")));
        assert!(!queue.paused && queue.steering().is_none());
        assert_eq!(queue.after_turn(Some("end_turn")), Some(prompt("one")));
        // Taking the message back also takes back the wish.
        queue.steer(0, "turn".into());
        queue.push(prompt("four"));
        queue.remove(0);
        assert_eq!(queue.after_turn(Some("cancelled")), None);
        assert!(queue.paused);
        // An Agent that is gone is not a turn that made way.
        queue.steer(0, "turn".into());
        assert_eq!(queue.after_turn(None), None);
        assert!(queue.steering().is_none());
        assert_eq!(texts(&queue), ["four"]);
    }

    #[test]
    fn management_bot_chat_queue_keeps_attachments() {
        let picture = Prompt {
            text: String::new(),
            files: vec![ManagementAttachment {
                name: "a.png".into(),
                path: Some("C:/a.png".into()),
                id: None,
                image: true,
            }],
            project: Some(ChatProject { id: "p".into(), name: "Alera".into() }),
        };
        assert!(!picture.is_empty() && prompt(" ").is_empty());
        assert_eq!(picture.preview(), "a.png");
        assert_eq!(picture.request()["projectId"], "p");
        assert!(prompt("a").request().get("projectId").is_none());
        assert_eq!(prompt("\n first\nsecond").preview(), "first");
        let mut queue = PromptQueue::default();
        queue.push(picture.clone());
        let sent = queue.after_turn(Some("end_turn")).unwrap();
        queue.restore(sent);
        assert_eq!(queue.remove(0), Some(picture));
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

    /// The relay of the Host is tested with the same file.
    #[test]
    fn management_bot_chat_prompts_are_those_the_relay_takes() {
        let known: serde_json::Value =
            serde_json::from_str(include_str!("../../tests/fixtures/management_requests.json"))
                .unwrap();
        let mut built = Prompt {
            text: "Also this".into(),
            files: vec![ManagementAttachment {
                name: "a.png".into(),
                path: Some("C:/a.png".into()),
                id: None,
                image: true,
            }],
            project: Some(ChatProject { id: "p".into(), name: "Alera".into() }),
        }
        .request();
        for key in ["managementSessionId", "generation"] {
            built[key] = known["prompt"][0][key].clone();
        }
        assert_eq!(built, known["prompt"][0]);
        built["meanwhile"] = true.into();
        assert_eq!(built, known["prompt"][1]);
    }

    #[test]
    fn management_queue_gives_a_working_agent_all_but_commands() {
        let mut queue = PromptQueue::default();
        for text in ["/compact", "one", "two"] {
            queue.push(Prompt { text: text.into(), ..Default::default() });
        }
        let text = |prompt: Option<Prompt>| prompt.map(|prompt| prompt.text);
        assert_eq!(text(queue.take_for_now()).as_deref(), Some("one"));
        assert_eq!(text(queue.take_for_now()).as_deref(), Some("two"));
        assert_eq!(text(queue.take_for_now()), None);
        queue.steer(0, "turn".into());
        queue.push(Prompt { text: "three".into(), ..Default::default() });
        assert_eq!(text(queue.take_for_now()), None);
    }
}
