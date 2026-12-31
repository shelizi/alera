//! How far a message of the group chat came and what can still be done with
//! it, decided once for every app. Only codes; the words are theirs.
//! `test/fixtures/room_message_state/cases.json` holds the rules they share.
use serde_json::{json, Value};

/// Its reader has it, or may have.
const ARRIVED: &[&str] = &[
    "answering",
    "delivered",
    "answered",
    "interrupted",
    "uncertain",
];

/// Reads the message as it is about to be sent, so it needs no further query.
/// `None` for a message that was for nobody.
pub(super) fn outbound(message: &Value) -> Option<Value> {
    let target = message["target"].as_object();
    let delivery = message["delivery"].as_str();
    if target.is_none() && delivery.is_none() {
        return None;
    }
    let targets = message["targets"].as_array().map_or(&[][..], Vec::as_slice);
    let any = |states: &[&str]| {
        std::iter::once(message)
            .chain(targets)
            .filter_map(|each| each["delivery"].as_str())
            .any(|state| states.contains(&state))
    };
    let remote = message["projectId"]
        .as_str()
        .is_some_and(|project| project.starts_with("peer:"));
    // Written for work that already runs on another computer.
    let further = remote
        && target
            .is_some_and(|target| target["kind"] != "bot" && target.get("id") != message.get("id"));
    let state = if message["heldUntil"].is_string() {
        Some("held")
    } else if remote && delivery == Some("uncertain") {
        Some(if further {
            "arrivalUnknown"
        } else {
            "askingPeer"
        })
    } else {
        delivery
    };
    let recalled = std::iter::once(message)
        .chain(targets)
        .any(|each| !each["recall"].is_null());
    let take_back = message["author"] == "user" && !remote && !recalled && any(ARRIVED);
    // Work of another computer is only sent again to someone.
    let retry = (any(&["failed"]) || further && any(&["uncertain"]))
        && (message["from"].is_null() || target.is_some());
    Some(json!({"state":state,"canTakeBack":take_back,"canRetry":retry}))
}

#[cfg(test)]
#[path = "room_outbound_tests.rs"]
mod room_outbound_tests;
