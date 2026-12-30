use serde_json::Value;

use crate::terminal_host::orchestration::agent_presence::{AgentPresence, AgentPresenceState};

use super::AgentHookEvent;

#[path = "normalize_dispatch.rs"]
mod dispatch;

#[derive(Debug, Clone)]
pub struct NormalizedAgentStatus {
    pub state: AgentPresenceState,
    pub prompt: String,
    pub tool_name: Option<String>,
    pub tool_input: Option<String>,
    pub last_assistant_message: Option<String>,
    pub interrupted: Option<bool>,
    pub self_stopped: bool,
}

pub fn hook_event_closes_session(event: &AgentHookEvent) -> bool {
    let Some(event_name) = normalized_event_name(event) else {
        return false;
    };
    matches!(
        (event.agent_type.as_str(), event_name.as_str()),
        ("codex", "SessionEnd")
            | ("claude", "SessionEnd")
            | ("copilot", "SessionEnd")
            | ("cursor", "sessionEnd")
            | ("pi", "session_shutdown")
            | ("grok", "SessionEnd")
            | ("devin", "SessionEnd")
            | ("fx", "SessionEnd")
            | ("vibe", "session_end")
    )
}

/// Whether the Agent only says that it got a message, and nothing about its
/// answer yet.
pub fn hook_event_brings_prompt(event: &AgentHookEvent) -> bool {
    normalized_event_name(event).as_deref() == Some("UserPromptSubmit")
}

pub fn hook_event_resets_session(event: &AgentHookEvent) -> bool {
    event.agent_type == "grok" && normalized_event_name(event).as_deref() == Some("SessionStart")
}

/// Whether the Agent only says that it went back to a conversation and waits
/// for input. `resumed` is whether the Host itself launched it that way, which
/// decides for an Agent that does not name the reason.
///
/// Never true for `compact`, which also happens in the middle of a turn, and
/// not for a new session, whose first prompt can already be on its way.
pub fn hook_event_awaits_input(event: &AgentHookEvent, resumed: bool) -> bool {
    let starts = normalized_event_name(event).is_some_and(|name| {
        name.replace(['_', '.'], "")
            .eq_ignore_ascii_case("sessionstart")
    });
    if !starts {
        return false;
    }
    match event.agent_type.as_str() {
        "claude" | "grok" | "vibe" | "copilot" | "cursor" | "devin" | "amp" => {
            match event.payload["source"].as_str() {
                // Grok calls a reopened conversation `load`.
                Some(source) => matches!(source, "resume" | "load" | "clear"),
                None => resumed,
            }
        }
        "pi" => {
            if event.payload["inputReady"] == false {
                return false;
            }
            match event.payload["source"].as_str() {
                Some(source) => matches!(source, "resume" | "load" | "clear"),
                None => event.payload["inputReady"] == true || resumed,
            }
        }
        // Its own Hook comes with the first prompt, see `resumed_agent_ready`.
        "codex" => event.payload[AWAITS_INPUT] == true,
        // `agy` (no SessionStart), `opencode`/`opencode2`, and `fx` emit no
        // resumable session-start hook that proves an idle composer.
        _ => false,
    }
}

/// Set by the Host on the event it writes for an Agent without such a Hook.
pub const AWAITS_INPUT: &str = "aleraAwaitsInput";

impl NormalizedAgentStatus {
    pub fn awaits_input() -> Self {
        Self {
            state: AgentPresenceState::Done,
            prompt: String::new(),
            tool_name: None,
            tool_input: None,
            last_assistant_message: None,
            interrupted: None,
            self_stopped: false,
        }
    }
}

