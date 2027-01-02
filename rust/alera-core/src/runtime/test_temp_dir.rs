//! Shared temporary directory management and synchronous SQLite pool closing
//! for tests.
//!
//! Kept outside `#[cfg(test)]` (like `store_for_tests.rs`) because `alera-cli`
//! tests need these helpers without adding a Cargo feature that would compile
//! `alera-core` twice. Nothing outside tests calls them; in production
//! `RuntimeStore::close_on_drop` is always `None` and the closer thread is
//! never spawned.
//!
//! Uses only normal `alera-core` dependencies (`std`, `tokio/rt`, `tokio/sync`,
//! `sqlx`, `uuid`) so release builds do not pull in `tempfile` (`dev-dependencies`).
use std::fs::{self, File, OpenOptions};
use std::io;
use std::ops::Deref;
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::sync::{Once, OnceLock};
use std::time::{Duration, SystemTime};

use sqlx::SqlitePool;
use tokio::sync::mpsc as tokio_mpsc;
use uuid::Uuid;

/// Explicit prefix identifying temporary directories owned by Alera tests.
#[doc(hidden)]
pub const TEST_TEMP_DIR_PREFIX: &str = "alera-test-";
const TEST_TEMP_LOCK_FILE: &str = ".alera-test.lock";
const STALE_TEST_TEMP_DIR_AGE: Duration = Duration::from_secs(24 * 60 * 60);
const POOL_CLOSE_TIMEOUT: Duration = Duration::from_secs(2);
const CREATE_ATTEMPTS: usize = 32;
#[cfg(windows)]
const FILE_ATTRIBUTE_DIRECTORY: u32 = 0x10;
#[cfg(windows)]
const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x0400;

type CloseRequest = (SqlitePool, mpsc::SyncSender<()>);

fn pool_closer() -> &'static tokio_mpsc::UnboundedSender<CloseRequest> {
    static CLOSER: OnceLock<tokio_mpsc::UnboundedSender<CloseRequest>> = OnceLock::new();
    CLOSER.get_or_init(|| {
        let (tx, mut rx) = tokio_mpsc::unbounded_channel::<CloseRequest>();
        std::thread::Builder::new()
            .name("alera-test-db-closer".to_owned())
            .spawn(move || {
                let Ok(runtime) = tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                else {
                    return;
                };
                // Spawn each close concurrently so a pool whose connection is
                // still held on a single-threaded test runtime never blocks
                // subsequent pools from closing.
                runtime.block_on(async move {
                    while let Some((pool, done)) = rx.recv().await {
                        tokio::spawn(async move {
                            pool.close().await;
                            let _ = done.send(());
                        });
                    }
                });
            })
            .expect("spawn test db closer thread");
        tx
    })
}

/// Closes a SQLite pool synchronously from `Drop` with a bounded timeout so a
/// connection held on the caller's single-threaded Tokio runtime cannot hang
/// the test run.
#[doc(hidden)]
pub fn close_pool_sync_for_test(pool: SqlitePool) {
    let (done_tx, done_rx) = mpsc::sync_channel(0);
    if pool_closer().send((pool, done_tx)).is_ok() {
        let _ = done_rx.recv_timeout(POOL_CLOSE_TIMEOUT);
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
    path: PathBuf,
}

impl TestTempDir {
    pub fn new() -> io::Result<Self> {
        sweep_stale_test_temp_dirs_once();
        Self::new_in(&std::env::temp_dir())
    }

    pub fn new_in(base: &Path) -> io::Result<Self> {
        let mut last_error = None;
        for _ in 0..CREATE_ATTEMPTS {
            let path = base.join(format!("{TEST_TEMP_DIR_PREFIX}{}", Uuid::new_v4()));
            match fs::create_dir(&path) {
                Ok(()) => {
                    let lock_path = path.join(TEST_TEMP_LOCK_FILE);
                    let mut options = OpenOptions::new();
                    options.read(true).write(true).create_new(true);
                    #[cfg(unix)]
                    {
                        use std::os::unix::fs::OpenOptionsExt;
                        options.mode(0o600);
                    }
                    let lock = match options.open(&lock_path) {
                        Ok(file) => file,
                        Err(error) => {
                            let _ = remove_dir_no_follow(&path);
                            return Err(error);
                        }
                    };
                    if let Err(error) = lock.lock() {
                        drop(lock);
                        let _ = remove_dir_no_follow(&path);
                        return Err(error);
                    }
                    return Ok(Self {
                        lock: Some(lock),
                        path,
                    });
                }
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {
                    last_error = Some(error);
                }
                Err(error) => return Err(error),
            }
        }
        Err(last_error.unwrap_or_else(|| {
            io::Error::new(
                io::ErrorKind::AlreadyExists,
                "could not create unique test temp directory",
            )
        }))
    }

    pub fn path(&self) -> &Path {
        &self.path
    }
}

impl AsRef<Path> for TestTempDir {
    fn as_ref(&self) -> &Path {
        &self.path
    }
}

impl Deref for TestTempDir {
    type Target = Path;

    fn deref(&self) -> &Self::Target {
        &self.path
    }
}

impl Drop for TestTempDir {
    fn drop(&mut self) {
        // Release the lock handle before removing the directory (Windows).
        drop(self.lock.take());
        let _ = remove_dir_no_follow(&self.path);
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
    use std::time::Instant;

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

    #[tokio::test]
    async fn held_connection_drop_returns_within_timeout_and_does_not_block_other_pool() {
        let dir1 = TestTempDir::new().unwrap();
        let dir2 = TestTempDir::new().unwrap();
        let store1 = crate::runtime::RuntimeStore::open_for_test(dir1.path())
            .await
            .unwrap();
        let store2 = crate::runtime::RuntimeStore::open_for_test(dir2.path())
            .await
            .unwrap();
        let conn = store1.pool().acquire().await.unwrap();

        let drop_thread = std::thread::spawn(move || {
            let started = Instant::now();
            drop(store1);
            started.elapsed()
        });
        std::thread::sleep(Duration::from_millis(50));

        // Second pool with no held connection must close immediately without
        // waiting on store1's held connection.
        let second_started = Instant::now();
        drop(store2);
        assert!(second_started.elapsed() < POOL_CLOSE_TIMEOUT);

        let first_elapsed = drop_thread.join().unwrap();
        assert!(first_elapsed < POOL_CLOSE_TIMEOUT + Duration::from_secs(2));
        drop(conn);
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
