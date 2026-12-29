//! Where someone was in each Bot chat, for the next start. It holds no words
//! of a chat.
use serde::{Deserialize, Serialize};
use std::{collections::HashMap, fs, io, path::Path, sync::Mutex};

const FILE: &str = "management-chat-places-v1.json";
const MAX_BYTES: u64 = 256 * 1024;
const MAX_PLACES: usize = 200;

/// The page and the small window write to the same file.
static WRITING: Mutex<()> = Mutex::new(());

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ChatPlace {
    /// The uppermost row on screen and how much of it was above.
    pub row: String,
    pub offset: f32,
    /// The newest message, and its length to tell whether it has grown.
    pub last: String,
    pub length: usize,
    /// The newest message was followed.
    pub ended: bool,
}

pub fn load_places(directory: &Path) -> HashMap<String, ChatPlace> {
    let path = directory.join(FILE);
    if !fs::metadata(&path).is_ok_and(|file| file.len() <= MAX_BYTES) {
        return HashMap::new();
    }
    let saved = fs::read(path).ok();
    saved
        .and_then(|saved| serde_json::from_slice(&saved).ok())
        .unwrap_or_default()
}

/// Leaves the places of the other chats as they are.
pub fn save_places(directory: &Path, changed: HashMap<String, ChatPlace>) -> io::Result<()> {
    let _writing = WRITING.lock().unwrap_or_else(|broken| broken.into_inner());
    let mut places = load_places(directory);
    if places.len() + changed.len() > MAX_PLACES {
        places.clear();
    }
    places.extend(changed);
    fs::create_dir_all(directory)?;
    let mut temporary = tempfile::NamedTempFile::new_in(directory)?;
    serde_json::to_writer(&mut temporary, &places)?;
    let saved = temporary.persist(directory.join(FILE));
    saved.map(|_| ()).map_err(|error| error.error)
}

#[cfg(test)]
#[test]
fn management_chat_places_survive_a_restart() {
    let root = tempfile::tempdir().unwrap();
    let place = |offset| ChatPlace {
        row: "g:4".into(),
        offset,
        last: "g:9".into(),
        length: 12,
        ended: true,
    };
    assert!(load_places(root.path()).is_empty());
    save_places(root.path(), HashMap::from([("a".into(), place(3.))])).unwrap();
    save_places(root.path(), HashMap::from([("b".into(), place(4.))])).unwrap();
    let saved = load_places(root.path());
    assert_eq!((&saved["a"], &saved["b"]), (&place(3.), &place(4.)));
    fs::write(root.path().join(FILE), "{").unwrap();
    assert!(load_places(root.path()).is_empty());
}
