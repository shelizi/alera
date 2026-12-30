//! Extracts actual test commands and raw outputs from verified Claude Code or
//! Codex session transcripts (JSONL). Read-only with bounded tail I/O.
use chrono::{DateTime, Utc};
use serde::Serialize;
use serde_json::Value;
use std::collections::HashMap;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

pub const MAX_TEST_RUNS: usize = 10;
const MAX_TEST_COMMAND_CHARS: usize = 300;
const MAX_TEST_OUTPUT_CHARS: usize = 800;
const MAX_TRANSCRIPT_SCAN_BYTES: u64 = 8 * 1024 * 1024;

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TestCommandRecord {
    pub command: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub exit_code: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub is_error: Option<bool>,
    pub output: String,
    #[serde(skip_serializing_if = "is_false")]
    pub output_truncated: bool,
    pub original_output_chars: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub timestamp: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TestCommandHistory {
    pub source: &'static str,
    pub verified: bool,
    pub runs: Vec<TestCommandRecord>,
    #[serde(skip_serializing_if = "is_zero")]
    pub omitted_runs: usize,
    pub note: String,
}

fn is_false(value: &bool) -> bool {
    !*value
}

fn is_zero(value: &usize) -> bool {
    *value == 0
}

fn clip_chars(text: &str, max_chars: usize) -> (String, usize, bool) {
    let total = text.chars().count();
    if total <= max_chars {
        return (text.to_owned(), total, false);
    }
    let gap = format!(
        "\n[... {} chars omitted ...]\n",
        total.saturating_sub(max_chars)
    );
    let gap_len = gap.chars().count();
    if max_chars <= gap_len + 2 {
        return (text.chars().take(max_chars).collect(), total, true);
    }
    let budget = max_chars - gap_len;
    let head_len = budget / 3;
    let tail_len = budget - head_len;
    let chars: Vec<char> = text.chars().collect();
    let head: String = chars[..head_len].iter().collect();
    let tail: String = chars[chars.len() - tail_len..].iter().collect();
    (format!("{head}{gap}{tail}"), total, true)
}

fn segment_is_test_command(segment: &str) -> bool {
    let mut tokens: Vec<&str> = segment.split_whitespace().collect();
    while let Some(first) = tokens.first() {
        if first.contains('=') && !first.starts_with('-') {
            tokens.remove(0);
        } else {
            break;
        }
    }
    if tokens.is_empty() {
        return false;
    }
    let cmd = tokens[0]
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or(tokens[0])
        .trim_end_matches(".exe")
        .trim_end_matches(".cmd")
        .to_ascii_lowercase();
    let arg = |idx: usize| tokens.get(idx).map(|s| s.to_ascii_lowercase());
    match cmd.as_str() {
        "cargo" => matches!(
            arg(1).as_deref(),
            Some("test" | "nextest" | "clippy" | "check")
        ),
        "flutter" | "dart" => matches!(arg(1).as_deref(), Some("test" | "analyze")),
        "npm" | "pnpm" => {
            matches!(arg(1).as_deref(), Some("test"))
                || (arg(1).as_deref() == Some("run")
                    && arg(2).is_some_and(|s| s == "test" || s.starts_with("test:")))
        }
        "yarn" | "bun" | "deno" | "go" | "dotnet" | "mvn" | "gradle" => {
            matches!(arg(1).as_deref(), Some("test"))
        }
        "make" => matches!(arg(1).as_deref(), Some("test" | "rust-test" | "check")),
        "python" | "python3" | "py" => {
            arg(1).as_deref() == Some("-m")
                && matches!(arg(2).as_deref(), Some("pytest" | "unittest"))
        }
        "pytest" | "jest" | "vitest" | "mocha" | "ctest" | "rspec" | "phpunit" => true,
        _ => false,
    }
}

pub fn is_test_command(command: &str) -> bool {
    command
        .split(['\n', ';', '|'])
        .flat_map(|part| part.split("&&"))
        .flat_map(|part| part.split("||"))
        .any(segment_is_test_command)
}

fn parse_time(value: &Value) -> Option<DateTime<Utc>> {
    value
        .as_str()
        .and_then(|s| DateTime::parse_from_rfc3339(s).ok())
        .map(|dt| dt.with_timezone(&Utc))
}

fn text_content(value: &Value) -> String {
    if let Some(s) = value.as_str() {
        return s.to_owned();
    }
    if let Some(arr) = value.as_array() {
        let parts: Vec<&str> = arr
            .iter()
            .filter_map(|item| {
                if let Some(s) = item.as_str() {
                    Some(s)
                } else if matches!(item["type"].as_str(), Some("text" | "output_text")) {
                    item["text"].as_str()
                } else {
                    None
                }
            })
            .collect();
        return parts.join("\n");
    }
    String::new()
}

fn codex_command_from_args(args: &Value) -> Option<String> {
    let parsed = if let Some(s) = args.as_str() {
        serde_json::from_str::<Value>(s).ok()?
    } else {
        args.clone()
    };
    if let Some(cmd) = parsed["command"]
        .as_str()
        .or_else(|| parsed["cmd"].as_str())
    {
        return Some(cmd.to_owned());
    }
    if let Some(arr) = parsed["command"].as_array() {
        let parts: Vec<&str> = arr.iter().filter_map(Value::as_str).collect();
        if !parts.is_empty() {
            return Some(parts.join(" "));
        }
    }
    None
}

fn codex_output_text_and_exit(value: &Value) -> (String, Option<i64>) {
    if let Some(s) = value.as_str() {
        if let Ok(parsed) = serde_json::from_str::<Value>(s) {
            if parsed.is_object() {
                let text = parsed["output"].as_str().unwrap_or(s).to_owned();
                let exit = parsed["metadata"]["exit_code"].as_i64();
                return (text, exit);
            }
        }
        return (s.to_owned(), None);
    }
    if value.is_object() {
        let text = value["output"].as_str().unwrap_or_default().to_owned();
        let exit = value["metadata"]["exit_code"]
            .as_i64()
            .or_else(|| value["exit_code"].as_i64());
        return (text, exit);
    }
    (String::new(), None)
}

/// Extracts test commands and raw outputs from Claude Code or Codex JSONL.
pub fn extract_test_commands_from_jsonl(
    provider: &str,
    jsonl: &str,
    native_session_id: &str,
    since: Option<DateTime<Utc>>,
) -> Vec<TestCommandRecord> {
    let mut pending: HashMap<String, (String, Option<String>)> = HashMap::new();
    let mut records = Vec::new();

    for line in jsonl.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let Ok(event) = serde_json::from_str::<Value>(trimmed) else {
            continue;
        };
        let ts = parse_time(&event["timestamp"]);
        let ts_str = event["timestamp"].as_str().map(str::to_owned);
        if let (Some(min_time), Some(event_time)) = (since, ts) {
            if event_time < min_time {
                continue;
            }
        }
        match provider {
            "claude" => {
                if event["sessionId"] != native_session_id || event["isSidechain"] == true {
                    continue;
                }
                let Some(items) = event["message"]["content"].as_array() else {
                    continue;
                };
                if event["type"] == "assistant" {
                    for item in items {
                        if item["type"] == "tool_use"
                            && item["name"]
                                .as_str()
                                .is_some_and(|n| n.eq_ignore_ascii_case("bash"))
                        {
                            let (Some(id), Some(cmd)) =
                                (item["id"].as_str(), item["input"]["command"].as_str())
                            else {
                                continue;
                            };
                            if is_test_command(cmd) {
                                pending.insert(id.to_owned(), (cmd.to_owned(), ts_str.clone()));
                            }
                        }
                    }
                } else if event["type"] == "user" {
                    for item in items {
                        if item["type"] != "tool_result" {
                            continue;
                        }
                        let Some(id) = item["tool_use_id"].as_str() else {
                            continue;
                        };
                        let Some((cmd, cmd_ts)) = pending.remove(id) else {
                            continue;
                        };
                        let raw_output = text_content(&item["content"]);
                        let (output, orig_chars, output_truncated) =
                            clip_chars(raw_output.trim(), MAX_TEST_OUTPUT_CHARS);
                        let (command, _, _) = clip_chars(cmd.trim(), MAX_TEST_COMMAND_CHARS);
                        records.push(TestCommandRecord {
                            command,
                            exit_code: None,
                            is_error: item["is_error"].as_bool(),
                            output,
                            output_truncated,
                            original_output_chars: orig_chars,
                            timestamp: cmd_ts.or_else(|| ts_str.clone()),
                        });
                    }
                }
            }
            "codex" => {
                let payload = &event["payload"];
                match (event["type"].as_str(), payload["type"].as_str()) {
                    (Some("response_item"), Some("function_call")) => {
                        let name = payload["name"].as_str().unwrap_or_default();
                        let shell = matches!(
                            name.to_ascii_lowercase().as_str(),
                            "shell" | "local_shell" | "exec_command" | "bash" | "powershell"
                        );
                        if !shell {
                            continue;
                        }
                        let (Some(id), Some(cmd)) = (
                            payload["call_id"].as_str(),
                            codex_command_from_args(&payload["arguments"]),
                        ) else {
                            continue;
                        };
                        if is_test_command(&cmd) {
                            pending.insert(id.to_owned(), (cmd, ts_str.clone()));
                        }
                    }
                    (Some("response_item"), Some("function_call_output")) => {
                        let Some(id) = payload["call_id"].as_str() else {
                            continue;
                        };
                        let Some((cmd, cmd_ts)) = pending.remove(id) else {
                            continue;
                        };
                        let (raw_output, exit_code) =
                            codex_output_text_and_exit(&payload["output"]);
                        let (output, orig_chars, output_truncated) =
                            clip_chars(raw_output.trim(), MAX_TEST_OUTPUT_CHARS);
                        let (command, _, _) = clip_chars(cmd.trim(), MAX_TEST_COMMAND_CHARS);
                        records.push(TestCommandRecord {
                            command,
                            exit_code,
                            is_error: exit_code.map(|code| code != 0),
                            output,
                            output_truncated,
                            original_output_chars: orig_chars,
                            timestamp: cmd_ts.or_else(|| ts_str.clone()),
                        });
                    }
                    (Some("event_msg"), Some("exec_command_begin")) => {
                        let Some(id) = payload["call_id"].as_str() else {
                            continue;
                        };
                        let Some(cmd) = codex_command_from_args(payload) else {
                            continue;
                        };
                        if is_test_command(&cmd) {
                            pending.insert(id.to_owned(), (cmd, ts_str.clone()));
                        }
                    }
                    (Some("event_msg"), Some("exec_command_end")) => {
                        let Some(id) = payload["call_id"].as_str() else {
                            continue;
                        };
                        let Some((cmd, cmd_ts)) = pending.remove(id) else {
                            continue;
                        };
                        let raw_output = payload["aggregated_output"]
                            .as_str()
                            .or_else(|| payload["stdout"].as_str())
                            .unwrap_or_default();
                        let exit_code = payload["exit_code"].as_i64();
                        let (output, orig_chars, output_truncated) =
                            clip_chars(raw_output.trim(), MAX_TEST_OUTPUT_CHARS);
                        let (command, _, _) = clip_chars(cmd.trim(), MAX_TEST_COMMAND_CHARS);
                        records.push(TestCommandRecord {
                            command,
                            exit_code,
                            is_error: exit_code.map(|code| code != 0),
                            output,
                            output_truncated,
                            original_output_chars: orig_chars,
                            timestamp: cmd_ts.or_else(|| ts_str.clone()),
                        });
                    }
                    _ => {}
                }
            }
            _ => break,
        }
    }
    records
}

