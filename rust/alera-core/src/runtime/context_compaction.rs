//! Pure response-slimming helpers for Alera MCP tools. Compaction applies
//! only when the resulting JSON is strictly shorter than the original payload;
//! otherwise the original is returned unchanged with no omission metadata.
//! Compaction errors fall back to the original payload without dropping data.
use super::bot_assignment_models::{BotAssignment, BotAssignmentState};
use serde_json::{json, Value};
use std::collections::BTreeMap;

pub const DEFAULT_MESSAGE_PREVIEW_CHARS: usize = 80;
pub const DEFAULT_REQUIREMENT_PREVIEW_CHARS: usize = 120;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TextPreview {
    pub text: String,
    pub original_chars: usize,
    pub omitted_chars: usize,
    pub truncated: bool,
}

pub fn preview_text(text: &str, max_chars: usize) -> TextPreview {
    let original_chars = text.chars().count();
    if original_chars <= max_chars {
        return TextPreview {
            text: text.to_owned(),
            original_chars,
            omitted_chars: 0,
            truncated: false,
        };
    }
    let truncated_text: String = text.chars().take(max_chars).collect();
    TextPreview {
        text: truncated_text,
        original_chars,
        omitted_chars: original_chars - max_chars,
        truncated: true,
    }
}

fn serialized_len(value: &Value) -> usize {
    serde_json::to_string(value).map_or(usize::MAX, |s| s.len())
}

fn pick_shorter(original: &Value, candidate: Value) -> Value {
    if serialized_len(&candidate) < serialized_len(original) {
        candidate
    } else {
        original.clone()
    }
}

/// Runs `compact` on `original`. If compaction returns an error, returns the
/// original payload unchanged with explicit fallback metadata.
pub fn compact_with_fallback<F>(mut original: Value, compact: F) -> Value
where
    F: FnOnce(&Value) -> Result<Value, &'static str>,
{
    match compact(&original) {
        Ok(slim) => slim,
        Err(reason) => {
            if let Some(obj) = original.as_object_mut() {
                obj.insert("compactionFallback".into(), json!(true));
                obj.insert("compactionError".into(), json!(reason));
                original
            } else {
                json!({
                    "value": original,
                    "compactionFallback": true,
                    "compactionError": reason,
                })
            }
        }
    }
}

fn state_label(state: BotAssignmentState) -> &'static str {
    match state {
        BotAssignmentState::Preparing => "preparing",
        BotAssignmentState::Running => "running",
        BotAssignmentState::NeedsInput => "needsInput",
        BotAssignmentState::Reported => "reported",
        BotAssignmentState::Accepted => "accepted",
        BotAssignmentState::Failed => "failed",
        BotAssignmentState::Stopped => "stopped",
        BotAssignmentState::Lost => "lost",
        BotAssignmentState::Uncertain => "uncertain",
    }
}

pub struct FilteredAssignments<'a> {
    pub items: Vec<&'a BotAssignment>,
    pub omitted_ended_count: usize,
    pub omitted_by_state: BTreeMap<&'static str, usize>,
    pub truncated_by_limit: usize,
}

/// Filters assignments for `alera.list_assignments`. When `include_completed`
/// is false, ended states (`accepted`, `failed`, `stopped`, `lost`) are omitted
/// and counted in `omitted_by_state` so failures are never silently hidden.
pub fn filter_assignments_by_completion<'a>(
    assignments: &'a [BotAssignment],
    include_completed: bool,
    limit: usize,
) -> FilteredAssignments<'a> {
    let mut kept = Vec::new();
    let mut omitted_ended_count = 0usize;
    let mut omitted_by_state = BTreeMap::new();

    for item in assignments {
        let ended = matches!(
            item.state,
            BotAssignmentState::Accepted
                | BotAssignmentState::Failed
                | BotAssignmentState::Stopped
                | BotAssignmentState::Lost
        );
        if !include_completed && ended {
            omitted_ended_count += 1;
            *omitted_by_state.entry(state_label(item.state)).or_insert(0) += 1;
            continue;
        }
        kept.push(item);
    }

    let truncated_by_limit = kept.len().saturating_sub(limit);
    kept.truncate(limit);

    FilteredAssignments {
        items: kept,
        omitted_ended_count,
        omitted_by_state,
        truncated_by_limit,
    }
}

/// Builds a concise note explaining omitted assignments and how to fetch them.
pub fn assignment_omission_note(
    omitted_ended_count: usize,
    omitted_by_state: &BTreeMap<&'static str, usize>,
    truncated_by_limit: usize,
) -> Option<String> {
    if omitted_ended_count == 0 && truncated_by_limit == 0 {
        return None;
    }
    let mut parts = Vec::new();
    if omitted_ended_count > 0 {
        let breakdown = omitted_by_state
            .iter()
            .map(|(state, count)| format!("{count} {state}"))
            .collect::<Vec<_>>()
            .join(", ");
        parts.push(format!(
            "omitted {omitted_ended_count} ({breakdown}); includeCompleted=true"
        ));
    }
    if truncated_by_limit > 0 {
        parts.push(format!("{truncated_by_limit} more open omitted"));
    }
    Some(parts.join("; "))
}

