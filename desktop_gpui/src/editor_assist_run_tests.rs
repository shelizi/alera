use super::*;
use std::cell::{Cell, RefCell};
use std::io::Error;

fn record(workspace: &str) -> Value {
    json!({"id":conversation_id(workspace, 0),"revision":3,"title":"t","provider":"claude"})
}

#[test]
fn a_missing_management_agent_rejects_the_draft_before_sending() {
    let relay = |method: &str, _: Value| match method {
        "sessions" => Ok(json!({"items":[]})),
        "preferences" => Ok(json!({})),
        _ => panic!("unexpected request {method}"),
    };
    let job = AssistJob {
        workspace_id: "w".into(),
        title: "t".into(),
        words: "words".into(),
        context: None,
        file: None,
        choice: AssistChoice::default(),
    };
    let result = run_assist(
        &relay,
        job,
        &AssistMemory::default(),
        &AtomicBool::new(false),
        &|_| {},
    );
    assert!(matches!(result, Err(AssistFailure::MissingManagementAgent)));
}

#[test]
fn a_working_conversation_is_archived_after_it_stopped() {
    let calls = RefCell::new(Vec::new());
    let polls = Cell::new(0);
    let relay = |method: &str, _: Value| -> std::io::Result<Value> {
        calls.borrow_mut().push(method.to_owned());
        Ok(match method {
            "sessions" => json!({"items":[{"record":record("w")}]}),
            "sessionStatus" => {
                polls.set(polls.get() + 1);
                let phase = if polls.get() < 3 {
                    "cancelling"
                } else {
                    "ready"
                };
                json!({"live":{"phase":phase}})
            }
            _ => json!({}),
        })
    };
    start_over(&relay, "w").unwrap();
    assert_eq!(polls.get(), 3);
    assert_eq!(calls.borrow().last().unwrap(), "updateSession");
}

#[test]
fn a_failed_cancel_still_gives_the_borrowed_model_back() {
    let cancelled = AtomicBool::new(false);
    let prompted = Cell::new(false);
    let refused = Cell::new(false);
    let models = RefCell::new(Vec::new());
    let relay = |method: &str, payload: Value| -> std::io::Result<Value> {
        Ok(match method {
            "sessions" => json!({"items":[{"record":record("w")}]}),
            "sessionStatus" => {
                // The turn runs until the cancel was tried.
                let phase = if prompted.get() && !refused.get() {
                    "running"
                } else {
                    "ready"
                };
                json!({"live":{"phase":phase,"generation":"g","configOptions":[
                    {"id":"model","currentValue":"usual","options":[{"value":"usual"},{"value":"once"}]}
                ]}})
            }
            "setConfigOption" => {
                models.borrow_mut().push(payload["value"].clone());
                json!({})
            }
            "prompt" => {
                prompted.set(true);
                cancelled.store(true, Ordering::SeqCst);
                json!({"turnId":"turn"})
            }
            "cancel" => {
                refused.set(true);
                return Err(Error::other("refused"));
            }
            _ => json!({}),
        })
    };
    let job = AssistJob {
        workspace_id: "w".into(),
        title: "t".into(),
        words: "words".into(),
        context: None,
        file: None,
        choice: AssistChoice {
            model: Some("once".into()),
            once: true,
            ..Default::default()
        },
    };
    let result = run_assist(&relay, job, &AssistMemory::default(), &cancelled, &|_| {});
    assert!(matches!(result, Err(AssistFailure::Said(_))));
    assert_eq!(*models.borrow(), [json!("once"), json!("usual")]);
}

