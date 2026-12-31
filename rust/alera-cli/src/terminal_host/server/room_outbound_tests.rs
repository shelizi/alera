use super::outbound;
use serde_json::{json, Value};

#[test]
fn a_message_is_judged_as_the_shared_cases_say() {
    let cases = include_str!("../../../../../test/fixtures/room_message_state/cases.json");
    let cases: Vec<Value> = serde_json::from_str(cases).unwrap();
    for case in cases {
        let nothing = json!({"state":null,"canTakeBack":false,"canRetry":false});
        let found = outbound(&case["message"]).unwrap_or(nothing);
        assert_eq!(found, case["expect"], "{}", case["name"]);
    }
}
