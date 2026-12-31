use super::super::RoomQuestions;
use super::QuestionState;
use serde_json::{json, Value};

fn cases() -> Vec<Value> {
    let cases = include_str!("../../test/fixtures/room_message_state/questions.json");
    serde_json::from_str(cases).unwrap()
}

#[test]
fn a_question_of_an_older_host_is_judged_as_the_shared_cases_say() {
    for case in cases() {
        let asked = RoomQuestions::read(&case["question"]).unwrap();
        let state = QuestionState::read(&case["expect"]["state"]).unwrap();
        assert_eq!(asked.state(), state, "{}", case["name"]);
        let confirmation = case["expect"]["confirmation"] == true;
        assert_eq!(asked.is_confirmation(), confirmation, "{}", case["name"]);
    }
}

#[test]
fn what_the_host_says_is_taken_as_it_is() {
    let mut told = cases().remove(0)["question"].clone();
    told["state"] = json!("notNeeded");
    told["confirmation"] = json!(true);
    let asked = RoomQuestions::read(&told).unwrap();
    assert!(!asked.waits() && asked.is_confirmation());
}