/// Keeps the newest `MAX_TEST_RUNS` records and reports how many earlier runs
/// were omitted.
pub fn bound_test_history(mut records: Vec<TestCommandRecord>) -> TestCommandHistory {
    let total = records.len();
    let omitted_runs = total.saturating_sub(MAX_TEST_RUNS);
    if omitted_runs > 0 {
        records.drain(0..omitted_runs);
    }
    TestCommandHistory {
        source: "nativeTranscript",
        verified: false,
        runs: records,
        omitted_runs,
        note: "Read from the Agent's verified session transcript tool records; Alera did not re-run these commands.".to_owned(),
    }
}

/// Reads at most the trailing 8 MiB of a verified transcript JSONL file.
pub fn read_test_commands_from_transcript(
    path: &Path,
    provider: &str,
    native_session_id: &str,
    since: Option<DateTime<Utc>>,
) -> std::io::Result<Vec<TestCommandRecord>> {
    let mut file = File::open(path)?;
    let len = file.metadata()?.len();
    let start = len.saturating_sub(MAX_TRANSCRIPT_SCAN_BYTES);
    file.seek(SeekFrom::Start(start))?;
    let mut buf = Vec::with_capacity((len - start) as usize);
    file.read_to_end(&mut buf)?;
    let slice = if start > 0 {
        buf.iter()
            .position(|b| *b == b'\n')
            .map_or(&[][..], |idx| &buf[idx + 1..])
    } else {
        buf.as_slice()
    };
    let text = String::from_utf8_lossy(slice);
    Ok(extract_test_commands_from_jsonl(
        provider,
        &text,
        native_session_id,
        since,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn recognizes_chained_test_commands_and_skips_non_tests() {
        assert!(is_test_command(
            "cd rust && CARGO_BUILD_JOBS=4 cargo test -p alera-core"
        ));
        assert!(is_test_command("flutter test test/unit/foo_test.dart"));
        assert!(is_test_command("npm run test:unit"));
        assert!(!is_test_command("git status --short"));
        assert!(!is_test_command("echo cargo test"));
    }

    #[test]
    fn extracts_claude_and_codex_raw_test_results() {
        let id = "550e8400-e29b-41d4-a716-446655440099";
        let claude_jsonl = [
            json!({"type":"assistant","sessionId":id,"timestamp":"2026-12-29T10:00:00Z","message":{"role":"assistant","content":[{"type":"tool_use","id":"t1","name":"Bash","input":{"command":"cargo test --lib old_case"}}]}}),
            json!({"type":"user","sessionId":id,"timestamp":"2026-12-29T10:00:01Z","message":{"role":"user","content":[{"type":"tool_result","tool_use_id":"t1","is_error":false,"content":"test result: ok"}]}}),
            json!({"type":"assistant","sessionId":id,"timestamp":"2026-12-30T01:00:00Z","message":{"role":"assistant","content":[{"type":"tool_use","id":"t2","name":"Bash","input":{"command":"cargo test --lib failing_case"}}]}}),
            json!({"type":"user","sessionId":id,"timestamp":"2026-12-30T01:00:05Z","message":{"role":"user","content":[{"type":"tool_result","tool_use_id":"t2","is_error":true,"content":"test result: FAILED. 0 passed; 1 failed"}]}}),
        ]
        .iter()
        .map(Value::to_string)
        .collect::<Vec<_>>()
        .join("\n");
        let since = DateTime::parse_from_rfc3339("2026-12-30T00:00:00Z")
            .unwrap()
            .with_timezone(&Utc);
        let found = extract_test_commands_from_jsonl("claude", &claude_jsonl, id, Some(since));
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].is_error, Some(true));
        assert!(found[0].output.contains("FAILED. 0 passed; 1 failed"));

        let codex_jsonl = [
            json!({"type":"response_item","timestamp":"2026-12-30T01:01:00Z","payload":{"type":"function_call","call_id":"c1","name":"shell","arguments":"{\"command\":[\"cargo\",\"test\",\"-p\",\"alera-core\"]}"}}),
            json!({"type":"response_item","timestamp":"2026-12-30T01:01:10Z","payload":{"type":"function_call_output","call_id":"c1","output":"{\"output\":\"test result: ok. 7 passed\",\"metadata\":{\"exit_code\":0}}"}}),
        ]
        .iter()
        .map(Value::to_string)
        .collect::<Vec<_>>()
        .join("\n");
        let codex_found = extract_test_commands_from_jsonl("codex", &codex_jsonl, id, Some(since));
        assert_eq!(codex_found.len(), 1);
        assert_eq!(codex_found[0].exit_code, Some(0));
        assert_eq!(codex_found[0].is_error, Some(false));
        assert!(codex_found[0].output.contains("7 passed"));
    }
}