pub fn normalize_hook_event(
    event: &AgentHookEvent,
    previous: Option<&AgentPresence>,
) -> Option<NormalizedAgentStatus> {
    let event_name = normalized_event_name(event)?;
    // Grok emits an observe-only Stop beside SessionEnd. It proves no turn
    // completion and must not reuse its last assistant text as a report.
    if event.agent_type == "grok"
        && event_name == "Stop"
        && event.payload["reason"]
            .as_str()
            .is_some_and(|reason| reason != "end_turn")
    {
        return None;
    }
    let tool_name = tool_name(&event.payload);
    let state = dispatch::normalize_state(event, &event_name, tool_name.as_deref(), previous)?;
    let starts_turn = starts_new_turn(event, &event_name);
    let user_message_part = matches!(event.agent_type.as_str(), "opencode" | "opencode2")
        && event_name == "MessagePart"
        && event.payload["role"] == "user";
    // `message` on Stop is often the *assistant* reply, never a new user
    // objective. Lifecycle/tool hooks may still carry explicit prompt fields.
    let prompt = first_string(
        &event.payload,
        &[
            "prompt",
            "user_prompt",
            "userPrompt",
            "initial_prompt",
            "initialPrompt",
            "user_message",
            "userMessage",
        ],
    )
    .or_else(|| {
        // AGY's documented common Hook fields contain the latest actual user
        // input; its Stop event otherwise carries no final assistant reply.
        (event.agent_type == "agy")
            .then(|| first_string(&event.payload, &["lastUserInput", "last_user_input"]))
            .flatten()
    })
    .or_else(|| {
        user_message_part
            .then(|| first_string(&event.payload, &["text"]))
            .flatten()
    })
    .or_else(|| {
        starts_turn
            .then(|| first_string(&event.payload, &["message"]))
            .flatten()
    })
    .unwrap_or_else(|| {
        previous
            .filter(|_| !starts_turn)
            .map_or_else(String::new, |entry| entry.prompt.clone())
    });
    let tool_input = tool_input(&event.payload).map(value_preview).or_else(|| {
        previous
            .filter(|_| !starts_turn)
            .and_then(|entry| entry.tool_input.clone())
    });
    let last_assistant_message = assistant_message(event, &event_name)
        .or_else(|| previous.and_then(|entry| entry.last_assistant_message.clone()));
    let interrupted = interrupted(event, &event_name, state);
    let self_stopped = self_stopped(event, &event_name, state, interrupted);
    Some(NormalizedAgentStatus {
        state,
        prompt,
        tool_name: tool_name.or_else(|| {
            previous
                .filter(|_| !starts_turn)
                .and_then(|entry| entry.tool_name.clone())
        }),
        tool_input,
        last_assistant_message,
        interrupted,
        self_stopped,
    })
}

fn normalize_copilot(
    event: &AgentHookEvent,
    name: &str,
    human_input: bool,
) -> Option<AgentPresenceState> {
    let notification = first_string(&event.payload, &["notification_type", "notificationType"]);
    if (name == "Notification"
        && matches!(
            notification.as_deref(),
            Some("permission_prompt" | "elicitation_dialog")
        ))
        || ((name == "PreToolUse" || name == "PermissionRequest") && human_input)
    {
        return Some(AgentPresenceState::Blocked);
    }
    match name {
        "SessionStart" | "UserPromptSubmit" | "PreToolUse" | "PostToolUse"
        | "PostToolUseFailure" | "PermissionRequest" => Some(AgentPresenceState::Working),
        "Stop" | "SessionEnd" => Some(AgentPresenceState::Done),
        "ErrorOccurred" if bool_field(&event.payload, "recoverable") == Some(true) => {
            Some(AgentPresenceState::Working)
        }
        "ErrorOccurred" => Some(AgentPresenceState::Done),
        _ => None,
    }
}

fn normalize_grok(event: &AgentHookEvent, name: &str) -> Option<AgentPresenceState> {
    if name == "Notification" {
        let message = first_string(&event.payload, &["message"])?.to_ascii_lowercase();
        if [
            "type your message",
            "enter send",
            "shift-tab normal",
            "ask a side question",
        ]
        .iter()
        .any(|needle| message.contains(needle))
        {
            return Some(AgentPresenceState::Done);
        }
        if [
            "permission",
            "approval",
            "approve",
            "allow",
            "confirm",
            "feedback",
            "question",
        ]
        .iter()
        .any(|needle| message.contains(needle))
        {
            return Some(AgentPresenceState::Waiting);
        }
        return None;
    }
    match name {
        "UserPromptSubmit" | "PreToolUse" | "PostToolUse" | "PostToolUseFailure"
        | "SubagentStart" => Some(AgentPresenceState::Working),
        "SubagentStop" | "Stop" | "StopFailure" | "StopCancelled" | "SessionEnd" => {
            Some(AgentPresenceState::Done)
        }
        _ => None,
    }
}

