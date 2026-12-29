use super::*;
use crate::{
    management_citations::cited_line, management_markdown::parse, management_rooms::RoomMessage,
};
use serde_json::json;

fn file(shown: &str, worktree: Option<&str>) -> Value {
    json!({"name":shown.rsplit('/').next(),"path":format!("/w/{shown}"),"shown":shown,
        "image":false,"ref":null,"remote":true,
        "project":worktree.map(|_| "Alera"),"worktree":worktree})
}

fn link(text: &str, line: Option<u64>, near: bool, files: &[Value]) -> Value {
    json!({"text":text,"line":line,"near":near,"more":false,"files":files})
}

fn links(names: &[&str]) -> FileLinks {
    let near = |name: &&str| link(name, None, true, &[file("lib/main.dart", Some("main"))]);
    read_file_links(&json!(names.iter().map(near).collect::<Vec<_>>()))
}

fn found<'a>(text: &'a str, names: &[&str]) -> Vec<&'a str> {
    let found = links_in_text(text, &links(names));
    found.into_iter().map(|(words, _)| &text[words]).collect()
}

fn line(source: &str, names: &[&str]) -> Inline {
    let mut blocks = parse(source);
    link_files(&mut blocks, &links(names));
    match blocks.swap_remove(0) {
        Block::Text { inline, .. } => inline,
        other => panic!("no text: {other:?}"),
    }
}

#[test]
fn message_file_links_are_read() {
    let mut value = json!({"sequence":1,"id":"m","author":"bot","text":"main.dart:120"});
    assert!(RoomMessage::read(&value).unwrap().file_links.is_empty());
    value["fileLinks"] = json!([
        link("main.dart:120", Some(120), true, &[file("lib/main.dart", Some("main"))]),
        link("/etc/hosts", None, true, &[file("/etc/hosts", None)]),
        link("nothing.rs", None, true, &[]),
        {"text":"broken"},
    ]);
    let message = RoomMessage::read(&value).unwrap();
    let [main, hosts] = message.file_links.as_slice() else {
        panic!("{:?}", message.file_links);
    };
    assert_eq!((main.line, main.more), (Some(120), false));
    let main = &main.files[0];
    assert_eq!(
        (main.shown.as_str(), main.place.as_str()),
        ("lib/main.dart", "Alera › main")
    );
    assert_eq!((hosts.line, hosts.files[0].place.as_str()), (None, ""));
}

#[test]
fn message_file_links_open_only_what_is_certain() {
    let one = file("lib/main.dart", Some("main"));
    let read = |value: Value| read_file_links(&json!([value])).remove(0);
    let opens = |value: Value| read(value).only().is_some();
    assert!(opens(link("main.dart", None, true, &[one.clone()])));
    assert!(!opens(link(
        "main.dart",
        None,
        true,
        &[one.clone(), one.clone()]
    )));
    assert!(
        !opens(link("main.dart", None, false, &[one.clone()])),
        "found elsewhere"
    );
    let mut more = link("main.dart", None, true, &[one]);
    more["more"] = json!(true);
    assert!(!opens(more));
}

#[test]
fn message_file_links_are_whole_names() {
    let names = ["main.dart", "main.dart:120"];
    assert_eq!(
        found("see main.dart:120, main.dart.", &names),
        ["main.dart:120", "main.dart"]
    );
    assert_eq!(found("請看main.dart的內容", &names), ["main.dart"]);
    for other in [
        "my_main.dart",
        "xmain.dart",
        "-main.dart",
        "lib/main.dart",
        "a\\main.dart",
        ".main.dart",
        "main.dart2",
        "main.dart_x",
        "main.dart-x",
    ] {
        assert!(found(other, &names).is_empty(), "{other}");
    }
    assert_eq!(
        found("lib/main.dart", &["main.dart", "lib/main.dart"]),
        ["lib/main.dart"]
    );
}

#[test]
fn message_file_links_stay_out_of_code_blocks() {
    let text = "main.dart\n```sh\ncat main.dart\n```\nmain.dart\n~~~\nmain.dart";
    let places = links_in_text(text, &links(&["main.dart"]));
    let places = places
        .into_iter()
        .map(|(words, _)| words.start)
        .collect::<Vec<_>>();
    assert_eq!(places, [0, 34]);
    let mut blocks = parse("```\nmain.dart\n```");
    let before = blocks.clone();
    link_files(&mut blocks, &links(&["main.dart"]));
    assert_eq!(blocks, before);
}

#[test]
fn message_file_links_keep_the_look_of_the_words() {
    let shown = line("**see main.dart now** and `main.dart`", &["main.dart"]);
    let looks = shown
        .spans
        .iter()
        .map(|(words, look)| (&shown.text[words.clone()], look.bold, look.code, look.link));
    assert_eq!(
        looks.collect::<Vec<_>>(),
        [
            ("see ", true, false, false),
            ("main.dart", true, false, true),
            (" now", true, false, false),
            ("main.dart", false, true, true),
        ]
    );
    let mixed = line("lib/**main**.dart", &["lib/main.dart"]);
    assert!(mixed.spans.iter().all(|(_, look)| look.link));
    assert_eq!(mixed.spans.len(), 3);
}

#[test]
fn message_file_links_and_links_to_messages_share_a_line() {
    let source = "[](alera-message:a) [main.dart](alera-message:b) then [main.dart](lib/x)";
    let shown = cited_line(&line(source, &["main.dart"]), str::to_owned);
    assert_eq!(shown.text, "Message main.dart then main.dart (lib/x)");
    assert_eq!(shown.links.len(), 2);
    let files = shown
        .files
        .iter()
        .map(|(words, _)| words.clone())
        .collect::<Vec<_>>();
    assert_eq!(files, [23..32]);
}
