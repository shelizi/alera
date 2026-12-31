use super::*;

#[test]
fn management_failure_stage_preserves_exact_load_diagnostic() {
    let mut initial = State::new(ManagementProvider::Devin);
    initial.stage = "sessionLoad";
    let shared = Arc::new(Mutex::new(initial));
    assert!(state(&shared).status()["failureStage"].is_null());
    close_run_admission(&shared, &Err(AcpError::Remote(-32016)));
    let status = state(&shared).status();
    assert_eq!(status["phase"], "failed");
    assert_eq!(status["failureStage"], "sessionLoad");
    assert_eq!(status["remoteErrorCode"], -32016);
    // An unsuccessful native load must not be reported as a new binding.
    assert!(status["sessionId"].is_null());
    close_run_admission(&shared, &Err(AcpError::Failed));
    assert_eq!(state(&shared).status()["remoteErrorCode"], -32016);
    let next = State::new(ManagementProvider::Devin);
    assert!(next.status()["remoteErrorCode"].is_null());
    assert!(next.status()["failureStage"].is_null());
}

#[test]
fn retained_events_report_gap_and_never_reuse_generation() {
    let mut s = State::new(ManagementProvider::Claude);
    assert_ne!(
        s.generation,
        State::new(ManagementProvider::Claude).generation
    );
    for i in 0..MAX_EVENTS + 10 {
        s.push(json!({"kind":"test","i":i}));
    }
    let page = s.page(0, 2).unwrap();
    assert_eq!(page["historyGap"], true);
    assert_eq!(page["items"][0]["cursor"], 11);
    assert_eq!(page["nextCursor"], 12);
    assert_eq!(page["hasMore"], true);
    assert!(s.page(s.cursor + 1, 1).is_err());
}

#[test]
fn oversized_updates_are_explicitly_omitted() {
    let mut s = State::new(ManagementProvider::Grok);
    s.push(json!({"text":"x".repeat(MAX_EVENT_BYTES+1)}));
    assert_eq!(
        s.page(0, 1).unwrap()["items"][0]["event"]["kind"],
        "omitted"
    );
}

#[test]
fn management_permission_queued_selection_is_invalidated_before_write() {
    let mut s = State::new(ManagementProvider::Devin);
    s.phase = Phase::Running;
    s.turn = Some("turn".into());
    s.observe_tool_review(&json!({"sessionUpdate":"tool_call","toolCallId":"call","title":"diagnostic_ping","rawInput":{},"status":"pending"}));
    let params = json!({"toolCall":{"toolCallId":"call"},"options":[{"optionId":"once","name":"Allow once","kind":"allow_once"}]});
    let review = s.tool_reviews.review(&params);
    s.pending.push(Permission {
        key: "key".into(),
        id: json!("request"),
        params,
        review,
        claimed: true,
        since: chrono::Utc::now(),
    });
    assert_eq!(
        s.queued_permission_choice("turn", "key", &json!("request"), Some("once")),
        Some(Some("once".into()))
    );
    assert_eq!(
        s.queued_permission_choice("other", "key", &json!("request"), Some("once")),
        None
    );
    s.observe_tool_review(&json!({"sessionUpdate":"tool_call_update","toolCallId":"call","rawInput":{"changed":true}}));
    assert_eq!(s.pending[0].review["reason"], "toolEvidenceChanged");
    assert_eq!(
        s.queued_permission_choice("turn", "key", &json!("request"), Some("once")),
        Some(None)
    );
    s.finish_turn();
    assert_eq!(
        s.queued_permission_choice("turn", "key", &json!("request"), Some("once")),
        None
    );
}

#[test]
fn streaming_chunks_do_not_trigger_session_change_callback() {
    let seen = Arc::new(std::sync::Mutex::new(Vec::<String>::new()));
    let recorded = seen.clone();
    let mut s = State::new(ManagementProvider::Codex);
    s.management_session_id = Some("chat-1".into());
    s.on_change = Some(Arc::new(move |id| recorded.lock().unwrap().push(id)));
    let _ = s.digest(
        json!({
            "sessionUpdate": "agent_message_chunk",
            "content": {"type": "text", "text": "hello chunk"}
        }),
        false,
    );
    let _ = s.digest(
        json!({
            "sessionUpdate": "agent_thought_chunk",
            "content": {"type": "text", "text": "thinking"}
        }),
        false,
    );
    assert!(seen.lock().unwrap().is_empty());
    s.notify_changed();
    assert_eq!(seen.lock().unwrap().as_slice(), ["chat-1"]);
}
