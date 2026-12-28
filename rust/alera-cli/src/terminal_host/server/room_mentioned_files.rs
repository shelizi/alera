//! Files that a message names in its words. The apps show them below it, like
//! files that came with it.
//!
//! The desktop app reads them itself, as the user could. For a phone the Host
//! is the guard: anybody who writes into the chat could name any file, so it
//! gets pictures, and other files only from the folders Alera works in, and
//! never what looks like a secret or what the user wrote there.
use super::room_requests::stored;
use super::ServerActor;
use crate::terminal_host::host_error::HostResult;
use alera_core::runtime::{RoomAttachment, RoomAuthor, RoomMessage, RuntimeStore};
use std::collections::{HashMap, HashSet};
use std::path::{Component, Path, PathBuf};
use std::time::Duration;

const MAX_NAMED: usize = 12;
const MAX_TRIED: usize = 60;
const MAX_TEXT: usize = 64 * 1024;
/// A drive of the network may not answer. The chat comes without its files.
const DEADLINE: Duration = Duration::from_millis(1500);
const PICTURES: [&str; 6] = ["png", "jpg", "jpeg", "gif", "webp", "bmp"];

/// What could be a path, longest first where its end is not clear.
fn candidates(text: &str) -> Vec<String> {
    let mut found = Vec::new();
    let mut end = text.len().min(MAX_TEXT);
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    let text = &text[..end];
    // Inside of quotes a path may hold spaces.
    for (open, close) in [('`', '`'), ('"', '"'), ('「', '」'), ('(', ')'), ('<', '>')] {
        for line in text.lines() {
            let mut rest = line;
            while let Some((_, after)) = rest.split_once(open) {
                let Some((inside, next)) = after.split_once(close) else {
                    break;
                };
                found.push(inside.trim().to_owned());
                rest = next;
            }
        }
    }
    let ends = |c: char| {
        c.is_whitespace() || "`\"'<>|*?「」『』（），。；、！？：【】《》".contains(c)
    };
    for word in text.split(ends) {
        let word = word.trim_start_matches(['(', '[', '{']);
        found.push(word.to_owned());
        // Words may stand before it without a space, above all in Chinese.
        let mut before = None;
        let start = word.char_indices().find_map(|(at, c)| {
            let after_words = before.replace(c).is_some_and(|c: char| !c.is_ascii());
            let rest = word[at..].as_bytes();
            let drive = rest.len() > 3 && c.is_ascii_alphabetic() && rest[1] == b':';
            let root = c == '/' && cfg!(unix) || drive && matches!(rest[2], b'\\' | b'/');
            (after_words && root).then_some(at)
        });
        let word = &word[start.unwrap_or(0)..];
        found.push(word.to_owned());
        // Words may follow without a space, above all in Chinese.
        let after_name = word.char_indices().rev().find_map(|(at, c)| {
            let ending = word[at + c.len_utf8()..].char_indices();
            let plain = ending.take_while(|(_, c)| c.is_ascii_alphanumeric());
            let length = plain.map(|(at, _)| at + 1).last().unwrap_or(0);
            (c == '.' && (1..=8).contains(&length)).then_some(at + 1 + length)
        });
        if let Some(end) = after_name.filter(|end| *end < word.len()) {
            found.push(word[..end].to_owned());
        }
    }
    found
}

/// Without the line a compiler names, and without the end of a sentence.
fn bare(name: &str) -> &str {
    let mut name = name.trim_end_matches(['.', ',', ';', ':', ')', ']', '}', '!']);
    for _ in 0..2 {
        match name.rsplit_once(':') {
            Some((before, line))
                if before.len() > 1
                    && !line.is_empty()
                    && line.bytes().all(|b| b.is_ascii_digit() || b == b'-') =>
            {
                name = before;
            }
            _ => break,
        }
    }
    name
}

/// `name` in the folder of the work the message is about, or as it is.
fn place(name: &str, folder: Option<&Path>) -> Option<PathBuf> {
    let name = bare(name);
    // Only asking for a file of another computer would sign in there.
    let elsewhere = name.starts_with("\\\\") || name.starts_with("//");
    if name.len() < 4 || name.len() > 1024 || elsewhere || name.contains("://") {
        return None;
    }
    let path = Path::new(name);
    if path.is_absolute() {
        return Some(path.to_owned());
    }
    let within = path
        .components()
        .all(|part| matches!(part, Component::Normal(_) | Component::CurDir));
    let named = path.extension().is_some() && name.contains(['/', '\\']);
    (within && named).then(|| folder.map(|folder| folder.join(path)))?
}

