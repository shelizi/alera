//! Which files of a worktree have a name that a message gives. Like the looks
//! at single paths this never holds back a page of the chat: the page takes
//! what is known, one thread for each drive reads beside the Host, and the apps
//! are told when an answer changed.
use super::named_file_looks::drive;
use super::ServerCommand;
use std::collections::{HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};
use tokio::sync::mpsc::UnboundedSender;

const AGAIN: Duration = Duration::from_secs(30);
const LATEST: Duration = Duration::from_secs(600);
const MAX_NAMES: usize = 2_000;
const MAX_FILES: usize = 200_000;
const MAX_DRIVES: usize = 16;
/// Of one name in one worktree.
pub(super) const MAX_SAME: usize = 20;

/// Every place of a name, below the worktree and with `/`.
pub(super) type Places = HashMap<String, Vec<String>>;

#[derive(Default)]
struct Worktree {
    /// None until it was looked for.
    names: HashMap<String, Option<Vec<String>>>,
    /// Also files that Git does not know yet, which takes longer.
    all: bool,
    again: Option<Instant>,
    /// Grows while looking again finds nothing new. A page is read every few
    /// seconds and may name files of many worktrees, and each walk opens
    /// every folder of one.
    pause: Duration,
    waits: bool,
}

#[derive(Default)]
struct Linked {
    folders: Vec<PathBuf>,
    again: Option<Instant>,
    waits: bool,
}

enum Job {
    Names(PathBuf),
    Linked(PathBuf),
}

#[derive(Default)]
struct State {
    worktrees: HashMap<PathBuf, Worktree>,
    linked: HashMap<PathBuf, Linked>,
    drives: HashMap<PathBuf, VecDeque<Job>>,
}

#[derive(Clone, Default)]
pub(super) struct FileNames(Arc<Mutex<State>>);

impl FileNames {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.0.lock().unwrap_or_else(|broken| broken.into_inner())
    }

    /// What is known by now. A name that is not in the answer was not looked
    /// for yet, and one without places is not there.
    pub(super) fn known(
        &self,
        root: &Path,
        all: bool,
        names: &[&str],
        inbox: &UnboundedSender<ServerCommand>,
    ) -> Places {
        let state = &mut *self.lock();
        let tree = state.worktrees.entry(root.to_owned()).or_default();
        if tree.names.len() > MAX_NAMES && !tree.waits {
            *tree = Worktree::default();
        }
        let mut due = tree.again.is_none_or(|again| again <= Instant::now());
        if all && !tree.all {
            tree.all = true;
            due = true;
        }
        let mut found = Places::new();
        for name in names {
            match tree.names.get(*name) {
                Some(Some(places)) => {
                    found.insert((*name).to_owned(), places.clone());
                }
                Some(None) => {}
                None => {
                    tree.names.insert((*name).to_owned(), None);
                    due = true;
                }
            }
        }
        if due && !tree.waits {
            tree.waits = self.begin(&mut state.drives, root, Job::Names(root.to_owned()), inbox);
        }
        found
    }

    /// Worktrees of the repository in `root`, registered in Alera or not.
    pub(super) fn linked(
        &self,
        root: &Path,
        inbox: &UnboundedSender<ServerCommand>,
    ) -> Vec<PathBuf> {
        let state = &mut *self.lock();
        let linked = state.linked.entry(root.to_owned()).or_default();
        let due = linked.again.is_none_or(|again| again <= Instant::now());
        if due && !linked.waits {
            linked.waits = self.begin(&mut state.drives, root, Job::Linked(root.to_owned()), inbox);
        }
        linked.folders.clone()
    }

    fn begin(
        &self,
        drives: &mut HashMap<PathBuf, VecDeque<Job>>,
        root: &Path,
        job: Job,
        inbox: &UnboundedSender<ServerCommand>,
    ) -> bool {
        let drive = drive(root);
        if let Some(queue) = drives.get_mut(&drive) {
            queue.push_back(job);
            return true;
        }
        if drives.len() >= MAX_DRIVES {
            return false;
        }
        let (own, inbox, name) = (self.clone(), inbox.clone(), drive.clone());
        let started = std::thread::Builder::new()
            .name("room-names".into())
            .spawn(move || own.work_through(&name, &inbox));
        if let Err(error) = started {
            tracing::warn!("file names of messages were not looked for: {error}");
            return false;
        }
        drives.insert(drive, VecDeque::from([job]));
        true
    }

    fn work_through(&self, drive: &Path, inbox: &UnboundedSender<ServerCommand>) {
        let mut changed = false;
        loop {
            let next = {
                let mut state = self.lock();
                let next = state.drives.get_mut(drive).and_then(VecDeque::pop_front);
                if next.is_none() {
                    state.drives.remove(drive);
                }
                next
            };
            let Some(job) = next else { break };
            changed |= match job {
                Job::Names(root) => self.look_for_names(&root),
                Job::Linked(root) => self.look_for_worktrees(&root),
            };
        }
        if changed {
            let _ = inbox.send(ServerCommand::RoomFilesFound);
        }
    }

    fn look_for_names(&self, root: &Path) -> bool {
        let (wanted, all) = {
            let mut state = self.lock();
            let Some(tree) = state.worktrees.get_mut(root) else {
                return false;
            };
            // What is asked for from now on needs another look.
            tree.waits = false;
            let wanted: Vec<String> = tree.names.keys().cloned().collect();
            (wanted, tree.all)
        };
        let begun = Instant::now();
        let found = places_of(root, &wanted, all);
        let slow = (begun.elapsed() * 100).clamp(AGAIN, LATEST);
        let mut state = self.lock();
        let Some(tree) = state.worktrees.get_mut(root) else {
            return false;
        };
        let mut changed = false;
        for (name, places) in found {
            if let Some(known) = tree.names.get_mut(&name) {
                changed |= known.as_ref() != Some(&places);
                *known = Some(places);
            }
        }
        tree.pause = if changed {
            AGAIN
        } else {
            (tree.pause * 2).clamp(AGAIN, LATEST)
        };
        tree.again = Some(Instant::now() + slow.max(tree.pause));
        changed
    }

    fn look_for_worktrees(&self, root: &Path) -> bool {
        let begun = Instant::now();
        let folders = linked_worktrees(root);
        let again = Instant::now() + (begun.elapsed() * 100).clamp(AGAIN, LATEST);
        let mut state = self.lock();
        let linked = state.linked.entry(root.to_owned()).or_default();
        let changed = linked.folders != folders;
        *linked = Linked {
            folders,
            again: Some(again),
            waits: false,
        };
        changed
    }

    #[cfg(test)]
    pub(super) async fn settle(&self) {
        while !self.lock().drives.is_empty() {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    }
}

