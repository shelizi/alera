//! Bounded, turn-local ACP tool-call evidence for permission review.
//! The original request remains authoritative for the wire response.
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};

const MAX_CALLS: usize = 64;
/// What the cards can show in full.
const MAX_CALL_BYTES: usize = 64 * 1024;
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
/// ACP v1 ToolCallUpdate is a partial update. Nullable optional fields
/// represent absent values, not replacement data. Concrete conflicting
/// values, unknown extensions and empty arrays remain real changes.
fn v1_missing_field(key: &str, value: &Value) -> bool {
    value.is_null()
        && matches!(
            key,
            "title" | "name" | "kind" | "rawInput" | "rawOutput" | "content" | "locations"
        )
}

fn conflict_field_label(key: &str) -> &'static str {
    match key {
        "toolCallId" => "toolCallId",
        "title" => "title",
        "name" => "name",
        "kind" => "kind",
        "rawInput" => "rawInput",
        "rawOutput" => "rawOutput",
        "content" => "content",
        "locations" => "locations",
        "_meta" => "_meta",
        _ => "extension",
    }
}

/// ACP v1 reserves root trace context for tracing, not authorization.
/// Non-string trace fields and all other metadata remain comparable.
fn review_field(key: &str, value: &Value) -> Option<Value> {
    if v1_missing_field(key, value) {
        return None;
    }
    if key == "_meta" {
        if value.is_null() {
            return None;
        }
        if let Some(fields) = value.as_object() {
            let mut normalized = fields.clone();
            normalized.retain(|name, value| {
                !(matches!(name.as_str(), "traceparent" | "tracestate" | "baggage")
                    && value.is_string())
            });
            return (!normalized.is_empty()).then_some(Value::Object(normalized));
        }
    }
    Some(value.clone())
}

/// A permission request may include metadata scoped to the request rather
/// than to the initial tool notification. Retain both objects for review,
/// without interpreting or overwriting any extension value.
fn merge_review_metadata(prior: &Value, request: &Value) -> Option<Value> {
    let prior = prior.as_object()?;
    let request = request.as_object()?;
    // Valid string trace context was removed by review_field.
    if prior
        .keys()
        .chain(request.keys())
        .any(|key| matches!(key.as_str(), "traceparent" | "tracestate" | "baggage"))
    {
        return None;
    }
    let mut merged = prior.clone();
    for (key, value) in request {
        if merged.get(key).is_some_and(|old| old != value) {
            return None;
        }
        merged.insert(key.clone(), value.clone());
    }
    Some(Value::Object(merged))
}

/// Whether there is something to read about what would be done.
fn readable(value: &Value) -> bool {
    bounded_text(&value["title"], MAX_CALL_BYTES).is_some()
        || !value["rawInput"].is_null()
        || value["content"].as_array().is_some_and(|v| !v.is_empty())
}

/// The answers that can be given. Rejecting is always possible. Allowing once
/// needs details that can be read, and allowing for good needs all of them.
fn selectable(options: &Value, reason: &str, call: &Value) -> Vec<String> {
    let Some(options) = options.as_array().filter(|v| v.len() <= MAX_OPTIONS) else {
        return Vec::new();
    };
    let ids: Vec<_> = options.iter().map(|o| o["optionId"].as_str()).collect();
    options
        .iter()
        .filter_map(|option| {
            let id = bounded_text(&option["optionId"], 1024)?;
            bounded_text(&option["name"], 1024)?;
            // One ID for two answers leaves open which one is sent.
            if ids.iter().filter(|other| **other == Some(id)).count() != 1 {
                return None;
            }
            let usable = match option["kind"].as_str()? {
                "reject_once" | "reject_always" => true,
                "allow_once" => {
                    reason == "ready" || reason == "incompleteToolDetails" && readable(call)
                }
                "allow_always" => reason == "ready",
                _ => false,
            };
            usable.then(|| id.to_owned())
        })
        .collect()
}

