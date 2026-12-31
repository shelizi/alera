use super::super::agent_cache_reading::{CacheReading, CacheSource};
use crate::agent_session_history_scan::ProviderHistoryRoot;
use serde_json::{json, Value};
use std::io::Write;
use std::path::{Path, PathBuf};

const ID: &str = "550e8400-e29b-41d4-a716-446655440021";

fn root(provider: &'static str, path: &Path) -> Vec<ProviderHistoryRoot> {
    vec![ProviderHistoryRoot {
        provider,
        account_id: "default".into(),
        path: path.into(),
    }]
}

fn write(file: &Path, lines: &[Value]) {
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    let mut open = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(file)
        .unwrap();
    for line in lines {
        writeln!(open, "{line}").unwrap();
    }
}

fn claude(minute: u32, hour: u64, five: u64, read: u64) -> Value {
    json!({"type":"assistant","sessionId":ID,"timestamp":format!("2026-12-28T10:{minute:02}:00.000Z"),
        "message":{"role":"assistant","usage":{"input_tokens":10,"output_tokens":5,
        "cache_creation_input_tokens":hour+five,"cache_read_input_tokens":read,
        "cache_creation":{"ephemeral_1h_input_tokens":hour,"ephemeral_5m_input_tokens":five}}}})
}

fn end(reading: &CacheReading) -> String {
    let end = reading
        .expires_at
        .map(|end| end.format("%H:%M").to_string());
    end.unwrap_or_default()
}

fn claude_file(dir: &Path) -> PathBuf {
    dir.join("-project").join(format!("{ID}.jsonl"))
}

#[test]
fn claude_ends_after_the_time_of_the_last_write() {
    let dir = tempfile::tempdir().unwrap();
    let roots = root("claude", dir.path());
    let file = claude_file(dir.path());
    let source = CacheSource::new("claude", ID).look(&roots);
    assert_eq!(source.reading, None);
    let mut other = claude(50, 0, 100, 0);
    other["isSidechain"] = json!(true);
    write(
        &file,
        &[claude(1, 1000, 0, 0), claude(2, 0, 0, 1000), other],
    );
    let source = source.look(&roots);
    let reading = source.reading.clone().unwrap();
    assert_eq!(
        (end(&reading).as_str(), reading.ttl_seconds),
        ("11:02", Some(3600))
    );
    assert_eq!(reading.context_tokens, Some(1015));
    assert_eq!((reading.reported, reading.hit()), (false, Some(true)));

    // It grew, by a request without a write and by a line that is cut.
    write(&file, &[claude(7, 0, 0, 1000)]);
    let mut open = std::fs::OpenOptions::new()
        .append(true)
        .open(&file)
        .unwrap();
    open.write_all(br#"{"type":"assistant","message":{"usage":{"inp"#)
        .unwrap();
    drop(open);
    let source = source.look(&roots);
    assert_eq!(end(source.reading.as_ref().unwrap()), "11:07");
    std::fs::remove_file(&file).unwrap();
    let source = source.look(&roots);
    assert_eq!(source.reading, None);

    write(&file, &[claude(9, 0, 100, 0)]);
    let reading = source.look(&roots).reading.unwrap();
    assert_eq!(
        (reading.ttl_seconds, reading.hit()),
        (Some(300), Some(false))
    );
}

#[test]
fn a_write_far_from_the_end_is_found() {
    let dir = tempfile::tempdir().unwrap();
    let file = claude_file(dir.path());
    let long = json!({"type":"user","text":"x".repeat(400 * 1024)});
    write(&file, &[claude(1, 1000, 0, 0), long, claude(3, 0, 0, 1000)]);
    let source = CacheSource::new("claude", ID).look(&root("claude", dir.path()));
    assert_eq!(end(&source.reading.unwrap()), "11:03");
}

#[test]
fn codex_counts_the_request_and_not_a_repeated_line() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir
        .path()
        .join(format!("2026/12/28/rollout-2026-12-28T10-00-00-{ID}.jsonl"));
    let count = |minute: u32, total: u64, info: bool| {
        let info = info.then(|| {
            json!({"total_token_usage":{"total_tokens":total},
            "last_token_usage":{"input_tokens":900,"cached_input_tokens":300,"output_tokens":100,"total_tokens":1000}})
        });
        json!({"timestamp":format!("2026-12-28T10:{minute:02}:00Z"),"type":"event_msg",
            "payload":{"type":"token_count","info":info}})
    };
    write(
        &file,
        &[
            count(1, 1, true),
            count(5, 2, true),
            count(20, 2, true),
            count(21, 0, false),
        ],
    );
    let source = CacheSource::new("codex", ID).look(&root("codex", dir.path()));
    let reading = source.reading.unwrap();
    assert_eq!((end(&reading).as_str(), reading.reported), ("10:35", false));
    assert_eq!(
        (reading.context_tokens, reading.hit()),
        (Some(1000), Some(false))
    );
}

#[test]
fn copilot_says_itself_when_it_ends() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join(ID).join("events.jsonl");
    let checkpoint = |state: Value| {
        json!({"type":"session.usage_checkpoint","timestamp":"2026-12-28T10:10:00Z","data":{
            "modelCacheState":state,"promptCacheBreakState":[{"models":{"model":{
            "prompt_tokens":500,"cache_read":400,"cache_expires_at":"2026-12-28T10:31:00Z"}}}]}})
    };
    write(&file, &[checkpoint(json!([]))]);
    let roots = root("copilot", dir.path());
    let source = CacheSource::new("copilot", ID).look(&roots);
    let reading = source.reading.clone().unwrap();
    assert_eq!(
        (reading.expires_at, reading.context_tokens),
        (None, Some(500))
    );
    let known = json!([{"cacheExpiresAt":"2026-12-28T10:31:00.286Z","cacheTtlSeconds":1800}]);
    write(&file, &[checkpoint(known)]);
    let reading = source.look(&roots).reading.unwrap();
    assert_eq!((end(&reading).as_str(), reading.reported), ("10:31", true));
    assert_eq!(
        reading.last_request.unwrap().format("%H:%M").to_string(),
        "10:01"
    );
    assert_eq!(reading.hit(), Some(true));
}

#[test]
fn an_unknown_agent_or_a_strange_id_reads_nothing() {
    let dir = tempfile::tempdir().unwrap();
    write(&dir.path().join("secret.jsonl"), &[claude(1, 1, 0, 0)]);
    for (agent, id) in [("grok", ID), ("claude", "../secret"), ("claude", "")] {
        let source = CacheSource::new(agent, id).look(&root("claude", dir.path()));
        assert_eq!(source.reading, None, "{agent} {id}");
    }
}
