//! Recent warnings and errors from the Host's own log, for an Agent to read.
//! The log is redacted when it is written. What is left of private places,
//! such as addresses and the home folder, is removed here as well.
use crate::terminal_host::diagnostics::redaction::redact;
use chrono::{DateTime, Duration, Utc};
use regex::{Captures, Regex};
use serde_json::{json, Value};
use std::io::{Read, Seek, SeekFrom};
use std::net::Ipv6Addr;
use std::path::Path;
use std::sync::LazyLock;

const MAX_FILES: usize = 4;
const MAX_BYTES: u64 = 256 * 1024;
const MAX_PROBLEMS: usize = 20;
const MAX_CHARS: usize = 300;
const RECENT: Duration = Duration::hours(24);

fn pattern(text: &str) -> Regex {
    Regex::new(text).expect("a valid pattern")
}
static SERVER: LazyLock<Regex> =
    LazyLock::new(|| pattern(r#"(?i)\b(https?|wss?|ssh)://[^\s/"'<>)]+"#));
static MAIL: LazyLock<Regex> = LazyLock::new(|| pattern(r"[\w.+-]+@[\w-]+(\.[\w-]+)+"));
static IPV4: LazyLock<Regex> = LazyLock::new(|| pattern(r"\b\d{1,3}(\.\d{1,3}){3}\b(:\d+)?"));
static IPV6: LazyLock<Regex> = LazyLock::new(|| pattern(r"[\w:.]*:[\w:.]*:[\w:.]*"));
static HOME: LazyLock<Regex> =
    LazyLock::new(|| pattern(r#"(?i)([a-z]:)?[\\/]+(users|home)[\\/]+[^\\/\s"']+"#));

pub(super) fn clean(text: &str) -> String {
    let text = redact(text);
    let text = SERVER.replace_all(&text, "$1://[server]");
    let text = MAIL.replace_all(&text, "[email]");
    let text = IPV4.replace_all(&text, "[address]");
    let text = IPV6.replace_all(&text, |found: &Captures<'_>| {
        let whole = found[0].trim_end_matches('.');
        if whole.parse::<Ipv6Addr>().is_ok() {
            "[address]".to_owned()
        } else {
            found[0].to_owned()
        }
    });
    HOME.replace_all(&text, "~")
        .chars()
        .take(MAX_CHARS)
        .collect()
}

fn tail(path: &Path) -> std::io::Result<String> {
    let mut file = std::fs::File::open(path)?;
    let length = file.metadata()?.len();
    file.seek(SeekFrom::Start(length.saturating_sub(MAX_BYTES)))?;
    let mut bytes = Vec::new();
    file.take(MAX_BYTES).read_to_end(&mut bytes)?;
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

/// Newest first. The same problem is listed once with its count.
pub(super) fn recent(folder: &Path, now: DateTime<Utc>) -> Vec<Value> {
    let mut files: Vec<_> = std::fs::read_dir(folder)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|entry| entry.path().extension().is_some_and(|name| name == "log"))
        .filter_map(|entry| Some((entry.metadata().ok()?.modified().ok()?, entry.path())))
        .collect();
    files.sort();
    let mut found: Vec<(DateTime<Utc>, String, String)> = Vec::new();
    for (_, path) in files.iter().rev().take(MAX_FILES) {
        for line in tail(path).unwrap_or_default().lines() {
            let Ok(record) = serde_json::from_str::<Value>(line) else {
                continue;
            };
            let level = record["level"].as_str().unwrap_or_default().to_uppercase();
            let at = record["ts"]
                .as_str()
                .and_then(|at| at.parse::<DateTime<Utc>>().ok());
            let Some(at) = at.filter(|at| now - *at <= RECENT) else {
                continue;
            };
            if !matches!(level.as_str(), "WARN" | "ERROR") {
                continue;
            }
            let mut text = record["msg"].as_str().unwrap_or_default().to_owned();
            if let Some(error) = record["error"].as_str() {
                text = format!("{text}: {error}");
            }
            found.push((at, level, clean(&text)));
        }
    }
    found.sort_by(|a, b| b.0.cmp(&a.0));
    let mut problems: Vec<(DateTime<Utc>, String, String, usize)> = Vec::new();
    for (at, level, text) in found {
        match problems
            .iter_mut()
            .find(|known| known.1 == level && known.2 == text)
        {
            Some(known) => known.3 += 1,
            None => problems.push((at, level, text, 1)),
        }
    }
    problems
        .into_iter()
        .take(MAX_PROBLEMS)
        .map(|(at, level, text, count)| {
            json!({"lastAt":at,"level":level.to_lowercase(),"message":text,"count":count})
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn private_places_are_removed_and_code_stays() {
        assert_eq!(
            clean(
                r"wss://relay.example.com:443/x from 10.1.2.3:5000 and fe80::1 by me@example.com in C:\Users\someone\work"
            ),
            r"wss://[server]/x from [address] and [address] by [email] in ~\work"
        );
        assert_eq!(clean("/home/someone/x at 12:30:45"), "~/x at 12:30:45");
        assert_eq!(clean("alera_cli::a::b failed"), "alera_cli::a::b failed");
        assert_eq!(clean(&"x".repeat(1000)).len(), MAX_CHARS);
    }

    #[test]
    fn repeated_problems_are_counted_and_old_ones_left_out() {
        let dir = tempfile::tempdir().unwrap();
        let now: DateTime<Utc> = "2026-12-27T12:00:00Z".parse().unwrap();
        let line = |at: &str, level: &str, text: &str| {
            json!({"ts":at,"level":level,"msg":text,"error":"timed out"}).to_string()
        };
        let log = [
            line("2026-12-25T12:00:00Z", "ERROR", "old"),
            line("2026-12-27T11:00:00Z", "WARN", "relay"),
            "not json".into(),
            line("2026-12-27T11:30:00Z", "INFO", "fine"),
            line("2026-12-27T11:40:00Z", "WARN", "relay"),
            line("2026-12-27T11:20:00Z", "ERROR", "store"),
        ]
        .join("\n");
        std::fs::write(dir.path().join("runtime.log"), log).unwrap();
        let found = recent(dir.path(), now);
        assert_eq!(found.len(), 2);
        assert_eq!(found[0]["message"], "relay: timed out");
        assert_eq!(
            (&found[0]["count"], &found[1]["level"]),
            (&json!(2), &json!("error"))
        );
        assert!(recent(&dir.path().join("missing"), now).is_empty());
    }
}
