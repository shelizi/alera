//! What an Agent was told in the turn that ends, read from its transcript. The
//! end of a turn does not answer everything its Terminal got: a message can
//! still wait, or be read together with another one that was typed at the same
//! time, and then a short reply says nothing about which one it answers.
use chrono::{DateTime, Utc};
use serde_json::Value;
use std::{
    fs::File,
    io::{Read, Seek, SeekFrom},
    path::Path,
};

use crate::agent_status::holds_message;

const MAX_SCAN: u64 = 1024 * 1024;

#[derive(Debug, PartialEq)]
enum Step {
    Told(String),
    Said,
    Worked,
    /// The turn before is over.
    Stopped,
}

#[derive(Debug, Default, PartialEq)]
pub(super) struct TurnInputs {
    /// Not read yet.
    waiting: Vec<String>,
    /// Read at once, and answered with nothing but words.
    together: Vec<String>,
    /// All that was read since then. None when the Agent notes what waits.
    read: Option<(DateTime<Utc>, Vec<String>)>,
}

impl TurnInputs {
    /// Those of the `sent` messages that this turn does not answer for certain.
    pub(super) fn unanswered(&self, sent: Vec<(String, DateTime<Utc>)>) -> Vec<String> {
        let holds = |all: &[String], text: &str| all.iter().any(|told| holds_message(told, text));
        let open = |(text, at): &(String, DateTime<Utc>)| {
            holds(&self.waiting, text)
                || holds(&self.together, text)
                || self.read.as_ref().is_some_and(|(since, read)| {
                    // An older one can have been read before what is known.
                    since <= at && !text.trim().is_empty() && !holds(read, text)
                })
        };
        sent.into_iter()
            .filter(open)
            .map(|(text, _)| text)
            .collect()
    }
}

/// The words of a message, which some programs split into parts.
fn words(content: &Value) -> String {
    if let Some(text) = content.as_str() {
        return text.to_owned();
    }
    let parts = content.as_array().into_iter().flatten();
    let texts: Vec<_> = parts.filter_map(|part| part["text"].as_str()).collect();
    texts.join("\n")
}

fn has(content: &Value, kind: &str) -> bool {
    let mut parts = content.as_array().into_iter().flatten();
    parts.any(|part| part["type"] == kind)
}

fn claude_step(record: &Value) -> Option<Step> {
    let not_said = ["isSidechain", "isMeta", "isCompactSummary"];
    if not_said.iter().any(|mark| record[*mark] == true) {
        return None;
    }
    let content = &record["message"]["content"];
    match record["type"].as_str()? {
        "assistant" if has(content, "tool_use") => Some(Step::Worked),
        "assistant" if has(content, "text") => Some(Step::Said),
        "user" if !has(content, "tool_result") => {
            let text = words(content);
            if text.starts_with("[Request interrupted by user") {
                return Some(Step::Stopped);
            }
            // Commands like /model run in the program and start no turn.
            let own = ["<command-name>", "<local-command", "<bash-"];
            let told = !text.trim().is_empty() && !own.iter().any(|own| text.starts_with(own));
            told.then_some(Step::Told(text))
        }
        // It was typed while the Agent worked, and read between two tools.
        "attachment" if record["attachment"]["type"] == "queued_command" => {
            Some(Step::Told(words(&record["attachment"]["prompt"])))
        }
        _ => None,
    }
}

fn codex_step(record: &Value) -> Option<Step> {
    let payload = &record["payload"];
    let kind = payload["type"].as_str()?;
    match (record["type"].as_str()?, kind) {
        ("event_msg", "user_message") => Some(Step::Told(payload["message"].as_str()?.to_owned())),
        ("event_msg", "item_completed") if payload["item"]["type"] == "UserMessage" => {
            Some(Step::Told(words(&payload["item"]["content"])))
        }
        ("event_msg", "task_started" | "turn_started" | "turn_aborted") => Some(Step::Stopped),
        ("response_item", "message") if payload["role"] == "assistant" => Some(Step::Said),
        ("response_item", kind) if kind.ends_with("_call") => Some(Step::Worked),
        _ => None,
    }
}

/// What was told at once and got nothing but a reply. More than a reply settles
/// it, and so does the same message when it is told again by itself.
fn told_together(steps: &[Step]) -> Vec<String> {
    let mut open: Vec<&String> = Vec::new();
    let mut told: Vec<&String> = Vec::new();
    let (mut said, mut worked) = (false, false);
    // The turn that ends now has a reply, even one that is not written yet.
    for step in steps.iter().chain([&Step::Said, &Step::Stopped]) {
        if matches!(step, Step::Told(_) | Step::Stopped) && (said || worked) {
            open.retain(|text| !told.contains(text));
            if told.len() > 1 && !worked {
                open.append(&mut told);
            }
            told.clear();
            (said, worked) = (false, false);
        }
        match step {
            // Some versions of Codex note it twice.
            Step::Told(text) if told.last() != Some(&text) => told.push(text),
            Step::Told(_) => {}
            Step::Said => said = true,
            Step::Worked => worked = true,
            Step::Stopped => told.clear(),
        }
    }
    open.into_iter().cloned().collect()
}

