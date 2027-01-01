use super::super::{history::history_event, joining::HeldPrompt, State};
use super::*;
use alera_core::management_acp::ManagementProvider;

fn last(s: &State) -> &Value {
    &s.events.back().unwrap().value
}

#[test]
fn messages_get_a_time_that_the_saved_history_keeps() {
    let mut s = State::new(ManagementProvider::Claude);
    s.push(json!({"kind":"userPrompt","turnId":"a","text":"Hello"}));
    let said = last(&s)["at"].as_u64().unwrap();
    assert_eq!(history_event(last(&s)).unwrap()["at"], said);
    let chunk = json!({"kind":"update","update":{"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":"Hi"}}});
    s.push(chunk);
    let replied = last(&s)["at"].as_u64().unwrap();
    assert_eq!(history_event(last(&s)).unwrap()["at"], replied);
    // Reading it again changes nothing.
    assert_eq!(s.page(0, 8).unwrap()["items"][1]["event"]["at"], replied);
}

#[test]
fn replays_and_status_events_get_no_time() {
    let mut s = State::new(ManagementProvider::Claude);
    s.push(json!({"kind":"promptFinished","stopReason":"end_turn"}));
    assert!(last(&s).get("at").is_none());
    s.push(json!({"kind":"update","replay":true,"update":{"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":"old"}}}));
    assert!(last(&s).get("at").is_none());
}

#[test]
fn a_held_message_keeps_the_time_it_was_sent() {
    let mut held = HeldPrompt::new(
        "next".into(),
        "Later".into(),
        "Later".into(),
        None,
        None,
        Vec::new(),
        None,
        Value::Null,
    );
    held.sent = Some(1_000);
    let mut s = State::new(ManagementProvider::Claude);
    s.phase = super::super::Phase::Ready;
    s.held.push_back(held);
    assert!(s.take_next_held().is_some());
    assert_eq!(s.began.as_ref().unwrap()["at"], 1_000);
}
