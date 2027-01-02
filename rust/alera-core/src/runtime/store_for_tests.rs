//! Opens a new store for a test from a copy of an empty, migrated database.
//!
//! `RuntimeStore::open` runs every schema statement and migration, which most
//! tests would only repeat. Here each test program runs them once. This is not
//! behind `cfg(test)` because the tests of `alera-cli` need it as well, and a
//! Cargo feature would build this crate twice. Nothing outside tests calls it.
use std::io::Write as _;
use std::path::Path;
use std::sync::{Mutex, PoisonError};

use anyhow::{ensure, Result};
use tokio::sync::OnceCell;

use super::store::RUNTIME_DATABASE_FILE_NAME;
use super::test_temp_dir::{sweep_stale_test_temp_dirs_once, TestTempDir};
use super::{
    create_private_runtime_file, harden_sqlite_files, prepare_private_runtime_directory,
    RuntimeStore,
};

/// `0` makes every test migrate again, to compare the time with one build.
const TEMPLATE_VARIABLE: &str = "ALERA_TEST_DATABASE_TEMPLATE";

impl RuntimeStore {
    /// Like `open` for a folder without a database, but without the migrations.
    /// An existing database, also one a test made look old, is opened and
    /// migrated by `open` itself. A test of a new or an old database should
    /// say `open`.
    #[doc(hidden)]
    pub async fn open_for_test(runtime_dir: &Path) -> Result<Self> {
        sweep_stale_test_temp_dirs_once();
        if std::env::var_os(TEMPLATE_VARIABLE).is_some_and(|value| value == "0") {
            let mut store = Self::open(runtime_dir).await?;
            store.enable_close_on_drop_for_test();
            return Ok(store);
        }
        if !place_new_database(runtime_dir, migrated_database().await?)? {
            let mut store = Self::open(runtime_dir).await?;
            store.enable_close_on_drop_for_test();
            return Ok(store);
        }
        let mut store = Self::connect(runtime_dir).await?;
        store.enable_close_on_drop_for_test();
        harden_sqlite_files(&runtime_dir.join(RUNTIME_DATABASE_FILE_NAME))?;
        Ok(store)
    }
}

/// False when the folder has a database already.
fn place_new_database(runtime_dir: &Path, database: &[u8]) -> Result<bool> {
    // Two stores of one test may open the same new folder at the same time.
    static PLACING: Mutex<()> = Mutex::new(());
    let _placing = PLACING.lock().unwrap_or_else(PoisonError::into_inner);
    prepare_private_runtime_directory(runtime_dir)?;
    let path = runtime_dir.join(RUNTIME_DATABASE_FILE_NAME);
    if path.try_exists()? {
        return Ok(false);
    }
    create_private_runtime_file(&path)?.write_all(database)?;
    Ok(true)
}

async fn migrated_database() -> Result<&'static [u8]> {
    static DATABASE: OnceCell<Vec<u8>> = OnceCell::const_new();
    let database = DATABASE
        .get_or_try_init(|| async {
            let folder = TestTempDir::new()?;
            migrate_new_database(folder.path()).await
        })
        .await?;
    Ok(database)
}

async fn migrate_new_database(folder: &Path) -> Result<Vec<u8>> {
    let store = RuntimeStore::open(folder).await?;
    // Only the main file is copied, so nothing may be left in the WAL.
    let busy: i64 = sqlx::query_scalar("PRAGMA wal_checkpoint(TRUNCATE)")
        .fetch_one(store.pool())
        .await?;
    ensure!(busy == 0, "the test database was not written completely");
    store.pool().close().await;
    Ok(std::fs::read(folder.join(RUNTIME_DATABASE_FILE_NAME))?)
}
