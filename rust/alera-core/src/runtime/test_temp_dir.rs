//! Shared temporary directory management and synchronous SQLite pool closing
//! for tests.
//!
//! On Windows, `sqlx::SqlitePool::drop` releases OS file handles lazily on a
//! background worker thread, so `tempfile::TempDir::drop` fails silently with
//! sharing violations and leaves `.tmp*` folders holding `runtime.sqlite*` and
//! `terminal_history.sqlite*`. Test stores attach [`CloseOnDropPool`] so pool
//! handles close synchronously before the directory is removed, and
//! [`TestTempDir`] marks directories with an explicit prefix plus lock file so
//! future test runs can safely sweep aborted leftovers older than 24 hours.
use std::fs::{self, File, OpenOptions};
use std::io;
use std::ops::Deref;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Sender, SyncSender};
use std::sync::{Mutex, Once, OnceLock, PoisonError};
use std::time::{Duration, SystemTime};

use sqlx::SqlitePool;

/// Explicit prefix identifying temporary directories owned by Alera tests.
#[doc(hidden)]
pub const TEST_TEMP_DIR_PREFIX: &str = "alera-test-";
const TEST_TEMP_LOCK_FILE: &str = ".alera-test.lock";
const STALE_TEST_TEMP_DIR_AGE: Duration = Duration::from_secs(24 * 60 * 60);
#[cfg(windows)]
const FILE_ATTRIBUTE_DIRECTORY: u32 = 0x10;
#[cfg(windows)]
const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x0400;

type CloseRequest = (SqlitePool, SyncSender<()>);

fn pool_closer() -> &'static Mutex<Sender<CloseRequest>> {
    static CLOSER: OnceLock<Mutex<Sender<CloseRequest>>> = OnceLock::new();
    CLOSER.get_or_init(|| {
        let (tx, rx) = mpsc::channel::<CloseRequest>();
        std::thread::Builder::new()
            .name("alera-test-db-closer".to_owned())
            .spawn(move || {
                let Ok(runtime) = tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                else {
                    return;
                };
                while let Ok((pool, done)) = rx.recv() {
                    runtime.block_on(pool.close());
                    let _ = done.send(());
                }
            })
            .expect("spawn test db closer thread");
        Mutex::new(tx)
    })
}

/// Closes a SQLite pool synchronously from `Drop` without panicking inside a
/// `current_thread` Tokio runtime.
#[doc(hidden)]
pub fn close_pool_sync_for_test(pool: SqlitePool) {
    let (done_tx, done_rx) = mpsc::sync_channel(0);
    let sent = {
        let guard = pool_closer().lock().unwrap_or_else(PoisonError::into_inner);
        guard.send((pool, done_tx)).is_ok()
    };
    if sent {
        let _ = done_rx.recv();
    }
}

/// Keeps a test SQLite pool open until the last handle clone drops, then closes
/// all pooled connections synchronously before any surrounding `TempDir` drops.
#[doc(hidden)]
pub struct CloseOnDropPool(SqlitePool);

impl CloseOnDropPool {
    pub fn new(pool: SqlitePool) -> Self {
        Self(pool)
    }
}

impl Drop for CloseOnDropPool {
    fn drop(&mut self) {
        close_pool_sync_for_test(self.0.clone());
    }
}

/// Temporary directory tagged with [`TEST_TEMP_DIR_PREFIX`] and guarded by an
/// exclusive OS lock file so stale leftovers from aborted runs can be swept
/// safely without touching live test directories or foreign temp files.
#[doc(hidden)]
pub struct TestTempDir {
    lock: Option<File>,
    dir: tempfile::TempDir,
}

impl TestTempDir {
    pub fn new() -> io::Result<Self> {
        sweep_stale_test_temp_dirs_once();
        Self::new_in(&std::env::temp_dir())
    }