fn is_picture(path: &Path) -> bool {
    let kind = path.extension().and_then(|kind| kind.to_str());
    kind.is_some_and(|kind| PICTURES.iter().any(|known| known.eq_ignore_ascii_case(kind)))
}

fn named_in(text: &str, folder: Option<&Path>) -> Vec<RoomAttachment> {
    let mut seen = HashSet::new();
    let mut files = Vec::new();
    let mut tried = 0;
    for path in candidates(text).iter().filter_map(|name| place(name, folder)) {
        if !seen.insert(path.clone()) {
            continue;
        }
        tried += 1;
        if tried > MAX_TRIED || files.len() == MAX_NAMED {
            break;
        }
        if !std::fs::metadata(&path).is_ok_and(|found| found.is_file()) {
            continue;
        }
        let Some(name) = path.file_name().and_then(|name| name.to_str()) else {
            continue;
        };
        files.push(RoomAttachment {
            id: None,
            name: name.to_owned(),
            image: is_picture(&path),
            path: path.to_string_lossy().into_owned(),
        });
    }
    files
}

/// Keys, passwords and what programs keep for themselves.
fn is_secret(path: &Path) -> bool {
    let hidden = path.components().any(|part| {
        let part = part.as_os_str().to_string_lossy().to_ascii_lowercase();
        part.starts_with('.') && !matches!(part.as_str(), "." | ".github" | ".vscode")
            || matches!(part.as_str(), "appdata" | "library")
    });
    let name = path.file_name().unwrap_or_default();
    let name = name.to_string_lossy().to_ascii_lowercase();
    let kind = name.rsplit_once('.').map_or("", |(_, kind)| kind);
    hidden
        || [
            "id_rsa", "id_dsa", "id_ecdsa", "id_ed25519", "credential", "secret", "password",
            "token", "apikey", "api_key", "api-key",
        ]
        .iter()
        .any(|word| name.contains(word))
        || [
            "env", "pem", "key", "pfx", "p12", "p8", "jks", "keystore", "kdbx", "ppk", "asc",
            "gpg", "sqlite", "db", "mobileprovision",
        ]
        .contains(&kind)
}

/// Whether the content is a picture and not only called one.
fn holds_picture(path: &Path) -> bool {
    use std::io::Read;
    let mut start = [0; 12];
    let read = std::fs::File::open(path).and_then(|mut file| file.read_exact(&mut start));
    read.is_ok()
        && (start.starts_with(b"\x89PNG")
            || start.starts_with(b"\xff\xd8\xff")
            || start.starts_with(b"GIF8")
            || start.starts_with(b"BM")
            || &start[..4] == b"RIFF" && &start[8..] == b"WEBP")
}

/// The part below a folder that is meant to be worked in, or all of `path`.
fn below<'a>(path: &'a Path, folders: &[PathBuf]) -> Option<&'a Path> {
    folders.iter().find_map(|folder| {
        let folder = dunce::canonicalize(folder).ok()?;
        path.strip_prefix(folder).ok()
    })
}

/// When a phone may have the file. What lies behind a link counts, whatever
/// the link is called.
fn for_phone(file: &RoomAttachment, folders: &[PathBuf]) -> Option<RoomAttachment> {
    let path = dunce::canonicalize(&file.path).ok()?;
    if is_secret(Path::new(&file.name)) {
        return None;
    }
    let allowed = match below(&path, folders) {
        Some(inside) => !is_secret(inside),
        // Agents leave their screenshots in the temporary folder.
        None => {
            let temporary = below(&path, &[std::env::temp_dir()]);
            file.image && !is_secret(temporary.unwrap_or(&path)) && holds_picture(&path)
        }
    };
    allowed.then(|| file.clone())
}

/// What the words of messages name.
pub(super) struct Mentions {
    folders: HashMap<String, PathBuf>,
}

impl Mentions {
    pub(super) async fn new(store: &RuntimeStore) -> HostResult<Self> {
        let all = store.list_all_workspaces().await.map_err(stored)?;
        let folders = all.into_iter().map(|item| (item.id, item.path.into()));
        Ok(Self {
            folders: folders.collect(),
        })
    }

    async fn look<T: Send + 'static>(
        self,
        work: impl FnOnce(Self) -> T + Send + 'static,
    ) -> Option<T> {
        let work = tokio::task::spawn_blocking(move || work(self));
        tokio::time::timeout(DEADLINE, work).await.ok()?.ok()
    }

    fn of(&self, message: &RoomMessage) -> Vec<RoomAttachment> {
        let folder = message.workspace_id.as_ref();
        let folder = folder.and_then(|id| self.folders.get(id));
        named_in(&message.text, folder.map(PathBuf::as_path))
    }

    fn readable(&self, message: &RoomMessage) -> Vec<RoomAttachment> {
        // A phone could write any path itself.
        if message.author == RoomAuthor::User {
            return Vec::new();
        }
        let folders: Vec<_> = self.folders.values().cloned().collect();
        let files = self.of(message).into_iter();
        files.filter_map(|file| for_phone(&file, &folders)).collect()
    }

    /// What a client may read of a message it names.
    pub(super) async fn readable_in(self, message: RoomMessage) -> Vec<RoomAttachment> {
        let found = self.look(move |all| all.readable(&message)).await;
        found.unwrap_or_default()
    }
}