/// Removes `action.text` from MCP receipts only when doing so strictly shrinks
/// the serialized JSON payload.
pub fn omit_action_text(receipt: &Value) -> Result<Value, &'static str> {
    let mut out = receipt
        .as_object()
        .cloned()
        .ok_or("Expected receipt object")?;
    let Some(action) = out.get_mut("action").and_then(Value::as_object_mut) else {
        return Ok(Value::Object(out));
    };
    if let Some(text) = action.get("text").and_then(Value::as_str) {
        let text_chars = text.chars().count();
        action.remove("text");
        action.insert("textOmitted".into(), json!(true));
        action.insert("textChars".into(), json!(text_chars));
        action.insert("readWith".into(), json!("alera.get_action_status"));
        return Ok(pick_shorter(receipt, Value::Object(out)));
    }
    Ok(Value::Object(out))
}

/// Slims a sent-message JSON entry only when strictly shorter than `original`.
pub fn slim_sent_message_json(
    original: &Value,
    include_text: bool,
    omit_text: bool,
) -> Result<Value, &'static str> {
    let mut out = original
        .as_object()
        .cloned()
        .ok_or("Expected message object")?;
    let text = out
        .get("text")
        .and_then(Value::as_str)
        .ok_or("Missing message text")?
        .to_owned();
    let text_chars = text.chars().count();
    if omit_text {
        out.remove("text");
        out.insert("textOmitted".into(), json!(true));
        out.insert("textChars".into(), json!(text_chars));
        out.insert("readWith".into(), json!("alera.read_room_message"));
        return Ok(pick_shorter(original, Value::Object(out)));
    }
    if include_text {
        return Ok(original.clone());
    }
    let preview = preview_text(&text, DEFAULT_MESSAGE_PREVIEW_CHARS);
    if !preview.truncated {
        return Ok(original.clone());
    }
    out.insert("text".into(), json!(preview.text));
    out.insert("textTruncated".into(), json!(true));
    out.insert("textChars".into(), json!(preview.original_chars));
    out.insert("omittedChars".into(), json!(preview.omitted_chars));
    out.insert("readWith".into(), json!("alera.read_room_message"));
    Ok(pick_shorter(original, Value::Object(out)))
}

