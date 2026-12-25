//! Bot chats opened in the main work area. They belong to no Project and are
//! saved apart from Workspace tabs, so closing a Workspace never touches them.
use serde_json::{json, Value};
use std::{collections::HashSet, fs, io, path::Path};
use uuid::Uuid;

const FILE: &str = "management-bot-tabs-gpui-v1.json";
const MAX_BYTES: u64 = 65_536;
const MAX_TABS: usize = 50;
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

    /// Shows the chat, reusing its tab when there is one.
    pub fn open(&mut self, chat: &str, label: &str) -> bool {
        if let Some(tab) = self.tabs.iter_mut().find(|tab| tab.chat == chat) {
            if !label.is_empty() {
                tab.label = label.to_owned();
            }
        } else if self.tabs.len() < MAX_TABS {
            self.tabs.push(BotTab {
                chat: chat.to_owned(),
                label: label.to_owned(),
            });
        } else {
            return false;
        }
        self.active = Some(chat.to_owned());
        self.visible = true;
        true
    }

    /// Closes only the views.
    pub fn close(&mut self, chats: &[String]) -> bool {
        let index = self.position().unwrap_or(0);
        let before = self.tabs.len();
        self.tabs.retain(|tab| !chats.contains(&tab.chat));
        if self.tabs.len() == before {
            return false;
        }
        if self.position().is_none() {
            let next = index.min(self.tabs.len().saturating_sub(1));
            self.active = self.tabs.get(next).map(|tab| tab.chat.clone());
        }
        self.visible &= !self.tabs.is_empty();
        true
    }

    pub fn cycle(&mut self, forward: bool) {
        let Some(index) = self.position() else {
            return;
        };
        let count = self.tabs.len();
        let next = (index + if forward { 1 } else { count - 1 }) % count;
        self.active = Some(self.tabs[next].chat.clone());
    }

    fn position(&self) -> Option<usize> {
        self.tabs
            .iter()
            .position(|tab| Some(&tab.chat) == self.active.as_ref())
    }

    pub fn load(directory: &Path) -> io::Result<Self> {
        let path = directory.join(FILE);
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
            .take(MAX_TABS)
            .collect();
        let active = value["activeId"]
            .as_str()
            .map(current)
            .filter(|id| tabs.iter().any(|tab| tab.chat == *id))
            .or_else(|| tabs.first().map(|tab| tab.chat.as_str()))
            .map(str::to_owned);
        Ok(Self {
            tabs,
            active,
            visible: false,
        })
    }

    pub fn save(&self, directory: &Path) -> io::Result<()> {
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
            .persist(directory.join(FILE))
            .map_err(|error| error.error)?;
        Ok(())
    }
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
    fn management_bot_tabs_never_duplicate_and_fall_back_when_closed() {
        let mut tabs = BotTabs::default();
        assert!(tabs.open(A, "Scout") && tabs.open(B, "Helper") && tabs.open(A, ""));
        assert_eq!(tabs.tabs.len(), 2);
        assert_eq!(tabs.tabs[0].label, "Scout");
        tabs.cycle(true);
        assert_eq!(tabs.active.as_deref(), Some(B));
        tabs.cycle(false);
        assert_eq!(tabs.active.as_deref(), Some(A));
        assert!(tabs.close(&[A.into()]));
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
