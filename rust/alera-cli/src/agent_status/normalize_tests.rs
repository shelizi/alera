use serde_json::{json, Value};

use super::*;

fn event(agent_type: &str, event_name: &str, payload: Value) -> AgentHookEvent {
    AgentHookEvent {
        terminal_session_id: "session-1".into(),
        workspace_id: "workspace-1".into(),
        tab_id: "tab-1".into(),
        agent_type: agent_type.into(),
        payload,
        event_name: Some(event_name.into()),
    }
}

#[test]
fn completed_claude_and_codex_hooks_capture_native_final_assistant_text() {
    for (provider, key) in [
        ("claude", "last_assistant_message"),
        ("codex", "last_agent_message"),
    ] {
        let status = normalize_hook_event(
            &event(provider, "Stop", json!({key:"測試完成，下一步驗收"})),
            None,
        )
        .unwrap();
        assert_eq!(status.state, AgentPresenceState::Done);
        assert_eq!(
            status.last_assistant_message.as_deref(),
            Some("測試完成，下一步驗收")
        );
    }
    let tool = normalize_hook_event(
        &event(
            "claude",
            "PostToolUse",
            json!({"tool_result":"SECRET TOOL OUTPUT"}),
        ),
        None,
    )
    .unwrap();
    assert!(tool.last_assistant_message.is_none());
}

#[test]
fn native_stop_aliases_preserve_final_reply() {
    for agent in ["codex", "claude"] {
        for event_name in ["stop", "STOP", "Stop"] {
            let status = normalize_hook_event(
                &event(
                    agent,
                    event_name,
                    json!({"last_agent_message":"native report"}),
                ),
                None,
            )
            .unwrap();
            assert_eq!(status.state, AgentPresenceState::Done);
            assert_eq!(
                status.last_assistant_message.as_deref(),
                Some("native report")
            );
        }
    }
}

#[test]
fn a_stop_message_is_not_mistaken_for_a_new_user_objective() {
    let previous = AgentPresence {
        agent_type: "claude".into(),
        state: AgentPresenceState::Working,
        state_started_at: chrono::Utc::now(),
        updated_at: chrono::Utc::now(),
        prompt: "原始工作：修正 GPUI".into(),
        tool_name: None,
        tool_input: None,
        last_assistant_message: None,
        interrupted: None,
        context: Default::default(),
        conversation_id: None,
    };
    let stop = normalize_hook_event(
        &event(
            "claude",
            "Stop",
            json!({
                "message":"已經修正並驗證",
                "last_assistant_message":"已經修正並驗證"
            }),
        ),
        Some(&previous),
    )
    .unwrap();
    assert_eq!(stop.prompt, "原始工作：修正 GPUI");
    assert_eq!(
        stop.last_assistant_message.as_deref(),
        Some("已經修正並驗證")
    );
}
#[test]
fn every_supported_agent_reports_working() {
    for (agent_type, event_name) in [
        ("codex", "UserPromptSubmit"),
        ("claude", "UserPromptSubmit"),
        ("copilot", "userPromptSubmitted"),
        ("cursor", "beforeSubmitPrompt"),
        ("agy", "PreInvocation"),
        ("opencode", "SessionBusy"),
        ("opencode2", "SessionBusy"),
        ("pi", "agent_start"),
        ("amp", "session.start"),
        ("grok", "UserPromptSubmit"),
        ("devin", "UserPromptSubmit"),
        ("fx", "Working"),
        ("vibe", "pre_agent"),
    ] {
        let status = normalize_hook_event(&event(agent_type, event_name, json!({})), None)
            .unwrap_or_else(|| panic!("{agent_type} event was not normalized"));
        assert_eq!(status.state, AgentPresenceState::Working, "{agent_type}");
    }
}

// Cursor emits the `before` event whether or not the user is asked, so the
// `after` event is the only thing that ends the wait for a long command.
#[test]
fn cursor_execution_events_close_the_approval_wait() {
    for event_name in ["beforeShellExecution", "beforeMCPExecution"] {
        let status = normalize_hook_event(&event("cursor", event_name, json!({})), None).unwrap();
        assert_eq!(status.state, AgentPresenceState::Waiting, "{event_name}");
    }
    for event_name in ["afterShellExecution", "afterMCPExecution"] {
        let status = normalize_hook_event(
            &event("cursor", event_name, json!({ "command": "sleep 30" })),
            None,
        )
        .unwrap();
        assert_eq!(status.state, AgentPresenceState::Working, "{event_name}");
        assert_eq!(status.tool_input.as_deref(), Some("sleep 30"));
    }
}

