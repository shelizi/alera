//! Items of a Codex turn as tool calls.
use super::{bounded, line, text_content};
use serde_json::{json, Value};

pub(super) fn plan(steps: &Value) -> Value {
    let entries: Vec<Value> = steps
        .as_array()
        .into_iter()
        .flatten()
        .map(|step| {
            let status = match step["status"].as_str() {
                Some("inProgress") => "in_progress",
                Some("completed") => "completed",
                _ => "pending",
            };
            json!({"content":step["step"],"priority":"medium","status":status})
        })
        .collect();
    json!({"sessionUpdate":"plan","entries":entries})
}

pub(super) fn commands(skills: &Value) -> Value {
    let mut commands = vec![json!({"name":"compact",
        "description":"Summarize the conversation to free context.","input":null})];
    let folders = skills["data"].as_array().into_iter().flatten();
    for skill in folders.flat_map(|f| f["skills"].as_array().into_iter().flatten()) {
        if let Some(name) = skill["name"].as_str().filter(|_| skill["enabled"] != false) {
            let short = &skill["interface"]["shortDescription"];
            let description = if short.is_string() {
                short
            } else {
                &skill["description"]
            };
            commands
                .push(json!({"name":format!("${name}"),"description":description,"input":null}));
        }
    }
    json!({"sessionUpdate":"available_commands_update","availableCommands":commands})
}

/// What is about to run. An approval shows the same words, so both are made
/// here from the same fields.
pub(super) fn command(
    command: &str,
    cwd: &Value,
    actions: &Value,
) -> (String, &'static str, Value) {
    let actions = actions.as_array().map_or(&[][..], Vec::as_slice);
    // The shell wrapper says nothing; the whole command is in the arguments.
    let title = match actions {
        [only] => only["command"].as_str().unwrap_or(command),
        _ => command,
    };
    let all = |kinds: &[&str]| {
        !actions.is_empty()
            && actions
                .iter()
                .all(|a| a["type"].as_str().is_some_and(|t| kinds.contains(&t)))
    };
    let kind = if all(&["read", "listFiles"]) {
        "read"
    } else if all(&["search", "read", "listFiles"]) {
        "search"
    } else {
        "execute"
    };
    (line(title), kind, json!({"command":command,"cwd":cwd}))
}

/// The two sides of the changed parts. Codex sends a unified patch for a
/// changed file and the plain text of an added or deleted one.
fn sides(change: &Value) -> (String, String) {
    let text = change["diff"].as_str().unwrap_or_default();
    match change["kind"]["type"].as_str() {
        Some("add") => return (String::new(), text.to_owned()),
        Some("delete") => return (text.to_owned(), String::new()),
        _ => {}
    }
    let (mut old, mut new) = (String::new(), String::new());
    let mut inside = false;
    for text in text.split_inclusive('\n') {
        if text.starts_with("@@") {
            inside = true;
            continue;
        }
        if !inside {
            continue;
        }
        match text.as_bytes().first() {
            Some(b'-') => old.push_str(&text[1..]),
            Some(b'+') => new.push_str(&text[1..]),
            Some(b' ') => {
                old.push_str(&text[1..]);
                new.push_str(&text[1..]);
            }
            _ => {}
        }
    }
    (old, new)
}

fn diffs(changes: &Value) -> Value {
    changes
        .as_array()
        .into_iter()
        .flatten()
        .map(|change| {
            let (old, new) = sides(change);
            json!({"type":"diff","path":change["path"],"oldText":old,"newText":new})
        })
        .collect()
}

/// The first report of a tool call. Messages and thoughts are none.
pub(super) fn call(item: &Value) -> Option<(String, Value)> {
    let id = item["id"].as_str().filter(|id| !id.is_empty())?.to_owned();
    let text = |key: &str| item[key].as_str().unwrap_or_default();
    let mut content = Value::Null;
    let (title, kind, input) = match item["type"].as_str()? {
        "commandExecution" => command(text("command"), &item["cwd"], &item["commandActions"]),
        "fileChange" => {
            content = diffs(&item["changes"]);
            let paths: Vec<&str> = item["changes"]
                .as_array()?
                .iter()
                .filter_map(|change| change["path"].as_str())
                .collect();
            let title = match paths[..] {
                [path] => format!("Edit {path}"),
                _ => format!("Edit {} files", paths.len()),
            };
            (line(&title), "edit", json!({"files":paths}))
        }
        "mcpToolCall" => (
            format!("mcp__{}__{}", text("server"), text("tool")),
            "other",
            item["arguments"].clone(),
        ),
        "dynamicToolCall" => (text("tool").to_owned(), "other", item["arguments"].clone()),
        "webSearch" => (
            line(&format!("Search the web: {}", text("query"))),
            "fetch",
            json!({"query":item["query"]}),
        ),
        "imageView" => (
            line(&format!("Read {}", text("path"))),
            "read",
            json!({"path":item["path"]}),
        ),
        "imageGeneration" => ("Generate Image".into(), "other", json!({})),
        "collabAgentToolCall" => (
            line(&format!("Agent: {}", text("tool"))),
            "think",
            json!({"prompt":item["prompt"]}),
        ),
        "contextCompaction" => ("Compact Context".into(), "other", json!({})),
        _ => return None,
    };
    let title = if title.trim().is_empty() {
        "Tool".into()
    } else {
        title
    };
    let input = if input.is_null() { json!({}) } else { input };
    let mut call = json!({"sessionUpdate":"tool_call","toolCallId":id,"title":title,
        "kind":kind,"status":"in_progress","rawInput":input});
    if !content.is_null() {
        call["content"] = content;
    }
    Some((id, call))
}

/// How it ended. Only what is new is repeated.
pub(super) fn result(item: &Value) -> Value {
    let failed = matches!(item["status"].as_str(), Some("failed" | "declined"))
        || item["exitCode"].as_i64().is_some_and(|code| code != 0)
        || item["success"] == false
        || !item["error"].is_null();
    let mut update = json!({"sessionUpdate":"tool_call_update","toolCallId":item["id"],
        "status":if failed { "failed" } else { "completed" }});
    let output = match item["type"].as_str() {
        Some("fileChange") => {
            update["content"] = diffs(&item["changes"]);
            return update;
        }
        Some("commandExecution") => item["aggregatedOutput"].as_str().map(str::to_owned),
        Some("mcpToolCall") => item["error"]["message"]
            .as_str()
            .map(str::to_owned)
            .or_else(|| written(&item["result"]["content"])),
        Some("dynamicToolCall") => written(&item["contentItems"]),
        _ => None,
    };
    if let Some(output) = output.filter(|text| !text.is_empty()) {
        update["content"] = text_content(&bounded(&output));
    }
    update
}

fn written(content: &Value) -> Option<String> {
    let texts: Vec<&str> = content
        .as_array()?
        .iter()
        .filter_map(|part| part["text"].as_str())
        .collect();
    (!texts.is_empty()).then(|| texts.join("\n"))
}
