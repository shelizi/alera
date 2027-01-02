//! Files that a message names in its words. The apps show them below it, like
//! files that came with it.
//!
//! The desktop app reads them itself, as the user could. For a phone the Host
//! is the guard: anybody who writes into the chat could name any file, so it
//! gets pictures, and other files only from the folders Alera works in, and
//! never what looks like a secret or what the user wrote there.
use super::named_file_looks::{is_picture, look_at, FileLooks, Found};
use super::room_file_links::{links_in, FileLink, Work};
use super::work_places::{all_worktrees, Worktree};
use super::worktree_file_names::MAX_SAME;
use super::room_requests::stored;
use super::{ServerActor, ServerCommand};
use crate::terminal_host::host_error::HostResult;
use alera_core::runtime::{RoomAttachment, RoomAuthor, RoomMessage, RoomTargetKind, RuntimeStore};
use alera_core::sensitive_names::is_secret_file_name;
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::path::{Component, Path, PathBuf};
use std::time::Duration;
use tokio::sync::mpsc::UnboundedSender;

const MAX_NAMED: usize = 12;
const MAX_TRIED: usize = 60;
pub(super) const MAX_TEXT: usize = 64 * 1024;
const DEADLINE: Duration = Duration::from_millis(1500);

/// What could be a path, longest first where its end is not clear.
pub(super) fn candidates(text: &str) -> Vec<String> {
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

/// What follows a name and is no part of it.
pub(super) const SENTENCE_ENDS: [char; 8] = ['.', ',', ';', ':', ')', ']', '}', '!'];

/// Only asking for a file of another computer would sign in there.
pub(super) fn is_place_elsewhere(name: &str) -> bool {
    name.starts_with("\\\\") || name.starts_with("//") || name.contains("://")
}

/// Without the line a compiler names, and without the end of a sentence.
pub(super) fn bare(name: &str) -> &str {
    let mut name = name.trim_end_matches(SENTENCE_ENDS);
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
    if name.len() < 4 || name.len() > 1024 || is_place_elsewhere(name) {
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

/// Every place the words may mean, whether or not something is there.
fn places_in(text: &str, folder: Option<&Path>) -> Vec<PathBuf> {
    let mut seen = HashSet::new();
    let names = candidates(text);
    let places = names.iter().filter_map(|name| place(name, folder));
    let places = places.filter(|path| seen.insert(path.clone()));
    places.take(MAX_TRIED).collect()
}

fn attachment(path: &Path) -> Option<RoomAttachment> {
    Some(RoomAttachment {
        id: None,
        name: path.file_name()?.to_str()?.to_owned(),
        image: is_picture(path),
        path: path.to_string_lossy().into_owned(),
        deleted: false,
    })
}

/// Keys, passwords and what programs keep for themselves.
pub(super) fn is_secret(path: &Path) -> bool {
    let hidden = path.components().any(|part| {
        let part = part.as_os_str().to_string_lossy().to_ascii_lowercase();
        part.starts_with('.') && !matches!(part.as_str(), "." | ".github" | ".vscode")
            || matches!(part.as_str(), "appdata" | "library")
    });
    let name = path.file_name().unwrap_or_default();
    hidden || is_secret_file_name(&name.to_string_lossy())
}

/// When a phone may have the file. What lies behind a link counts, whatever
/// the link is called. `folders` are those meant to be worked in, without links.
fn for_phone(name: &str, found: &Found, folders: &[PathBuf], temporary: Option<&Path>) -> bool {
    if is_secret(Path::new(name)) {
        return false;
    }
    let path = &found.real;
    match folders.iter().find_map(|folder| path.strip_prefix(folder).ok()) {
        Some(inside) => !is_secret(inside),
        // Agents leave their screenshots in the temporary folder.
        None => {
            let inside = temporary.and_then(|folder| path.strip_prefix(folder).ok());
            found.picture && !is_secret(inside.unwrap_or(path))
        }
    }
}

/// Where the files of some messages may lie, and which of them a phone gets.
#[derive(Clone)]
pub(super) struct Mentions {
    /// By workspace, as they are written.
    folders: HashMap<String, PathBuf>,
    worktrees: Vec<Worktree>,
    /// Of the work a message is about: its workspace, and where the Agent was
    /// seen, by assignment.
    work: HashMap<String, (String, Option<String>)>,
    looks: FileLooks,
}

/// Every file, those a phone may read, and the names that lead to one.
#[derive(Default)]
pub(super) struct NamedFiles {
    pub(super) files: Vec<RoomAttachment>,
    pub(super) readable: HashSet<String>,
    pub(super) links: Vec<Value>,
}

fn work_of(message: &RoomMessage) -> Option<&str> {
    let told = message.target.as_ref();
    let told = told.filter(|target| target.kind == RoomTargetKind::Assignment);
    let own = message.assignment_id.as_deref();
    own.or_else(|| told.map(|target| target.id.as_str()))
}

impl Mentions {
    pub(super) async fn new(
        store: &RuntimeStore,
        looks: &FileLooks,
        messages: &[RoomMessage],
        inbox: &UnboundedSender<ServerCommand>,
    ) -> HostResult<Self> {
        let worktrees = all_worktrees(store, &looks.names, inbox).await?;
        let folders = worktrees.iter().filter_map(|tree| {
            Some((tree.workspace_id.clone()?, tree.path.clone()))
        });
        let folders = folders.collect();
        let ids: Vec<&str> = messages.iter().filter_map(work_of).collect();
        let found = store.bot_assignments_named(&ids).await.map_err(stored)?;
        let mut seen = store.work_places(&ids).await.map_err(stored)?;
        let work = found.into_iter().map(|(id, item)| {
            let seen = seen.remove(&id);
            (id, (item.workspace_id, seen))
        });
        Ok(Self {
            folders,
            work: work.collect(),
            worktrees,
            looks: looks.clone(),
        })
    }

    fn places(&self, message: &RoomMessage) -> Vec<PathBuf> {
        if !message.text.contains(['/', '\\']) {
            return Vec::new();
        }
        let folder = message.workspace_id.as_ref();
        let folder = folder.and_then(|id| self.folders.get(id));
        places_in(&message.text, folder.map(PathBuf::as_path))
    }

    fn links(
        &self,
        message: &RoomMessage,
        inbox: &UnboundedSender<ServerCommand>,
    ) -> Vec<FileLink> {
        let known = work_of(message).and_then(|id| self.work.get(id));
        let of_work = known.map(|(workspace, _)| workspace.as_str());
        let work = Work {
            workspace: message.workspace_id.as_deref().or(of_work),
            project: message.project_id.as_deref(),
            seen: known.and_then(|(_, seen)| seen.as_deref()),
        };
        links_in(message, work, &self.worktrees, &self.looks.names, inbox)
    }

    /// What a client may read of a message it names, by the place it means.
    /// Looked at again, because a file may have become another one.
    pub(super) async fn readable_in(
        self,
        message: &RoomMessage,
        wanted: impl Fn(&str) -> bool,
        inbox: &UnboundedSender<ServerCommand>,
    ) -> Option<RoomAttachment> {
        // A phone could write any path itself.
        if message.author == RoomAuthor::User {
            return None;
        }
        let links = self.links(message, inbox).into_iter();
        let linked = links.flat_map(|link| link.files).map(|file| file.path);
        let mut places = self.places(message).into_iter().chain(linked);
        let path = places.find(|path| wanted(&path.to_string_lossy()))?;
        let file = attachment(&path)?;
        // A folder on a drive that does not answer must not hold back others.
        let temporary = std::env::temp_dir();
        let all = self.folders.values().chain([&temporary]);
        let known = self.looks.known(all.map(PathBuf::as_path), inbox);
        let near = self.folders.into_values();
        let near = near
            .map(|folder| (known.get(&folder).map(|found| found.real.clone()), folder));
        let near: Vec<_> = near.collect();
        let (name, place) = (file.name.clone(), path.clone());
        let look = move || {
            let found = look_at(&place).filter(|found| found.file)?;
            let real = |(known, folder): (Option<PathBuf>, PathBuf)| {
                let around = || place.starts_with(&folder);
                known.or_else(|| around().then(|| dunce::canonicalize(&folder).ok())?)
            };
            let folders: Vec<_> = near.into_iter().filter_map(real).collect();
            let temporary = dunce::canonicalize(temporary).ok();
            for_phone(&name, &found, &folders, temporary.as_deref()).then_some(())
        };
        let allowed = self.looks.read(&path, DEADLINE, look).await.flatten();
        allowed.map(|()| file)
    }
}

impl ServerActor {
    /// By message, as far as the files are known by now. Never waits for a
    /// drive.
    pub(super) async fn files_named_in(
        &self,
        messages: &[RoomMessage],
    ) -> HostResult<HashMap<String, NamedFiles>> {
        if !messages.iter().any(|message| message.text.contains(['/', '\\', '.'])) {
            return Ok(HashMap::new());
        }
        let looks = &self.rooms.files;
        let all = Mentions::new(&self.runtime_store, looks, messages, &self.inbox).await?;
        let mut named: Vec<_> = messages
            .iter()
            .map(|message| (message, all.places(message), all.links(message, &self.inbox)))
            .collect();
        named.retain(|(_, places, links)| !places.is_empty() || !links.is_empty());
        if named.is_empty() {
            return Ok(HashMap::new());
        }
        let temporary = std::env::temp_dir();
        let folders = all.folders.values().chain([&temporary]);
        let places = named.iter().flat_map(|(_, places, links)| {
            let linked = links.iter().flat_map(|link| &link.files);
            places.iter().chain(linked.map(|file| &file.path))
        });
        let known = looks.known(folders.chain(places).map(PathBuf::as_path), &self.inbox);
        let real = |folder: &PathBuf| known.get(folder).map(|found| found.real.clone());
        let folders: Vec<_> = all.folders.values().filter_map(real).collect();
        let temporary = real(&temporary);
        let show = |(message, places, links): (&RoomMessage, Vec<PathBuf>, Vec<FileLink>)| {
            let own = message.author == RoomAuthor::User;
            let remote = |file: &RoomAttachment, found: &Found| {
                !own && for_phone(&file.name, found, &folders, temporary.as_deref())
            };
            let there = |path: &PathBuf| {
                let found = known.get(path).filter(|found| found.file)?;
                Some((attachment(path)?, found))
            };
            let named: Vec<_> = places.iter().filter_map(there).take(MAX_NAMED).collect();
            let readable = named.iter().filter(|(file, found)| remote(file, found));
            let readable = readable.map(|(file, _)| file.path.clone()).collect();
            let links = links.into_iter().filter_map(|link| {
                let files = link.files.iter().filter_map(|meant| {
                    let (file, found) = there(&meant.path)?;
                    let mut shown = json!(meant);
                    shown["remote"] = json!(remote(&file, found));
                    let file = json!(file);
                    let all = shown.as_object_mut()?;
                    all.extend(file.as_object()?.clone());
                    Some(shown)
                });
                let mut files: Vec<Value> = files.collect();
                let more = files.len() > MAX_SAME;
                files.truncate(MAX_SAME);
                (!files.is_empty()).then(|| {
                    json!({"text":link.text,"line":link.line,"near":link.near,
                        "more":more,"files":files})
                })
            });
            let links: Vec<_> = links.collect();
            let files: Vec<_> = named.into_iter().map(|(file, _)| file).collect();
            let shown = NamedFiles { files, readable, links };
            (!shown.files.is_empty() || !shown.links.is_empty())
                .then(|| (message.id.clone(), shown))
        };
        Ok(named.into_iter().filter_map(show).collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(text: &str, folder: &Path) -> Vec<String> {
        let places = places_in(text, Some(folder)).into_iter();
        let files = places.filter(|path| look_at(path).is_some_and(|found| found.file));
        files.filter_map(|path| Some(attachment(&path)?.name)).collect()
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
        let folders = [dunce::canonicalize(work.path()).unwrap()];
        let temporary = dunce::canonicalize(std::env::temp_dir()).unwrap();
        let png = b"\x89PNG\r\n\x1a\n0000";
        std::fs::create_dir(work.path().join(".ssh")).unwrap();
        let may = |folder: &tempfile::TempDir, name: &str, content: &[u8]| {
            let path = folder.path().join(name);
            std::fs::write(&path, content).unwrap();
            for_phone(name, &look_at(&path).unwrap(), &folders, Some(&temporary))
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

    #[test]
    fn the_apps_judge_paths_as_the_host_does() {
        let cases: Vec<serde_json::Value> = serde_json::from_str(include_str!(
            "../../../../../packages/alera_management/test/fixtures/secret_paths.json"
        ))
        .unwrap();
        for case in cases {
            // A backslash separates folders only on Windows.
            let path = case["path"].as_str().unwrap().replace('\\', "/");
            assert_eq!(is_secret(Path::new(&path)), case["secret"].as_bool().unwrap(), "{path}");
        }
    }
}
