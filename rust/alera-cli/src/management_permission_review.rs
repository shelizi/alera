//! Bounded, turn-local ACP tool-call evidence for permission review.
//! The original request remains authoritative for the wire response.
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};

const MAX_CALLS: usize = 64;
const MAX_CALL_BYTES: usize = 16 * 1024;
const MAX_TOTAL_BYTES: usize = 256 * 1024;
const MAX_OPTIONS: usize = 32;

fn bounded_text(value: &Value, max: usize) -> Option<&str> {
    value
        .as_str()
        .filter(|s| !s.trim().is_empty() && s.len() <= max && !s.chars().any(char::is_control))
}
fn call_id(value: &Value) -> Option<&str> {
    bounded_text(&value["toolCallId"], 1024)
}
fn details(value: &Value) -> bool {
    call_id(value).is_some()
        && bounded_text(&value["title"], 2048).is_some()
        && value.get("rawInput").is_some_and(|v| !v.is_null())
        && serde_json::to_string_pretty(value).is_ok_and(|s| s.len() <= MAX_CALL_BYTES)
}

#[derive(Default)]
pub(crate) struct ToolReviewCache {
    calls: BTreeMap<String, Value>,
    poisoned: BTreeSet<String>,
    blocked: bool,
}
impl ToolReviewCache {
    pub(crate) fn clear(&mut self) {
        *self = Self::default();
    }
    /// Returns the affected call id. Retained tool identity never crosses a
    /// native prompt or accepts a replayed history event.
    pub(crate) fn observe(&mut self, update: &Value) -> Option<String> {
        let kind = update["sessionUpdate"].as_str()?;
        if !matches!(kind, "tool_call" | "tool_call_update") {
            return None;
        }
        let id = call_id(update)?.to_owned();
        if self.blocked || self.poisoned.contains(&id) {
            return Some(id);
        }
        if kind == "tool_call" && self.calls.contains_key(&id) {
            // Duplicate call creation is ambiguous even if its fields match.
            self.calls.remove(&id);
            self.poisoned.insert(id.clone());
            return Some(id);
        }
        if !self.calls.contains_key(&id) && self.calls.len() + self.poisoned.len() >= MAX_CALLS {
            self.clear();
            self.blocked = true;
            return Some(id);
        }
        // An update without an observed initial tool_call is not evidence.
        if kind == "tool_call_update" && !self.calls.contains_key(&id) {
            self.poisoned.insert(id.clone());
            return Some(id);
        }
        let mut snapshot = self
            .calls
            .get(&id)
            .cloned()
            .unwrap_or_else(|| json!({"toolCallId":id}));
        if let Some(fields) = update.as_object() {
            for (key, value) in fields {
                // Retain all provider-supplied operation details, but omit
                // execution status and the notification discriminator.
                if !matches!(key.as_str(), "sessionUpdate" | "status") {
                    snapshot[key] = value.clone();
                }
            }
        }
        if serde_json::to_vec(&snapshot).map_or(usize::MAX, |v| v.len()) > MAX_CALL_BYTES {
            self.calls.remove(&id);
            self.poisoned.insert(id.clone());
            return Some(id);
        }
        self.calls.insert(id.clone(), snapshot);
        let bytes = self
            .calls
            .values()
            .map(|v| serde_json::to_vec(v).map_or(MAX_CALL_BYTES + 1, |v| v.len()))
            .sum::<usize>();
        if bytes > MAX_TOTAL_BYTES {
            self.clear();
            self.blocked = true;
        }
        Some(id)
    }
    pub(crate) fn review(&self, params: &Value) -> Value {
        let original = &params["toolCall"];
        let mut call = original.clone();
        let mut source = "request";
        let mut reason = "incompleteToolDetails";
        let id = call_id(original);
        if let Some(id) = id {
            if self.blocked || self.poisoned.contains(id) {
                reason = "ambiguousToolEvidence";
            } else if let Some(prior) = self.calls.get(id) {
                // Conflicting fields cannot be silently overwritten. A null
                // field in the request is not a license to use old arguments.
                let conflict = original.as_object().is_some_and(|fields| {
                    fields.iter().any(|(key, value)| {
                        key != "status" && prior.get(key).is_some_and(|old| old != value)
                    })
                });
                if conflict {
                    reason = "conflictingToolEvidence";
                } else if let (Some(target), Some(fields)) =
                    (call.as_object_mut(), prior.as_object())
                {
                    for (key, value) in fields {
                        if !target.contains_key(key) {
                            target.insert(key.clone(), value.clone());
                            source = "sameTurnToolUpdate";
                        }
                    }
                    if details(&call) {
                        reason = "ready";
                    }
                }
            } else if details(&call) {
                reason = "ready";
            }
        }
        let mut selectable = Vec::new();
        if reason == "ready" {
            let mut seen = BTreeSet::new();
            if let Some(options) = params["options"]
                .as_array()
                .filter(|v| !v.is_empty() && v.len() <= MAX_OPTIONS)
            {
                for option in options {
                    let Some(id) = bounded_text(&option["optionId"], 1024) else {
                        reason = "invalidOptions";
                        break;
                    };
                    if bounded_text(&option["name"], 1024).is_none() || !seen.insert(id) {
                        reason = "invalidOptions";
                        break;
                    }
                    match option["kind"].as_str() {
                        Some("allow_once" | "reject_once") => selectable.push(id.to_owned()),
                        Some("allow_always" | "reject_always") => {}
                        _ => {
                            reason = "invalidOptions";
                            break;
                        }
                    }
                }
                if reason == "ready" && selectable.is_empty() {
                    reason = "noOneTimeOptions";
                }
            } else {
                reason = "invalidOptions";
            }
        }
        if reason != "ready" {
            selectable.clear();
        }
        // Do not retain a second oversized tool payload in the UI snapshot.
        if serde_json::to_string_pretty(&call).map_or(true, |s| s.len() > MAX_CALL_BYTES) {
            call = Value::Null;
        }
        json!({"toolCall":call,"source":source,"reason":reason,"selectableOptionIds":selectable})
    }
}
pub(crate) fn permits(review: &Value, id: &str) -> bool {
    review["reason"] == "ready"
        && review["selectableOptionIds"]
            .as_array()
            .is_some_and(|options| options.iter().any(|v| v.as_str() == Some(id)))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn request() -> Value {
        json!({"toolCall":{"toolCallId":"call"},"options":[
            {"optionId":"once","name":"Allow once","kind":"allow_once"},
            {"optionId":"always","name":"Always","kind":"allow_always"},
            {"optionId":"deny","name":"Reject once","kind":"reject_once"}]})
    }
    fn update() -> Value {
        json!({"sessionUpdate":"tool_call","toolCallId":"call","title":"diagnostic_ping","rawInput":{},"status":"pending"})
    }
    #[test]
    fn management_permission_exact_turn_metadata_and_one_time_only() {
        let mut cache = ToolReviewCache::default();
        assert!(!permits(&cache.review(&request()), "once"));
        cache.observe(&update());
        let review = cache.review(&request());
        assert_eq!(review["source"], "sameTurnToolUpdate");
        assert_eq!(review["toolCall"]["rawInput"], json!({}));
        assert!(permits(&review, "once"));
        assert!(permits(&review, "deny"));
        assert!(!permits(&review, "always"));
        cache.clear();
        assert!(!permits(&cache.review(&request()), "once"));
    }
    #[test]
    fn management_permission_conflict_duplicate_and_missing_initial_event_fail_closed() {
        let mut cache = ToolReviewCache::default();
        cache.observe(&json!({"sessionUpdate":"tool_call_update","toolCallId":"call","title":"diagnostic_ping","rawInput":{}}));
        assert!(!permits(&cache.review(&request()), "once"));
        cache.clear();
        cache.observe(&update());
        let mut request = request();
        request["toolCall"]["rawInput"] = json!({"changed":true});
        assert_eq!(cache.review(&request)["reason"], "conflictingToolEvidence");
        request["toolCall"]
            .as_object_mut()
            .unwrap()
            .remove("rawInput");
        cache.observe(&update());
        assert_eq!(cache.review(&request)["reason"], "ambiguousToolEvidence");
    }
    #[test]
    fn management_permission_invalid_options_and_changed_arguments() {
        let mut cache = ToolReviewCache::default();
        cache.observe(&update());
        let mut r = request();
        let prior = cache.review(&r);
        cache.observe(
            &json!({"sessionUpdate":"tool_call_update","toolCallId":"call","status":"in_progress"}),
        );
        assert_eq!(prior, cache.review(&r));
        cache.observe(&json!({"sessionUpdate":"tool_call_update","toolCallId":"call","rawInput":{"changed":true}}));
        assert_ne!(prior, cache.review(&r));
        r["options"][1]["optionId"] = json!("once");
        assert_eq!(cache.review(&r)["reason"], "invalidOptions");
        assert!(!permits(&cache.review(&r), "once"));
    }
    #[test]
    fn management_permission_complete_request_and_bounded_cache() {
        let mut cache = ToolReviewCache::default();
        let mut r = request();
        r["toolCall"] = json!({"toolCallId":"call","title":"tool","rawInput":{}});
        assert!(permits(&cache.review(&r), "once"));
        for i in 0..=MAX_CALLS {
            cache.observe(&json!({"sessionUpdate":"tool_call","toolCallId":format!("id{i}"),"title":"tool","rawInput":{}}));
        }
        assert_eq!(cache.review(&r)["reason"], "ambiguousToolEvidence");
        cache.clear();
        assert!(permits(&cache.review(&r), "once"));
    }
}
