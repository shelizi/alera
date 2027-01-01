//! When a message of a conversation was said. The time is part of its event, so
//! it is saved with it and stays the same however often the event is read.
//! Apps show it, and nothing of it is ever told to an Agent.
use serde_json::{json, Value};
use std::time::{SystemTime, UNIX_EPOCH};

/// Milliseconds since 1970.
pub(super) fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_millis() as u64)
}

/// Only what is shown as a message. One that waited has its time already.
pub(super) fn stamp(event: &mut Value) {
    let shown = match event["kind"].as_str() {
        Some("userPrompt") => true,
        Some("update") if event["replay"] != true => matches!(
            event["update"]["sessionUpdate"].as_str(),
            Some("agent_message_chunk" | "agent_thought_chunk" | "tool_call" | "tool_call_update")
        ),
        _ => false,
    };
    if shown && event.get("at").is_none() {
        event["at"] = json!(now());
    }
}

#[cfg(test)]
#[path = "said_at_tests.rs"]
mod tests;