fn normalize_vibe_notification(event: &AgentHookEvent) -> Option<AgentPresenceState> {
    match event.payload["notification_type"].as_str()? {
        "approval_requested" | "question_asked" => Some(AgentPresenceState::Waiting),
        // The host sends `turn_interrupted` itself, see `vibe_title_interrupt`.
        "turn_failed" | "turn_interrupted" => Some(AgentPresenceState::Done),
        _ => None,
    }
}

fn normalized_event_name(event: &AgentHookEvent) -> Option<String> {
    let raw = event.event_name.clone().or_else(|| {
        first_string(
            &event.payload,
            &["hook_event_name", "hookEventName", "hook_type", "hookType"],
        )
    });
    let raw = if event.agent_type == "copilot" {
        raw.or_else(|| infer_copilot_event_name(&event.payload))?
    } else {
        raw?
    };
    if event.agent_type == "copilot" {
        return Some(
            match raw.as_str() {
                "sessionStart" => "SessionStart",
                "sessionEnd" => "SessionEnd",
                "userPromptSubmitted" | "userPromptSubmit" => "UserPromptSubmit",
                "preToolUse" => "PreToolUse",
                "postToolUse" => "PostToolUse",
                "postToolUseFailure" => "PostToolUseFailure",
                "agentStop" | "stop" => "Stop",
                "errorOccurred" => "ErrorOccurred",
                "permissionRequest" => "PermissionRequest",
                "notification" => "Notification",
                _ => return Some(raw),
            }
            .to_string(),
        );
    }
    if matches!(event.agent_type.as_str(), "claude" | "codex") {
        let compact = raw.to_ascii_lowercase();
        return Some(
            match compact.as_str() {
                "sessionstart" | "session_start" => "SessionStart",
                "sessionend" | "session_end" => "SessionEnd",
                "userpromptsubmit" | "user_prompt_submit" => "UserPromptSubmit",
                "pretooluse" | "pre_tool_use" => "PreToolUse",
                "posttooluse" | "post_tool_use" => "PostToolUse",
                "posttoolusefailure" | "post_tool_use_failure" => "PostToolUseFailure",
                "permissionrequest" | "permission_request" => "PermissionRequest",
                "stop" => "Stop",
                "stopfailure" | "stop_failure" => "StopFailure",
                "interrupt" => "Interrupt",
                _ => return Some(raw),
            }
            .to_string(),
        );
    }
    if event.agent_type == "grok" {
        let compact = raw
            .chars()
            .filter(|char| char.is_ascii_alphanumeric())
            .collect::<String>()
            .to_ascii_lowercase();
        return Some(
            match compact.as_str() {
                "sessionstart" => "SessionStart",
                "userpromptsubmit" => "UserPromptSubmit",
                "pretooluse" => "PreToolUse",
                "posttooluse" => "PostToolUse",
                "posttoolusefailure" => "PostToolUseFailure",
                "notification" => "Notification",
                "subagentstart" => "SubagentStart",
                "subagentstop" | "subagentend" => "SubagentStop",
                "stop" => "Stop",
                "stopfailure" => "StopFailure",
                "stopcancelled" => "StopCancelled",
                "sessionend" => "SessionEnd",
                _ => return Some(raw),
            }
            .to_string(),
        );
    }
    Some(raw)
}

