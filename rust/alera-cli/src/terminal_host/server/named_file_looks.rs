//! What is known about the paths that messages name. A drive of the network may
//! not answer for a long time, so nothing here is looked at while a page of the
//! chat is read: the page takes what is known, one thread for each drive looks
//! beside the Host, and the apps are told when something was found.
use super::worktree_file_names::FileNames;
use super::{ServerActor, ServerCommand};
use std::collections::{HashMap, VecDeque};
use std::path::{Component, Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};
use tokio::sync::{mpsc::UnboundedSender, Semaphore};

const PICTURES: [&str; 6] = ["png", "jpg", "jpeg", "gif", "webp", "bmp"];
/// Files come and go. A drive that takes long is asked less often, and so is a
/// path that stays as it was.
const AGAIN: Duration = Duration::from_secs(10);
const LATEST: Duration = Duration::from_secs(300);
/// A message often names a file before it is written.
const MISSING_LATEST: Duration = Duration::from_secs(60);
/// Several files that are found one after another are one change.
const TOGETHER: Duration = Duration::from_millis(300);
const MAX_DRIVES: usize = 16;
const MAX_KNOWN: usize = 10_000;
/// Clients that read files of the same drive at once.
const READERS: usize = 4;

pub(super) fn is_picture(path: &Path) -> bool {
    let kind = path.extension().and_then(|kind| kind.to_str());
    kind.is_some_and(|kind| PICTURES.iter().any(|known| known.eq_ignore_ascii_case(kind)))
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

#[derive(Clone, PartialEq)]
pub(super) struct Found {
    /// What lies behind a link.
    pub(super) real: PathBuf,
    pub(super) file: bool,
    pub(super) picture: bool,
}

/// May take as long as the drive wants.
pub(super) fn look_at(path: &Path) -> Option<Found> {
    let file = std::fs::metadata(path).ok()?.is_file();
    let real = dunce::canonicalize(path).ok()?;
    let picture = file && is_picture(path) && holds_picture(&real);
    Some(Found { real, file, picture })
}

/// What answers, or does not, as a whole.
pub(super) fn drive(path: &Path) -> PathBuf {
    let depth = match path.components().next() {
        Some(Component::Prefix(_)) => 1,
        // Such as /mnt/share or /Volumes/Share.
        _ => 3,
    };
    path.components().take(depth).collect()
}

struct Known {
    found: Option<Found>,
    /// None while a thread is on its way to it.
    again: Option<Instant>,
    /// Doubles while nothing changes. Zero before the first look.
    pause: Duration,
}

#[derive(Default)]
struct Looks {
    known: HashMap<PathBuf, Known>,
    /// What each thread still has to look at.
    drives: HashMap<PathBuf, VecDeque<PathBuf>>,
    readers: HashMap<PathBuf, Arc<Semaphore>>,
}

type Look = dyn Fn(&Path) -> Option<Found> + Send + Sync;

#[derive(Clone)]
pub(super) struct FileLooks {
    looks: Arc<Mutex<Looks>>,
    look: Arc<Look>,
    pub(super) names: FileNames,
}

impl Default for FileLooks {
    fn default() -> Self {
        Self::new(look_at)
    }
}

impl FileLooks {
    pub(super) fn new(look: impl Fn(&Path) -> Option<Found> + Send + Sync + 'static) -> Self {
        Self {
            looks: Arc::default(),
            look: Arc::new(look),
            names: FileNames::default(),
        }
    }

    fn lock(&self) -> MutexGuard<'_, Looks> {
        self.looks.lock().unwrap_or_else(|broken| broken.into_inner())
    }

    /// What is known by now. Asks for the rest without waiting for it, and
    /// never for a path that is being looked at already.
    pub(super) fn known<'a>(
        &self,
        paths: impl Iterator<Item = &'a Path>,
        inbox: &UnboundedSender<ServerCommand>,
    ) -> HashMap<PathBuf, Found> {
        let now = Instant::now();
        let mut looks = self.lock();
        let looks = &mut *looks;
        if looks.known.len() > MAX_KNOWN {
            looks.known.retain(|_, known| known.again.is_none());
        }
        let mut found = HashMap::new();
        for path in paths {
            let known = looks.known.get(path);
            if let Some(there) = known.and_then(|known| known.found.as_ref()) {
                found.insert(path.to_owned(), there.clone());
            }
            if known.is_some_and(|known| known.again.is_none_or(|again| again > now)) {
                continue;
            }
            let drive = drive(path);
            let runs = looks.drives.contains_key(&drive);
            if !runs && looks.drives.len() >= MAX_DRIVES {
                continue;
            }
            let queue = looks.drives.entry(drive.clone()).or_default();
            queue.push_back(path.to_owned());
            if !runs {
                let (own, inbox) = (self.clone(), inbox.clone());
                let started = std::thread::Builder::new()
                    .name("room-files".into())
                    .spawn(move || own.look_through(&drive, &inbox));
                if let Err(error) = started {
                    tracing::warn!("files of messages were not looked for: {error}");
                    looks.drives.remove(&self::drive(path));
                    continue;
                }
            }
            let known = looks.known.entry(path.to_owned());
            let known = known.or_insert(Known {
                found: None,
                again: None,
                pause: Duration::ZERO,
            });
            known.again = None;
        }
        found
    }

    fn look_through(&self, drive: &Path, inbox: &UnboundedSender<ServerCommand>) {
        let mut changed = false;
        let mut told = Instant::now();
        loop {
            let next = {
                let mut looks = self.lock();
                let next = looks.drives.get_mut(drive).and_then(VecDeque::pop_front);
                if next.is_none() {
                    looks.drives.remove(drive);
                }
                next
            };
            if changed && (next.is_none() || told.elapsed() >= TOGETHER) {
                let _ = inbox.send(ServerCommand::RoomFilesFound);
                (changed, told) = (false, Instant::now());
            }
            let Some(path) = next else { return };
            let begun = Instant::now();
            let found = (self.look)(&path);
            let slow = (begun.elapsed() * 20).clamp(AGAIN, LATEST);
            let mut looks = self.lock();
            let before = looks.known.get(&path);
            let differs = before.and_then(|known| known.found.as_ref()) != found.as_ref();
            let last = before.map_or(Duration::ZERO, |known| known.pause);
            let latest = match found {
                Some(_) => LATEST,
                None => MISSING_LATEST,
            };
            let pause = match differs || last.is_zero() {
                true => AGAIN,
                false => (last * 2).min(latest),
            };
            changed |= differs;
            let known = Known {
                found: found.clone(),
                again: Some(Instant::now() + slow.max(pause)),
                pause,
            };
            looks.known.insert(path, known);
        }
    }

    /// Runs `work`, which reads `path`, beside the Host. A drive that does not
    /// answer holds back no more than a few threads.
    pub(super) async fn read<T: Send + 'static>(
        &self,
        path: &Path,
        deadline: Duration,
        work: impl FnOnce() -> T + Send + 'static,
    ) -> Option<T> {
        let readers = {
            let mut looks = self.lock();
            let readers = looks.readers.entry(drive(path));
            readers.or_insert_with(|| Arc::new(Semaphore::new(READERS))).clone()
        };
        let work = async move {
            let place = readers.acquire_owned().await.ok()?;
            let work = tokio::task::spawn_blocking(move || {
                let _place = place;
                work()
            });
            work.await.ok()
        };
        tokio::time::timeout(deadline, work).await.ok()?
    }

    #[cfg(test)]
    pub(super) async fn settle(&self) {
        self.names.settle().await;
        while !self.lock().drives.is_empty() {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    }
}

impl ServerActor {
    pub(super) fn show_found_files(&self) {
        self.notice_room(None);
    }
}

#[cfg(test)]
#[path = "named_file_looks_tests.rs"]
mod tests;
