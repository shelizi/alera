//! Where a question of the group chat stands, decided once for every app.
//! Only codes; the words are theirs.
//! `test/fixtures/room_message_state/questions.json` holds the shared rules.
use serde_json::{json, Value};

/// Adds `state` and `confirmation` to a question as it is about to be sent.
pub(super) fn mark(question: &mut Value) {
    let state = if question["open"] == true {
        "waiting"
    } else if !question["answers"].is_null() || !question["answeredBy"].is_null() {
        "answered"
    } else {
        match question["ended"]["how"].as_str() {
            Some("withdrawn") => "withdrawn",
            Some("notNeeded") => "notNeeded",
            Some("replaced") => "replaced",
            Some("terminal") => "terminal",
            _ => "closed",
        }
    };
    // Something to agree to or not.
    let confirmation = question["confirm"].is_object()
        && question["items"].as_array().is_some_and(|items| {
            matches!(&items[..], [only] if only["options"].as_array().is_some_and(|it| it.len() == 2))
        });
    question["state"] = json!(state);
    question["confirmation"] = json!(confirmation);
}

#[cfg(test)]
#[path = "room_question_state_tests.rs"]
mod room_question_state_tests;
