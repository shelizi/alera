//! A separate, size-bounded startup journal, independent of the runtime
//! subscriber and usable before ownership is acquired. Each entry holds a
//! short-lived cross-process lock, so failed contenders cannot rotate the
//! live host's runtime.log or keep handles to renamed startup logs.
use std::io::{self, Write};
use std::path::Path;
use std::time::{Duration, Instant};

use alera_core::runtime::{open_private_runtime_file, prepare_private_runtime_directory};

use super::jsonl_layer::timestamp;
use super::redaction::redact;
use super::rotating_writer::RotatingFileWriter;

const MAX_BYTES: u64 = 512 * 1024;
const MAX_FILES: usize = 3;
/// A journal entry must not hold up the start of a Host.
const LOCK_WAIT: Duration = Duration::from_millis(250);

pub(super) fn write(runtime_dir: &Path, level: &str, stage: &str, message: &str) -> io::Result<()> {
    write_within(runtime_dir, level, stage, message, LOCK_WAIT)
}

fn write_within(
    runtime_dir: &Path,
    level: &str,
    stage: &str,
    message: &str,
    lock_wait: Duration,
) -> io::Result<()> {
    let directory = runtime_dir.join("logs");
    prepare_private_runtime_directory(runtime_dir)?;
    prepare_private_runtime_directory(&directory)?;
    let lock = open_private_runtime_file(&directory.join("startup.lock"))?;
    let deadline = Instant::now() + lock_wait;
    loop {
        match lock.try_lock() {
            Ok(()) => break,
            Err(std::fs::TryLockError::WouldBlock) if Instant::now() < deadline => {
                std::thread::sleep(Duration::from_millis(10));
            }
            Err(std::fs::TryLockError::WouldBlock) => {
                return Err(io::Error::new(
                    io::ErrorKind::WouldBlock,
                    "startup journal busy",
                ));
            }
            Err(std::fs::TryLockError::Error(error)) => return Err(error),
        }
    }
    let record = serde_json::json!({
        "ts": timestamp(),
        "level": level,
        "source": "runtime",
        "logger": "alera.host.startup",
        "event": stage,
        "pid": std::process::id(),
        "msg": redact(message).chars().take(4096).collect::<String>(),
    });
    let mut writer = RotatingFileWriter::new(&directory, "startup", MAX_BYTES, MAX_FILES);
    writer.write_all(format!("{record}\n").as_bytes())?;
    writer.flush()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn startup_journal_is_independent_and_redacted() {
        let dir = tempfile::tempdir().unwrap();
        let token = "startup-test-secret-value";
        super::super::redaction::register_secret(token);
        write(dir.path(), "ERROR", "exit", &format!("failed: {token}")).unwrap();
        write(dir.path(), "INFO", "begin", "retry").unwrap();
        let log = std::fs::read_to_string(dir.path().join("logs/startup.log")).unwrap();
        assert!(!log.contains(token));
        assert!(!dir.path().join("logs/runtime.log").exists());
        let rows: Vec<serde_json::Value> = log
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect();
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0]["event"], "exit");
        assert_eq!(rows[1]["event"], "begin");
        assert_eq!(rows[0]["pid"], std::process::id());
    }

    #[test]
    fn concurrent_startup_entries_are_complete() {
        let dir = tempfile::tempdir().unwrap();
        std::thread::scope(|scope| {
            for _ in 0..4 {
                let path = dir.path();
                scope.spawn(move || {
                    for _ in 0..8 {
                        // Completeness is checked here, not the speed of the disk.
                        let wait = Duration::from_secs(60);
                        write_within(path, "INFO", "attempt", "starting", wait).unwrap();
                    }
                });
            }
        });
        let log = std::fs::read_to_string(dir.path().join("logs/startup.log")).unwrap();
        assert_eq!(log.lines().count(), 32);
        for line in log.lines() {
            assert_eq!(
                serde_json::from_str::<serde_json::Value>(line).unwrap()["event"],
                "attempt"
            );
        }
    }
}
