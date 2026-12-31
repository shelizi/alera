use super::*;
use std::cell::{Cell, RefCell};
use std::io::Error;

fn record(workspace: &str) -> Value {
    json!({"id":conversation_id(workspace, 0),"revision":3,"title":"t","provider":"claude"})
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
