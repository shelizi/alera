//! What an Agent was told in the turn that ends, read from its transcript. The
//! end of a turn does not answer everything its Terminal got: a message can
//! still wait, or be read together with another one that was typed at the same
//! time, and then a short reply says nothing about which one it answers.
use alera_core::runtime::DeliveredMessage;
use chrono::{DateTime, Utc};
use serde_json::Value;
use std::{
    fs::File,
    io::{Read, Seek, SeekFrom},
    path::Path,
};

use super::room_attachments::FILES_FOLLOW;

const MAX_SCAN: u64 = 1024 * 1024;

#[derive(Debug, PartialEq)]
enum Step {
    Told(String),
    Said,
    Worked,
    /// The turn before is over.
    Stopped,
}

/// Something the Agent read.
#[derive(Debug)]
struct Input {
    text: String,
    at: Option<DateTime<Utc>>,
}

#[derive(Debug)]
pub(super) struct TurnInputs {
    /// Not read yet, for an Agent that notes that.
    waiting: Option<Vec<String>>,
    /// Read at once, and answered with nothing but words.
    together: Vec<String>,
    read: Vec<Input>,
    /// When the part of the transcript that was looked at begins.
    since: Option<DateTime<Utc>>,
}

impl TurnInputs {
    /// The IDs of those that this turn does not answer for certain. `sent` has
    /// the oldest first.
    pub(super) fn unanswered(&self, sent: &[DeliveredMessage]) -> Vec<String> {
        let unread = self.unread(sent);
        let open = |message: &&DeliveredMessage| {
            let told = |text: &String| is_message(text, &message.text);
            unread.contains(&message.id.as_str()) || self.together.iter().any(told)
        };
        let open = sent.iter().filter(open);
        open.map(|message| message.id.clone()).collect()
    }

    /// Each input is one message, so the same words can be sent twice.
    fn unread<'a>(&self, sent: &'a [DeliveredMessage]) -> Vec<&'a str> {
        let mut unread: Vec<&'a str> = Vec::new();
        if let Some(waiting) = &self.waiting {
            // What was sent last is read last.
            for text in waiting.iter().rev() {
                let mut newest = sent.iter().rev();
                let waits = newest.find(|message| {
                    is_message(text, &message.text) && !unread.contains(&message.id.as_str())
                });
                unread.extend(waits.map(|message| message.id.as_str()));
            }
            return unread;
        }
        let mut used = vec![false; self.read.len()];
        for message in sent {
            // An older one can have been read before what is known.
            let known = self.since.is_some_and(|since| since <= message.created_at);
            if !known || message.text.trim().is_empty() {
                continue;
            }
            let read = self.read.iter().enumerate().position(|(at, input)| {
                !used[at]
                    && input.at >= Some(message.created_at)
                    && is_message(&input.text, &message.text)
            });
            match read {
                Some(at) => used[at] = true,
                None => unread.push(message.id.as_str()),
            }
        }
        unread
    }
}

