//! One bounded native event source for Git and workspace file changes.
//! Callbacks never read the filesystem or touch GPUI. Separate debounce
//! lanes keep filename/content invalidation independent of Git scans.
use notify::event::{AccessKind, AccessMode, ModifyKind};
use notify::{Event, EventKind, RecommendedWatcher, RecursiveMode, Watcher};
use std::path::{Component, Path, PathBuf};
use std::sync::mpsc::{sync_channel, Receiver, SyncSender};
use std::time::{Duration, Instant};

const QUIET_PERIOD: Duration = Duration::from_millis(250);
const MAX_DELAY: Duration = Duration::from_millis(1400);
const FILE_QUIET_PERIOD: Duration = Duration::from_millis(120);
const FILE_MAX_DELAY: Duration = Duration::from_millis(750);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct GitWatchInvalidation {
    pub status: bool,
    pub graph: bool,
    /// Names, visibility, or directory structure may have changed.
    pub files: bool,
    /// Saved content matches may have changed.
    pub contents: bool,
}

fn affects_graph_history(path: &Path) -> bool {
    match path.components().next() {
        Some(Component::Normal(name)) => matches!(
            name.to_string_lossy().as_ref(),
            "HEAD" | "packed-refs" | "refs" | "logs" | "shallow" | "FETCH_HEAD"
        ),
        _ => false,
    }
}

fn interesting_path(path: &Path) -> bool {
    !path.components().any(|c| match c {
        Component::Normal(name) => matches!(
            name.to_string_lossy().as_ref(),
            "node_modules" | "target" | "dist" | ".dart_tool" | ".worktrees"
        ),
        _ => false,
    })
}

fn git_metadata(relative: &Path) -> bool {
    !relative.components().next().is_some_and(|part| match part {
        Component::Normal(name) => matches!(
            name.to_string_lossy().as_ref(),
            "objects" | "hooks" | "lfs" | "worktrees"
        ),
        _ => false,
    })
}

fn affects_visibility(path: &Path) -> bool {
    path.file_name()
        .is_some_and(|name| name == ".gitignore" || name == ".ignore")
        || path == Path::new("info/exclude")
        || path == Path::new("config")
        || path == Path::new("config.worktree")
}

fn classify_event(
    event: Option<&Event>,
    root: &Path,
    gitdir: Option<&Path>,
    common: Option<&Path>,
) -> GitWatchInvalidation {
    let git = gitdir.is_some();
    let all = GitWatchInvalidation {
        status: git,
        graph: git,
        files: true,
        contents: true,
    };
    let Some(event) = event else {
        return all;
    };
    if event.need_rescan() || event.paths.is_empty() {
        return all;
    }
    let (structural, content) = match event.kind {
        EventKind::Create(_) | EventKind::Remove(_) | EventKind::Any => (true, true),
        EventKind::Modify(ModifyKind::Data(_)) => (false, true),
        EventKind::Modify(_) => (true, true),
        EventKind::Access(AccessKind::Close(AccessMode::Write)) => (false, true),
        _ => return GitWatchInvalidation::default(),
    };
    let mut changes = GitWatchInvalidation::default();
    for path in &event.paths {
        // Private worktree metadata takes precedence over the shared Git dir.
        let metadata = gitdir
            .and_then(|dir| path.strip_prefix(dir).ok())
            .or_else(|| common.and_then(|dir| path.strip_prefix(dir).ok()));
        if let Some(relative) = metadata {
            if !git_metadata(relative) {
                continue;
            }
            changes.status = git;
            changes.graph |= affects_graph_history(relative);
            if affects_visibility(relative) {
                changes.files = true;
                changes.contents = true;
            }
            continue;
        }
        let Ok(relative) = path.strip_prefix(root) else {
            continue;
        };
        if relative.as_os_str().is_empty() {
            return all;
        }
        if !interesting_path(relative) {
            continue;
        }
        if relative
            .components()
            .any(|c| matches!(c, Component::Normal(name) if name == ".git"))
        {
            // A linked worktree's .git pointer or a nested Git metadata
            // change can affect ignore rules and repository identity.
            if relative == Path::new(".git") {
                return all;
            }
            continue;
        }
        changes.status |= git;
        changes.files |= structural || affects_visibility(relative);
        changes.contents |= content;
    }
    changes
}

