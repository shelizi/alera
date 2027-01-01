//! How the editor assistant is asked for a change and how its answer is read and
//! placed. The rules are written down in `docs/chat-editor-context-20261231.md`
//! and its test data is shared with the classic app. All offsets are UTF-16 code
//! units; the editor counts bytes and converts at its own boundary.

/// This is an agreement with the Agent, not a limit on what it may do. The same
/// words as `managementEditAsk` of the classic app.
pub fn edit_ask(edit_id: &str, instructions: &str) -> String {
    let mut ask = format!(
        "This is the editor assistant. Never change the file named here with a \
         tool or a command: do not edit, write or patch it. To change it, answer \
         with one fenced block of at least four backticks, longer than any line of \
         backticks in it, tagged alera-edit:{edit_id}. It holds either the \
         replacement for the selection (the text to insert at the cursor when \
         nothing is selected), or, to change other places or more than the \
         selection, or when selectionTruncated is true, one or more parts written \
         as a line <<<<<<< SEARCH, the current lines exactly as they are and often \
         enough to occur once, a line ======= WITH, the new lines, and a line \
         >>>>>>> REPLACE. The editor shows the change in the code and writes it \
         only when the user accepts. Questions, other files and commands are \
         handled as usual."
    );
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

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EditReply {
    pub answer: String,
    pub proposal: Option<String>,
    pub edit_id: Option<String>,
}

/// The number of backticks that start a line, and what follows them.
fn fence_of(line: &str) -> Option<(usize, &str)> {
    let line = line.trim_end();
    let length = line.len() - line.trim_start_matches('`').len();
    (length >= 3).then(|| (length, &line[length..]))
}

fn edit_tag(info: &str) -> Option<&str> {
    let id = info
        .strip_prefix("alera-edit:")?
        .trim_end_matches([' ', '\t']);
    let valid = !id.is_empty()
        && id
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-');
    valid.then_some(id)
}

/// The last proposal in `reply`, with what is said around it. An answer without
/// a well formed block is only an answer.
pub fn edit_reply(reply: &str) -> EditReply {
    let lines: Vec<&str> = reply.split('\n').collect();
    let (mut fence, mut opened, mut info) = (0, 0, "");
    let mut found: Option<(usize, usize, &str)> = None;
    let mut size = 0;
    let mut ended_early = false;
    for (index, line) in lines.iter().enumerate() {
        let Some((length, rest)) = fence_of(line) else {
            continue;
        };
        if fence == 0 {
            (fence, opened, info) = (length, index, rest);
            // Such a block after a change was probably its real closing fence.
            ended_early |= found.is_some() && info.is_empty() && length >= size;
        } else if length >= fence && rest.is_empty() {
            if let Some(id) = edit_tag(info).filter(|_| fence >= 4) {
                found = Some((opened, index, id));
                size = fence;
                ended_early = false;
            }
            fence = 0;
        }
    }
    // A fence left over means that the content ended somewhere else than meant.
    let Some((first, last, id)) = found.filter(|_| fence == 0 && !ended_early) else {
        return EditReply {
            answer: reply.to_owned(),
            proposal: None,
            edit_id: None,
        };
    };
    let around: Vec<&str> = lines[..first]
        .iter()
        .chain(&lines[last + 1..])
        .copied()
        .collect();
    EditReply {
        answer: around.join("\n").trim().to_owned(),
        proposal: Some(lines[first + 1..last].join("\n")),
        edit_id: Some(id.to_owned()),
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
    fn replies_are_read_like_the_classic_app() {
        for case in cases("reply_parsing.json") {
            let read = edit_reply(text(&case, "reply"));
            assert_eq!(read.edit_id.as_deref(), case["editId"].as_str(), "{case}");
            assert_eq!(
                read.proposal.as_deref(),
                case["proposal"].as_str(),
                "{case}"
            );
            if let Some(answer) = case["answer"].as_str() {
                assert_eq!(read.answer, answer, "{case}");
            }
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
        assert!(edit_ask("1a2b3c4d", "").contains("tagged alera-edit:1a2b3c4d. It holds"));
        assert!(edit_ask("a", "Keep it short.").ends_with("as usual.\nKeep it short."));
    }
}
