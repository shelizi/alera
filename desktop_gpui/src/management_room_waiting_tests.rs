use super::*;
use serde_json::json;

fn question(id: &str, more: Value) -> Value {
    let mut message = json!({"sequence":1,"id":id,"author":"bot","authorId":"b","authorName":"Lead",
        "text":"Push main?","projectId":"p","workspaceId":"w","question":{"open":true,
        "items":[{"question":"Push main?","options":[{"label":"Agree"},{"label":"Don't"}]}],
        "confirm":{"affects":"The remote branch"}}});
    for (key, value) in more.as_object().unwrap() {
        message[key] = value.clone();
    }
    message
}

fn worker(id: &str, state: &str, activity: &str) -> Value {
    json!({"id":id,"title":"Job","state":state,"projectId":"p","workspaceId":"w",
        "workspaceName":"main","profileName":"Codex","tabId":id,"canBeTold":true,
        "activity":{"state":activity}})
}

fn room(value: Value) -> RoomState {
    RoomState::read(&json!({"room":value})).unwrap()
}

#[test]
fn a_confirmation_tells_what_it_affects() {
    let asked = RoomMessage::read(&question("q", json!({}))).unwrap();
    assert_eq!(asked.workspace_id.as_deref(), Some("w"));
    let asked = asked.question.unwrap();
    assert_eq!(asked.affects.as_deref(), Some("The remote branch"));
    assert!(asked.is_confirmation() && asked.ended.is_none());
    // Buttons for two choices do not fit anything else.
    let mut other = question("q", json!({}));
    other["question"]["items"][0]["options"] = json!([{"label":"A"},{"label":"B"},{"label":"C"}]);
    let other = RoomMessage::read(&other).unwrap().question.unwrap();
    assert!(!other.is_confirmation());
}

#[test]
fn an_answer_in_words_is_an_answer() {
    let read = |more: Value| {
        let mut message = question("q", json!({}));
        for (key, value) in more.as_object().unwrap() {
            message["question"][key] = value.clone();
        }
        RoomMessage::read(&message).unwrap().question.unwrap()
    };
    let words = read(json!({"open":false,"answeredBy":{"id":"r","text":"Later"}}));
    assert!(words.was_answered() && words.answers.is_none());
    let by = words.answered_by.unwrap();
    assert_eq!((by.id.as_str(), by.text.as_deref()), ("r", Some("Later")));
    let deleted = read(json!({"open":false,"answeredBy":{"id":"r"}}));
    assert!(deleted.was_answered() && deleted.answered_by.unwrap().text.is_none());
    assert!(read(json!({"open":false,"answers":[[0]]})).was_answered());
    // An older Host only says that it is closed.
    assert!(!read(json!({"open":false})).was_answered());
    assert!(!read(json!({})).was_answered());
}

#[test]
fn a_question_tells_how_it_ended() {
    let read = |ended| RoomQuestionEnd::read(&ended);
    let withdrawn = |by: Option<&str>| RoomQuestionEnd::Withdrawn {
        by: by.map(str::to_owned),
        reason: "Done".into(),
    };
    assert_eq!(
        read(json!({"how":"withdrawn","reason":"Done","by":"Lead"})),
        Some(withdrawn(Some("Lead")))
    );
    assert_eq!(
        read(json!({"how":"withdrawn","reason":"Done"})),
        Some(withdrawn(None))
    );
    assert_eq!(
        read(json!({"how":"notNeeded"})),
        Some(RoomQuestionEnd::NotNeeded)
    );
    assert_eq!(
        read(json!({"how":"replaced"})),
        Some(RoomQuestionEnd::Replaced)
    );
    assert_eq!(read(json!({"how":"later"})), None);
    assert_eq!(read(Value::Null), None);
}

#[test]
fn everything_that_waits_is_listed_once() {
    let state = room(json!({
        "features":["waiting"],
        "questions":[question("q1", json!({})),
            question("q2", json!({"author":"worker","assignmentId":"a"})),
            {"id":"broken"}],
        "waiting":[{"id":"c:1","kind":"approval","botId":"b","botName":"Lead","chatId":"c","title":"Run tests"},
            {"id":"c:2","kind":"proposal","botId":"b","botName":"Lead","chatId":"c","title":null}],
        "lead":{"id":"b","name":"Lead","approval":{"id":"1","title":"Run tests"}},
        "workers":[worker("a","needsInput","waiting"), worker("d","needsInput","waiting"),
            worker("e","running","working")]}));
    let questions = state.questions.iter().map(|one| one.id.as_str());
    assert_eq!(questions.collect::<Vec<_>>(), ["q1", "q2"]);
    // The lead is named by the Host already.
    let approvals = state.waiting_for_approval();
    assert_eq!(approvals.len(), 2);
    assert_eq!(
        (approvals[0].title.as_str(), approvals[0].proposal),
        ("Run tests", false)
    );
    assert!(approvals[1].title.is_empty() && approvals[1].proposal);
    let workers = state.waiting_workers();
    assert_eq!(
        workers
            .iter()
            .map(|one| one.id.as_str())
            .collect::<Vec<_>>(),
        ["d"]
    );
    assert_eq!(state.waits_for_user(), 5);
}

#[test]
fn an_older_host_still_tells_of_workers_and_the_lead() {
    let state = room(json!({
        "lead":{"id":"b","name":"Lead","chatId":"c","approval":{"id":"1","title":"Run tests"}},
        "workers":[worker("a","needsInput","waiting"), worker("e","running","working")]}));
    assert!(state.questions.is_empty() && state.waiting.is_empty());
    let lead = &state.waiting_for_approval()[0];
    assert_eq!(
        (lead.chat.as_str(), lead.title.as_str()),
        ("c", "Run tests")
    );
    assert_eq!(state.waits_for_user(), 2);
    assert_eq!(room(json!({"workers":[]})).waits_for_user(), 0);
}

#[test]
fn only_an_answer_ends_what_a_terminal_shows() {
    let read = |more| RoomMessage::read(&question("q", more)).unwrap();
    let work = |bot: Value| {
        let mut work = worker("a", "needsInput", "waiting");
        work["workerBotId"] = bot;
        Assignment::read(&work).unwrap()
    };
    let asked = read(json!({"author":"worker","assignmentId":"a"}));
    assert!(can_be_dismissed(&read(json!({})), None));
    assert!(!can_be_dismissed(&asked, Some(&work(Value::Null))));
    assert!(!can_be_dismissed(&asked, None));
    assert!(can_be_dismissed(&asked, Some(&work(json!("b2")))));
    let mut closed = read(json!({}));
    closed.question.as_mut().unwrap().open = false;
    assert!(!can_be_dismissed(&closed, None));
}