struct DebouncedSignal {
    inbox: Receiver<()>,
    first: Option<Instant>,
    last: Option<Instant>,
}
impl DebouncedSignal {
    fn channel() -> (SyncSender<()>, Self) {
        let (tx, inbox) = sync_channel(1);
        (
            tx,
            Self {
                inbox,
                first: None,
                last: None,
            },
        )
    }

    fn observe(&mut self, now: Instant) {
        if self.inbox.try_iter().next().is_some() {
            self.first.get_or_insert(now);
            self.last = Some(now);
        }
    }

    fn poll(&mut self, now: Instant, quiet: Duration, max: Duration) -> bool {
        self.observe(now);
        if let (Some(first), Some(last)) = (self.first, self.last) {
            if now.saturating_duration_since(last) >= quiet
                || now.saturating_duration_since(first) >= max
            {
                self.first = None;
                self.last = None;
                return true;
            }
        }
        false
    }

    fn next_wake_delay(&self, now: Instant, quiet: Duration, max: Duration) -> Option<Duration> {
        let (first, last) = (self.first?, self.last?);
        Some(
            quiet
                .saturating_sub(now.saturating_duration_since(last))
                .min(max.saturating_sub(now.saturating_duration_since(first))),
        )
    }
}

pub struct GitWatchService {
    _watcher: RecommendedWatcher,
    status: DebouncedSignal,
    graph: DebouncedSignal,
    files: DebouncedSignal,
    contents: DebouncedSignal,
    watched_root: PathBuf,
}

impl GitWatchService {
    /// `git_root` may be the workspace, a repository inside it, or the
    /// checkout around it.
    pub fn start(workspace: &Path, git_root: &Path) -> Result<Self, String> {
        Self::start_with_wake(workspace, git_root, || {})
    }

    pub fn start_with_wake(
        workspace: &Path,
        git_root: &Path,
        wake: impl Fn() + Send + Sync + 'static,
    ) -> Result<Self, String> {
        let root = dunce::canonicalize(workspace).map_err(|e| e.to_string())?;
        if !root.is_dir() {
            return Err("Workspace is not a directory".into());
        }
        // Plain folders still need file and search updates. Only an exact
        // checkout root owns Git invalidation.
        let checkout = dunce::canonicalize(git_root).unwrap_or_else(|_| git_root.to_path_buf());
        let dirs = git2::Repository::discover(&checkout).ok().and_then(|repo| {
            let workdir = dunce::canonicalize(repo.workdir()?).ok()?;
            if workdir != checkout {
                return None;
            }
            Some((
                dunce::canonicalize(repo.path()).ok()?,
                dunce::canonicalize(repo.commondir()).ok()?,
            ))
        });
        let (gitdir, common) = dirs.map_or((None, None), |(g, c)| (Some(g), Some(c)));
        let (status_tx, status) = DebouncedSignal::channel();
        let (graph_tx, graph) = DebouncedSignal::channel();
        let (files_tx, files) = DebouncedSignal::channel();
        let (contents_tx, contents) = DebouncedSignal::channel();
        let event_root = root.clone();
        let event_gitdir = gitdir.clone();
        let event_common = common.clone();
        let wake = std::sync::Arc::new(wake);
        let mut watcher = notify::recommended_watcher(move |result: notify::Result<Event>| {
            let changes = classify_event(
                result.as_ref().ok(),
                &event_root,
                event_gitdir.as_deref(),
                event_common.as_deref(),
            );
            if changes.status {
                let _ = status_tx.try_send(());
            }
            if changes.graph {
                let _ = graph_tx.try_send(());
            }
            if changes.files {
                let _ = files_tx.try_send(());
            }
            if changes.contents {
                let _ = contents_tx.try_send(());
            }
            if changes.status || changes.graph || changes.files || changes.contents {
                wake();
            }
        })
        .map_err(|e| format!("Workspace filesystem watcher unavailable: {e}"))?;
        watcher
            .watch(&root, RecursiveMode::Recursive)
            .map_err(|e| format!("Cannot watch workspace: {e}"))?;
        // Shared branch refs live outside a linked checkout. Exclude the
        // unrelated worktree metadata and object churn in classify_event.
        if let Some(common_dir) = common.as_ref().filter(|dir| !dir.starts_with(&root)) {
            watcher
                .watch(common_dir, RecursiveMode::Recursive)
                .map_err(|e| format!("Cannot watch common Git refs: {e}"))?;
        }
        if let Some(private) = gitdir.as_ref().filter(|dir| {
            !dir.starts_with(&root)
                && !common
                    .as_ref()
                    .is_some_and(|common| dir.starts_with(common))
        }) {
            watcher
                .watch(private, RecursiveMode::Recursive)
                .map_err(|e| format!("Cannot watch Git worktree metadata: {e}"))?;
        }
        Ok(Self {
            _watcher: watcher,
            status,
            graph,
            files,
            contents,
            watched_root: root,
        })
    }