impl ServerActor {
    /// By message: every file, and those a phone may read.
    pub(super) async fn files_named_in(
        &self,
        messages: &[RoomMessage],
    ) -> HostResult<HashMap<String, (Vec<RoomAttachment>, HashSet<String>)>> {
        let wanted = messages.iter().filter(|message| message.text.contains(['/', '\\']));
        let wanted: Vec<RoomMessage> = wanted.cloned().collect();
        if wanted.is_empty() {
            return Ok(HashMap::new());
        }
        let look = |all: Mentions| {
            wanted
                .into_iter()
                .filter_map(|message| {
                    let files = all.of(&message);
                    let readable = all.readable(&message).into_iter().map(|file| file.path);
                    (!files.is_empty()).then(|| (message.id, (files, readable.collect())))
                })
                .collect()
        };
        let found = Mentions::new(&self.runtime_store).await?.look(look).await;
        Ok(found.unwrap_or_default())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(text: &str, folder: &Path) -> Vec<String> {
        let files = named_in(text, Some(folder)).into_iter();
        files.map(|file| file.name).collect()
    }

    #[test]
    fn a_path_is_found_however_it_is_written() {
        let dir = tempfile::tempdir().unwrap();
        let root = dunce::canonicalize(dir.path()).unwrap();
        std::fs::create_dir(root.join("src")).unwrap();
        for name in ["shot.png", "two words.txt", "截圖.png", "src/main.rs"] {
            std::fs::write(root.join(name), "x").unwrap();
        }
        let at = |name: &str| root.join(name).display().to_string();
        for (text, expected) in [
            (format!("Look at {}.", at("shot.png")), "shot.png"),
            (format!("截圖在{}，請看", at("截圖.png")), "截圖.png"),
            (format!("存成 {}的檔案", at("shot.png")), "shot.png"),
            (format!("`{}`", at("two words.txt")), "two words.txt"),
            (format!("[here]({})", at("shot.png")), "shot.png"),
            (format!("{}:12:4 fails", at("src/main.rs")), "main.rs"),
            ("see src/main.rs:12-20".to_owned(), "main.rs"),
        ] {
            assert_eq!(names(&text, &root), [expected], "{text}");
        }
        for text in [
            at("gone.png"),
            at("src"),
            "https://example.com/shot.png".to_owned(),
            "\\\\server\\share\\shot.png".to_owned(),
            "//server/share/shot.png".to_owned(),
            "src/../shot.png".to_owned(),
            "shot.png".to_owned(),
        ] {
            assert_eq!(names(&text, &root), [""; 0], "{text}");
        }
        // The same file twice is one.
        let twice = format!("{0} and `{0}`", at("shot.png"));
        assert_eq!(names(&twice, &root).len(), 1);
    }

    #[test]
    fn a_phone_gets_pictures_and_files_of_the_work_but_no_secrets() {
        let work = tempfile::tempdir().unwrap();
        let other = tempfile::Builder::new().prefix("other").tempdir().unwrap();
        let folders = [work.path().to_owned()];
        let png = b"\x89PNG\r\n\x1a\n0000";
        std::fs::create_dir(work.path().join(".ssh")).unwrap();
        let may = |folder: &tempfile::TempDir, name: &str, content: &[u8]| {
            let path = folder.path().join(name);
            std::fs::write(&path, content).unwrap();
            let file = RoomAttachment {
                id: None,
                name: name.to_owned(),
                image: is_picture(&path),
                path: path.to_string_lossy().into_owned(),
            };
            for_phone(&file, &folders).is_some()
        };
        assert!(may(&work, "notes.txt", b"hello"));
        for name in [".env", "server.pem", "id_rsa", ".ssh/config", "credentials.json"] {
            assert!(!may(&work, name, b"hello"), "{name}");
        }
        assert!(!may(&other, "notes.txt", b"hello"));
        assert!(!may(&other, "letter.png", b"not a picture"));
        assert!(may(&other, "shot.png", png));
        assert!(!may(&other, "secret.png", png));
        assert!(is_secret(Path::new("C:/Users/me/AppData/Local/Mail/shot.png")));
    }
}