/// Brings a pending review up to date with what the turn showed since it was
/// asked. Details the user has not seen never become allowed unnoticed.
pub(crate) fn follow_up(pending: &mut Value, fresh: Value, options: &Value) {
    let reason = pending["reason"].as_str().unwrap_or_default();
    if !matches!(reason, "ready" | "invalidOptions" | "incompleteToolDetails") || *pending == fresh
    {
        return;
    }
    // Only what was missing arrived, and nothing contradicts it.
    if reason == "incompleteToolDetails" && fresh["reason"] == "ready" {
        *pending = fresh;
        return;
    }
    pending["reason"] = json!("toolEvidenceChanged");
    pending["selectableOptionIds"] =
        json!(selectable(options, "toolEvidenceChanged", &Value::Null));
}

fn details(value: &Value) -> bool {
    call_id(value).is_some()
        && bounded_text(&value["title"], 2048).is_some()
        && value.get("rawInput").is_some_and(|v| !v.is_null())
        && serde_json::to_string_pretty(value).is_ok_and(|s| s.len() <= MAX_CALL_BYTES)
}

#[derive(Clone, Default, Serialize, Deserialize)]
pub(crate) struct ToolReviewCache {
    calls: BTreeMap<String, Value>,
    /// Updates that came before their call was announced.
    #[serde(default)]
    early: BTreeMap<String, Value>,
    #[serde(default)]
    oversized: BTreeSet<String>,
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
        if self.blocked || self.poisoned.contains(&id) || self.oversized.contains(&id) {
            return Some(id);
        }
        if kind == "tool_call" && self.calls.contains_key(&id) {
            // Duplicate call creation is ambiguous even if its fields match.
            self.calls.remove(&id);
            self.poisoned.insert(id.clone());
            return Some(id);
        }
        let known = self.calls.contains_key(&id) || self.early.contains_key(&id);
        let count =
            self.calls.len() + self.early.len() + self.poisoned.len() + self.oversized.len();
        if !known && count >= MAX_CALLS {
            self.clear();
            self.blocked = true;
            return Some(id);
        }
        // Some Agents report progress before they announce the call.
        let announced = kind == "tool_call" || self.calls.contains_key(&id);
        let mut snapshot = self
            .calls
            .get(&id)
            .or_else(|| self.early.get(&id))
            .cloned()
            .unwrap_or_else(|| json!({"toolCallId":id}));
        if let Some(fields) = update.as_object() {
            for (key, value) in fields {
                // Retain all provider-supplied operation details, but omit
                // execution status and the notification discriminator.
                if matches!(key.as_str(), "sessionUpdate" | "status") {
                    continue;
                }
                let Some(value) = review_field(key, value) else {
                    continue;
                };
                let contradicts = kind == "tool_call"
                    && matches!(key.as_str(), "rawInput" | "locations")
                    && snapshot.get(key).is_some_and(|old| *old != value);
                if contradicts {
                    self.early.remove(&id);
                    self.poisoned.insert(id.clone());
                    return Some(id);
                }
                snapshot[key] = value;
            }
        }
        if serde_json::to_string_pretty(&snapshot).map_or(usize::MAX, |v| v.len()) > MAX_CALL_BYTES
        {
            self.calls.remove(&id);
            self.early.remove(&id);
            self.oversized.insert(id.clone());
            return Some(id);
        }
        if !announced {
            self.early.insert(id.clone(), snapshot);
            return Some(id);
        }
        self.early.remove(&id);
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
    #[cfg(test)]
    pub(crate) fn diagnostic_metadata_shape(&self, params: &Value) -> Value {
        let original = &params["toolCall"];
        let prior = call_id(original).and_then(|id| self.calls.get(id));
        let before = prior
            .and_then(|v| v.get("_meta"))
            .and_then(Value::as_object);
        let after = review_field("_meta", &original["_meta"]);
        let after = after.as_ref().and_then(Value::as_object);
        let shared = before
            .into_iter()
            .flat_map(|v| v.keys())
            .filter(|k| after.is_some_and(|v| v.contains_key(*k)))
            .count();
        let changed = before
            .into_iter()
            .flat_map(|v| v.iter())
            .filter(|(k, v)| {
                after
                    .and_then(|m| m.get(*k))
                    .is_some_and(|other| other != *v)
            })
            .count();
        let prior_title = prior.and_then(|v| v["title"].as_str()).unwrap_or_default();
        let prior_input = prior.map(|v| &v["rawInput"]);
        json!({
            "priorNonTraceKeys": before.map_or(0, |v| v.len()),
            "requestNonTraceKeys": after.map_or(0, |v| v.len()),
            "sharedNonTraceKeys": shared,
            "changedNonTraceKeys": changed,
            "requestMetaIsNull": original["_meta"].is_null(),
            "requestMetaIsObject": original["_meta"].is_object(),
            "priorHasCompleteDetails": prior.is_some_and(details),
            "priorTitleMatchesDiagnostic": prior_title.contains("alera_list_terminals")
                || prior_title.contains("alera.list_terminals") || prior_title.contains("diagnostic_ping"),
            "priorHasRawInput": prior_input.is_some_and(|v| !v.is_null()),
            "priorInputMatchesDiagnostic": prior_input.is_some_and(|v| {
                v == &json!({"limit":1}) || v["arguments"] == json!({"limit":1})
                    || v["input"] == json!({"limit":1}) || v["parameters"] == json!({"limit":1})
            }),
        })
    }