/// The Host saves a turn after it ended, and refuses to be asked to while the
/// conversation lives.
#[test]
fn the_answer_is_read_once_the_host_has_saved_all_of_it() {
    // Stored history is refused without a real generation.
    const RUN: &str = "11111111-1111-4111-8111-111111111111";
    let events = RefCell::new(Vec::<Value>::new());
    let saved = Cell::new(0);
    let running = Cell::new(false);
    let relay = |method: &str, payload: Value| -> std::io::Result<Value> {
        Ok(match method {
            "sessions" => json!({"items":[{"record":record("w")}]}),
            "flushHistory" => {
                return Err(Error::other(
                    "The active session checkpoints automatically.",
                ))
            }
            "sessionStatus" => {
                let phase = if running.replace(false) {
                    "running"
                } else {
                    saved.set((saved.get() + 100).min(events.borrow().len()));
                    "ready"
                };
                json!({"live":{"phase":phase,"generation":RUN,
                    "latestCursor":events.borrow().len(),
                    "historySavedThroughCursor":saved.get()}})
            }
            "prompt" => {
                let mut events = events.borrow_mut();
                events.push(json!({"kind":"userPrompt","text":payload["text"]}));
                for n in 0..300 {
                    events.push(json!({"kind":"update","update":{
                        "sessionUpdate":"agent_message_chunk",
                        "content":{"type":"text","text":format!("{n};")}}}));
                }
                events.push(json!({"kind":"promptFinished","turnId":"turn"}));
                running.set(true);
                json!({"turnId":"turn"})
            }
            "sessionHistory" => {
                let end = payload["beforeSequence"]
                    .as_u64()
                    .map_or(saved.get(), |before| before as usize - 1);
                let start = end.saturating_sub(payload["limit"].as_u64().unwrap() as usize);
                let items: Vec<Value> = (start..end)
                    .map(|n| {
                        json!({"sequence":n + 1,"cursor":n + 1,"generation":RUN,
                            "event":events.borrow()[n]})
                    })
                    .collect();
                json!({"managementSessionId":payload["managementSessionId"],"items":items,
                    "nextBeforeSequence":(end > start).then_some(start + 1),
                    "latestSequence":(end > start).then_some(end),"hasOlder":start > 0})
            }
            _ => json!({}),
        })
    };
    let job = AssistJob {
        workspace_id: "w".into(),
        title: "t".into(),
        words: "words".into(),
        context: None,
        file: None,
        choice: AssistChoice::default(),
    };
    let cancelled = AtomicBool::new(false);
    let result = run_assist(&relay, job, &AssistMemory::default(), &cancelled, &|_| {});
    let expected: String = (0..300).map(|n| format!("{n};")).collect();
    assert!(matches!(result, Ok(answer) if answer.reply == expected));
}

#[test]
fn devin_gets_the_whole_file_and_says_why_nothing_was_proposed() {
    let prompted = RefCell::new(None);
    let relay = |method: &str, payload: Value| -> std::io::Result<Value> {
        Ok(match method {
            "sessions" => json!({"items":[]}),
            "preferences" => json!({"defaultProvider":"devin"}),
            "editorAssistant" => json!({"model":"swe-2-flash-medium","models":[]}),
            "sessionStatus" => json!({"live":{"phase":"ready","generation":"g"}}),
            "prompt" => {
                *prompted.borrow_mut() = payload["text"].as_str().map(str::to_owned);
                return Err(Error::other("enough"));
            }
            "createSession" => json!({}),
            _ => panic!("unexpected request {method}"),
        })
    };
    let job = AssistJob {
        workspace_id: "w".into(),
        title: "t".into(),
        words: "words".into(),
        context: Some(EditorChatContext {
            tab_id: "tab".into(),
            path: "a.rs".into(),
            ..Default::default()
        }),
        file: Some("fn whole_file() {}".into()),
        choice: AssistChoice::default(),
    };
    let result = run_assist(
        &relay,
        job,
        &AssistMemory::default(),
        &AtomicBool::new(false),
        &|_| {},
    );
    assert!(matches!(result, Err(AssistFailure::Said(_))));
    assert!(prompted.borrow().as_deref().unwrap().contains("whole_file"));
}
