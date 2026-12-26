use super::*;

fn page(sequences: std::ops::RangeInclusive<i64>, more: bool) -> RoomPage {
    let messages = sequences
        .map(|n| {
            json!({"sequence":n,"id":format!("m{n}"),"projectId":"p","author":"worker",
                "authorName":"Codex","text":"x","event":"reported","assignmentId":"a"})
        })
        .collect::<Vec<_>>();
    RoomPage::read(&json!({"messages":messages,"hasMore":more,
        "assignments":[{"id":"a","state":"reported","projectId":"p","workspaceId":"w","workspaceName":"main",
            "canBeTold":true}],
        "chats":[{"projectId":"p","botId":"b","chatId":"c"}]}))
    .unwrap()
}

#[test]
fn management_rooms_keep_older_messages_when_the_newest_are_read_again() {
    let mut shown = page(11..=20, true);
    shown.add_older(page(1..=10, false));
    shown.renew(page(13..=22, true));
    let sequences: Vec<_> = shown.messages.iter().map(|m| m.sequence).collect();
    assert_eq!(sequences, (1..=22).collect::<Vec<_>>());
    assert!(!shown.has_more);
    let newest = |n| shown.is_newest_of_worker(shown.message(n).unwrap());
    assert!(newest("m22") && !newest("m21"));
    assert_eq!(shown.worktrees("p"), [("w".into(), "main".into())]);
    assert!(shown.worktrees("q").is_empty());
    assert_eq!(shown.chat_of("", "b").map(String::as_str), Some("c"));
    assert_eq!(shown.reachable, ["a"]);
}

#[test]
fn management_rooms_lay_out_only_what_changed() {
    assert_eq!(changed_rows(&[1, 2, 3], &[1, 2, 3]), (3..3, 0));
    assert_eq!(changed_rows(&[1, 2], &[1, 2, 3]), (2..2, 1));
    assert_eq!(changed_rows(&[3, 4], &[1, 2, 3, 4]), (0..0, 2));
    assert_eq!(changed_rows(&[1, 2, 3], &[1, 9, 3]), (1..2, 1));
    assert_eq!(changed_rows(&[1, 1], &[1]), (1..2, 0));
    assert_eq!(changed_rows(&[], &[1]), (0..0, 1));
}

#[test]
fn management_rooms_repeat_only_the_same_message() {
    let draft = |id: &str, text: &str| RoomDraft {
        id: id.into(),
        project_id: "p".into(),
        workspace_id: None,
        text: text.into(),
        reply_to: None,
        target: Some(RoomTarget {
            bot: false,
            id: "a".into(),
            name: "Codex".into(),
        }),
        start_in: None,
        note: false,
    };
    let unsent = draft("1", "Go");
    assert_eq!(draft("2", "Go").repeats(Some(&unsent)).id, "1");
    assert_eq!(draft("2", "Stop").repeats(Some(&unsent)).id, "2");
    assert_eq!(
        unsent.request(),
        json!({"messageId":"1","projectId":"p","text":"Go",
            "target":{"kind":"assignment","id":"a"}})
    );
    let start = RoomDraft {
        start_in: Some("w".into()),
        ..draft("2", "Go")
    };
    assert_eq!(start.clone().repeats(Some(&unsent)).id, "2");
    assert_eq!(start.method(), "startRoomWorker");
    assert_eq!(
        start.request(),
        json!({"messageId":"2","projectId":"p","text":"Go","workspaceId":"w","profileId":"a"})
    );
}

#[test]
fn management_rooms_say_only_when_a_message_is_a_note() {
    let message = RoomDraft {
        id: "1".into(),
        project_id: "p".into(),
        workspace_id: None,
        text: "Go".into(),
        reply_to: None,
        target: None,
        start_in: None,
        note: false,
    };
    assert_eq!(
        message.request(),
        json!({"messageId":"1","projectId":"p","text":"Go"})
    );
    let note = RoomDraft {
        id: "2".into(),
        note: true,
        ..message.clone()
    };
    assert_eq!(
        note.request(),
        json!({"messageId":"2","projectId":"p","text":"Go","note":true})
    );
    // Another meaning is another message.
    assert_eq!(note.repeats(Some(&message)).id, "2");
}

#[test]
fn management_rooms_know_the_lead_and_whether_it_can_be_set() {
    let state = |mut room: Value| {
        room["workers"] = json!([]);
        RoomState::read(&json!({"rooms":[],"room":room})).unwrap()
    };
    let older = state(json!({"leadBotId":"b"}));
    assert!(!older.can_set_lead && older.lead.is_none());
    assert_eq!(older.lead_bot.as_deref(), Some("b"));
    let none = state(json!({"leadBotId":null,"lead":null}));
    assert!(none.can_set_lead && none.lead.is_none());
    let full = state(json!({"leadBotId":"b","lead":{"id":"b","name":"Lead",
        "instructions":"Plan first.","provider":"codex","asksFirst":true,"archived":false,
        "chatId":"c","models":{"codex":"gpt","claude":"opus"},"choosesModel":true,
        "modelName":"GPT","effortName":"High"}}));
    let lead = full.lead.unwrap();
    assert!(full.can_set_lead && lead.asks_first && !lead.archived);
    assert_eq!(lead.chat.as_deref(), Some("c"));
    assert_eq!(lead.provider.as_deref(), Some("codex"));
    assert_eq!(lead.models["claude"], "opus");
    assert!(lead.chooses_model);
    assert_eq!(lead.model_name.as_deref(), Some("GPT"));
    assert_eq!(lead.effort_name.as_deref(), Some("High"));
    // Before its chat exists, and without a chosen Agent.
    let bare = state(json!({"lead":{"id":"b","name":"Lead","instructions":"",
        "provider":null,"asksFirst":false,"archived":true}}));
    let bare = bare.lead.unwrap();
    assert!(bare.archived && bare.chat.is_none() && bare.models.is_empty());
    assert!(bare.provider.is_none() && bare.instructions.is_empty());
    assert!(!bare.chooses_model && bare.model_name.is_none());
}

#[test]
fn management_rooms_choose_a_worktree_only_when_one_is_free() {
    let start = |busy: bool| {
        RoomStart::read(&json!({"agents":[{"id":"c","name":"Codex"}],
            "workspaces":[{"id":"a","name":"main","projectId":"p","busy":busy},
                {"id":"b","name":"fix","projectId":"q","busy":false}]}))
    };
    assert_eq!(start(true).only_choice("", None).as_deref(), Some("b"));
    assert_eq!(start(true).only_choice("", Some("a")).as_deref(), Some("b"));
    assert_eq!(start(false).only_choice("", None), None);
    assert_eq!(start(false).only_choice("q", None).as_deref(), Some("b"));
    assert_eq!(
        start(false).only_choice("", Some("a")).as_deref(),
        Some("a")
    );
    assert_eq!(RoomStart::read(&Value::Null), RoomStart::default());
}
