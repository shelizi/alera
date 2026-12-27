//! Bot chats opened in the main work area. They belong to no Project and are
//! saved apart from Workspace tabs, so closing a Workspace never touches them.
use serde_json::{json, Value};
use std::{collections::HashSet, fs, io, path::Path};
use uuid::Uuid;

const FILE: &str = "management-bot-tabs-gpui-v1.json";
/// The conversation that the small window showed last.
const DOCK_FILE: &str = "management-dock-gpui-v1.json";
const MAX_BYTES: u64 = 65_536;
/// The group chat, which takes part as a tab like any other. Tabs saved when
/// each project had its own group name the project after it.
pub const ROOM_TAB: &str = "room:";

fn current(tab: &str) -> &str {
    if tab.starts_with(ROOM_TAB) {
        ROOM_TAB
    } else {
        tab
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BotTab {
    pub chat: String,
    /// Only for reading. The conversation is always found by its exact ID.
    pub label: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BotTabs {
    pub tabs: Vec<BotTab>,
    pub active: Option<String>,
    /// Whether the active chat covers the Workspace. Never saved: starting
    /// Alera must not cover it or move the keyboard away from a Terminal.
    pub visible: bool,
}

impl BotTabs {
    pub fn contains(&self, chat: &str) -> bool {
        self.tabs.iter().any(|tab| tab.chat == chat)
    }

    /// Shows the chat in place of the one that was there. The list beside it
    /// leads to the others.
    pub fn open(&mut self, chat: &str, label: &str) {
        let before = self.tabs.drain(..).find(|tab| tab.chat == chat);
        let label = if label.is_empty() {
            before.map(|tab| tab.label).unwrap_or_default()
        } else {
            label.to_owned()
        };
        self.tabs = vec![BotTab {
            chat: chat.to_owned(),
            label,
        }];
        self.active = Some(chat.to_owned());
        self.visible = true;
    }

    /// Closes only the view.
    pub fn close(&mut self, chats: &[String]) -> bool {
        if !self.tabs.iter().any(|tab| chats.contains(&tab.chat)) {
            return false;
        }
        *self = Self::default();
        true
    }

    pub fn load(directory: &Path) -> io::Result<Self> {
        Self::load_from(directory.join(FILE))
    }

    fn load_from(path: std::path::PathBuf) -> io::Result<Self> {
        match fs::metadata(&path) {
            Ok(meta) if meta.len() > MAX_BYTES => return Err(io::ErrorKind::InvalidData.into()),
            Ok(_) => {}
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Self::default()),
            Err(error) => return Err(error),
        }
        let value: Value = serde_json::from_slice(&fs::read(path)?)?;
        if value["version"] != 1 {
            return Err(io::ErrorKind::InvalidData.into());
        }
        let mut seen = HashSet::new();
        let tabs: Vec<BotTab> = value["tabs"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|row| {
                let chat = current(row["id"].as_str()?);
                let valid = chat == ROOM_TAB
                    || Uuid::parse_str(chat).is_ok_and(|id| id.to_string() == chat);
                (valid && seen.insert(chat.to_owned())).then(|| BotTab {
                    chat: chat.to_owned(),
                    label: row["label"].as_str().unwrap_or_default().to_owned(),
                })
            })
            .collect();
        let active = value["activeId"]
            .as_str()
            .map(current)
            .filter(|id| tabs.iter().any(|tab| tab.chat == *id))
            .or_else(|| tabs.first().map(|tab| tab.chat.as_str()))
            .map(str::to_owned);
        // An earlier version kept a tab for each chat.
        let tabs = tabs
            .into_iter()
            .filter(|tab| Some(&tab.chat) == active.as_ref())
            .collect();
        Ok(Self {
            tabs,
            active,
            visible: false,
        })
    }

    pub fn save(&self, directory: &Path) -> io::Result<()> {
        self.save_as(directory, FILE)
    }

    fn save_as(&self, directory: &Path, file: &str) -> io::Result<()> {
        fs::create_dir_all(directory)?;
        let tabs: Vec<Value> = self
            .tabs
            .iter()
            .map(|tab| json!({"id":tab.chat,"label":tab.label}))
            .collect();
        let mut temporary = tempfile::NamedTempFile::new_in(directory)?;
        serde_json::to_writer(
            &mut temporary,
            &json!({"version":1,"activeId":self.active,"tabs":tabs}),
        )?;
        temporary
            .persist(directory.join(file))
            .map_err(|error| error.error)?;
        Ok(())
    }
}

/// The group chat, until another conversation was opened there.
pub fn load_dock_chat(directory: &Path) -> String {
    let saved = BotTabs::load_from(directory.join(DOCK_FILE)).ok();
    let shown = saved.and_then(|saved| saved.active);
    shown.unwrap_or_else(|| ROOM_TAB.to_owned())
}

pub fn save_dock_chat(directory: &Path, chat: &str) -> io::Result<()> {
    let mut shown = BotTabs::default();
    shown.open(chat, "");
    shown.save_as(directory, DOCK_FILE)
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
    fn management_bot_tabs_hold_the_one_chat_that_is_shown() {
        let mut tabs = BotTabs::default();
        tabs.open(A, "Scout");
        tabs.open(A, "");
        assert_eq!(tabs.tabs[0].label, "Scout");
        tabs.open(B, "Helper");
        assert_eq!((tabs.tabs.len(), tabs.contains(A)), (1, false));
        assert_eq!((tabs.active.as_deref(), tabs.visible), (Some(B), true));
        assert!(!tabs.close(&[A.into()]));
        assert!(tabs.close(&[B.into()]));
        assert_eq!(tabs, BotTabs::default());
    }

    #[test]
    fn management_bot_tabs_reopen_behind_the_workspace() {
        let root = tempfile::tempdir().unwrap();
        assert_eq!(BotTabs::load(root.path()).unwrap(), BotTabs::default());
        let mut tabs = BotTabs::default();
        tabs.open(A, "偵察");
        tabs.open(B, "Helper");
        tabs.open(ROOM_TAB, "");
        tabs.save(root.path()).unwrap();
        tabs.visible = false;
        assert_eq!(BotTabs::load(root.path()).unwrap(), tabs);
        let damaged = json!({"version":1,"activeId":"x","tabs":[{"id":"../x"},{"id":A},{"id":A}]});
        fs::write(root.path().join(FILE), damaged.to_string()).unwrap();
        let loaded = BotTabs::load(root.path()).unwrap();
        assert_eq!((loaded.tabs.len(), loaded.active.as_deref()), (1, Some(A)));
        let several = json!({"version":1,"activeId":B,"tabs":[{"id":A},{"id":B}]});
        fs::write(root.path().join(FILE), several.to_string()).unwrap();
        let last = BotTabs::load(root.path()).unwrap();
        assert_eq!((last.tabs.len(), last.contains(B)), (1, true));
        let groups = json!({"version":1,"activeId":"room:b","tabs":[
            {"id":"room:a","label":"A"},{"id":"room:b"}]});
        fs::write(root.path().join(FILE), groups.to_string()).unwrap();
        let joined = BotTabs::load(root.path()).unwrap();
        assert_eq!(joined.tabs.len(), 1);
        assert_eq!(joined.active.as_deref(), Some(ROOM_TAB));
        fs::write(root.path().join(FILE), "{}").unwrap();
        assert!(BotTabs::load(root.path()).is_err());
    }

    #[test]
    fn management_bot_dock_starts_with_the_group_chat_and_keeps_the_last_one() {
        let root = tempfile::tempdir().unwrap();
        assert_eq!(load_dock_chat(root.path()), ROOM_TAB);
        save_dock_chat(root.path(), A).unwrap();
        assert_eq!(load_dock_chat(root.path()), A);
        assert_eq!(BotTabs::load(root.path()).unwrap(), BotTabs::default());
        save_dock_chat(root.path(), ROOM_TAB).unwrap();
        assert_eq!(load_dock_chat(root.path()), ROOM_TAB);
        fs::write(root.path().join(DOCK_FILE), "{").unwrap();
        assert_eq!(load_dock_chat(root.path()), ROOM_TAB);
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
