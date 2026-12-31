use crate::management_rooms::RoomPage;
use serde_json::{json, Value};
use std::collections::BTreeSet;

fn cases() -> Vec<Value> {
    let cases = include_str!("../../test/fixtures/room_message_state/newest.json");
    serde_json::from_str(cases).unwrap()
}

/// The newest entries and last reports among these messages, by their IDs.
fn judged(messages: &[Value], workers: &[Value]) -> (BTreeSet<String>, BTreeSet<String>) {
    let messages = messages.iter().enumerate().map(|(n, each)| {
        let mut message = json!({"sequence":n + 1,"projectId":"p","author":"bot",
            "authorName":"Scout","text":"Ran all tests. They pass."});
        let fields = each.as_object().unwrap().clone();
        message.as_object_mut().unwrap().extend(fields);
        message
    });
    let workers = workers.iter().map(|each| {
        let mut worker = each.clone();
        worker["title"] = json!("Fix");
        worker["projectId"] = json!("p");
        worker
    });
    let page = json!({"messages":messages.collect::<Vec<_>>(),
        "assignments":workers.collect::<Vec<_>>()});
    let page = RoomPage::read(&page).unwrap();
    let hidden = page.accepted_on_cards();
    let newest = page.messages.iter();
    let newest = newest.filter(|message| page.is_newest_of_worker(message, &hidden));
    let reports = page.messages.iter();
    let reports = reports.filter(|message| page.is_last_report(message));
    (
        newest.map(|message| message.id.clone()).collect(),
        reports.map(|message| message.id.clone()).collect(),
    )
}

/// Loads from every message on, as older pages come one by one.
fn check(case: &Value, workers: &[Value]) {
    let messages = case["messages"].as_array().unwrap();
    let expected = |key: &str| {
        let ids = case["expect"][key].as_array().unwrap().iter();
        ids.map(|id| id.as_str().unwrap().to_owned())
    };
    for from in 0..messages.len() {
        let loaded = &messages[from..];
        let here = |id: &str| loaded.iter().any(|message| message["id"] == id);
        let (newest, reports) = judged(loaded, workers);
        let places = expected("newest").filter_map(|place| {
            if here(&place) {
                return Some(place);
            }
            // Without its card an acceptance stands for itself.
            let mut folded = case["folded"].as_object().into_iter().flatten();
            let found = folded.find(|(id, card)| **card == place.as_str() && here(id));
            found.map(|(id, _)| id.clone())
        });
        let name = &case["name"];
        assert_eq!(newest, places.collect(), "{name} from {from}");
        let last = expected("lastReport").filter(|id| here(id));
        assert_eq!(reports, last.collect(), "{name} from {from}");
    }
}

#[test]
fn loading_page_by_page_judges_as_loading_all_does() {
    for case in cases() {
        check(&case, case["workers"].as_array().unwrap());
    }
}

#[test]
fn an_older_host_is_judged_from_the_messages() {
    for case in cases() {
        if case["needsHost"] == true {
            continue;
        }
        let mut workers = case["workers"].as_array().unwrap().clone();
        for worker in &mut workers {
            worker.as_object_mut().unwrap().remove("reportMessageId");
        }
        check(&case, &workers);
    }
}
