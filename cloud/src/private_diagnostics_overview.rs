//! Read-only aggregate resource and backup information. Never opens a database.
use super::{admin_console, database_path, live_diagnostics, optional_value};
use crate::database::DatabaseDriver;
use serde_json::{json, Value};
use std::{
    ffi::OsString,
    fs,
    io::{self, ErrorKind, IsTerminal, Write},
    path::{Path, PathBuf},
    time::Duration,
};

pub(super) struct Observation {
    pub(super) now: i64,
    pub(super) live: Value,
    pub(super) history: Value,
    pub(super) resources: Value,
    pub(super) backups: Value,
}

fn file_bytes(path: &Path, optional: bool) -> Option<u64> {
    match fs::symlink_metadata(path) {
        Ok(metadata) if metadata.file_type().is_file() => {
            #[cfg(windows)]
            {
                use std::os::windows::fs::MetadataExt;
                if metadata.file_attributes() & 0x400 != 0 {
                    return None;
                }
            }
            Some(metadata.len())
        }
        Err(error) if optional && error.kind() == ErrorKind::NotFound => Some(0),
        _ => None,
    }
}

fn sidecar(path: &Path, suffix: &str) -> PathBuf {
    let mut name: OsString = path.as_os_str().to_owned();
    name.push(suffix);
    name.into()
}

fn sqlite_resources(path: &Path) -> Value {
    let database = file_bytes(path, false);
    let wal = database.and_then(|_| file_bytes(&sidecar(path, "-wal"), true));
    let shm = database.and_then(|_| file_bytes(&sidecar(path, "-shm"), true));
    let total = database
        .zip(wal)
        .zip(shm)
        .and_then(|((db, wal), shm)| db.checked_add(wal)?.checked_add(shm));
    json!({
        "state": if total.is_some() { "observed" } else { "unavailable" },
        "databaseBytes":database, "walBytes":wal, "shmBytes":shm,
        "sqliteFileBytes":total,
    })
}

fn resources(driver: DatabaseDriver) -> Value {
    match driver {
        DatabaseDriver::Postgres => json!({"state":"postgres","sqliteFileBytes":null}),
        DatabaseDriver::Sqlite => database_path()
            .map(|path| sqlite_resources(&path))
            .unwrap_or_else(|_| json!({"state":"unavailable","sqliteFileBytes":null})),
    }
}

fn backup_summary(inventory: &Value, now: i64) -> Value {
    if inventory["configured"] == false {
        return json!({"state":if inventory["reason"] == "postgres" {"postgres"} else {"disabled"}});
    }
    let count = inventory["completedCount"].as_u64();
    let latest = inventory["latestCompletedAt"].as_i64();
    let interval = inventory["intervalSeconds"].as_u64();
    let age = latest
        .and_then(|at| now.checked_sub(at))
        .filter(|age| *age >= 0);
    let state = match (count, age, interval) {
        (Some(0), _, _) => "noCompletedBackup",
        (Some(_), Some(age), Some(interval)) if interval > 0 && (age as u64) <= interval => {
            "withinInterval"
        }
        (Some(_), Some(_), Some(interval)) if interval > 0 => "overdue",
        _ => "unavailable",
    };
    // Never copy the source path, snapshot IDs, or database contents.
    json!({
        "state":state, "completedCount":count,
        "completedBytes":inventory["completedBytes"].as_u64(),
        "latestCompletedAt":latest, "ageSeconds":age, "intervalSeconds":interval,
        "maxBytes":inventory["maxBytes"].as_u64(), "keep":inventory["keep"].as_u64(),
        "verification":"completionRecordsOnly",
    })
}

impl Observation {
    pub(super) fn read(driver: DatabaseDriver, now: i64) -> Self {
        let address = match optional_value("ALERA_BIND") {
            Ok(Some(value)) => value.parse().ok(),
            Ok(None) => "127.0.0.1:6769".parse().ok(),
            Err(_) => None,
        };
        let live = live_diagnostics::read_from_env(driver, address, now);
        let history = live_diagnostics::history_from_env(driver, now);
        let backups = admin_console::backups(driver)
            .map(|value| backup_summary(&value, now))
            .unwrap_or_else(|_| json!({"state":"unavailable"}));
        Self {
            now,
            live,
            history,
            resources: resources(driver),
            backups,
        }
    }
}

