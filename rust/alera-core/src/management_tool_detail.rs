//! What a tool call received and produced, for a person who opens it. The
//! conversation itself carries only names and counts; this is read on demand.
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use similar::{ChangeTag, TextDiff};

const MAX_INPUT: usize = 8 * 1024;
const MAX_OUTPUT: usize = 48 * 1024;
const MAX_PATCH: usize = 48 * 1024;
const MAX_FILES: usize = 20;
/// Comparing larger texts would hold up the conversation.
const MAX_COMPARED: usize = 256 * 1024;

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ManagementToolDetail {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub input: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub output: Option<String>,
    /// Something was too long and only its beginning or end is kept.
    pub truncated: bool,
    pub diffs: Vec<ManagementToolDiff>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ManagementToolDiff {
    pub path: String,
    pub added: u64,
    pub removed: u64,
    /// Unified hunks without file headers.
    pub patch: String,
}

fn floor(text: &str, mut at: usize) -> usize {
    while !text.is_char_boundary(at) {
        at -= 1;
    }
    at
}

fn head(text: &str, limit: usize, truncated: &mut bool) -> String {
    if text.len() <= limit {
        return text.to_owned();
    }
    *truncated = true;
    text[..floor(text, limit)].to_owned()
}

/// Commands report what matters last, so both ends are kept.
fn ends(text: &str, truncated: &mut bool) -> String {
    if text.len() <= MAX_OUTPUT {
        return text.to_owned();
    }
    *truncated = true;
    let first = floor(text, MAX_OUTPUT / 4);
    let last = floor(text, text.len() - MAX_OUTPUT * 3 / 4);
    format!("{}\n…\n{}", &text[..first], &text[last..])
}

fn readable(value: &Value, keys: &[&str]) -> Option<String> {
    let text = match value {
        Value::Null => return None,
        Value::String(text) => text.clone(),
        Value::Object(fields) if fields.is_empty() => return None,
        Value::Object(fields) => match keys.iter().find_map(|key| fields.get(*key)) {
            Some(Value::String(text)) => text.clone(),
            Some(Value::Array(parts)) if parts.iter().all(Value::is_string) => parts
                .iter()
                .filter_map(Value::as_str)
                .collect::<Vec<_>>()
                .join(" "),
            _ => serde_json::to_string_pretty(value).ok()?,
        },
        other => serde_json::to_string_pretty(other).ok()?,
    };
    (!text.trim().is_empty()).then_some(text)
}

fn compare(item: &Value) -> Option<ManagementToolDiff> {
    let path = item["path"].as_str().filter(|path| !path.is_empty())?;
    let old = item["oldText"].as_str().unwrap_or_default();
    let new = item["newText"].as_str().unwrap_or_default();
    let mut diff = ManagementToolDiff {
        path: path.chars().take(1024).collect(),
        added: 0,
        removed: 0,
        patch: String::new(),
    };
    if old.len() + new.len() > MAX_COMPARED {
        diff.added = new.lines().count() as u64;
        diff.removed = old.lines().count() as u64;
        return Some(diff);
    }
    let text = TextDiff::configure()
        .timeout(std::time::Duration::from_millis(200))
        .diff_lines(old, new);
    for change in text.iter_all_changes() {
        match change.tag() {
            ChangeTag::Insert => diff.added += 1,
            ChangeTag::Delete => diff.removed += 1,
            ChangeTag::Equal => {}
        }
    }
    diff.patch = text
        .unified_diff()
        .context_radius(3)
        .missing_newline_hint(false)
        .to_string();
    Some(diff)
}

/// Names and line counts of changed files, small enough for every message.
pub fn changed_files(content: &Value) -> Option<Value> {
    let files: Vec<Value> = content
        .as_array()?
        .iter()
        .filter(|item| item["type"] == "diff")
        .filter_map(compare)
        .take(MAX_FILES)
        .map(|diff| json!({"path":diff.path,"added":diff.added,"removed":diff.removed}))
        .collect();
    (!files.is_empty()).then(|| json!(files))
}

impl ManagementToolDetail {
    /// Agents repeat only what changed; a reported list replaces the earlier.
    /// Returns whether anything is different now.
    pub fn observe(&mut self, update: &Value) -> bool {
        let before = self.clone();
        if let Some(input) = readable(&update["rawInput"], &["command", "cmd"]) {
            self.input = Some(head(&input, MAX_INPUT, &mut self.truncated));
        }
        if let Some(items) = update["content"].as_array() {
            let text = items
                .iter()
                .filter(|item| item["type"] == "content")
                .filter_map(|item| item["content"]["text"].as_str())
                .collect::<Vec<_>>()
                .join("\n");
            if !text.trim().is_empty() {
                self.output = Some(ends(&text, &mut self.truncated));
            }
            let mut room = MAX_PATCH;
            let diffs: Vec<_> = items
                .iter()
                .filter(|item| item["type"] == "diff")
                .filter_map(compare)
                .take(MAX_FILES)
                .map(|mut diff| {
                    if diff.patch.is_empty() && diff.added + diff.removed > 0 {
                        self.truncated = true;
                    }
                    diff.patch = head(&diff.patch, room, &mut self.truncated);
                    room -= diff.patch.len();
                    diff
                })
                .collect();
            if !diffs.is_empty() {
                self.diffs = diffs;
            }
        }
        if self.output.is_none() && self.diffs.is_empty() {
            let keys = [
                "formatted_output",
                "aggregated_output",
                "output",
                "stdout",
                "content",
            ];
            if let Some(output) = readable(&update["rawOutput"], &keys) {
                self.output = Some(ends(&output, &mut self.truncated));
            }
        }
        *self != before
    }

    pub fn is_empty(&self) -> bool {
        self.input.is_none() && self.output.is_none() && self.diffs.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn details_follow_updates_and_stay_bounded() {
        let mut detail = ManagementToolDetail::default();
        assert!(!detail.observe(&json!({"status":"pending","rawInput":{}})));
        assert!(detail.is_empty());
        assert!(detail.observe(&json!({"rawInput":{"command":["cargo","test"]}})));
        assert_eq!(detail.input.as_deref(), Some("cargo test"));
        detail.observe(&json!({"rawOutput":{"exit_code":0,"formatted_output":"ok"}}));
        assert_eq!(detail.output.as_deref(), Some("ok"));
        let text = |text: String| json!({"content":[{"type":"content","content":{"type":"text","text":text}}]});
        detail.observe(&text("done".into()));
        assert!(!detail.observe(&json!({"status":"completed"})));
        assert_eq!(detail.output.as_deref(), Some("done"));
        detail.observe(&text(format!("{}end", "長".repeat(MAX_OUTPUT))));
        let output = detail.output.unwrap();
        assert!(detail.truncated && output.len() <= MAX_OUTPUT + 8 && output.ends_with("end"));
    }

    #[test]
    fn changed_files_are_compared_by_line() {
        let update = json!({"content":[
            {"type":"diff","path":"src/a.rs","oldText":"a\nb\nc\n","newText":"a\nB\nc\nd\n"},
            {"type":"diff","path":"new.txt","oldText":null,"newText":"one\n"},
            {"type":"diff","path":"big","oldText":"","newText":"x\n".repeat(MAX_COMPARED)}]});
        let files = changed_files(&update["content"]).unwrap();
        assert_eq!(files[0], json!({"path":"src/a.rs","added":2,"removed":1}));
        assert_eq!(files[1], json!({"path":"new.txt","added":1,"removed":0}));
        let mut detail = ManagementToolDetail::default();
        detail.observe(&update);
        assert!(detail.diffs[0].patch.contains("-b\n+B\n c\n+d\n"));
        assert!(detail.diffs[2].patch.is_empty() && detail.truncated);
        assert!(changed_files(&json!([])).is_none());
    }
}
