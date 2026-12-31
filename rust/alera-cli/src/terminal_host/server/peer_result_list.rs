//! The list of what one piece of work changed and named. It is made again for
//! every request, and an entry is read only where the file truly lies.
use super::peer_files::{
    has_forbidden_path_prefix, is_reparse_or_symlink, is_secret_peer_file,
    prepare_outgoing_peer_file, read_outgoing_peer_chunk, read_verified_file, PEER_FILE_MAX_BYTES,
};
use super::room_mentioned_files::{bare, candidates, is_place_elsewhere};
use super::secret_content::{holds_key, Prints};
use alera_core::runtime::RoomChanges;
use base64::Engine as _;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::cell::OnceCell;
use std::collections::{HashMap, HashSet};
use std::path::{Component, Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::UNIX_EPOCH;

const MAX_RESULTS: usize = 100;
/// Of one report.
const MAX_TRIED: usize = 60;
const MAX_PATH_CHARS: usize = 512;

/// What the list of one piece of work is made of.
pub(super) struct Sources {
    pub(super) assignment: String,
    /// As it is stored, which may go through a link.
    pub(super) worktree: PathBuf,
    /// Where the files the other computer sent for this work lie.
    pub(super) received: PathBuf,
    /// ID and words of each report, newest first.
    pub(super) reports: Vec<(String, String)>,
    /// What changed, by report.
    pub(super) changes: HashMap<String, RoomChanges>,
    /// What secret files held when the work began.
    pub(super) stored: Prints,
}

#[derive(Debug)]
pub(super) struct Entry {
    pub(super) id: String,
    pub(super) name: String,
    /// Inside the worktree, or among the received files.
    pub(super) path: String,
    pub(super) changed: bool,
    pub(super) size: u64,
    pub(super) added: usize,
    pub(super) removed: usize,
    /// Where it truly lies, and the root it was found below. None when it may
    /// not or cannot be read.
    pub(super) file: Option<(PathBuf, PathBuf)>,
    /// The report and the path its difference is stored under.
    pub(super) diff: Option<(String, String)>,
    pub(super) problem: Option<&'static str>,
}

#[derive(Debug, Default)]
pub(super) struct Listing {
    pub(super) files: Vec<Entry>,
    pub(super) more: usize,
    pub(super) shared: bool,
}

struct Root {
    written: PathBuf,
    real: PathBuf,
}

impl Root {
    fn new(written: &Path) -> Option<Self> {
        Some(Self {
            written: written.to_owned(),
            real: dunce::canonicalize(written).ok()?,
        })
    }

    /// By the words alone, so that no other place is even looked at.
    fn holds(&self, path: &Path) -> bool {
        let key = |path: &Path| {
            let text = path.to_string_lossy().replace('\\', "/");
            match cfg!(windows) {
                true => text.to_lowercase(),
                false => text,
            }
        };
        let path = key(path);
        [&self.written, &self.real].into_iter().any(|root| {
            let root = key(root);
            path.strip_prefix(root.trim_end_matches('/'))
                .is_some_and(|rest| rest.starts_with('/'))
        })
    }
}

/// A plain relative path. A colon would name a stream of a Windows file, whose
/// ending then hides what the file is.
fn plain(relative: &Path) -> bool {
    relative.components().all(|part| match part {
        Component::Normal(part) => !part.to_string_lossy().contains(':'),
        Component::CurDir => true,
        _ => false,
    })
}

fn leaf(path: &Path) -> String {
    path.file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// Where the file truly lies after every link, which has to be inside `root`,
/// and its size and time.
fn look(root: &Root, path: &Path) -> Result<(PathBuf, u64, u128), &'static str> {
    let real = dunce::canonicalize(path).map_err(|_| "file_missing")?;
    let inside = real.strip_prefix(&root.real).map_err(|_| "invalid_path")?;
    if !plain(inside) || has_forbidden_path_prefix(&real) {
        return Err("invalid_path");
    }
    if is_secret_peer_file(&leaf(path), Some(&real), Some(&root.real)) {
        return Err("secret_file");
    }
    let meta = std::fs::symlink_metadata(&real).map_err(|_| "file_missing")?;
    if is_reparse_or_symlink(&meta) || !meta.is_file() {
        return Err("invalid_path");
    }
    let changed = meta.modified().ok();
    let changed = changed.and_then(|at| at.duration_since(UNIX_EPOCH).ok());
    Ok((real, meta.len(), changed.map_or(0, |at| at.as_nanos())))
}

/// A difference holds the content of a file, also of one that is gone. It is
/// kept back for a secret, and when a link lies on the way, which may lead the
/// comparison out of the worktree.
fn may_compare(root: &Root, relative: &str) -> Result<(), &'static str> {
    let path = Path::new(relative);
    if !plain(path) {
        return Err("invalid_path");
    }
    if is_secret_peer_file(&leaf(path), Some(path), None) {
        return Err("secret_file");
    }
    let mut current = root.real.clone();
    for part in path.components() {
        current.push(part);
        match std::fs::symlink_metadata(&current) {
            Ok(meta) if is_reparse_or_symlink(&meta) => return Err("invalid_path"),
            Ok(_) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => break,
            Err(_) => return Err("invalid_path"),
        }
    }
    Ok(())
}

