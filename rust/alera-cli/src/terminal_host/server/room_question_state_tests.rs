use super::mark;
use serde_json::Value;

#[test]
fn a_question_is_judged_as_the_shared_cases_say() {
    let cases = include_str!("../../../../../test/fixtures/room_message_state/questions.json");
    let cases: Vec<Value> = serde_json::from_str(cases).unwrap();
    for case in cases {
        let mut question = case["question"].clone();
        mark(&mut question);
        assert_eq!(
            question["state"], case["expect"]["state"],
            "{}",
            case["name"]
        );
        let confirmation = &case["expect"]["confirmation"];
        assert_eq!(&question["confirmation"], confirmation, "{}", case["name"]);
    }
}
