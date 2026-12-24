//! Continuing a conversation in a new Agent session: with another Agent, from
//! an earlier message, or in a new chat. A session cannot be edited or read by
//! others, so the next one starts fresh and reads what was said so far.
use super::*;
use crate::management_bot_instructions::runtime_of;

const MAX_TRANSCRIPT: usize = 2 * 1024 * 1024;

/// Kept outside the Agent folder. Its presence means the next message still
/// has to point at the transcript.
fn marker(folder: &Path, session: &str) -> Option<PathBuf> {
    Some(
        runtime_of(folder)?
            .join("management-agent-handoffs")
            .join(session),
    )
}

/// Readable text of the conversation. When it is too long the oldest part is
/// left out and that is said.
pub(crate) fn transcript(events: &[Value]) -> String {
    let mut text = String::new();
    let mut agent = false;
    for event in events {
        match event["kind"].as_str() {
            Some("userPrompt") => {
                text.push_str("\n\n## User\n\n");
                text.push_str(event["text"].as_str().unwrap_or_default());
                for item in event["attachments"].as_array().into_iter().flatten() {
                    if let Some(path) = item["path"].as_str() {
                        text.push_str(&format!("\n\n(Attached: {path})"));
                    }
                }
                agent = false;
            }
            Some("historyGap" | "omitted") => {
                text.push_str("\n\n(Part of the conversation was not kept.)");
                agent = false;
            }
            Some("update") => {
                let update = &event["update"];
                if update["sessionUpdate"] == "agent_message_chunk" {
                    if !std::mem::replace(&mut agent, true) {
                        text.push_str("\n\n## Agent\n\n");
                    }
                    text.push_str(update["content"]["text"].as_str().unwrap_or_default());
                } else if update["sessionUpdate"] == "tool_call" {
                    if let Some(title) = update["title"].as_str() {
                        text.push_str(&format!("\n\n(Used a tool: {title})"));
                        agent = false;
                    }
                }
            }
            _ => {}
        }
    }
    let mut from = text.len().saturating_sub(MAX_TRANSCRIPT);
    while !text.is_char_boundary(from) {
        from += 1;
    }
    let gap = if from > 0 {
        "\n\n(The oldest part was left out.)"
    } else {
        ""
    };
    format!("# Earlier conversation{gap}{}\n", &text[from..])
}

/// `choices` says whether the model and mode still fit the next session.
pub(crate) fn prepare(
    folder: &Path,
    session: &str,
    transcript: &str,
    choices: bool,
) -> std::io::Result<()> {
    let marker = marker(folder, session).ok_or(std::io::ErrorKind::NotFound)?;
    alera_core::runtime::prepare_private_runtime_directory(folder)?;
    if let Some(parent) = marker.parent() {
        alera_core::runtime::prepare_private_runtime_directory(parent)?;
    }
    let path = folder.join(format!("earlier-chat-{session}.md"));
    std::fs::write(&path, transcript)?;
    if let (false, Some(choices)) = (choices, lifecycle::choice_file(folder, session)) {
        let _ = std::fs::remove_file(choices);
    }
    std::fs::write(marker, path.display().to_string())
}

/// Nothing was said before, so there is nothing to read.
pub(crate) fn discard(folder: &Path, session: &str) {
    introduced(folder, session);
    let _ = std::fs::remove_file(folder.join(format!("earlier-chat-{session}.md")));
}

/// What the Agent receives; the chat keeps showing what the user wrote.
pub(super) fn introduce(folder: &Path, session: &str, text: &str) -> Option<String> {
    // A command has to come first in a message. The next one introduces it.
    if text.starts_with('/') {
        return None;
    }
    let path = std::fs::read_to_string(marker(folder, session)?).ok()?;
    let full = format!(
        "[This conversation started earlier, in another session. Read the file `{path}` first. It is our shared history, so continue from there without repeating it.]\n\n{text}"
    );
    (full.len() <= acp::MAX_PROMPT_BYTES).then_some(full)
}

pub(super) fn introduced(folder: &Path, session: &str) {
    if let Some(marker) = marker(folder, session) {
        let _ = std::fs::remove_file(marker);
    }
}

impl ManagementAgent {
    /// Closes the Agent of an idle conversation and forgets it once every
    /// message is stored. False means it is still working or closing. The
    /// provider session is given up, so it gets no time to save itself: some
    /// adapters need nearly five seconds for that, and the Host waits here.
    pub(crate) async fn release(&mut self, id: &str) -> bool {
        self.discard(id, true);
        if self.close_for_archive(id).is_err() {
            self.discard(id, false);
            return false;
        }
        for _ in 0..100 {
            if !self.named_is_active(id) {
                break;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        if self.named_is_active(id) {
            return false;
        }
        if !self.named.contains_key(id) {
            return true;
        }
        if self.flush_named(id).await.is_err() {
            return false;
        }
        self.named.remove(id);
        true
    }

    fn discard(&self, id: &str, value: bool) {
        if let Some(run) = self.named.get(id) {
            state(&run.shared).discarded = value;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_next_agent_is_pointed_at_the_whole_conversation_once() {
        let root = tempfile::tempdir().unwrap();
        let folder = root.path().join("bots").join("bot");
        let events = [
            json!({"kind":"userPrompt","text":"Which branch?"}),
            json!({"kind":"update","update":{"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":"It is "}}}),
            json!({"kind":"update","update":{"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":"main."}}}),
        ];
        let text = transcript(&events);
        assert!(text.contains("## User\n\nWhich branch?\n\n## Agent\n\nIt is main."));
        assert!(introduce(&folder, "chat", "Next").is_none());
        prepare(&folder, "chat", &text, false).unwrap();
        assert!(introduce(&folder, "chat", "/review").is_none());
        let sent = introduce(&folder, "chat", "Next").unwrap();
        assert!(sent.ends_with("\n\nNext") && sent.contains("earlier-chat-chat.md"));
        assert!(introduce(&folder, "chat", &"x".repeat(acp::MAX_PROMPT_BYTES)).is_none());
        introduced(&folder, "chat");
        assert!(introduce(&folder, "chat", "Next").is_none());
        assert_eq!(
            std::fs::read_to_string(folder.join("earlier-chat-chat.md")).unwrap(),
            text
        );
        let long = [json!({"kind":"userPrompt","text":"長".repeat(MAX_TRANSCRIPT)})];
        assert!(transcript(&long).starts_with("# Earlier conversation\n\n(The oldest"));
    }
}