fn places_of(root: &Path, wanted: &[String], all: bool) -> Places {
    let mut found: Places = wanted
        .iter()
        .map(|name| (name.clone(), Vec::new()))
        .collect();
    let mut by_file: HashMap<&str, Vec<&str>> = HashMap::new();
    for name in wanted {
        let file = name
            .rsplit_once('/')
            .map_or(name.as_str(), |(_, file)| file);
        by_file.entry(file).or_default().push(name);
    }
    each_file(root, all, |path| {
        let file = path.rsplit_once('/').map_or(path, |(_, file)| file);
        for name in by_file.get(file).into_iter().flatten() {
            let above = path.strip_suffix(name);
            if above.is_some_and(|above| above.is_empty() || above.ends_with('/')) {
                let places = found.entry((*name).to_owned()).or_default();
                places.push(path.to_owned());
            }
        }
    });
    for places in found.values_mut() {
        // The one that is written in full comes first.
        places.sort_by_key(|path| (path.matches('/').count(), path.clone()));
        places.dedup();
        places.truncate(MAX_SAME + 1);
    }
    found
}

fn each_file(root: &Path, all: bool, mut each: impl FnMut(&str)) {
    if !all {
        let index = git2::Repository::open(root).and_then(|repo| repo.index());
        if let Ok(index) = index {
            for entry in index.iter().take(MAX_FILES) {
                if let Ok(path) = std::str::from_utf8(&entry.path) {
                    each(path);
                }
            }
            return;
        }
    }
    let top = root.to_owned();
    let walk = ignore::WalkBuilder::new(root)
        .hidden(false)
        .filter_entry(move |entry| {
            let folder = entry.file_type().is_some_and(|kind| kind.is_dir());
            // Another worktree in this one is a place of its own.
            entry.file_name() != ".git"
                && (!folder || entry.path() == top || !entry.path().join(".git").exists())
        })
        .build();
    let files = walk
        .flatten()
        .filter(|entry| entry.file_type().is_some_and(|kind| kind.is_file()));
    for entry in files.take(MAX_FILES) {
        if let Some(path) = entry.path().strip_prefix(root).ok().and_then(Path::to_str) {
            each(&path.replace('\\', "/"));
        }
    }
}

fn linked_worktrees(root: &Path) -> Vec<PathBuf> {
    let Ok(repo) = git2::Repository::open(root) else {
        return Vec::new();
    };
    let Ok(names) = repo.worktrees() else {
        return Vec::new();
    };
    let names: HashSet<String> = names
        .iter()
        .filter_map(|name| Some(name.ok()??.to_owned()))
        .collect();
    let mut folders: Vec<PathBuf> = names
        .iter()
        .filter_map(|name| repo.find_worktree(name).ok())
        .filter_map(|tree| dunce::canonicalize(tree.path()).ok())
        .collect();
    folders.sort();
    folders
}

#[cfg(test)]
#[path = "worktree_file_names_tests.rs"]
mod tests;