    pub(crate) fn review(&self, params: &Value) -> Value {
        let original = &params["toolCall"];
        let mut call = original.clone();
        if let Some(fields) = call.as_object_mut() {
            *fields = fields
                .iter()
                .filter_map(|(key, value)| review_field(key, value).map(|v| (key.clone(), v)))
                .collect();
        }
        let mut source = "request";
        let mut reason = "incompleteToolDetails";
        let mut conflicting_fields = BTreeSet::new();
        let id = call_id(original);
        if let Some(id) = id {
            let announced = self.calls.get(id);
            if self.blocked || self.poisoned.contains(id) {
                reason = "ambiguousToolEvidence";
            } else if self.oversized.contains(id) {
                reason = "tooLarge";
            } else if let Some(prior) = announced.or_else(|| self.early.get(id)) {
                // Concrete conflicts still fail closed, including changed
                // arguments, empty arrays and conflicting extension values.
                let mut merged_metadata = None;
                if let Some(fields) = call.as_object() {
                    for (key, value) in fields {
                        if key == "status" {
                            continue;
                        }
                        if let Some(old) = prior.get(key).filter(|old| *old != value) {
                            if key == "_meta" && details(prior) {
                                merged_metadata = merge_review_metadata(old, value);
                                if merged_metadata.is_some() {
                                    continue;
                                }
                            }
                            conflicting_fields.insert(conflict_field_label(key));
                        }
                    }
                }
                if !conflicting_fields.is_empty() {
                    reason = "conflictingToolEvidence";
                } else if let (Some(target), Some(fields)) =
                    (call.as_object_mut(), prior.as_object())
                {
                    if let Some(metadata) = merged_metadata {
                        if target.get("_meta") != Some(&metadata) {
                            source = "sameTurnToolUpdate";
                        }
                        target.insert("_meta".into(), metadata);
                    }
                    for (key, value) in fields {
                        if !target.contains_key(key) {
                            target.insert(key.clone(), value.clone());
                            source = "sameTurnToolUpdate";
                        }
                    }
                    if announced.is_some() && details(&call) {
                        reason = "ready";
                    }
                }
            } else if details(&call) {
                reason = "ready";
            }
        }
        // Do not retain a second oversized tool payload in the UI snapshot.
        if serde_json::to_string_pretty(&call).map_or(true, |s| s.len() > MAX_CALL_BYTES) {
            call = Value::Null;
            if matches!(reason, "ready" | "incompleteToolDetails") {
                reason = "tooLarge";
            }
        }
        let selectable = selectable(&params["options"], reason, &call);
        let offered = params["options"].as_array().map_or(0, Vec::len);
        if reason == "ready" && (selectable.len() != offered || offered == 0) {
            reason = "invalidOptions";
        }
        json!({"toolCall":call,"source":source,"reason":reason,"selectableOptionIds":selectable,
            "conflictingFields":conflicting_fields})
    }
}
pub(crate) fn permits(review: &Value, id: &str) -> bool {
    review["selectableOptionIds"]
        .as_array()
        .is_some_and(|options| options.iter().any(|v| v.as_str() == Some(id)))
}

