//! The chats in the main work area. They belong to no Project, so switching or
//! closing a Workspace never touches them.
use serde_json::{json, Value};
use std::{fs, io, path::Path};
use uuid::Uuid;

/// The conversation that the small window showed last.
const DOCK_FILE: &str = "management-dock-gpui-v1.json";
const MAX_BYTES: u64 = 65_536;
/// The group chat. Saved places from when each project had its own group name
/// the project after it.
pub const ROOM_TAB: &str = "room:";

/// The one tab for the group chat and the chats of Bots, at the far left of the
/// file tabs. Neither what it shows nor that it was open is saved: starting
/// Alera shows the last file or Terminal.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChatTab {
    /// What the tab shows, the group chat or the ID of a conversation.
    pub active: String,
    /// Whether it covers the Workspace.
    pub visible: bool,
    /// The file of a message that is shown instead, in a tab of its own.
    pub file: Option<u64>,
}

impl Default for ChatTab {
    fn default() -> Self {
        Self { active: ROOM_TAB.to_owned(), visible: false, file: None }
    }
}

impl ChatTab {
    pub fn open(&mut self, chat: &str) {
        self.active = chat.to_owned();
        self.visible = true;
        self.file = None;
    }

    /// The group chat takes the place of a conversation that is gone.
    pub fn forget(&mut self, chats: &[String]) -> bool {
        let gone = chats.contains(&self.active);
        if gone {
            self.active = ROOM_TAB.to_owned();
        }
        gone
    }
}

/// The group chat, until another conversation was opened there.
pub fn load_dock_chat(directory: &Path) -> String {
    let saved = read_dock_chat(&directory.join(DOCK_FILE)).ok().flatten();
    saved.unwrap_or_else(|| ROOM_TAB.to_owned())
}

fn read_dock_chat(path: &Path) -> io::Result<Option<String>> {
    if fs::metadata(path)?.len() > MAX_BYTES {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let value: Value = serde_json::from_slice(&fs::read(path)?)?;
    let chat = value["activeId"].as_str().filter(|_| value["version"] == 1);
    let known = |chat: &&str| {
        chat.starts_with(ROOM_TAB) || Uuid::parse_str(chat).is_ok_and(|id| id.to_string() == *chat)
    };
    let chat = chat.filter(known);
    Ok(chat.map(|chat| if chat.starts_with(ROOM_TAB) { ROOM_TAB } else { chat }.to_owned()))
}

pub fn save_dock_chat(directory: &Path, chat: &str) -> io::Result<()> {
    fs::create_dir_all(directory)?;
    let mut temporary = tempfile::NamedTempFile::new_in(directory)?;
    let saved = json!({"version":1,"activeId":chat,"tabs":[{"id":chat,"label":""}]});
    serde_json::to_writer(&mut temporary, &saved)?;
    temporary.persist(directory.join(DOCK_FILE)).map_err(|error| error.error)?;
    Ok(())
}

/// A dropped path as plain text for a prompt. This is prose for an Agent, not
/// a shell command, so nothing is escaped. `before` and `after` are the draft
/// around the caret.
pub fn dropped_path_text(path: &Path, before: &str, after: &str) -> Option<String> {
    let path = path.to_str()?;
    if path.is_empty() || path.chars().any(char::is_control) {
        return None;
    }
    let quote = match (path.contains(char::is_whitespace), path.contains('`')) {
        (false, _) => "",
        (true, false) => "`",
        (true, true) => "\"",
    };
    let lead = if before.is_empty() || before.ends_with(char::is_whitespace) {
        ""
    } else {
        " "
    };
    let trail = if after.starts_with(char::is_whitespace) {
        ""
    } else {
        " "
    };
    Some(format!("{lead}{quote}{path}{quote}{trail}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    const A: &str = "00000000-0000-4000-8000-000000000011";
    const B: &str = "00000000-0000-4000-8000-000000000012";

    #[test]
    fn management_bot_tab_shows_one_chat_and_starts_behind_the_workspace() {
        let mut tab = ChatTab::default();
        assert_eq!((tab.active.as_str(), tab.visible), (ROOM_TAB, false));
        tab.open(A);
        assert_eq!((tab.active.as_str(), tab.visible), (A, true));
        assert!(!tab.forget(&[B.into()]));
        assert!(tab.forget(&[B.into(), A.into()]));
        assert_eq!((tab.active.as_str(), tab.visible), (ROOM_TAB, true));
    }

    #[test]
    fn management_bot_dock_starts_with_the_group_chat_and_keeps_the_last_one() {
        let root = tempfile::tempdir().unwrap();
        assert_eq!(load_dock_chat(root.path()), ROOM_TAB);
        save_dock_chat(root.path(), A).unwrap();
        assert_eq!(load_dock_chat(root.path()), A);
        save_dock_chat(root.path(), ROOM_TAB).unwrap();
        assert_eq!(load_dock_chat(root.path()), ROOM_TAB);
        for damaged in ["{", "{}", r#"{"version":1,"activeId":"../x"}"#] {
            fs::write(root.path().join(DOCK_FILE), damaged).unwrap();
            assert_eq!(load_dock_chat(root.path()), ROOM_TAB);
        }
    }

    #[test]
    fn management_bot_tabs_drop_paths_as_plain_text() {
        let text = |path: &str, before, after| dropped_path_text(Path::new(path), before, after);
        assert_eq!(text("/a/b", "", "").as_deref(), Some("/a/b "));
        assert_eq!(
            text("/工作 區/b", "see", " now").as_deref(),
            Some(" `/工作 區/b`")
        );
        assert_eq!(text("/a `b", "", "").as_deref(), Some("\"/a `b\" "));
        assert!(text("/a\nb", "", "").is_none());
    }
}
