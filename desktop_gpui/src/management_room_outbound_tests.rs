use super::super::RoomMessage;
use super::RoomOutbound;
use serde_json::{json, Value};

fn cases() -> Vec<Value> {
    let cases = include_str!("../../test/fixtures/room_message_state/cases.json");
    serde_json::from_str(cases).unwrap()
}

#[test]
fn a_message_of_an_older_host_is_judged_as_the_shared_cases_say() {
    for case in cases() {
        let message = RoomMessage::read(&case["message"]).unwrap();
        assert!(message.outbound.is_none());
        let expected = RoomOutbound::read(&case["expect"]).unwrap();
        assert_eq!(message.outbound(), expected, "{}", case["name"]);
    }
}

#[test]
fn what_the_host_says_is_taken_as_it_is() {
    let mut told = cases().remove(0)["message"].clone();
    told["outbound"] = json!({"state":"queued","canTakeBack":true,"canRetry":true});
    let message = RoomMessage::read(&told).unwrap();
    assert!(message.can_take_back() && message.can_retry());
}