/// Automatically select one-time approval only for an exact advertised
/// Alera MCP call in the already enabled management session.
pub(crate) fn management_auto_allow_once(params: &Value, review: &Value) -> Option<String> {
    if review["reason"] != "ready" {
        return None;
    }
    let call = &review["toolCall"];
    let qualified = |title: &str| -> Option<String> {
        let name = title
            .strip_prefix("Calling ")
            .and_then(|s| s.strip_suffix(" from alera-management"))
            .or_else(|| title.strip_prefix("mcp__alera-management__"))
            .or_else(|| title.strip_prefix("alera-management__"))
            // Mistral Vibe rewrites every character outside [A-Za-z0-9_].
            .or_else(|| title.strip_prefix("mcp_alera_management."))?;
        if let Some(suffix) = name.strip_prefix("alera_") {
            Some(format!("alera.{suffix}"))
        } else if name.starts_with("alera.") {
            Some(name.to_owned())
        } else {
            None
        }
    };
    let name = qualified(call["title"].as_str()?)?;
    if let Some(reported) = call["name"].as_str() {
        if qualified(reported).as_deref() != Some(name.as_str())
            && reported != name
            && reported != name.replace("alera.", "alera_")
        {
            return None;
        }
    }
    let catalog = crate::management_mcp::catalog();
    let definition = catalog["tools"]
        .as_array()?
        .iter()
        .find(|tool| tool["name"] == name)?;
    let input = &call["rawInput"];
    if !input.is_object()
        || !jsonschema::validator_for(&definition["inputSchema"])
            .ok()?
            .is_valid(input)
    {
        return None;
    }
    let mut options = params["options"]
        .as_array()?
        .iter()
        .filter(|option| option["kind"] == "allow_once");
    let option = options.next()?["optionId"].as_str()?;
    if options.next().is_some() || !permits(review, option) {
        return None;
    }
    Some(option.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn management_permission_auto_allow_is_exact_catalog_and_server_scoped() {
        let mut cache = ToolReviewCache::default();
        let p = json!({"toolCall":{"toolCallId":"call"},
            "options":[{"optionId":"once","name":"Allow once","kind":"allow_once"},
                {"optionId":"always","name":"Always","kind":"allow_always"}]});
        cache.observe(&json!({"sessionUpdate":"tool_call","toolCallId":"call",
            "title":"Calling alera_list_projects from alera-management","rawInput":{"limit":1}}));
        assert_eq!(
            management_auto_allow_once(&p, &cache.review(&p)).as_deref(),
            Some("once")
        );
        let mut cache = ToolReviewCache::default();
        cache.observe(&json!({"sessionUpdate":"tool_call","toolCallId":"call",
            "title":"mcp_alera_management.alera_list_projects","rawInput":{"limit":1}}));
        assert_eq!(
            management_auto_allow_once(&p, &cache.review(&p)).as_deref(),
            Some("once")
        );
        for (title, args) in [
            ("Calling alera_list_projects from other", json!({"limit":1})),
            ("mcp_other.alera_list_projects", json!({"limit":1})),
            (
                "mcp_alera_management.alera_list_projects",
                json!({"command":"dir"}),
            ),
            (
                "Calling alera_execute_command from alera-management",
                json!({"command":"dir"}),
            ),
            (
                "Calling alera_list_projects from alera-management",
                json!({"limit":0}),
            ),
            (
                "Calling alera_list_projects from alera-management",
                json!({"command":"dir"}),
            ),
        ] {
            let mut cache = ToolReviewCache::default();
            cache.observe(&json!({"sessionUpdate":"tool_call","toolCallId":"call","title":title,"rawInput":args}));
            assert!(management_auto_allow_once(&p, &cache.review(&p)).is_none());
        }
        let mut changed = p.clone();
        changed["toolCall"]["rawInput"] = json!({"limit":2});
        assert!(management_auto_allow_once(&changed, &cache.review(&changed)).is_none());
    }
    fn request() -> Value {
        json!({"toolCall":{"toolCallId":"call"},"options":[
            {"optionId":"once","name":"Allow once","kind":"allow_once"},
            {"optionId":"always","name":"Always","kind":"allow_always"},
            {"optionId":"deny","name":"Reject once","kind":"reject_once"},
            {"optionId":"never","name":"Reject always","kind":"reject_always"}]})
    }
    fn update() -> Value {
        json!({"sessionUpdate":"tool_call","toolCallId":"call","title":"diagnostic_ping","rawInput":{},"status":"pending"})
    }
    #[test]
    fn management_permission_exact_turn_metadata_and_all_native_options() {
        let mut cache = ToolReviewCache::default();
        assert!(!permits(&cache.review(&request()), "once"));
        cache.observe(&update());
        let review = cache.review(&request());
        assert_eq!(review["source"], "sameTurnToolUpdate");
        assert_eq!(review["toolCall"]["rawInput"], json!({}));
        assert!(permits(&review, "once"));
        assert!(permits(&review, "deny"));
        assert!(permits(&review, "always"));
        assert!(permits(&review, "never"));
        cache.clear();
        assert!(!permits(&cache.review(&request()), "once"));
        // Rejecting never depends on the details.
        assert!(permits(&cache.review(&request()), "deny"));
        assert!(permits(&cache.review(&request()), "never"));
    }
    #[test]
    fn management_permission_partial_details_allow_once_only_when_readable() {
        let cache = ToolReviewCache::default();
        let mut r = request();
        r["toolCall"]["title"] = json!("Run something");
        let review = cache.review(&r);
        assert_eq!(review["reason"], "incompleteToolDetails");
        assert_eq!(
            review["selectableOptionIds"],
            json!(["once", "deny", "never"])
        );
    }
    #[test]
    fn management_permission_updates_before_the_call_do_not_spoil_it() {
        let mut cache = ToolReviewCache::default();
        let early =
            json!({"sessionUpdate":"tool_call_update","toolCallId":"call","title":"Running"});
        cache.observe(&early);
        cache.observe(&early);
        cache.observe(&update());
        assert_eq!(cache.review(&request())["reason"], "ready");
        cache.clear();
        cache.observe(
            &json!({"sessionUpdate":"tool_call_update","toolCallId":"call","rawInput":{"a":1}}),
        );
        cache.observe(&update());
        let review = cache.review(&request());
        assert_eq!(review["reason"], "ambiguousToolEvidence");
        assert_eq!(review["selectableOptionIds"], json!(["deny", "never"]));
    }
    #[test]
    fn management_permission_later_changes_keep_only_rejections() {
        let mut cache = ToolReviewCache::default();
        let r = request();
        let mut pending = cache.review(&r);
        cache.observe(&update());
        follow_up(&mut pending, cache.review(&r), &r["options"]);
        assert_eq!(pending["reason"], "ready");
        cache.observe(
            &json!({"sessionUpdate":"tool_call_update","toolCallId":"call","rawInput":{"x":1}}),
        );
        follow_up(&mut pending, cache.review(&r), &r["options"]);
        assert_eq!(pending["reason"], "toolEvidenceChanged");
        assert_eq!(pending["selectableOptionIds"], json!(["deny", "never"]));
    }
    #[test]
    fn management_permission_conflict_duplicate_and_missing_initial_event_fail_closed() {
        let mut cache = ToolReviewCache::default();
        cache.observe(&json!({"sessionUpdate":"tool_call_update","toolCallId":"call","title":"diagnostic_ping","rawInput":{}}));
        assert!(!permits(&cache.review(&request()), "always"));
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
    fn management_permission_v1_null_optional_fields_retain_same_turn_evidence() {
        let mut cache = ToolReviewCache::default();
        let mut r = request();
        r["toolCall"]["title"] = Value::Null;
        r["toolCall"]["name"] = Value::Null;
        r["toolCall"]["rawInput"] = Value::Null;
        r["toolCall"]["kind"] = Value::Null;
        r["toolCall"]["content"] = Value::Null;
        r["toolCall"]["locations"] = Value::Null;
        assert!(!permits(&cache.review(&r), "once"));
        cache.observe(&json!({"sessionUpdate":"tool_call","toolCallId":"call",
            "title":"Read diagnostic","name":"alera_list_terminals","kind":"read",
            "rawInput":{"limit":1},"content":[],"locations":[]}));
        cache.observe(
            &json!({"sessionUpdate":"tool_call_update","toolCallId":"call",
            "title":null,"rawInput":null,"name":null,"status":"pending"}),
        );
        let review = cache.review(&r);
        assert_eq!(review["reason"], "ready");
        assert_eq!(review["toolCall"]["rawInput"], json!({"limit":1}));
        assert_eq!(review["toolCall"]["name"], "alera_list_terminals");
        assert_eq!(review["source"], "sameTurnToolUpdate");
        assert!(permits(&review, "once"));
        assert!(permits(&review, "always"));
        r["toolCall"]["rawInput"] = json!({"limit":2});
        let conflict = cache.review(&r);
        assert_eq!(conflict["conflictingFields"], json!(["rawInput"]));
        assert!(!permits(&conflict, "once"));
        r["toolCall"]["rawInput"] = Value::Null;
        r["toolCall"]["locations"] = json!([{"path":"changed"}]);
        assert!(!permits(&cache.review(&r), "once"));
        cache.clear();
        r["toolCall"]["locations"] = Value::Null;
        assert!(!permits(&cache.review(&r), "once"));
    }

    #[test]
    fn management_permission_trace_context_is_not_operation_evidence() {
        let mut cache = ToolReviewCache::default();
        let mut update = update();
        update["_meta"] = json!({"traceparent":"first","devin":{"target":"unchanged"}});
        cache.observe(&update);
        let mut r = request();
        r["toolCall"]["_meta"] =
            json!({"traceparent":"second","tracestate":"trace","devin":{"target":"unchanged"}});
        assert!(permits(&cache.review(&r), "once"));
        r["toolCall"]["_meta"] = json!({"traceparent":"third"});
        assert!(permits(&cache.review(&r), "once"));
        r["toolCall"]["_meta"] = Value::Null;
        assert!(permits(&cache.review(&r), "once"));
        r["toolCall"]["_meta"] = json!({"devin":{"target":"changed"}});
        assert_eq!(cache.review(&r)["conflictingFields"], json!(["_meta"]));
        assert!(!permits(&cache.review(&r), "once"));
        r["toolCall"]["_meta"] = json!({"traceparent":{"unexpected":"object"}});
        assert!(!permits(&cache.review(&r), "once"));
    }

    #[test]
    fn management_permission_disjoint_metadata_preserves_both_review_sources() {
        let mut cache = ToolReviewCache::default();
        let mut first = update();
        first["rawInput"] = json!({"limit":1});
        first["_meta"] = json!({"provider/a":1,"provider/b":true,
            "provider/c":{"target":"original"},"provider/d":[]});
        cache.observe(&first);
        let mut r = request();
        r["toolCall"]["rawInput"] = Value::Null;
        r["toolCall"]["_meta"] = json!({"provider/request":{"review":true}});
        let review = cache.review(&r);
        assert_eq!(review["reason"], "ready");
        assert_eq!(review["source"], "sameTurnToolUpdate");
        assert_eq!(review["toolCall"]["rawInput"], json!({"limit":1}));
        assert_eq!(
            review["toolCall"]["_meta"],
            json!({"provider/a":1,
            "provider/b":true,"provider/c":{"target":"original"},"provider/d":[],
            "provider/request":{"review":true}})
        );
        assert!(permits(&review, "once"));
        assert!(permits(&review, "always"));
        r["toolCall"]["_meta"]["provider/c"] = json!({"target":"changed"});
        let conflict = cache.review(&r);
        assert_eq!(conflict["conflictingFields"], json!(["_meta"]));
        assert!(!permits(&conflict, "once"));
        r["toolCall"]["_meta"] = json!({"provider/request":{"review":true}});
        r["toolCall"]["rawInput"] = json!({"limit":2});
        assert!(!permits(&cache.review(&r), "once"));
        cache.clear();
        r["toolCall"]["rawInput"] = Value::Null;
        assert!(!permits(&cache.review(&r), "once"));
        cache.observe(&json!({"sessionUpdate":"tool_call","toolCallId":"call",
            "title":"diagnostic_ping","_meta":{"provider/a":1}}));
        r["toolCall"]["rawInput"] = json!({"limit":1});
        assert!(!permits(&cache.review(&r), "once"));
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
        assert!(permits(&cache.review(&r), "deny"));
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
