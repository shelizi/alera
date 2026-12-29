//! The queue Claude Code keeps in its conversation file. What is typed while it
//! works is noted there, and noted again when it is read.
use serde_json::Value;
use std::{
    collections::VecDeque,
    fs::File,
    io::{Read, Seek, SeekFrom},
    path::Path,
};

const MAX_SCAN: u64 = 1024 * 1024;

/// What still waits and what was read, each oldest first.
#[derive(Debug, Default, PartialEq)]
pub(super) struct PromptQueue {
    pub waiting: Vec<String>,
    pub taken: Vec<String>,
}

/// Only an entry that was seen to be queued
/// counts, so a file that was cut off never makes a message look unread.
pub(super) fn read(
    path: &Path,
    _provider: &str,
    native: &str,
) -> std::io::Result<Option<PromptQueue>> {
    let mut file = File::open(path)?;
    let start = file.metadata()?.len().saturating_sub(MAX_SCAN);
    file.seek(SeekFrom::Start(start))?;
    let mut bytes = Vec::new();
    file.take(MAX_SCAN).read_to_end(&mut bytes)?;
    let mut queue: VecDeque<Option<String>> = VecDeque::new();
    let mut taken = Vec::new();
    for line in bytes.split(|byte| *byte == b'\n') {
        // The first line may be half a line, which does not parse.
        let Ok(entry) = serde_json::from_slice::<Value>(line) else {
            continue;
        };
        if entry["type"] != "queue-operation" || entry["sessionId"] != native {
            continue;
        }
        let content = entry["content"].as_str();
        match entry["operation"].as_str() {
            Some("enqueue") => queue.push_back(content.map(str::to_owned)),
            Some("dequeue") => {
                taken.extend(queue.pop_front().flatten());
            }
            Some("remove") => {
                let known = queue.iter().position(|waits| waits.as_deref() == content);
                taken.extend(queue.remove(known.unwrap_or_default()).flatten());
            }
            // The user took all of it back into the input.
            _ => queue.clear(),
        }
    }
    Ok(Some(PromptQueue {
        waiting: queue.into_iter().flatten().collect(),
        taken,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn only_what_was_not_read_yet_waits() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.jsonl");
        let queue = |entries: &[(&str, Option<&str>)]| {
            let lines: String = entries
                .iter()
                .map(|(operation, content)| {
                    let entry = json!({"type":"queue-operation","operation":operation,
                        "sessionId":"a","content":content});
                    format!("{entry}\n")
                })
                .collect();
            std::fs::write(&path, format!("half\"}}\n{lines}")).unwrap();
            read(&path, "claude", "a").unwrap().unwrap()
        };
        let waits = |entries: &[(&str, Option<&str>)]| queue(entries).waiting;
        let (one, two) = (("enqueue", Some("one")), ("enqueue", Some("two")));
        assert_eq!(waits(&[one, two]), ["one", "two"]);
        assert_eq!(waits(&[one, two, ("dequeue", None)]), ["two"]);
        assert_eq!(waits(&[one, two, ("remove", Some("two"))]), ["one"]);
        assert!(waits(&[one, two, ("popAll", Some("one\ntwo"))]).is_empty());
        assert!(waits(&[("dequeue", None)]).is_empty());
        let read_both = queue(&[one, two, ("remove", Some("two")), ("dequeue", None)]);
        assert_eq!(read_both.taken, ["two", "one"]);
        assert!(queue(&[one, ("popAll", Some("one"))]).taken.is_empty());
        assert_eq!(
            read(&path, "claude", "b").unwrap().unwrap(),
            PromptQueue::default()
        );
    }
}