/// Slims one requirement JSON entry only when strictly shorter than `original`.
pub fn slim_requirement_json(original: &Value, include_full: bool) -> Result<Value, &'static str> {
    let mut out = original
        .as_object()
        .cloned()
        .ok_or("Expected requirement object")?;
    if include_full {
        return Ok(Value::Object(out));
    }
    let text = out
        .get("text")
        .and_then(Value::as_str)
        .ok_or("Missing requirement text")?
        .to_owned();
    let preview = preview_text(&text, DEFAULT_REQUIREMENT_PREVIEW_CHARS);
    if !preview.truncated {
        return Ok(original.clone());
    }
    out.insert("text".into(), json!(preview.text));
    out.insert("textTruncated".into(), json!(true));
    out.insert("textChars".into(), json!(preview.original_chars));
    out.insert("omittedChars".into(), json!(preview.omitted_chars));
    let lookup = if out.get("messageId").is_some_and(|v| !v.is_null()) {
        "alera.read_room_message"
    } else {
        "task"
    };
    out.insert("readWith".into(), json!(lookup));
    Ok(pick_shorter(original, Value::Object(out)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::runtime::bot_lead_work_store::WorkChain;
    use chrono::Utc;

    fn assignment(id: &str, state: BotAssignmentState) -> BotAssignment {
        let now = Utc::now();
        BotAssignment {
            id: id.into(),
            bot_id: "bot".into(),
            chat_id: "chat".into(),
            title: id.into(),
            task: "Task".into(),
            project_id: "proj".into(),
            workspace_id: "ws".into(),
            workspace_instance_id: "inst".into(),
            workspace_name: "Main".into(),
            profile_id: "prof".into(),
            profile_name: "Worker".into(),
            agent_type: "claude".into(),
            tab_id: None,
            session_id: None,
            session_instance: None,
            conversation_id: None,
            state,
            waiting_since: None,
            turn_sequence: 0,
            report: None,
            report_truncated: false,
            reported_at: None,
            accepted_by: None,
            accepted_evidence: None,
            last_error: None,
            created_at: now,
            updated_at: now,
            ended_at: None,
            background: Vec::new(),
            background_until: None,
            untold: false,
            worker_bot_id: None,
            chain: WorkChain {
                origin_bot_id: None,
                root_id: None,
                parent_id: None,
                depth: 1,
                origin_host_id: None,
                host_id: None,
            },
        }
    }

    #[test]
    fn fallback_returns_original_when_compaction_fails() {
        let original = json!({"text": "keep me"});
        let result = compact_with_fallback(original, |_| Err("bad shape"));
        assert_eq!(result["text"], "keep me");
        assert_eq!(result["compactionFallback"], true);
        assert_eq!(result["compactionError"], "bad shape");
    }

    #[test]
    fn filters_ended_assignments_by_default_and_counts_each_state() {
        let all = [
            assignment("r1", BotAssignmentState::Running),
            assignment("rep", BotAssignmentState::Reported),
            assignment("acc", BotAssignmentState::Accepted),
            assignment("fail", BotAssignmentState::Failed),
            assignment("lost", BotAssignmentState::Lost),
            assignment("unc", BotAssignmentState::Uncertain),
        ];
        let filtered = filter_assignments_by_completion(&all, false, 10);
        let ids: Vec<&str> = filtered.items.iter().map(|item| item.id.as_str()).collect();
        assert_eq!(ids, ["r1", "rep", "unc"]);
        assert_eq!(filtered.omitted_ended_count, 3);
        assert_eq!(filtered.omitted_by_state["accepted"], 1);
        assert_eq!(filtered.omitted_by_state["failed"], 1);
        assert_eq!(filtered.omitted_by_state["lost"], 1);
        let note = assignment_omission_note(
            filtered.omitted_ended_count,
            &filtered.omitted_by_state,
            filtered.truncated_by_limit,
        )
        .unwrap();
        assert!(note.contains("1 failed") && note.contains("includeCompleted=true"));

        let all_shown = filter_assignments_by_completion(&all, true, 10);
        assert_eq!(all_shown.items.len(), 6);
        assert_eq!(all_shown.omitted_ended_count, 0);
    }

    #[test]
    fn keeps_short_text_unchanged_and_omits_long_text() {
        let short_receipt = json!({"actionId":"a0","status":"applied","action":{"kind":"agentMessage","text":"Fix CI"}});
        let kept = omit_action_text(&short_receipt).unwrap();
        assert_eq!(kept, short_receipt);

        let long_text = "Detailed instruction about updating the Host module. ".repeat(4);
        let long_receipt = json!({"actionId":"a1","status":"pendingApproval","action":{"kind":"agentMessage","text":long_text}});
        let slim = omit_action_text(&long_receipt).unwrap();
        assert!(slim["action"].get("text").is_none());
        assert_eq!(slim["action"]["textOmitted"], true);
        assert_eq!(slim["action"]["textChars"], long_text.chars().count());
        assert_eq!(slim["action"]["readWith"], "alera.get_action_status");
        assert!(serialized_len(&slim) < serialized_len(&long_receipt));

        let short_msg = json!({"messageId":"m0","text":"one"});
        assert_eq!(
            slim_sent_message_json(&short_msg, false, true).unwrap(),
            short_msg
        );
        assert_eq!(
            slim_sent_message_json(&short_msg, false, false).unwrap(),
            short_msg
        );

        let slightly_long_msg = json!({"messageId":"m2","text":"a".repeat(95)});
        assert_eq!(
            slim_sent_message_json(&slightly_long_msg, false, false).unwrap(),
            slightly_long_msg,
            "preview metadata would make a 95-char message longer"
        );

        let long_msg = json!({"messageId":"m1","text":"x".repeat(220)});
        let preview = slim_sent_message_json(&long_msg, false, false).unwrap();
        assert_eq!(preview["text"].as_str().unwrap().len(), 80);
        assert_eq!(preview["textTruncated"], true);
        assert_eq!(preview["omittedChars"], 140);
        assert_eq!(preview["readWith"], "alera.read_room_message");
        assert!(serialized_len(&preview) < serialized_len(&long_msg));

        let omitted = slim_sent_message_json(&long_msg, false, true).unwrap();
        assert!(omitted.get("text").is_none());
        assert_eq!(omitted["textOmitted"], true);
        assert_eq!(omitted["textChars"], 220);
        assert!(serialized_len(&omitted) < serialized_len(&long_msg));
    }

    #[test]
    fn requirement_preview_applies_only_when_shorter() {
        let borderline = json!({"requirementId":"r0","messageId":"m1","text":"a".repeat(140)});
        assert_eq!(
            slim_requirement_json(&borderline, false).unwrap(),
            borderline
        );

        let req = json!({"requirementId":"r1","messageId":"m1","text":"a".repeat(260)});
        let slim = slim_requirement_json(&req, false).unwrap();
        assert_eq!(slim["textTruncated"], true);
        assert_eq!(slim["omittedChars"], 140);
        assert_eq!(slim["readWith"], "alera.read_room_message");
        assert!(serialized_len(&slim) < serialized_len(&req));

        let task_req = json!({"requirementId":"r0","messageId":null,"text":"a".repeat(260)});
        let slim_task = slim_requirement_json(&task_req, false).unwrap();
        assert_eq!(slim_task["readWith"], "task");

        let full = slim_requirement_json(&req, true).unwrap();
        assert_eq!(full["text"].as_str().unwrap().len(), 260);
    }
}