    pub fn new_in(base: &Path) -> io::Result<Self> {
        let dir = tempfile::Builder::new()
            .prefix(TEST_TEMP_DIR_PREFIX)
            .tempdir_in(base)?;
        let lock_path = dir.path().join(TEST_TEMP_LOCK_FILE);
        let mut options = OpenOptions::new();
        options.read(true).write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let lock = options.open(&lock_path)?;
        lock.lock()?;
        Ok(Self {
            lock: Some(lock),
            dir,
        })
    }

    pub fn path(&self) -> &Path {
        self.dir.path()
    }
}

impl AsRef<Path> for TestTempDir {
    fn as_ref(&self) -> &Path {
        self.dir.path()
    }
}

impl Deref for TestTempDir {
    type Target = Path;

    fn deref(&self) -> &Self::Target {
        self.dir.path()
    }
}

impl Drop for TestTempDir {
    fn drop(&mut self) {
        // Release the lock handle before `TempDir` removes the folder (Windows).
        drop(self.lock.take());
    }
}

/// Sweeps stale [`TEST_TEMP_DIR_PREFIX`] directories in `std::env::temp_dir()`
/// at most once per test binary.
#[doc(hidden)]
pub fn sweep_stale_test_temp_dirs_once() {
    static SWEEP: Once = Once::new();
    SWEEP.call_once(|| {
        let _ = sweep_stale_test_temp_dirs_in(
            &std::env::temp_dir(),
            SystemTime::now(),
            STALE_TEST_TEMP_DIR_AGE,
        );
    });
}

fn is_symlink_or_reparse_point(meta: &fs::Metadata) -> bool {
    if meta.file_type().is_symlink() {
        return true;
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
            return true;
        }
    }
    false
}

fn is_older_than(meta: &fs::Metadata, now: SystemTime, max_age: Duration) -> bool {
    let Ok(modified) = meta.modified() else {
        return false;
    };
    now.duration_since(modified).is_ok_and(|age| age >= max_age)
}

fn remove_dir_no_follow(path: &Path) -> io::Result<()> {
    for entry in fs::read_dir(path)? {
        let entry = entry?;
        let child = entry.path();
        let meta = fs::symlink_metadata(&child)?;
        if is_symlink_or_reparse_point(&meta) {
            // Unlink the symlink/junction itself without descending into its target.
            #[cfg(windows)]
            {
                use std::os::windows::fs::MetadataExt;
                if meta.file_attributes() & FILE_ATTRIBUTE_DIRECTORY != 0 {
                    fs::remove_dir(&child)?;
                    continue;
                }
            }
            fs::remove_file(&child)?;
        } else if meta.is_dir() {
            remove_dir_no_follow(&child)?;
        } else {
            fs::remove_file(&child)?;
        }
    }
    fs::remove_dir(path)
}

