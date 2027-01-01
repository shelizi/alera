//! What the GPUI app was allowed to ask before its requests moved into the
//! table of the Host.
//!
//! The file was written from the code of that time: name, name at the Host,
//! milliseconds to wait, accepted fields and required fields. A line changes
//! only when the app is meant to be allowed more or less.
use super::*;
use crate::terminal_host::mobile_management_fields;
use std::collections::BTreeSet;

const REQUESTS: &str = include_str!("request_snapshot.txt");
const SESSION: &str = "6f1c2b3a-4d5e-4f60-8a7b-9c0d1e2f3a4b";

fn names(column: &str) -> Vec<&str> {
    column
        .split(',')
        .filter(|name| !name.is_empty() && *name != "-")
        .collect()
}

/// A value every request that takes the field accepts.
fn value(field: &str) -> Value {
    match field {
        "managementSessionId" | "generation" => json!(SESSION),
        "days" => json!(30),
        "includeModels" | "includeStages" | "includeReview" => json!(true),
        _ => json!("x"),
    }
}

fn payload(fields: &[&str]) -> Value {
    fields
        .iter()
        .map(|field| ((*field).to_owned(), value(field)))
        .collect::<serde_json::Map<_, _>>()
        .into()
}

/// Every field any request has here or for a phone, and some of nobody.
fn all_fields() -> BTreeSet<&'static str> {
    let mut all = BTreeSet::from(["path", "command", "token", "nativeSessionId", "Text", ""]);
    for line in REQUESTS.lines() {
        let columns: Vec<&str> = line.split('\t').collect();
        all.extend(names(columns[3]));
        all.extend(mobile_management_fields(columns[0]).map_or(&[][..], |known| known.0));
    }
    all
}

/// One line as the code answers it now.
fn now(line: &str) -> String {
    let columns: Vec<&str> = line.split('\t').collect();
    let (method, required) = (columns[0], names(columns[4]));
    let Ok((host, wait)) = admit(method, &payload(&required)) else {
        return format!("{method}\trefused\t-\t-\t-");
    };
    let accepts = |field: &str| {
        let mut asked = payload(&required);
        asked[field] = value(field);
        // A saved link of a terminal is named by both or not at all.
        if method == "terminalClaims" && matches!(field, "tabId" | "sessionId") {
            asked["tabId"] = value("tabId");
            asked["sessionId"] = value("sessionId");
        }
        admit(method, &asked).is_ok()
    };
    // In the order of the line, and what it does not name after that.
    let mut fields: Vec<&str> = names(columns[3]);
    let others: Vec<&str> = all_fields()
        .into_iter()
        .filter(|field| !fields.contains(field))
        .collect();
    fields.extend(others);
    fields.retain(|field| accepts(field));
    let needs = |field: &str| {
        let mut without = payload(&required);
        without.as_object_mut().unwrap().remove(field);
        let mut wrong = payload(&required);
        wrong[field] = json!(-1);
        let mut other_spelling = payload(&required);
        if value(field) == json!(SESSION) {
            other_spelling[field] = json!(SESSION.to_uppercase());
        } else {
            other_spelling[field] = json!("*");
        }
        [without, wrong, other_spelling]
            .iter()
            .all(|asked| admit(method, asked).is_err())
    };
    let needed: Vec<&str> = required.iter().copied().filter(|it| needs(it)).collect();
    let or_none = |list: Vec<&str>| {
        if list.is_empty() {
            "-".to_owned()
        } else {
            list.join(",")
        }
    };
    format!(
        "{method}\t{host}\t{wait}\t{}\t{}",
        or_none(fields),
        or_none(needed)
    )
}

#[test]
fn every_request_of_the_app_keeps_its_answer() {
    assert_eq!(REQUESTS.lines().count(), 119);
    let changed: Vec<String> = REQUESTS
        .lines()
        .filter_map(|line| {
            let now = now(line);
            (now != line).then(|| format!("- {line}\n+ {now}"))
        })
        .collect();
    assert!(changed.is_empty(), "{}", changed.join("\n"));
}

#[test]
fn what_is_refused_stays_refused_with_any_scope() {
    let refused: Vec<&str> = REQUESTS
        .lines()
        .filter_map(|line| line.split_once("\trefused\t"))
        .map(|(method, _)| method)
        .collect();
    assert_eq!(refused.len(), 17);
    for method in refused {
        for fields in [
            &[][..],
            &["managementSessionId"],
            &["managementSessionId", "generation"],
            &["workspace"],
            &["days"],
        ] {
            assert!(admit(method, &payload(fields)).is_err(), "{method}");
        }
    }
}

#[test]
fn only_an_object_is_a_payload() {
    for line in REQUESTS.lines() {
        let method = line.split('\t').next().unwrap();
        for wrong in [json!(null), json!([]), json!("x"), json!(1)] {
            assert!(admit(method, &wrong).is_err(), "{method} {wrong}");
        }
    }
}