#[test]
fn codex_waiting_status_preserves_nested_tool_details() {
    let status = normalize_hook_event(
        &event(
            "codex",
            "PreToolUse",
            json!({
                "prompt": "Choose a deployment",
                "toolCall": {
                    "name": "request_user_input",
                    "arguments": {"environment": "production"}
                }
            }),
        ),
        None,
    )
    .expect("codex status");

    assert_eq!(status.state, AgentPresenceState::Waiting);
    assert_eq!(status.prompt, "Choose a deployment");
    assert_eq!(status.tool_name.as_deref(), Some("request_user_input"));
    assert!(status
        .tool_input
        .as_deref()
        .is_some_and(|value| { value.contains("environment") && value.contains("production") }));
}

#[test]
fn new_turn_clears_stale_tool_details() {
    let previous = AgentPresence {
        agent_type: "codex".into(),
        state: AgentPresenceState::Waiting,
        state_started_at: chrono::Utc::now(),
        updated_at: chrono::Utc::now(),
        prompt: "Old prompt".into(),
        tool_name: Some("request_user_input".into()),
        tool_input: Some("old input".into()),
        last_assistant_message: None,
        interrupted: None,
        context: Default::default(),
        conversation_id: None,
    };
    let status = normalize_hook_event(
        &event("codex", "UserPromptSubmit", json!({"prompt": "New prompt"})),
        Some(&previous),
    )
    .expect("codex status");

    assert_eq!(status.prompt, "New prompt");
    assert_eq!(status.tool_name, None);
    assert_eq!(status.tool_input, None);
}

#[test]
fn lifecycle_events_are_detected_before_state_normalization() {
    assert!(hook_event_resets_session(&event(
        "grok",
        "session_start",
        json!({})
    )));
    assert!(hook_event_closes_session(&event(
        "pi",
        "session_shutdown",
        json!({})
    )));
    assert!(hook_event_closes_session(&event(
        "fx",
        "SessionEnd",
        json!({})
    )));
    assert!(hook_event_closes_session(&event(
        "devin",
        "SessionEnd",
        json!({})
    )));
    assert!(hook_event_closes_session(&event(
        "codex",
        "SessionEnd",
        json!({})
    )));
    assert!(hook_event_closes_session(&event(
        "claude",
        "SessionEnd",
        json!({})
    )));
}

#[test]
fn vibe_turns_report_prompt_waits_and_final_reply() {
    let start = normalize_hook_event(
        &event("vibe", "pre_agent", json!({"prompt": "ship it"})),
        None,
    )
    .expect("turn start");
    assert_eq!(start.state, AgentPresenceState::Working);
    assert_eq!(start.prompt, "ship it");
    for (kind, expected) in [
        ("approval_requested", Some(AgentPresenceState::Waiting)),
        ("question_asked", Some(AgentPresenceState::Waiting)),
        ("turn_failed", Some(AgentPresenceState::Done)),
        ("turn_interrupted", Some(AgentPresenceState::Done)),
        ("turn_completed", None),
    ] {
        let status = normalize_hook_event(
            &event("vibe", "notification", json!({"notification_type": kind})),
            None,
        );
        assert_eq!(status.as_ref().map(|value| value.state), expected, "{kind}");
        if expected == Some(AgentPresenceState::Done) {
            let status = status.unwrap();
            assert_eq!(status.interrupted, Some(true), "{kind}");
            assert_eq!(status.self_stopped, kind == "turn_failed", "{kind}");
        }
    }
    let end = normalize_hook_event(
        &event("vibe", "post_agent", json!({"response_text": "shipped"})),
        None,
    )
    .expect("turn end");
    assert_eq!(end.last_assistant_message.as_deref(), Some("shipped"));
    assert_eq!(end.interrupted, None);
    assert!(normalize_hook_event(&event("vibe", "session_start", json!({})), None).is_none());
    assert!(hook_event_closes_session(&event("vibe", "session_end", json!({}))));
}

#[test]
fn devin_hook_states_map_to_presence_states() {
    for (event_name, expected) in [
        ("UserPromptSubmit", AgentPresenceState::Working),
        ("PermissionRequest", AgentPresenceState::Blocked),
        ("Stop", AgentPresenceState::Done),
        ("SessionEnd", AgentPresenceState::Done),
    ] {
        let status = normalize_hook_event(&event("devin", event_name, json!({})), None)
            .unwrap_or_else(|| panic!("Devin {event_name} event was not normalized"));
        assert_eq!(status.state, expected, "{event_name}");
    }
}