/// Non-recursively scans direct children of `base` and deletes only unlocked
/// [`TEST_TEMP_DIR_PREFIX`] directories with a regular `.alera-test.lock` file
/// older than `max_age`. Never follows symlinks or Windows junctions.
#[doc(hidden)]
pub fn sweep_stale_test_temp_dirs_in(base: &Path, now: SystemTime, max_age: Duration) -> usize {
    let Ok(entries) = fs::read_dir(base) else {
        return 0;
    };
    let mut removed = 0usize;
    for entry in entries.flatten() {
        let file_name = entry.file_name();
        let Some(name) = file_name.to_str() else {
            continue;
        };
        if !name.starts_with(TEST_TEMP_DIR_PREFIX) {
            continue;
        }
        let path: PathBuf = entry.path();
        let Ok(meta) = fs::symlink_metadata(&path) else {
            continue;
        };
        if is_symlink_or_reparse_point(&meta) || !meta.is_dir() {
            continue;
        }
        if !is_older_than(&meta, now, max_age) {
            continue;
        }
        let lock_path = path.join(TEST_TEMP_LOCK_FILE);
        let Ok(lock_meta) = fs::symlink_metadata(&lock_path) else {
            continue;
        };
        if is_symlink_or_reparse_point(&lock_meta) || !lock_meta.is_file() {
            continue;
        }
        if !is_older_than(&lock_meta, now, max_age) {
            continue;
        }
        let Ok(lock_file) = OpenOptions::new().read(true).write(true).open(&lock_path) else {
            continue;
        };
        if lock_file.try_lock().is_err() {
            continue;
        }
        // Release our probe handle so Windows can remove `.alera-test.lock`.
        drop(lock_file);
        if remove_dir_no_follow(&path).is_ok() {
            removed += 1;
        }
    }
    removed
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_fake_stale(base: &Path, name: &str, with_lock: bool) -> PathBuf {
        let dir = base.join(name);
        fs::create_dir(&dir).unwrap();
        if with_lock {
            fs::write(dir.join(TEST_TEMP_LOCK_FILE), b"").unwrap();
        }
        dir
    }

    #[test]
    fn ignores_dirs_without_prefix_without_lock_or_not_stale() {
        let root = tempfile::tempdir().unwrap();
        let foreign = make_fake_stale(root.path(), ".tmp-foreign", true);
        let no_lock = make_fake_stale(root.path(), "alera-test-nolock", false);
        let recent = make_fake_stale(root.path(), "alera-test-recent", true);
        let removed =
            sweep_stale_test_temp_dirs_in(root.path(), SystemTime::now(), STALE_TEST_TEMP_DIR_AGE);
        assert_eq!(removed, 0);
        assert!(foreign.exists());
        assert!(no_lock.exists());
        assert!(recent.exists());
    }

    #[test]
    fn removes_only_stale_unlocked_prefixed_dir() {
        let root = tempfile::tempdir().unwrap();
        let unlocked = make_fake_stale(root.path(), "alera-test-stale", true);
        let locked = make_fake_stale(root.path(), "alera-test-live", true);
        let guard = OpenOptions::new()
            .read(true)
            .write(true)
            .open(locked.join(TEST_TEMP_LOCK_FILE))
            .unwrap();
        guard.lock().unwrap();

        let future = SystemTime::now() + STALE_TEST_TEMP_DIR_AGE + Duration::from_secs(60);
        let removed = sweep_stale_test_temp_dirs_in(root.path(), future, STALE_TEST_TEMP_DIR_AGE);
        assert_eq!(removed, 1);
        assert!(!unlocked.exists());
        assert!(locked.exists());
    }

    #[test]
    fn test_temp_dir_uses_prefix_and_cleans_up_on_drop() {
        let root = tempfile::tempdir().unwrap();
        let dir = TestTempDir::new_in(root.path()).unwrap();
        let path = dir.path().to_path_buf();
        let name = path.file_name().unwrap().to_str().unwrap();
        assert!(name.starts_with(TEST_TEMP_DIR_PREFIX));
        assert!(path.join(TEST_TEMP_LOCK_FILE).is_file());
        drop(dir);
        assert!(!path.exists());
    }

    #[cfg(unix)]
    #[test]
    fn sweep_does_not_follow_symlinks() {
        let root = tempfile::tempdir().unwrap();
        let outside = tempfile::tempdir().unwrap();
        let sentinel = outside.path().join("keep.txt");
        fs::write(&sentinel, b"keep").unwrap();

        let stale = make_fake_stale(root.path(), "alera-test-symlink", true);
        std::os::unix::fs::symlink(outside.path(), stale.join("link")).unwrap();

        let future = SystemTime::now() + STALE_TEST_TEMP_DIR_AGE + Duration::from_secs(60);
        let removed = sweep_stale_test_temp_dirs_in(root.path(), future, STALE_TEST_TEMP_DIR_AGE);
        assert_eq!(removed, 1);
        assert!(!stale.exists());
        assert!(sentinel.exists());
    }
}