    pub fn root(&self) -> &Path {
        &self.watched_root
    }

    pub fn observe_events(&mut self, now: Instant) {
        self.status.observe(now);
        self.graph.observe(now);
        self.files.observe(now);
        self.contents.observe(now);
    }

    pub fn poll(&mut self, now: Instant) -> GitWatchInvalidation {
        GitWatchInvalidation {
            status: self.status.poll(now, QUIET_PERIOD, MAX_DELAY),
            graph: self.graph.poll(now, QUIET_PERIOD, MAX_DELAY),
            files: self.files.poll(now, FILE_QUIET_PERIOD, FILE_MAX_DELAY),
            contents: self.contents.poll(now, FILE_QUIET_PERIOD, FILE_MAX_DELAY),
        }
    }

    pub fn next_wake_delay(&self, now: Instant) -> Option<Duration> {
        [
            self.status.next_wake_delay(now, QUIET_PERIOD, MAX_DELAY),
            self.graph.next_wake_delay(now, QUIET_PERIOD, MAX_DELAY),
            self.files
                .next_wake_delay(now, FILE_QUIET_PERIOD, FILE_MAX_DELAY),
            self.contents
                .next_wake_delay(now, FILE_QUIET_PERIOD, FILE_MAX_DELAY),
        ]
        .into_iter()
        .flatten()
        .min()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn debounce_deadline_uses_quiet_period_then_caps_continuous_events() {
        let (tx, mut signal) = DebouncedSignal::channel();
        let start = Instant::now();
        tx.try_send(()).unwrap();
        assert!(!signal.poll(start, Duration::from_millis(250), Duration::from_millis(700)));
        assert_eq!(
            signal.next_wake_delay(start, Duration::from_millis(250), Duration::from_millis(700)),
            Some(Duration::from_millis(250)),
        );
        let later = start + Duration::from_millis(600);
        tx.try_send(()).unwrap();
        assert!(!signal.poll(later, Duration::from_millis(250), Duration::from_millis(700)));
        assert_eq!(
            signal.next_wake_delay(later, Duration::from_millis(250), Duration::from_millis(700)),
            Some(Duration::from_millis(100)),
        );
    }

    #[test]
    fn observations_merge_file_events_until_the_quiet_deadline() {
        let (tx, mut signal) = DebouncedSignal::channel();
        let start = Instant::now();
        tx.try_send(()).unwrap();
        signal.observe(start);
        let later = start + Duration::from_millis(90);
        tx.try_send(()).unwrap();
        signal.observe(later);
        assert!(!signal.poll(
            start + Duration::from_millis(200),
            FILE_QUIET_PERIOD,
            FILE_MAX_DELAY,
        ));
        assert!(signal.poll(start + Duration::from_millis(210), FILE_QUIET_PERIOD, FILE_MAX_DELAY));
    }

    #[test]
    fn separates_content_edits_from_structure_and_git_metadata() {
        use notify::event::{CreateKind, DataChange, RenameMode};
        let root = Path::new("/repo");
        let git = root.join(".git");
        let classify = |event: &Event| classify_event(Some(event), root, Some(&git), Some(&git));
        let edit = Event::new(EventKind::Modify(ModifyKind::Data(DataChange::Content)))
            .add_path(root.join("src/main.rs"));
        assert_eq!(
            classify(&edit),
            GitWatchInvalidation {
                status: true,
                contents: true,
                ..Default::default()
            }
        );
        let rename = Event::new(EventKind::Modify(ModifyKind::Name(RenameMode::Both)))
            .add_path(root.join("old.rs"))
            .add_path(root.join("new.rs"));
        assert_eq!(
            classify(&rename),
            GitWatchInvalidation {
                status: true,
                files: true,
                contents: true,
                graph: false
            }
        );
        let ignore = Event::new(EventKind::Modify(ModifyKind::Data(DataChange::Content)))
            .add_path(root.join(".gitignore"));
        assert!(classify(&ignore).files);
        let git_ref =
            Event::new(EventKind::Create(CreateKind::File)).add_path(git.join("refs/heads/new"));
        assert_eq!(
            classify(&git_ref),
            GitWatchInvalidation {
                status: true,
                graph: true,
                ..Default::default()
            }
        );
        let object = Event::new(EventKind::Create(CreateKind::File))
            .add_path(git.join("objects/pack/a.pack"));
        assert_eq!(classify(&object), GitWatchInvalidation::default());
        let read = Event::new(EventKind::Access(AccessKind::Close(AccessMode::Read)))
            .add_path(root.join("src/main.rs"));
        assert_eq!(classify(&read), GitWatchInvalidation::default());
        assert_eq!(
            classify_event(None, root, Some(&git), Some(&git)),
            GitWatchInvalidation {
                status: true,
                graph: true,
                files: true,
                contents: true
            }
        );
    }

    #[test]
    fn ordinary_folder_watcher_observes_external_file_creation() {
        let dir = tempfile::tempdir().unwrap();
        let root = dunce::canonicalize(dir.path()).unwrap();
        let mut watcher = GitWatchService::start(&root, &root).unwrap();
        std::fs::write(root.join("new.txt"), "hello").unwrap();
        let mut observed = GitWatchInvalidation::default();
        for _ in 0..35 {
            std::thread::sleep(Duration::from_millis(70));
            let result = watcher.poll(Instant::now());
            observed.files |= result.files;
            observed.contents |= result.contents;
            assert!(!result.status && !result.graph);
            if observed.files && observed.contents {
                break;
            }
        }
        assert!(observed.files && observed.contents);
    }

    #[test]
    fn continuous_file_events_have_a_bounded_deadline() {
        let (tx, mut signal) = DebouncedSignal::channel();
        let now = Instant::now();
        for i in 0..8 {
            let _ = tx.try_send(());
            assert!(!signal.poll(
                now + Duration::from_millis(i * 100),
                FILE_QUIET_PERIOD,
                FILE_MAX_DELAY
            ));
        }
        let _ = tx.try_send(());
        assert!(signal.poll(
            now + Duration::from_millis(800),
            FILE_QUIET_PERIOD,
            FILE_MAX_DELAY
        ));
        assert!(!signal.poll(
            now + Duration::from_millis(801),
            FILE_QUIET_PERIOD,
            FILE_MAX_DELAY
        ));
    }

    #[test]
    fn skips_high_churn_build_paths() {
        assert!(!interesting_path(Path::new("repo/node_modules/pkg/a.js")));
        assert!(!interesting_path(Path::new("repo/target/debug/file")));
        assert!(interesting_path(Path::new("repo/src/main.rs")));
        assert!(interesting_path(Path::new("repo/.git/index")));
        // Absolute parent .worktrees names must not hide a linked checkout;
        // the callback strips the watched root before applying this filter.
        let linked = Path::new("C:/repo/.worktrees/topic/src/main.rs");
        let relative = linked.strip_prefix("C:/repo/.worktrees/topic").unwrap();
        assert!(interesting_path(relative));
    }

    #[test]
    fn recognizes_graph_ref_metadata_without_treating_index_as_history() {
        for path in [
            "HEAD",
            "refs/heads/main",
            "refs/tags/v1",
            "packed-refs",
            "logs/HEAD",
            "FETCH_HEAD",
        ] {
            assert!(affects_graph_history(Path::new(path)), "{path}");
        }
        for path in ["index", "objects/pack/a.pack", "config", "COMMIT_EDITMSG"] {
            assert!(!affects_graph_history(Path::new(path)), "{path}");
        }
        let common = Path::new("C:/project/.git");
        let linked = common.join("worktrees").join("branch_2");
        let head = linked.join("HEAD");
        let own_relative = head.strip_prefix(&linked).unwrap();
        assert!(affects_graph_history(own_relative));
        let shared = common.join("refs/heads/feature");
        assert!(affects_graph_history(shared.strip_prefix(common).unwrap()));
    }

    #[test]
    fn watches_external_branch_creation_as_graph_and_status_invalidation() {
        let dir = tempfile::tempdir().unwrap();
        let repo = git2::Repository::init(dir.path()).unwrap();
        let root = dunce::canonicalize(dir.path()).unwrap();
        std::fs::write(root.join("tracked.txt"), "initial\n").unwrap();
        let mut index = repo.index().unwrap();
        index.add_path(Path::new("tracked.txt")).unwrap();
        let tree = repo.find_tree(index.write_tree().unwrap()).unwrap();
        let sig = git2::Signature::now("Test", "test@example.invalid").unwrap();
        repo.commit(Some("HEAD"), &sig, &sig, "base", &tree, &[])
            .unwrap();
        drop(tree);
        let mut watcher = GitWatchService::start(&root, &root).unwrap();
        let head = repo.head().unwrap().peel_to_commit().unwrap();
        repo.branch("external-update", &head, false).unwrap();
        let mut result = GitWatchInvalidation::default();
        for _ in 0..35 {
            std::thread::sleep(Duration::from_millis(70));
            let next = watcher.poll(Instant::now());
            result.status |= next.status;
            result.graph |= next.graph;
            if result.graph {
                break;
            }
        }
        assert!(
            result.graph,
            "Git Graph did not observe external branch creation"
        );
        assert!(
            result.status,
            "Git status should refresh along with external ref changes"
        );
    }

    #[test]
    fn observes_worktree_file_changes_without_git_writes() {
        use std::fs;
        let dir = tempfile::tempdir().unwrap();
        let repo = git2::Repository::init(dir.path()).unwrap();
        let root = dunce::canonicalize(dir.path()).unwrap();
        let mut watcher = GitWatchService::start(&root, &root).unwrap();
        drop(repo);
        fs::write(root.join("watched.txt"), "hello").unwrap();
        // Windows events are asynchronous; bounded wait avoids a flaky
        // assumption that a notification arrives in the same thread turn.
        let mut observed = false;
        for _ in 0..35 {
            std::thread::sleep(Duration::from_millis(70));
            if watcher.poll(Instant::now()).status {
                observed = true;
                break;
            }
        }
        assert!(observed, "worktree watcher did not observe file creation");
    }
}