/// Changes with the content, so an entry always means one state of a file and
/// an interrupted transfer never joins two.
fn result_id(assignment: &str, area: &str, path: &str, size: u64, changed: u128) -> String {
    let mut hasher = Sha256::new();
    for part in [
        assignment,
        area,
        path,
        &size.to_string(),
        &changed.to_string(),
    ] {
        hasher.update(part.as_bytes());
        hasher.update([0]);
    }
    let mut bytes = [0u8; 16];
    bytes.copy_from_slice(&hasher.finalize()[..16]);
    uuid::Builder::from_random_bytes(bytes)
        .into_uuid()
        .to_string()
}

fn slashes(path: &Path) -> String {
    path.components()
        .filter_map(|part| match part {
            Component::Normal(part) => Some(part.to_string_lossy()),
            _ => None,
        })
        .collect::<Vec<_>>()
        .join("/")
}

fn size_problem(size: u64) -> Option<&'static str> {
    match size {
        0 => Some("empty_file"),
        size if size > PEER_FILE_MAX_BYTES => Some("file_too_large"),
        _ => None,
    }
}

/// Tells secrets by their content: keys of known shapes, and what secret files
/// held when the work began or hold now.
pub(super) struct Guard {
    stored: Prints,
    stamp: String,
    worktree: PathBuf,
    /// Looked for once, and only when something was not judged before.
    now: OnceCell<Prints>,
}

impl Guard {
    pub(super) fn new(stored: &Prints, worktree: &Path) -> Self {
        Self {
            stored: stored.clone(),
            stamp: stored.stamp(),
            worktree: worktree.to_owned(),
            now: OnceCell::new(),
        }
    }

    pub(super) fn refuses(&self, content: &[u8]) -> bool {
        let now = || Prints::of_worktree(&self.worktree);
        holds_key(content)
            || self.stored.matches(content)
            || self.now.get_or_init(now).matches(content)
    }

    /// A difference repeats the lines with a sign before each.
    pub(super) fn refuses_difference(&self, diff: &str) -> bool {
        let lines = diff
            .lines()
            .map(|line| line.strip_prefix(['+', '-', ' ']).unwrap_or(line));
        self.refuses(lines.collect::<Vec<_>>().join("\n").as_bytes())
    }

    /// Kept by the entry, which changes with the file, so that the parts of one
    /// file are not judged again and again.
    fn holds_back(&self, entry: &Entry) -> Result<bool, &'static str> {
        static JUDGED: OnceLock<Mutex<HashMap<String, bool>>> = OnceLock::new();
        let Some((path, root)) = &entry.file else {
            return Ok(false);
        };
        let key = format!("{}:{}", entry.id, self.stamp);
        let judged = JUDGED.get_or_init(Default::default);
        let lock = || judged.lock().unwrap_or_else(|error| error.into_inner());
        if let Some(known) = lock().get(&key) {
            return Ok(*known);
        }
        let secret = self.refuses(&read_verified_file(&entry.name, path, Some(root))?);
        let mut judged = lock();
        if judged.len() >= 1000 {
            judged.clear();
        }
        judged.insert(key, secret);
        Ok(secret)
    }
}