fn assistant_message(event: &AgentHookEvent, name: &str) -> Option<String> {
    if matches!(
        (event.agent_type.as_str(), name),
        ("opencode", "MessagePart") | ("opencode2", "MessagePart") | ("pi", "message_end")
    ) && first_string(&event.payload, &["role"]).as_deref() == Some("assistant")
    {
        return first_string(&event.payload, &["text"]);
    }
    if event.agent_type == "cursor" && name == "afterAgentResponse" {
        return first_string(&event.payload, &["text"]);
    }
    if event.agent_type == "vibe" && name == "post_agent" {
        return first_string(&event.payload, &["response_text"]);
    }
    if event.agent_type == "amp" && name == "agent.end" {
        return last_assistant_message(&event.payload);
    }
    if matches!(event.agent_type.as_str(), "claude" | "codex") {
        // Native Stop fields differ between Claude Code and Codex versions.
        // Never promote tool/result/notification payloads into an Agent
        // report; only a completed model turn can update this field.
        if !matches!(name, "Stop" | "StopFailure" | "SessionEnd") {
            return None;
        }
        return first_string(
            &event.payload,
            &[
                "last_assistant_message",
                "lastAssistantMessage",
                "last_agent_message",
                "lastAgentMessage",
                "assistant_message",
                "assistantMessage",
            ],
        );
    }
    // Grok's Stop envelope sends Claude's `last_assistant_message` beside
    // `lastAssistantMessage`. Either spelling is the final reply.
    first_string(
        &event.payload,
        &[
            "lastAssistantMessage",
            "last_assistant_message",
            "assistant_message",
            "assistantMessage",
        ],
    )
}

fn starts_new_turn(event: &AgentHookEvent, name: &str) -> bool {
    matches!(
        (event.agent_type.as_str(), name),
        ("codex", "SessionStart")
            | ("codex", "UserPromptSubmit")
            | ("claude", "UserPromptSubmit")
            | ("copilot", "SessionStart")
            | ("copilot", "UserPromptSubmit")
            | ("cursor", "beforeSubmitPrompt")
            | ("cursor", "sessionStart")
            | ("agy", "PreInvocation")
            | ("pi", "before_agent_start")
            | ("amp", "session.start")
            | ("amp", "agent.start")
            | ("grok", "UserPromptSubmit")
            | ("devin", "SessionStart")
            | ("devin", "UserPromptSubmit")
            | ("fx", "Working")
            | ("vibe", "pre_agent")
    )
}

pub(super) fn is_human_input_tool(value: &str) -> bool {
    let normalized = value
        .chars()
        .filter(|char| char.is_ascii_alphanumeric())
        .collect::<String>()
        .to_ascii_lowercase();
    [
        "askuser",
        "askuserquestion",
        "askquestion",
        "askpermission",
        "askapproval",
        "requestuserinput",
        "requestpermission",
        "requestapproval",
        "humaninput",
        "elicitation",
    ]
    .iter()
    .any(|candidate| normalized.contains(candidate))
}

pub(super) fn tool_name(payload: &Value) -> Option<String> {
    first_string(payload, &["tool_name", "toolName", "name", "tool"])
        .or_else(|| {
            nested_value(payload, &["tool_call", "toolCall"])
                .and_then(|value| first_string(value, &["tool_name", "toolName", "name", "tool"]))
        })
        .or_else(|| {
            first_array_value(payload, &["tool_calls", "toolCalls"])
                .and_then(|value| first_string(value, &["tool_name", "toolName", "name", "tool"]))
        })
}

/// The tool an event is about, and what it was given.
pub fn hook_tool(payload: &Value) -> Option<(String, &Value)> {
    Some((tool_name(payload)?, tool_input(payload)?))
}

pub(super) fn tool_input(payload: &Value) -> Option<&Value> {
    const INPUT_KEYS: &[&str] = &[
        "tool_input",
        "toolInput",
        "input",
        "arguments",
        "args",
        "command",
    ];
    first_value(payload, INPUT_KEYS)
        .or_else(|| {
            nested_value(payload, &["tool_call", "toolCall"])
                .and_then(|value| first_value(value, INPUT_KEYS))
        })
        .or_else(|| {
            first_array_value(payload, &["tool_calls", "toolCalls"])
                .and_then(|value| first_value(value, INPUT_KEYS))
        })
}

