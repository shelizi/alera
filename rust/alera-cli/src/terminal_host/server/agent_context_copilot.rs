//! The final reply of a Copilot turn. Its `Stop` Hook names only the event log
//! of the conversation. Only the log below the configured Copilot home that
//! belongs to the conversation of the Hook is read, and only visible replies.
use std::{
    fs::File,
    io::{Read, Seek, SeekFrom},
    path::{Path, PathBuf},
};

use serde_json::Value;
use uuid::Uuid;

const MAX_SCAN: u64 = 1024 * 1024;
const MAX_TEXT: usize = 8000;

pub(super) fn session_logs() -> Option<PathBuf> {
    let home = std::env::var_os("COPILOT_HOME").map(PathBuf::from);
    let home = home.or_else(|| Some(crate::user_home::home_dir()?.join(".copilot")))?;
    Some(home.join("session-state"))
}

pub(super) async fn completed_report(payload: &Value) -> Option<String> {
    let field = |names: [&str; 2]| names.iter().find_map(|name| payload[*name].as_str());
    let native = field(["session_id", "sessionId"])?.to_owned();
    let claimed = PathBuf::from(field(["transcript_path", "transcriptPath"])?);
    let logs = session_logs()?;
    tokio::task::spawn_blocking(move || report_in(&logs, &native, &claimed))
        .await
        .ok()
        .flatten()
}

pub(super) async fn read_model(native: &str) -> Option<String> {
    let logs = session_logs()?;
    let native = native.to_owned();
    tokio::task::spawn_blocking(move || read_model_in(&logs, &native))
        .await
        .ok()
        .flatten()
}

pub(super) fn read_model_in(logs: &Path, native: &str) -> Option<String> {
    if Uuid::parse_str(native).ok()?.to_string() != native {
        return None;
    }
    let expected = dunce::canonicalize(logs)
        .ok()?
        .join(native)
        .join("events.jsonl");
    if dunce::canonicalize(&expected).ok()? != expected {
        return None;
    }
    let mut file = File::open(&expected).ok()?;
    let start = file.metadata().ok()?.len().saturating_sub(MAX_SCAN);
    file.seek(SeekFrom::Start(start)).ok()?;
    let mut bytes = Vec::new();
    file.take(MAX_SCAN).read_to_end(&mut bytes).ok()?;
    let mut lines = bytes.split(|byte| *byte == b'\n');
    if start > 0 {
        lines.next();
    }
    for line in lines.rev() {
        let Ok(entry) = serde_json::from_slice::<Value>(line) else {
            continue;
        };
        let model = match entry["type"].as_str() {
            Some("session.model_change") => entry["data"]["newModel"].as_str(),
            Some("session.start") => entry["data"]["selectedModel"]
                .as_str()
                .or_else(|| entry["data"]["model"].as_str()),
            _ => None,
        };
        if let Some(model) = model.map(str::trim).filter(|s| !s.is_empty()) {
            return Some(model.to_owned());
        }
    }
    None
}

fn report_in(logs: &Path, native: &str, claimed: &Path) -> Option<String> {
    if Uuid::parse_str(native).ok()?.to_string() != native || !claimed.is_absolute() {
        return None;
    }
    let expected = dunce::canonicalize(logs)
        .ok()?
        .join(native)
        .join("events.jsonl");
    // Neither a link nor the log of another conversation is followed.
    if dunce::canonicalize(&expected).ok()? != expected
        || dunce::canonicalize(claimed).ok()? != expected
    {
        return None;
    }
    last_reply(&expected)
}

fn last_reply(path: &Path) -> Option<String> {
    let mut file = File::open(path).ok()?;
    let start = file.metadata().ok()?.len().saturating_sub(MAX_SCAN);
    file.seek(SeekFrom::Start(start)).ok()?;
    let mut bytes = Vec::new();
    file.take(MAX_SCAN).read_to_end(&mut bytes).ok()?;
    let mut lines = bytes.split(|byte| *byte == b'\n');
    if start > 0 {
        lines.next();
    }
    for line in lines.rev() {
        let Ok(entry) = serde_json::from_slice::<Value>(line) else {
            continue;
        };
        match entry["type"].as_str() {
            // What came before belongs to an earlier turn.
            Some("user.message") => return None,
            Some("assistant.message") => {
                let text = entry["data"]["content"].as_str().unwrap_or_default().trim();
                if !text.is_empty() {
                    return Some(text.chars().take(MAX_TEXT).collect());
                }
            }
            _ => {}
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn only_the_reply_of_the_last_turn_of_this_conversation_is_read() {
        let home = tempfile::tempdir().unwrap();
        let native = Uuid::new_v4().to_string();
        let log = home.path().join(&native).join("events.jsonl");
        std::fs::create_dir_all(log.parent().unwrap()).unwrap();
        let write = |entries: &[Value]| {
            let lines: Vec<_> = entries.iter().map(Value::to_string).collect();
            std::fs::write(&log, lines.join("\n")).unwrap();
        };
        let user = json!({"type":"user.message","data":{"content":"Fix it"}});
        let reply = |text: &str| json!({"type":"assistant.message","data":{"content":text}});
        let tool = json!({"type":"tool.execution_complete","data":{"content":"secret"}});
        write(&[
            user.clone(),
            reply("Old"),
            user.clone(),
            reply("Fixed"),
            reply(""),
            tool.clone(),
        ]);
        let read = || report_in(home.path(), &native, &log);
        assert_eq!(read().as_deref(), Some("Fixed"));
        write(&[user.clone(), reply("Old"), user, tool]);
        assert_eq!(read(), None);

        write(&[reply("Fixed")]);
        let other = Uuid::new_v4().to_string();
        assert_eq!(report_in(home.path(), &other, &log), None);
        let foreign = tempfile::tempdir().unwrap();
        assert_eq!(report_in(foreign.path(), &native, &log), None);
        assert_eq!(report_in(home.path(), "../x", &log), None);
    }
}