pub(super) fn read(
    path: &Path,
    provider: &str,
    native: &str,
) -> std::io::Result<Option<TurnInputs>> {
    let step_of: fn(&Value) -> Option<Step> = match provider {
        "claude" => claude_step,
        "codex" => codex_step,
        _ => return Ok(None),
    };
    let mut file = File::open(path)?;
    let start = file.metadata()?.len().saturating_sub(MAX_SCAN);
    file.seek(SeekFrom::Start(start))?;
    let mut bytes = Vec::new();
    file.take(MAX_SCAN).read_to_end(&mut bytes)?;
    let mut since = None;
    let mut steps = Vec::new();
    for line in bytes.split(|byte| *byte == b'\n') {
        // The first line may be half a line, which does not parse.
        let Ok(record) = serde_json::from_slice::<Value>(line) else {
            continue;
        };
        let at = record["timestamp"].as_str();
        let at = at.and_then(|at| DateTime::parse_from_rfc3339(at).ok());
        since = since.or(at.map(|at| at.with_timezone(&Utc)));
        steps.extend(step_of(&record));
    }
    let together = told_together(&steps);
    if provider == "claude" {
        let queue = super::agent_waiting_prompts::read(path, provider, native)?;
        return Ok(Some(TurnInputs {
            waiting: queue.unwrap_or_default().waiting,
            together,
            read: None,
        }));
    }
    let told = steps.into_iter().filter_map(|step| match step {
        Step::Told(text) => Some(text),
        _ => None,
    });
    let told = told.collect();
    Ok(Some(TurnInputs {
        waiting: Vec::new(),
        together,
        read: since.map(|since| (since, told)),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const START: &str = "2026-12-31T01:55:00Z";

    fn at(time: &str) -> DateTime<Utc> {
        DateTime::parse_from_rfc3339(time)
            .unwrap()
            .with_timezone(&Utc)
    }

    /// What stays open of a message with the text `Do the work`.
    fn left(provider: &str, records: &[Value], sent_at: &str) -> bool {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("t.jsonl");
        let lines: Vec<_> = records.iter().map(Value::to_string).collect();
        std::fs::write(&path, lines.join("\n")).unwrap();
        let inputs = read(&path, provider, "a").unwrap().unwrap();
        let open = inputs.unanswered(vec![("Do the work".into(), at(sent_at))]);
        assert!(open.is_empty() || open == ["Do the work"]);
        !open.is_empty()
    }

    fn user(text: &str) -> Value {
        json!({"type":"user","message":{"content":text}})
    }

    fn claude(kind: &str) -> Value {
        json!({"type":"assistant","message":{"content":[{"type":kind,"text":"OK"}]}})
    }

    #[test]
    fn a_reply_to_two_prompts_at_once_answers_neither_for_certain() {
        let result = json!({"type":"user","message":{"content":[{"type":"tool_result"}]}});
        let queued = json!({"type":"attachment",
            "attachment":{"type":"queued_command","prompt":"Do the work"}});
        let work = user("<pasted_content id=\"7\">\nDo the\nwork\n</pasted_content>");
        for (records, open) in [
            (vec![user("Say OK"), work.clone(), claude("text")], true),
            (vec![work.clone(), user("Say OK"), claude("text")], true),
            (
                vec![user("Say OK"), claude("text"), work.clone(), claude("text")],
                false,
            ),
            // It stays open in later turns, until it is told again.
            (
                vec![
                    user("Say OK"),
                    work.clone(),
                    claude("text"),
                    user("Thanks"),
                    claude("text"),
                ],
                true,
            ),
            (
                vec![
                    user("Say OK"),
                    work.clone(),
                    claude("text"),
                    work.clone(),
                    claude("text"),
                ],
                false,
            ),
            (vec![work.clone(), claude("text")], false),
            // It did something, which a short reply needs not.
            (
                vec![
                    user("Say OK"),
                    work.clone(),
                    claude("tool_use"),
                    result.clone(),
                    claude("text"),
                ],
                false,
            ),
            (
                vec![
                    user("Fix it"),
                    claude("tool_use"),
                    result,
                    queued,
                    claude("text"),
                ],
                false,
            ),
            (
                vec![
                    user("Say OK"),
                    user("[Request interrupted by user]"),
                    work,
                    claude("text"),
                ],
                false,
            ),
        ] {
            assert_eq!(left("claude", &records, START), open, "{records:?}");
        }
    }

    #[test]
    fn what_claude_has_not_read_stays_open() {
        let queue = |operation: &str| {
            json!({"type":"queue-operation","operation":operation,"sessionId":"a",
                "content":"Do the work"})
        };
        let waits = vec![user("Say OK"), queue("enqueue"), claude("text")];
        assert!(left("claude", &waits, START));
        let taken = [waits, vec![queue("dequeue")]].concat();
        assert!(!left("claude", &taken, START));
    }

    #[test]
    fn codex_answers_only_what_it_noted() {
        let event =
            |payload: Value| json!({"type":"event_msg","timestamp":START,"payload":payload});
        let began = event(json!({"type":"task_started"}));
        let told = |text: &str| {
            event(json!({"type":"item_completed",
                "item":{"type":"UserMessage","content":[{"type":"text","text":text}]}}))
        };
        let item = |payload: Value| json!({"type":"response_item","payload":payload});
        let said = item(json!({"type":"message","role":"assistant"}));
        let call = item(json!({"type":"custom_tool_call"}));
        let ok = || told("Say OK");
        let work = || told("Do the work");
        let later = "2026-12-31T01:56:00Z";
        let earlier = "2026-12-31T01:54:00Z";
        let turn = |more: Vec<Value>| [vec![began.clone()], more, vec![said.clone()]].concat();
        assert!(left("codex", &turn(vec![ok()]), later));
        // It can have been read before the part that is known.
        assert!(!left("codex", &turn(vec![ok()]), earlier));
        assert!(!left("codex", &turn(vec![work()]), later));
        assert!(!left(
            "codex",
            &turn(vec![ok(), call.clone(), work()]),
            later
        ));
        assert!(left("codex", &turn(vec![ok(), work()]), later));
        assert!(!left("codex", &turn(vec![ok(), work(), call]), later));
        // Noted in both ways.
        let old = event(json!({"type":"user_message","message":"Do the work"}));
        assert!(!left("codex", &turn(vec![work(), old]), later));
    }
}