pub(super) fn backup_state(value: &Value) -> &'static str {
    match value.as_str() {
        Some("withinInterval") => "Within configured interval",
        Some("overdue") => "Past configured interval",
        Some("noCompletedBackup") => "No completed backup",
        Some("postgres") => "Not applicable (PostgreSQL)",
        Some("disabled") => "Disabled",
        _ => "Unavailable",
    }
}

pub(super) fn bytes(value: &Value) -> String {
    value
        .as_u64()
        .map(|n| {
            if n < 1024 {
                format!("{n} B")
            } else if n < 1048576 {
                format!("{:.2} KiB", n as f64 / 1024.0)
            } else {
                format!("{:.2} MiB", n as f64 / 1048576.0)
            }
        })
        .unwrap_or_else(|| "Unknown".into())
}

pub(super) async fn watch(driver: DatabaseDriver) -> anyhow::Result<()> {
    anyhow::ensure!(
        io::stdout().is_terminal(),
        "private watch requires a local interactive terminal"
    );
    let mut tick = tokio::time::interval(Duration::from_secs(5));
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    let stopped = tokio::signal::ctrl_c();
    tokio::pin!(stopped);
    loop {
        tokio::select! {
            signal = &mut stopped => { signal?; break; }
            _ = tick.tick() => {
                let frame = tokio::task::spawn_blocking(move || {
                    let report = Observation::read(driver, chrono::Utc::now().timestamp());
                    super::diagnostics_dashboard::terminal_frame(driver, &report)
                }).await?;
                let mut output = io::stdout().lock();
                write!(output, "\x1b[2J\x1b[H{frame}")?;
                output.flush()?;
            }
        }
    }
    println!("\nRelay watch stopped.");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn backup_status_never_exposes_paths_or_implies_verification() {
        let inventory = json!({"configured":true,"completedCount":2,"latestCompletedAt":100,
            "completedBytes":123,"intervalSeconds":60,"maxBytes":999,"keep":7,
            "managedDirectory":"private/path","snapshots":[{"file":"private/db.sqlite"}]});
        let current = backup_summary(&inventory, 160);
        assert_eq!(current["state"], "withinInterval");
        assert_eq!(current["verification"], "completionRecordsOnly");
        assert_eq!(backup_summary(&inventory, 161)["state"], "overdue");
        assert_eq!(backup_summary(&inventory, 99)["state"], "unavailable");
        assert_eq!(
            backup_summary(&json!({"configured":true,"completedCount":0}), 160)["state"],
            "noCompletedBackup"
        );
        assert!(!current.to_string().contains("private/"));
        assert_eq!(
            backup_summary(&json!({"configured":false}), 0)["state"],
            "disabled"
        );
    }

    #[test]
    fn sqlite_storage_usage_includes_wal_and_shm_without_opening_db() {
        let root = tempfile::tempdir().unwrap();
        let db = root.path().join("fixture.sqlite");
        assert_eq!(sqlite_resources(&db)["state"], "unavailable");
        fs::write(&db, [0; 64]).unwrap();
        assert_eq!(sqlite_resources(&db)["sqliteFileBytes"], 64);
        fs::write(sidecar(&db, "-wal"), [0; 32]).unwrap();
        fs::write(sidecar(&db, "-shm"), [0; 16]).unwrap();
        let report = sqlite_resources(&db);
        assert_eq!(report["sqliteFileBytes"], 112);
        assert_eq!(report["walBytes"], 32);
        assert!(!report.to_string().contains("fixture.sqlite"));
        fs::remove_file(sidecar(&db, "-wal")).unwrap();
        fs::create_dir(sidecar(&db, "-wal")).unwrap();
        assert!(sqlite_resources(&db)["sqliteFileBytes"].is_null());
    }
}
