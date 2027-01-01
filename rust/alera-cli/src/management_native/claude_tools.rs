//! Tools of Claude Code as the chat shows them.
use super::{line, text_content};
use crate::management_agent::editor_assistant::EDITOR_ROOT_ENV;
use serde_json::{json, Value};

pub(super) fn servers(list: &Value) -> Value {
    let mut servers = serde_json::Map::new();
    for server in list.as_array().into_iter().flatten() {
        let Some(name) = server["name"].as_str() else {
            continue;
        };
        let env: serde_json::Map<String, Value> = server["env"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|e| Some((e["name"].as_str()?.to_owned(), e["value"].clone())))
            .collect();
        servers.insert(
            name.to_owned(),
            json!({"type":"stdio","command":server["command"],"args":server["args"],"env":env}),
        );
    }
    Value::Object(servers)
}

/// The project of an editor assistant, which the Host names to its server.
pub(super) fn editor_root(list: &Value) -> Option<String> {
    servers(list)
        .as_object()?
        .values()
        .find_map(|server| server["env"][EDITOR_ROOT_ENV].as_str().map(str::to_owned))
}

pub(super) fn commands(list: &Value) -> Value {
    let commands: Vec<Value> = list
        .as_array()
        .into_iter()
        .flatten()
        .map(|command| {
            json!({"name":command["name"],"description":command["description"],
                "input":{"hint":command["argumentHint"]}})
        })
        .collect();
    json!({"sessionUpdate":"available_commands_update","availableCommands":commands})
}

pub(super) fn plan(name: &str, input: &Value) -> Option<Value> {
    if name != "TodoWrite" {
        return None;
    }
    let entries: Vec<Value> = input["todos"]
        .as_array()?
        .iter()
        .map(|todo| json!({"content":todo["content"],"status":todo["status"],"priority":"medium"}))
        .collect();
    Some(json!({"sessionUpdate":"plan","entries":entries}))
}

fn title(name: &str, input: &Value) -> (String, &'static str) {
    let field = |key: &str| input[key].as_str().unwrap_or_default();
    let with = |verb: &str, key: &str| {
        let value = field(key);
        if value.is_empty() {
            verb.to_owned()
        } else {
            line(&format!("{verb} {value}"))
        }
    };
    match name {
        "Bash" | "PowerShell" if !field("command").is_empty() => {
            (line(field("command")), "execute")
        }
        "Read" => (with("Read", "file_path"), "read"),
        "Edit" => (with("Edit", "file_path"), "edit"),
        "Write" => (with("Write", "file_path"), "edit"),
        "NotebookEdit" => (with("Edit", "notebook_path"), "edit"),
        "Grep" => (with("Search for", "pattern"), "search"),
        "Glob" => (with("Find", "pattern"), "search"),
        "WebFetch" => (with("Fetch", "url"), "fetch"),
        "WebSearch" => (with("Search the web:", "query"), "fetch"),
        "Task" | "Agent" => (with("Agent:", "description"), "think"),
        "" => ("Tool".into(), "other"),
        _ => (line(name), "other"),
    }
}

/// `before` is the file as it was, known once the change is made.
fn change(name: &str, input: &Value, before: &Value) -> Option<Value> {
    let path = &input["file_path"];
    let (old, new) = match name {
        "Edit" => (&input["old_string"], &input["new_string"]),
        "Write" => (before, &input["content"]),
        _ => return None,
    };
    path.is_string()
        .then(|| json!([{"type":"diff","path":path,"oldText":old,"newText":new}]))
}

pub(super) fn call(id: &str, name: &str, input: &Value, update: &str) -> Value {
    let (title, kind) = title(name, input);
    let mut call = json!({"sessionUpdate":update,"toolCallId":id,"title":title,"name":name,
        "kind":kind,"status":"in_progress","rawInput":input});
    if let Some(content) = change(name, input, &Value::Null) {
        call["content"] = content;
    }
    call
}

pub(super) fn result(call: &Value, block: &Value, detail: &Value) -> Value {
    let failed = block["is_error"] == true;
    let mut update = json!({"sessionUpdate":"tool_call_update","toolCallId":call["toolCallId"],
        "status":if failed { "failed" } else { "completed" }});
    let name = call["name"].as_str().unwrap_or_default();
    if !failed {
        if let Some(content) = change(name, &call["rawInput"], &detail["originalFile"]) {
            update["content"] = content;
            return update;
        }
    }
    let content = &block["content"];
    let text = content.as_str().map(str::to_owned).or_else(|| {
        let texts: Vec<&str> = content
            .as_array()?
            .iter()
            .filter_map(|part| part["text"].as_str())
            .collect();
        Some(texts.join("\n"))
    });
    if let Some(text) = text.filter(|text| !text.is_empty()) {
        update["content"] = text_content(&text);
    }
    update
}

pub(super) fn options(suggestions: &Value) -> Value {
    let mut options = vec![json!({"optionId":"allow","name":"Allow Once","kind":"allow_once"})];
    let suggested = suggestions.as_array().filter(|s| !s.is_empty());
    if let Some(suggested) = suggested {
        // Only a rule in a settings file outlives the conversation.
        let lasting = suggested.iter().any(|s| s["destination"] != "session");
        let edits = suggested
            .iter()
            .any(|s| s["type"] == "setMode" && s["mode"] == "acceptEdits");
        let name = match (edits, lasting) {
            (true, _) => "Allow All Edits in This Chat",
            (_, true) => "Always Allow",
            _ => "Allow for This Chat",
        };
        options.push(json!({"optionId":"always","name":name,"kind":"allow_always"}));
    }
    options.push(json!({"optionId":"reject","name":"Reject","kind":"reject_once"}));
    json!(options)
}

pub(super) fn denied(message: &str, interrupt: bool) -> Value {
    json!({"behavior":"deny","message":message,"interrupt":interrupt})
}

/// The context after the last request, not the sum of the whole turn.
pub(super) fn usage(result: &Value, model: &str) -> Option<Value> {
    let last = result["usage"]["iterations"]
        .as_array()
        .and_then(|requests| requests.last())
        .unwrap_or(&result["usage"]);
    let used: u64 = [
        "input_tokens",
        "cache_creation_input_tokens",
        "cache_read_input_tokens",
        "output_tokens",
    ]
    .iter()
    .filter_map(|key| last[*key].as_u64())
    .sum();
    let models = result["modelUsage"].as_object()?;
    let size = models.get(model).or_else(|| {
        models
            .values()
            .max_by_key(|model| model["cacheReadInputTokens"].as_u64())
    })?["contextWindow"]
        .as_u64()?;
    (used > 0).then(|| {
        json!({"sessionUpdate":"usage_update","used":used,"size":size,
            "cost":{"amount":result["total_cost_usd"],"currency":"USD"}})
    })
}

/// An older program says nothing about its account, which proves nothing.
pub(super) fn signed_out(account: &Value) -> bool {
    account["apiProvider"] == "firstParty"
        && account["tokenSource"] == "none"
        && sign_in(account).is_none()
}

pub(super) fn sign_in(account: &Value) -> Option<&'static str> {
    let named = |key: &str| {
        account[key]
            .as_str()
            .is_some_and(|value| !value.is_empty() && value != "none")
    };
    if named("apiProvider") && account["apiProvider"] != "firstParty" {
        Some("provider")
    } else if named("subscriptionType") {
        Some("subscription")
    } else {
        named("apiKeySource").then_some("usage")
    }
}