#[test]
fn fx_herdr_states_map_to_presence_states() {
    for (event_name, expected) in [
        ("Working", AgentPresenceState::Working),
        ("Blocked", AgentPresenceState::Blocked),
        ("Idle", AgentPresenceState::Done),
    ] {
        let status =
            normalize_hook_event(&event("fx", event_name, json!({})), None).expect("fx status");
        assert_eq!(status.state, expected, "{event_name}");
    }
}

#[test]
fn copilot_can_infer_missing_event_name() {
    let mut event = event(
        "copilot",
        "ignored",
        json!({"prompt": "Implement the change"}),
    );
    event.event_name = None;
    let status = normalize_hook_event(&event, None).expect("copilot status");
    assert_eq!(status.state, AgentPresenceState::Working);
    assert_eq!(status.prompt, "Implement the change");
}

#[test]
fn descriptor_rules_normalize_common_events_for_each_agent() {
    for (agent_type, event_name, expected) in [
        ("codex", "SessionStart", AgentPresenceState::Working),
        ("codex", "Interrupt", AgentPresenceState::Done),
        ("codex", "SessionEnd", AgentPresenceState::Done),
        ("claude", "PostToolUseFailure", AgentPresenceState::Working),
        ("claude", "StopFailure", AgentPresenceState::Done),
        ("copilot", "SessionEnd", AgentPresenceState::Done),
        (
            "cursor",
            "beforeShellExecution",
            AgentPresenceState::Waiting,
        ),
        ("antigravity", "PostInvocation", AgentPresenceState::Working),
        ("opencode", "SessionIdle", AgentPresenceState::Done),
        (
            "opencode2",
            "PermissionRequest",
            AgentPresenceState::Waiting,
        ),
        ("pi", "agent_settled", AgentPresenceState::Done),
        ("pi", "session_shutdown", AgentPresenceState::Done),
        ("amp", "tool.result", AgentPresenceState::Working),
        ("grok", "StopFailure", AgentPresenceState::Done),
        ("devin", "PermissionRequest", AgentPresenceState::Blocked),
        ("fx", "Idle", AgentPresenceState::Done),
        ("vibe", "post_agent", AgentPresenceState::Done),
    ] {
        let status = normalize_hook_event(&event(agent_type, event_name, json!({})), None)
            .unwrap_or_else(|| panic!("{agent_type} {event_name} was not normalized"));
        assert_eq!(status.state, expected, "{agent_type} {event_name}");
    }
}

#[test]
fn pi_initial_input_and_ui_prompt_require_explicit_readiness() {
    for (name, payload, expected) in [
        ("session_start", json!({}), AgentPresenceState::Working),
        ("session_start", json!({"inputReady":true}), AgentPresenceState::Done),
        ("ui_prompt_start", json!({}), AgentPresenceState::Waiting),
        ("ui_prompt_end", json!({"inputReady":false}), AgentPresenceState::Working),
        ("ui_prompt_end", json!({"inputReady":true}), AgentPresenceState::Done),
        ("model_select", json!({"inputReady":true}), AgentPresenceState::Done),
        ("agent_settled", json!({"waitingForInput":true}), AgentPresenceState::Waiting),
    ] {
        let actual = normalize_hook_event(&event("pi", name, payload), None).unwrap();
        assert_eq!(actual.state, expected, "{name}");
    }
}

#[test]
fn codex_interrupt_is_marked_interrupted() {
    let status = normalize_hook_event(&event("codex", "Interrupt", json!({})), None)
        .expect("Codex Interrupt status");

    assert_eq!(status.state, AgentPresenceState::Done);
    assert_eq!(status.interrupted, Some(true));
    assert!(!status.self_stopped);
}

#[test]
fn grok_stop_cancelled_is_marked_interrupted() {
    let status = normalize_hook_event(
        &event(
            "grok",
            "stop_cancelled",
            json!({ "reason": "user_interrupt" }),
        ),
        None,
    )
    .expect("Grok StopCancelled status");

    assert_eq!(status.state, AgentPresenceState::Done);
    assert_eq!(status.interrupted, Some(true));
    assert!(!status.self_stopped);
}

