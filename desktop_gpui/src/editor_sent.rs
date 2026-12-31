//! Which unsaved text each conversation already has. The chat at the lower right
//! and the editor assistant write into the same conversations, so they share one
//! record and forget together.
use crate::editor_chat_context::{split_editor_context, with_editor_context, EditorChatContext};
use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};

/// A hash of the text per conversation and tab.
#[derive(Default)]
pub struct SentText(Mutex<HashMap<(String, String), u64>>);

impl SentText {
    /// The record of the whole app.
    pub fn app() -> Arc<Self> {
        static APP: OnceLock<Arc<SentText>> = OnceLock::new();
        APP.get_or_init(Default::default).clone()
    }

    fn sent(&self) -> MutexGuard<'_, HashMap<(String, String), u64>> {
        self.0
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// Also every generation and recipient under `conversation`.
    pub fn forget(&self, conversation: &str) {
        let under = format!("{conversation}:");
        self.sent()
            .retain(|(one, _), _| one != conversation && !one.starts_with(&under));
    }

    /// `words` with `context`, without the text of the file when `conversation`
    /// already has it.
    pub fn message(
        &self,
        words: &str,
        conversation: Option<&str>,
        mut context: EditorChatContext,
        max_bytes: usize,
    ) -> String {
        // A command such as `/compact` may make the Agent forget.
        if let Some(one) = conversation.filter(|_| words.starts_with('/')) {
            self.forget(one);
        }
        let hash = {
            use std::hash::{Hash, Hasher};
            let mut hasher = std::collections::hash_map::DefaultHasher::new();
            context.content.hash(&mut hasher);
            hasher.finish()
        };
        let key = conversation.map(|one| (one.to_owned(), context.tab_id.clone()));
        let mut sent = self.sent();
        if context.content_state == "full"
            && key.as_ref().and_then(|key| sent.get(key)) == Some(&hash)
        {
            context.content.clear();
            context.content_state = "unchanged".into();
        }
        let text = with_editor_context(words, Some(&context), max_bytes);
        let went = split_editor_context(&text).1;
        if let Some(key) = key.filter(|_| went.is_some_and(|one| one.content_state == "full")) {
            sent.insert(key, hash);
        }
        text
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn context() -> EditorChatContext {
        EditorChatContext {
            v: 1,
            tab_id: "tab".into(),
            path: "a.rs".into(),
            content: "fn main() {}".into(),
            content_state: "full".into(),
            ..Default::default()
        }
    }

    fn state(record: &SentText, words: &str, conversation: &str) -> String {
        let text = record.message(words, Some(conversation), context(), 65536);
        split_editor_context(&text).1.unwrap().content_state
    }

    #[test]
    fn what_one_side_sent_or_forgot_holds_for_the_other() {
        let record = SentText::default();
        assert_eq!(state(&record, "from the box", "chat:1"), "full");
        assert_eq!(state(&record, "from the chat", "chat:1"), "unchanged");
        assert_eq!(
            record.message("/compact", Some("chat:1"), context(), 65536),
            "/compact"
        );
        assert_eq!(state(&record, "after compact", "chat:1"), "full");
        record.forget("chat");
        assert_eq!(state(&record, "again", "chat:1"), "full");
    }

    #[test]
    fn the_app_has_one_record() {
        assert!(Arc::ptr_eq(&SentText::app(), &SentText::app()));
    }
}