/// Reads the disk, so it is not called on the server actor.
pub(super) fn listing(sources: &Sources) -> Listing {
    let worktree = Root::new(&sources.worktree);
    let received = Root::new(&sources.received);
    let mut found = Listing::default();
    let mut names = HashSet::new();
    let mut real_paths = HashSet::new();
    let changes = sources
        .reports
        .iter()
        .filter_map(|(id, _)| Some((id, sources.changes.get(id)?)));
    for (message, changes) in changes {
        found.shared |= changes.shared;
        found.more = found.more.max(changes.more);
        let Some(root) = &worktree else {
            continue;
        };
        for file in &changes.files {
            let relative = Path::new(&file.path);
            if file.path.len() > MAX_PATH_CHARS
                || !plain(relative)
                || !names.insert(file.path.clone())
            {
                continue;
            }
            if found.files.len() == MAX_RESULTS {
                found.more += 1;
                continue;
            }
            let compared = may_compare(root, &file.path);
            let (at, size, changed, problem) = match look(root, &root.real.join(relative)) {
                Ok((real, size, changed)) => {
                    real_paths.insert(real.clone());
                    let problem = size_problem(size);
                    (problem.is_none().then_some(real), size, changed, problem)
                }
                Err(problem) => (None, 0, 0, Some(problem)),
            };
            found.files.push(Entry {
                id: result_id(&sources.assignment, "work", &file.path, size, changed),
                name: leaf(relative),
                path: file.path.clone(),
                changed: true,
                size,
                added: file.added,
                removed: file.removed,
                file: at.map(|at| (at, root.real.clone())),
                diff: compared
                    .is_ok()
                    .then(|| (message.clone(), file.path.clone())),
                problem: compared.err().filter(|it| *it == "secret_file").or(problem),
            });
        }
    }
    for (_, text) in &sources.reports {
        for name in candidates(text).iter().take(MAX_TRIED) {
            let name = bare(name);
            if name.len() < 3 || name.len() > MAX_PATH_CHARS || is_place_elsewhere(name) {
                continue;
            }
            let written = Path::new(name);
            let (root, area, path) = if written.is_absolute() {
                let holds = |root: &&Root| root.holds(written);
                match (
                    worktree.as_ref().filter(holds),
                    received.as_ref().filter(holds),
                ) {
                    _ if has_forbidden_path_prefix(written) => continue,
                    (Some(root), _) => (root, "work", written.to_owned()),
                    (_, Some(root)) => (root, "received", written.to_owned()),
                    _ => continue,
                }
            } else {
                let Some(root) = &worktree else {
                    continue;
                };
                if !plain(written) || written.extension().is_none() {
                    continue;
                }
                (root, "work", root.real.join(written))
            };
            // Only what is there: most words that look like a name are none.
            let looked = look(root, &path);
            let (real, size, changed, problem) = match looked {
                Ok((real, size, changed)) => (real, size, changed, size_problem(size)),
                Err("secret_file") => {
                    let Ok(real) = dunce::canonicalize(&path) else {
                        continue;
                    };
                    (real, 0, 0, Some("secret_file"))
                }
                Err(_) => continue,
            };
            if !real_paths.insert(real.clone()) {
                continue;
            }
            if found.files.len() == MAX_RESULTS {
                found.more += 1;
                continue;
            }
            let Ok(inside) = real.strip_prefix(&root.real) else {
                continue;
            };
            let shown = slashes(inside);
            found.files.push(Entry {
                id: result_id(&sources.assignment, area, &shown, size, changed),
                name: leaf(&real),
                path: shown,
                changed: false,
                size,
                added: 0,
                removed: 0,
                file: problem.is_none().then(|| (real.clone(), root.real.clone())),
                diff: None,
                problem,
            });
        }
    }
    let guard = Guard::new(&sources.stored, &sources.worktree);
    for entry in &mut found.files {
        let problem = match guard.holds_back(entry) {
            Ok(false) => continue,
            Ok(true) => "secret_file",
            Err(problem) => problem,
        };
        (entry.file, entry.diff, entry.problem) = (None, None, Some(problem));
    }
    found
}

pub(super) fn told(listing: &Listing) -> Value {
    let files = listing.files.iter().map(|entry| {
        json!({"id":entry.id,"name":entry.name,"path":entry.path,
            "from":if entry.changed { "changed" } else { "named" },
            "size":entry.size,"added":entry.added,"removed":entry.removed,
            "diff":entry.diff.is_some(),"problem":entry.problem})
    });
    json!({"files":files.collect::<Vec<_>>(),"more":listing.more,"shared":listing.shared})
}

pub(super) fn part(entry: &Entry, offset: u64, hash: bool) -> Result<Value, &'static str> {
    let Some((path, root)) = &entry.file else {
        return Err(entry.problem.unwrap_or("file_missing"));
    };
    let (path, size, sha256) = if hash {
        let prepared = prepare_outgoing_peer_file(&entry.name, path, Some(root))?;
        (prepared.path, prepared.size, Some(prepared.sha256))
    } else {
        (path.clone(), entry.size, None)
    };
    let bytes = read_outgoing_peer_chunk(&entry.name, &path, Some(root), size, offset)?;
    let mut told = json!({"resultId":entry.id,"name":entry.name,"size":size,"offset":offset,
        "data":base64::engine::general_purpose::STANDARD.encode(bytes)});
    if let Some(sha256) = sha256 {
        told["sha256"] = json!(sha256);
    }
    Ok(told)
}

#[cfg(test)]
#[path = "peer_result_list_tests.rs"]
mod tests;