#[test]
fn stop_failure_is_self_stopped_unless_explicitly_cancelled() {
    for agent in ["claude", "grok"] {
        let failed = normalize_hook_event(&event(agent, "StopFailure", json!({})), None)
            .expect("StopFailure status");
        assert_eq!(failed.state, AgentPresenceState::Done, "{agent}");
        assert_eq!(failed.interrupted, Some(true), "{agent}");
        assert!(failed.self_stopped, "{agent}");

        for payload in [
            json!({"interrupted": true}),
            json!({"is_interrupt": true}),
            json!({"status": "cancelled"}),
        ] {
            let cancelled = normalize_hook_event(&event(agent, "StopFailure", payload), None)
                .expect("cancelled StopFailure status");
            assert!(!cancelled.self_stopped, "{agent}");
        }
    }
}

#[test]
fn grok_end_turn_reads_the_snake_case_final_reply() {
    let status = normalize_hook_event(
        &event(
            "grok",
            "Stop",
            json!({"reason":"end_turn","last_assistant_message":"Committed"}),
        ),
        None,
    )
    .expect("Grok end-of-turn Stop");
    assert_eq!(status.state, AgentPresenceState::Done);
    assert_eq!(status.last_assistant_message.as_deref(), Some("Committed"));
}

#[test]
fn grok_session_end_stop_is_not_a_turn_completion() {
    for reason in ["channel_closed", "shutdown"] {
        assert!(
            normalize_hook_event(&event("grok", "Stop", json!({"reason":reason})), None).is_none(),
            "{reason}"
        );
    }
    let completed = normalize_hook_event(&event("grok", "Stop", json!({"reason":"end_turn"})), None)
        .expect("Grok end-of-turn Stop");
    assert_eq!(completed.state, AgentPresenceState::Done);
}

#[test]
fn grok_subagent_hooks_have_turn_boundaries() {
    let started = normalize_hook_event(&event("grok", "subagent_start", json!({})), None)
        .expect("Grok SubagentStart status");
    assert_eq!(started.state, AgentPresenceState::Working);

    let stopped = normalize_hook_event(
        &event(
            "grok",
            "subagent_end",
            json!({"lastAssistantMessage":"Child report"}),
        ),
        None,
    )
    .expect("Grok SubagentStop status");
    assert_eq!(stopped.state, AgentPresenceState::Done);
    assert_eq!(stopped.last_assistant_message.as_deref(), Some("Child report"));
}

#[test]
fn agy_stop_is_interrupted_only_when_the_user_cancelled() {
    let cancelled = normalize_hook_event(
        &event(
            "agy",
            "Stop",
            json!({ "terminationReason": "TERMINATION_REASON_USER_CANCELED" }),
        ),
        None,
    )
    .expect("AGY cancelled Stop status");
    assert_eq!(cancelled.state, AgentPresenceState::Done);
    assert_eq!(cancelled.interrupted, Some(true));
    assert!(!cancelled.self_stopped);

    let completed = normalize_hook_event(
        &event(
            "agy",
            "Stop",
            json!({ "terminationReason": "TERMINATION_REASON_NO_TOOL_CALL" }),
        ),
        None,
    )
    .expect("AGY completed Stop status");
    assert_eq!(completed.state, AgentPresenceState::Done);
    assert_eq!(completed.interrupted, None);
    assert!(!completed.self_stopped);
}

#[test]
fn payload_sensitive_custom_handlers_keep_their_irregular_behavior() {
    let copilot = normalize_hook_event(
        &event(
            "copilot",
            "Notification",
            json!({"notification_type": "permission_prompt"}),
        ),
        None,
    )
    .expect("copilot status");
    assert_eq!(copilot.state, AgentPresenceState::Blocked);

    let cursor_previous = AgentPresence {
        agent_type: "cursor".into(),
        state: AgentPresenceState::Done,
        state_started_at: chrono::Utc::now(),
        updated_at: chrono::Utc::now(),
        prompt: String::new(),
        tool_name: None,
        tool_input: None,
        last_assistant_message: None,
        interrupted: None,
        context: Default::default(),
        conversation_id: None,
    };
    let cursor = normalize_hook_event(
        &event("cursor", "afterAgentResponse", json!({})),
        Some(&cursor_previous),
    )
    .expect("cursor status");
    assert_eq!(cursor.state, AgentPresenceState::Done);

    let agy = normalize_hook_event(&event("agy", "Stop", json!({"fullyIdle": false})), None)
        .expect("agy status");
    assert_eq!(agy.state, AgentPresenceState::Working);

    let grok = normalize_hook_event(
        &event(
            "grok",
            "Notification",
            json!({"message": "approve this action"}),
        ),
        None,
    )
    .expect("grok status");
    assert_eq!(grok.state, AgentPresenceState::Waiting);
}

