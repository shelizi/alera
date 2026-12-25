//! Display metadata only: names, counts and which files changed. Arguments,
//! output and diff bodies are kept apart, see `management_tool_detail`.
use serde_json::{json, Value};

const KINDS: &[&str] = &[
    "read",
    "edit",
    "delete",
    "move",
    "search",
    "execute",
    "think",
    "fetch",
    "switch_mode",
    "other",
];
const RESULT_KEYS: [&str; 4] = ["text", "diff", "terminal", "other"];

pub fn project_tool_update(update: &Value) -> Value {
    let mut value = json!({
        "sessionUpdate":update["sessionUpdate"],
        "toolCallId":update["toolCallId"],
        "title":update["title"],
        "status":update["status"],
    });
    if let Some(kind) = update["kind"]
        .as_str()
        .or_else(|| update["toolKind"].as_str())
        .filter(|k| KINDS.contains(k))
    {
        value["toolKind"] = json!(kind);
    }
    let counts = if let Some(items) = update["content"].as_array() {
        let mut counts = [0u64; 4];
        for item in items {
            let index = match item["type"].as_str() {
                Some("content") if item["content"]["type"] == "text" => 0,
                Some("diff") => 1,
                Some("terminal") => 2,
                _ => 3,
            };
            counts[index] = counts[index].saturating_add(1).min(65535);
        }
        Some(counts)
    } else {
        // Mobile and persisted history can already contain projected metadata.
        let mut counts = [0u64; 4];
        let summary = &update["resultSummary"];
        let valid = RESULT_KEYS.iter().enumerate().all(|(i, key)| {
            if let Some(count) = summary[*key].as_u64().filter(|n| *n <= 65535) {
                counts[i] = count;
                true
            } else {
                false
            }
        });
        valid.then_some(counts)
    };
    if let Some(counts) = counts {
        value["resultSummary"] =
            json!({"text":counts[0],"diff":counts[1],"terminal":counts[2],"other":counts[3]});
    }
    let files = crate::management_tool_detail::changed_files(&update["content"]).or_else(|| {
        let files = update["files"].as_array()?;
        (!files.is_empty() && files.len() <= 20).then(|| update["files"].clone())
    });
    if let Some(files) = files {
        value["files"] = files;
    }
    if !update["rawOutput"].is_null() || update["rawOutputReported"] == true {
        value["rawOutputReported"] = json!(true);
    }
    value
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn metadata_is_idempotent_and_has_no_payload_values() {
        let update = json!({"sessionUpdate":"tool_call_update","toolCallId":"test","kind":"execute","status":"completed",
            "content":[{"type":"content","content":{"type":"text","text":"secret result"}},
                {"type":"diff","path":"src/main.rs","oldText":"secret diff"},{"type":"terminal","terminalId":"secret terminal"},
                {"type":"content","content":{"type":"image","data":"secret image"}}],
            "rawInput":{"secret":"secret argument"},"rawOutput":{"secret":"secret output"}});
        let result = project_tool_update(&update);
        assert_eq!(result["toolKind"], "execute");
        assert_eq!(
            result["resultSummary"],
            json!({"text":1,"diff":1,"terminal":1,"other":1})
        );
        assert_eq!(
            result["files"],
            json!([{"path":"src/main.rs","added":0,"removed":1}])
        );
        assert_eq!(result["rawOutputReported"], true);
        assert_eq!(project_tool_update(&result), result);
        assert!(!result.to_string().contains("secret"));
        assert!(project_tool_update(
            &json!({"kind":"secret kind","resultSummary":{"text":99999999}})
        )["resultSummary"]
            .is_null());
        assert!(project_tool_update(&json!({"kind":"secret kind"}))["toolKind"].is_null());
    }
    #[test]
    fn missing_content_is_not_zero_results() {
        assert!(project_tool_update(&json!({"status":"pending"}))["resultSummary"].is_null());
        assert_eq!(
            project_tool_update(&json!({"content":[]}))["resultSummary"],
            json!({"text":0,"diff":0,"terminal":0,"other":0})
        );
    }
}
