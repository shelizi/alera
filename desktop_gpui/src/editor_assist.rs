//! How the editor assistant is asked for a change and how its answer is read and
//! placed. The rules are written down in `docs/chat-editor-context-20261231.md`
//! and its test data is shared with the classic app. All offsets are UTF-16 code
//! units; the editor counts bytes and converts at its own boundary.

/// For the prompt box of the editor, whose Agent has no tool that could do
/// more. The tag finds the request again in the history. The same words as
/// `managementEditorAssistAsk` of the classic app.
pub fn editor_assist_ask(edit_id: &str, instructions: &str) -> String {
    let ask = format!(
        "Editor assistant, request alera-edit:{edit_id}. Change the file named here \
         with alera.propose_edit. For other files or commands, tell the user to \
         press Continue in Chat."
    );
    with_instructions(ask, instructions)
}

fn with_instructions(mut ask: String, instructions: &str) -> String {
    if !instructions.is_empty() {
        ask.push('\n');
        ask.push_str(instructions);
    }
    ask
}

/// The conversation of one worktree: the UUID v5 both apps find without the
/// Host knowing what it is for.
pub fn conversation_id(workspace_id: &str, n: usize) -> String {
    let name = format!("alera:editor-assistant:{workspace_id}:{n}");
    uuid::Uuid::new_v5(&uuid::Uuid::NAMESPACE_URL, name.as_bytes()).to_string()
}

/// Under which key unsaved text counts as received by a conversation.
pub fn conversation_sent_key(conversation: &str, generation: &str) -> String {
    format!("{conversation}:{generation}")
}

/// The same for the group chat, or `None` when it has to be sent again every
/// time.
pub fn room_sent_key(recipients: &[&str], starts: bool) -> Option<String> {
    match recipients {
        [one] if !starts => Some(format!("room:{one}")),
        _ => None,
    }
}

const NEWLINE: u16 = b'\n' as u16;
const RETURN: u16 = b'\r' as u16;

fn units(text: &str) -> Vec<u16> {
    text.encode_utf16().collect()
}

/// What goes into `text` for a proposal that replaces `start` to `end`.
pub fn edit_insertion(text: &str, start: usize, end: usize, proposal: &str) -> String {
    let newline = if text.contains("\r\n") { "\r\n" } else { "\n" };
    let inserted = proposal.replace("\r\n", "\n").replace('\n', newline);
    if proposal.is_empty() || inserted.ends_with('\n') {
        return inserted;
    }
    let text = units(text);
    let whole_lines = if start < end {
        text.get(end - 1) == Some(&NEWLINE)
    } else {
        (start == 0 || text.get(start - 1) == Some(&NEWLINE))
            && text
                .get(start)
                .is_some_and(|unit| *unit != NEWLINE && *unit != RETURN)
    };
    if whole_lines {
        inserted + newline
    } else {
        inserted
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;

    fn cases(name: &str) -> Vec<Value> {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../packages/alera_management/test/fixtures/editor_assist")
            .join(name);
        serde_json::from_str(&std::fs::read_to_string(path).expect("shared fixtures")).unwrap()
    }

    fn text<'a>(case: &'a Value, key: &str) -> &'a str {
        case[key]
            .as_str()
            .unwrap_or_else(|| panic!("{key} in {case}"))
    }

    fn number(case: &Value, key: &str) -> usize {
        case[key]
            .as_u64()
            .unwrap_or_else(|| panic!("{key} in {case}")) as usize
    }

    #[test]
    fn conversation_ids_match_the_classic_app() {
        for case in cases("conversation_ids.json") {
            let id = conversation_id(text(&case, "workspaceId"), number(&case, "n"));
            assert_eq!(id, text(&case, "id"), "{case}");
        }
    }

    #[test]
    fn insertions_match_the_classic_app() {
        for case in cases("replacement.json") {
            let inserted = edit_insertion(
                text(&case, "text"),
                number(&case, "start"),
                number(&case, "end"),
                text(&case, "proposal"),
            );
            assert_eq!(inserted, text(&case, "inserted"), "{case}");
        }
    }

    #[test]
    fn sent_once_keys_match_the_classic_app() {
        for case in cases("sent_once_keys.json") {
            let key = if case["room"] == true {
                let recipients: Vec<&str> = case["recipients"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|one| one.as_str().unwrap())
                    .collect();
                room_sent_key(&recipients, case["startsWorker"] == true)
            } else {
                Some(conversation_sent_key(
                    text(&case, "conversation"),
                    text(&case, "generation"),
                ))
            };
            assert_eq!(key.as_deref(), case["key"].as_str(), "{case}");
        }
    }

    #[test]
    fn the_request_names_its_block_and_carries_the_instructions() {
        assert!(editor_assist_ask("1a2b3c4d", "").contains("request alera-edit:1a2b3c4d."));
        assert!(editor_assist_ask("a", "Keep it short.").ends_with("in Chat.\nKeep it short."));
    }
}