#[test]
fn only_a_resumed_or_cleared_conversation_awaits_input() {
    let start = |agent: &str, name: &str, payload: serde_json::Value| AgentHookEvent {
        terminal_session_id: "terminal".into(),
        workspace_id: "workspace".into(),
        tab_id: "tab".into(),
        agent_type: agent.into(),
        event_name: Some(name.into()),
        payload,
    };
    for (agent, name, payload, resumed, awaits) in [
        (
            "claude",
            "SessionStart",
            json!({"source":"resume"}),
            false,
            true,
        ),
        (
            "claude",
            "SessionStart",
            json!({"source":"clear"}),
            false,
            true,
        ),
        // Its first prompt can be on its way, or a turn can be running.
        (
            "claude",
            "SessionStart",
            json!({"source":"startup"}),
            true,
            false,
        ),
        (
            "claude",
            "SessionStart",
            json!({"source":"compact"}),
            true,
            false,
        ),
        ("claude", "UserPromptSubmit", json!({}), true, false),
        (
            "grok",
            "session_start",
            json!({"source":"resume"}),
            true,
            true,
        ),
        (
            "grok",
            "session_start",
            json!({"source":"new"}),
            true,
            false,
        ),
        (
            "grok",
            "session_start",
            json!({"source":"load"}),
            false,
            true,
        ),
        ("vibe", "session_start", json!({}), true, true),
        ("vibe", "session_start", json!({}), false, false),
        // These start with the prompt, so they work.
        (
            "codex",
            "SessionStart",
            json!({"source":"resume"}),
            true,
            false,
        ),
        (
            "codex",
            "SessionStart",
            json!({AWAITS_INPUT: true}),
            true,
            true,
        ),
        (
            "copilot",
            "SessionStart",
            json!({"source":"resume"}),
            true,
            true,
        ),
        (
            "copilot",
            "SessionStart",
            json!({"source":"startup"}),
            true,
            false,
        ),
        ("copilot", "SessionStart", json!({}), true, true),
        ("copilot", "SessionStart", json!({}), false, false),
        (
            "cursor",
            "sessionStart",
            json!({"source":"resume"}),
            false,
            true,
        ),
        (
            "cursor",
            "sessionStart",
            json!({"source":"compact"}),
            true,
            false,
        ),
        ("cursor", "sessionStart", json!({}), true, true),
        ("cursor", "sessionStart", json!({}), false, false),
        (
            "devin",
            "SessionStart",
            json!({"source":"resume"}),
            false,
            true,
        ),
        (
            "devin",
            "SessionStart",
            json!({"source":"new"}),
            true,
            false,
        ),
        ("devin", "SessionStart", json!({}), true, true),
        ("devin", "SessionStart", json!({}), false, false),
        (
            "amp",
            "session.start",
            json!({"source":"load"}),
            false,
            true,
        ),
        (
            "amp",
            "session.start",
            json!({"source":"startup"}),
            true,
            false,
        ),
        ("amp", "session.start", json!({}), true, true),
        ("amp", "session.start", json!({}), false, false),
        (
            "pi",
            "session_start",
            json!({"source":"resume"}),
            false,
            true,
        ),
        (
            "pi",
            "session_start",
            json!({"source":"resume","inputReady":false}),
            true,
            false,
        ),
        (
            "pi",
            "session_start",
            json!({"source":"startup","inputReady":true}),
            true,
            false,
        ),
        (
            "pi",
            "session_start",
            json!({"source":"compact"}),
            true,
            false,
        ),
        (
            "pi",
            "session_start",
            json!({"inputReady":true}),
            false,
            true,
        ),
        (
            "pi",
            "session_start",
            json!({"inputReady":false}),
            true,
            false,
        ),
        ("pi", "session_start", json!({}), true, true),
        ("pi", "session_start", json!({}), false, false),
        // These Agents expose no resumable SessionStart hook proving an idle composer.
        (
            "agy",
            "SessionStart",
            json!({"source":"resume"}),
            true,
            false,
        ),
        (
            "opencode",
            "SessionStart",
            json!({"source":"resume"}),
            true,
            false,
        ),
        (
            "opencode2",
            "SessionStart",
            json!({"source":"resume"}),
            true,
            false,
        ),
        (
            "fx",
            "SessionStart",
            json!({"source":"resume"}),
            true,
            false,
        ),
    ] {
        let event = start(agent, name, payload);
        assert_eq!(
            hook_event_awaits_input(&event, resumed),
            awaits,
            "{event:?}"
        );
    }
}