fn infer_copilot_event_name(payload: &Value) -> Option<String> {
    if first_value(payload, &["tool_name", "toolName", "tool_call", "toolCall"]).is_some() {
        return Some("PreToolUse".to_string());
    }
    if first_string(payload, &["notification_type", "notificationType"]).is_some() {
        return Some("Notification".to_string());
    }
    if first_string(payload, &["prompt", "user_prompt", "userPrompt"]).is_some() {
        return Some("UserPromptSubmit".to_string());
    }
    None
}

fn last_assistant_message(payload: &Value) -> Option<String> {
    let messages = first_value(payload, &["messages"])?.as_array()?;
    messages.iter().rev().find_map(|message| {
        (first_string(message, &["role"]).as_deref() == Some("assistant"))
            .then(|| first_string(message, &["text", "content"]))
            .flatten()
    })
}

fn interrupted(event: &AgentHookEvent, name: &str, state: AgentPresenceState) -> Option<bool> {
    if state != AgentPresenceState::Done {
        return None;
    }
    let interrupted = bool_field(&event.payload, "interrupted") == Some(true)
        || bool_field(&event.payload, "is_interrupt") == Some(true)
        || first_string(&event.payload, &["status"]).as_deref() == Some("cancelled")
        || name == "Interrupt"
        || name == "StopCancelled"
        || agy_stop_user_canceled(event, name)
        || (event.agent_type == "vibe" && name == "notification")
        || name.contains("Failure");
    interrupted.then_some(true)
}

/// True only when the provider reported an error or failed turn on its own,
/// never on explicit user interrupts or cancellations that may leave draft text.
fn self_stopped(
    event: &AgentHookEvent,
    name: &str,
    state: AgentPresenceState,
    interrupted: Option<bool>,
) -> bool {
    if state != AgentPresenceState::Done || interrupted != Some(true) {
        return false;
    }
    if bool_field(&event.payload, "interrupted") == Some(true)
        || bool_field(&event.payload, "is_interrupt") == Some(true)
        || first_string(&event.payload, &["status"]).as_deref() == Some("cancelled")
        || agy_stop_user_canceled(event, name)
    {
        return false;
    }
    name.eq_ignore_ascii_case("StopFailure")
        || (event.agent_type == "vibe"
            && name == "notification"
            && event.payload["notification_type"].as_str() == Some("turn_failed"))
}

// Antigravity reports a cancelled turn as a Stop whose `terminationReason` is
// `TERMINATION_REASON_USER_CANCELED`; there is no separate interrupt event.
fn agy_stop_user_canceled(event: &AgentHookEvent, name: &str) -> bool {
    event.agent_type == "agy"
        && name == "Stop"
        && first_string(&event.payload, &["terminationReason", "termination_reason"])
            .is_some_and(|reason| reason.to_ascii_uppercase().ends_with("USER_CANCELED"))
}

fn first_string(value: &Value, keys: &[&str]) -> Option<String> {
    let record = value.as_object()?;
    keys.iter().find_map(|key| {
        let value = record.get(*key)?.as_str()?.trim();
        (!value.is_empty()).then(|| value.to_string())
    })
}

fn first_value<'a>(value: &'a Value, keys: &[&str]) -> Option<&'a Value> {
    let record = value.as_object()?;
    keys.iter().find_map(|key| record.get(*key))
}

fn nested_value<'a>(value: &'a Value, keys: &[&str]) -> Option<&'a Value> {
    first_value(value, keys).filter(|entry| entry.is_object())
}

fn first_array_value<'a>(value: &'a Value, keys: &[&str]) -> Option<&'a Value> {
    first_value(value, keys)?.as_array()?.first()
}

fn bool_field(value: &Value, key: &str) -> Option<bool> {
    value.as_object()?.get(key)?.as_bool()
}

fn value_preview(value: &Value) -> String {
    let text = value
        .as_str()
        .map(str::to_string)
        .unwrap_or_else(|| value.to_string());
    text.chars().take(2_000).collect()
}

#[cfg(test)]
#[path = "normalize_tests.rs"]
mod tests;
