//! The question with choices an Agent shows in its Terminal, as its Hook
//! describes it. Claude Code and Codex use the same shape.
use super::normalize::{is_human_input_tool, tool_input, tool_name};
use super::AgentHookEvent;
use alera_core::runtime::{check_room_questions, RoomOption, RoomQuestion};
use serde_json::Value;

fn line(value: &Value) -> String {
    let text = value.as_str().unwrap_or_default();
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn question(value: &Value) -> Option<RoomQuestion> {
    // An answer that must stay secret has no place in a chat.
    if value["isSecret"] == true {
        return None;
    }
    let options = value["options"].as_array()?.iter();
    Some(RoomQuestion {
        question: line(&value["question"]),
        options: options
            .map(|option| RoomOption {
                label: line(&option["label"]),
                description: line(&option["description"]),
            })
            .collect(),
        multiple: value["multiSelect"] == true,
    })
}

/// Nothing unless all of it can be shown.
pub(crate) fn asked_questions(event: &AgentHookEvent) -> Option<Vec<RoomQuestion>> {
    if !tool_name(&event.payload).is_some_and(|name| is_human_input_tool(&name)) {
        return None;
    }
    let items = tool_input(&event.payload)?["questions"]
        .as_array()?
        .iter()
        .map(question)
        .collect::<Option<Vec<_>>>()?;
    check_room_questions(&items).is_ok().then_some(items)
}