/// Whether what an Agent read is this message and not only holds its words.
fn is_message(told: &str, message: &str) -> bool {
    let plain = |text: &str| text.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut told = told.trim();
    // Claude Code puts a long paste between two marks.
    if let Some((_, pasted)) = told
        .strip_prefix("<pasted_content")
        .and_then(|rest| rest.split_once('>'))
    {
        told = pasted
            .rsplit_once("</pasted_content")
            .map_or(pasted, |(text, _)| text);
    }
    let (told, message) = (plain(told), plain(message));
    let Some(more) = told.strip_prefix(&message).filter(|_| !message.is_empty()) else {
        return false;
    };
    // What Alera itself adds below a message.
    let added = more.trim_start();
    more.is_empty()
        || (added.len() < more.len()
            && [FILES_FOLLOW, "[Alera] "]
                .iter()
                .any(|own| added.starts_with(own)))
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
fn told_together<'a>(steps: impl Iterator<Item = &'a Step>) -> Vec<String> {
    // The turn that ends now has a reply, even one that is not written yet.
    static END: [Step; 2] = [Step::Said, Step::Stopped];
    let mut open: Vec<&String> = Vec::new();
    let mut told: Vec<&String> = Vec::new();
    let (mut said, mut worked) = (false, false);
    for step in steps.chain(&END) {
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
    let (mut since, mut now) = (None, None);
    let mut steps = Vec::new();
    for line in bytes.split(|byte| *byte == b'\n') {
        // The first line may be half a line, which does not parse.
        let Ok(record) = serde_json::from_slice::<Value>(line) else {
            continue;
        };
        let at = record["timestamp"].as_str();
        let at = at.and_then(|at| DateTime::parse_from_rfc3339(at).ok());
        let at = at.map(|at| at.with_timezone(&Utc));
        since = since.or(at);
        // Claude Code notes when something was typed, not when it was read.
        now = now.max(at);
        steps.extend(step_of(&record).map(|step| (now, step)));
    }
    let together = told_together(steps.iter().map(|(_, step)| step));
    let waiting = match provider {
        "claude" => {
            let queue = super::agent_waiting_prompts::read(path, provider, native)?;
            Some(queue.unwrap_or_default().waiting)
        }
        _ => None,
    };
    let read = steps.into_iter().filter_map(|(at, step)| match step {
        Step::Told(text) => Some(Input { text, at }),
        _ => None,
    });
    Ok(Some(TurnInputs {
        waiting,
        together,
        read: read.collect(),
        since,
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

    fn sent(id: &str, text: &str, time: &str) -> DeliveredMessage {
        DeliveredMessage {
            id: id.into(),
            text: text.into(),
            created_at: at(time),
        }
    }

    fn inputs(provider: &str, records: &[Value]) -> TurnInputs {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("t.jsonl");
        let lines: Vec<_> = records.iter().map(Value::to_string).collect();
        std::fs::write(&path, lines.join("\n")).unwrap();
        read(&path, provider, "a").unwrap().unwrap()
    }

    /// Whether a message with the text `Do the work` stays open.
    fn left(provider: &str, records: &[Value], sent_at: &str) -> bool {
        let work = [sent("work", "Do the work", sent_at)];
        !inputs(provider, records).unanswered(&work).is_empty()
    }

    #[test]
    fn a_message_is_not_what_only_holds_its_words() {
        for told in [
            "OK",
            " OK\n",
            "OK\n\nAttached files:\n- a.png",
            "OK\n\n[Alera] Be short.",
            "<pasted_content id=\"7\">\nOK\n</pasted_content id=\"7\">",
        ] {
            assert!(is_message(told, "OK"), "{told}");
        }
        for told in ["Say OK", "OK then", "OKAttached files:", "ok", ""] {
            assert!(!is_message(told, "OK"), "{told}");
        }
        assert!(!is_message("OK", "") && !is_message("", ""));
    }

    #[test]
    fn the_same_words_can_be_sent_twice() {
        let queue = |operation: &str, text: &str| {
            json!({"type":"queue-operation","operation":operation,"sessionId":"a",
                "content":text})
        };
        let both = [sent("first", "OK", START), sent("second", "OK", START)];
        let waits = [user("OK"), queue("enqueue", "OK")];
        assert_eq!(inputs("claude", &waits).unanswered(&both), ["second"]);
        let long = [user("OK"), queue("enqueue", "Say OK when it works")];
        assert!(inputs("claude", &long).unanswered(&both).is_empty());
        let told = json!({"type":"event_msg","timestamp":START,
            "payload":{"type":"user_message","message":"OK"}});
        assert_eq!(inputs("codex", &[told]).unanswered(&both), ["second"]);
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
        let event = |payload: Value| json!({"type":"event_msg","timestamp":"2026-12-31T01:57:00Z","payload":payload});
        let began = json!({"type":"event_msg","timestamp":START,
            "payload":{"type":"task_started"}});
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
