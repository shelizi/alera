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
    let newest = |n| shown.is_newest_of_worker(shown.message(n).unwrap(), &Default::default());
    assert!(newest("m22") && !newest("m21"));
    assert_eq!(shown.worktrees("p"), [("w".into(), "main".into())]);
    assert!(shown.worktrees("q").is_empty());
    assert_eq!(shown.chat_of("", "b").map(String::as_str), Some("c"));
    assert_eq!(shown.reachable, ["a"]);
    // What came in between was never read, so it has to be asked for.
    shown.renew(page(30..=40, true));
    assert_eq!(shown.messages.len(), 11);
    assert!(shown.has_more);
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
        also_to: Vec::new(),
        start_in: None,
        remote: None,
        choice: Default::default(),
        join: None,
        attachments: Vec::new(),
        undo: false,
    };
    let unsent = draft("1", "Go");
    let shown = unsent.message("now", None);
    assert!(!shown.confirmed() && shown.mine());
    assert_eq!(shown.delivery_label(), Some("Sending…"));
    let failed = unsent.message("now", Some("Gone"));
    assert_eq!(failed.delivery_label(), Some("Not Sent"));
    assert_eq!(failed.problem.as_deref(), Some("Gone"));
    let mut page = RoomPage::default();
    for sequence in [3, 1, 2, 2] {
        page.add_stored(RoomMessage {
            sequence,
            id: sequence.to_string(),
            ..shown.clone()
        });
    }
    assert!(page.messages.iter().map(|m| m.sequence).eq([1, 2, 3]));
    assert_eq!(
        unsent.request(),
        json!({"messageId":"1","projectId":"p","text":"Go",
            "target":{"kind":"assignment","id":"a"}})
    );
    let start = RoomDraft {
        also_to: Vec::new(),
        start_in: Some("w".into()),
        join: None,
        ..draft("2", "Go")
    };
    assert_eq!(start.method(), "startRoomWorker");
    assert_eq!(
        start.request(),
        json!({"messageId":"2","projectId":"p","text":"Go","workspaceId":"w","profileId":"a"})
    );
    let mut chosen = start;
    chosen.choice.model = Some("opus".into());
    assert_eq!(chosen.request()["model"], "opus");
    assert!(chosen.request().get("effort").is_none());
}

#[test]
fn management_rooms_send_and_show_files_only_when_there_are_some() {
    let file = |path: Option<&str>, id: Option<&str>| ManagementAttachment {
        name: "shot.png".into(),
        path: path.map(str::to_owned),
        id: id.map(str::to_owned),
        image: true,
    };
    let mut draft = RoomDraft {
        id: "1".into(),
        project_id: String::new(),
        workspace_id: None,
        text: String::new(),
        reply_to: None,
        target: None,
        also_to: Vec::new(),
        start_in: None,
        remote: None,
        choice: Default::default(),
        join: None,
        attachments: Vec::new(),
        undo: false,
    };
    assert!(draft.request().get("attachments").is_none());
    draft.attachments = vec![file(Some("C:/shot.png"), None), file(None, Some("u"))];
    assert_eq!(
        draft.request()["attachments"],
        json!([{"path":"C:/shot.png"},{"id":"u"}])
    );
    assert_eq!(draft.message("now", None).attachments, draft.attachments);
    let stored = RoomMessage::read(&json!({"sequence":1,"id":"1","author":"user","text":"",
        "attachments":[{"id":"u","name":"shot.png","path":"C:/shot.png","image":true}]}))
    .unwrap();
    assert_eq!(stored.attachments, [file(Some("C:/shot.png"), Some("u"))]);
    let room = |more: Value| {
        let mut room = json!({"workers":[]});
        room["features"] = more;
        RoomState::read(&json!({"room":room})).unwrap()
    };
    assert!(room(json!(["attachments"])).can("attachments"));
    assert!(!room(Value::Null).can("attachments"));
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
fn management_rooms_read_todo_titles_and_preserve_legacy_details() {
    let state = RoomState::read(&json!({"room":{"workers":[],"todos":[
        {"id":"old","content":"Check the build\nKeep the full original note","status":"pending"},
        {"id":"new","title":"Review result","details":"Check the summary",
            "content":"Review result\nCheck the summary","status":"inProgress"}
    ]}}))
    .unwrap();
    assert_eq!(state.todos.len(), 2);
    assert_eq!(state.todos[0].title, "Check the build");
    assert_eq!(
        state.todos[0].details,
        "Check the build\nKeep the full original note"
    );
    assert_eq!(
        state.todos[0].content,
        "Check the build\nKeep the full original note"
    );
    assert_eq!(state.todos[1].title, "Review result");
    assert_eq!(state.todos[1].details, "Check the summary");
    assert_eq!(state.todos[1].tray_status(), "in_progress");
}

#[test]
fn management_rooms_read_a_frozen_bot_creation_preview_without_guessing_old_questions() {
    let preview = json!({"items":[{"question":"Create Helper?","multiple":false,
        "options":[{"label":"Agree","description":""},{"label":"Don't","description":""}]}],
        "answers":null,"open":true,"confirm":{"affects":"Model: model-two",
        "botCreation":{"botId":"b","homeSessionId":"c","name":"Helper",
        "purpose":"Review changes","avatar":"review","provider":"codex",
        "model":"model-two","effort":"high"}}});
    let asked = RoomQuestions::read(&preview).unwrap();
    let bot = asked.bot_creation.unwrap();
    assert_eq!(
        (&bot.name, &bot.purpose, &bot.avatar, &bot.provider),
        (
            &"Helper".to_owned(),
            &"Review changes".to_owned(),
            &"review".to_owned(),
            &"codex".to_owned()
        )
    );
    assert_eq!(bot.model.as_deref(), Some("model-two"));
    assert_eq!(bot.effort.as_deref(), Some("high"));

    let older = json!({"items":preview["items"],"answers":null,"open":true,
        "confirm":{"affects":"Model: model-two"}});
    assert!(RoomQuestions::read(&older).unwrap().bot_creation.is_none());
}

#[test]
fn management_rooms_distinguish_card_answers_from_replies() {
    let items = json!([{"question":"Which?","multiple":false,"options":[
        {"label":"Agree","description":""},{"label":"No","description":""}
    ]}]);
    let card = RoomQuestions::read(&json!({"items":items.clone(),"answers":[[0]],
        "open":false,"answeredBy":{"id":"card-answer"}}))
    .unwrap();
    assert_eq!(card.card_answer_id(), Some("card-answer"));
    assert!(!card.has_typed_words());
    let typed = RoomQuestions::read(&json!({"items":items.clone(),"answers":[[]],
        "own":["Keep the local file."],"open":false,"answeredBy":{"id":"card-answer"}}))
    .unwrap();
    assert!(typed.has_typed_words());
    assert_eq!(card.answered_by.as_ref().unwrap().text, None);

    let reply = RoomQuestions::read(&json!({"items":items,"answers":null,
        "open":false,"answeredBy":{"id":"outside-reply","text":"Agree, and more."}}))
    .unwrap();
    assert_eq!(reply.card_answer_id(), None);
    assert_eq!(
        reply.answered_by.as_ref().unwrap().text.as_deref(),
        Some("Agree, and more.")
    );
}

#[test]
fn management_rooms_name_the_computer_with_newer_lead_settings() {
    let news = |value: Value| {
        let state = json!({"rooms":[],"room":{"workers":[],"settingsNews":value}});
        RoomState::read(&state).unwrap().settings_news
    };
    assert_eq!(
        news(json!({"revision":4,"deviceName":"Laptop"})).as_deref(),
        Some("Laptop")
    );
    assert!(news(Value::Null).is_none());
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

#[test]
fn management_rooms_read_what_a_work_changed() {
    let report = |changes: Value| {
        RoomMessage::read(
            &json!({"sequence":1,"id":"1","author":"worker","text":"Done",
            "event":"reported","assignmentId":"a","changes":changes}),
        )
        .unwrap()
        .changes
    };
    let found = report(
        json!({"files":[{"path":"src/a.rs","added":3,"removed":1},{}],
        "more":2,"shared":true}),
    );
    let found = found.unwrap();
    assert_eq!(found.files.len(), 1);
    assert_eq!(
        (found.files[0].added, found.more, found.shared),
        (3, 2, true)
    );
    assert!(report(Value::Null).is_none());
    assert!(report(json!({"files":[],"more":0,"shared":false})).is_none());
}

#[test]
fn management_rooms_keep_the_name_a_work_had() {
    let report = |more: Value| {
        let mut message = json!({"sequence":1,"id":"1","author":"worker","text":"Done",
            "event":"reported","assignmentId":"a"});
        message["workTitle"] = more;
        RoomMessage::read(&message).unwrap().work_title
    };
    assert_eq!(report(json!("Fix CI")).as_deref(), Some("Fix CI"));
    assert_eq!(report(Value::Null), None);
}

#[test]
fn management_rooms_know_every_message_an_answer_belongs_to() {
    let message = RoomMessage::read(&json!({"sequence":3,"id":"3","author":"bot","text":"Yes",
        "replyTo":"2","quote":{"authorName":"You","text":"Which name?"},
        "alsoAnswers":[{"messageId":"1","authorName":"You","text":"Which port?"},{"text":"x"}]}))
    .unwrap();
    let also = ("1".to_owned(), "You".to_owned(), "Which port?".to_owned());
    assert_eq!(message.also_answers, [also]);
}

#[test]
fn management_rooms_know_what_a_bot_tells_an_agent() {
    let told = |more: Value| {
        let mut message = json!({"sequence":1,"id":"1","author":"bot","text":"Go on",
            "target":{"kind":"assignment","id":"a","name":"Codex"}});
        for (key, value) in more.as_object().unwrap() {
            message[key] = value.clone();
        }
        RoomMessage::read(&message).unwrap().tells_agent()
    };
    assert!(told(json!({})));
    assert!(told(json!({"delivery":"failed","problem":"Gone"})));
    assert!(!told(json!({"author":"user"})));
    assert!(!told(json!({"target":null})));
    assert!(!told(json!({"event":"running"})));
    assert!(!told(json!({"question":{"open":true,"items":[]}})));
}

#[test]
fn management_rooms_know_what_can_still_be_undone_or_taken_back() {
    let read = |more: Value| {
        let mut message = json!({"sequence":1,"id":"m","author":"user","text":"Go"});
        for (key, value) in more.as_object().unwrap() {
            message[key] = value.clone();
        }
        RoomMessage::read(&message).unwrap()
    };
    let held = read(json!({"delivery":"queued","heldUntil":"2026-12-28T10:00:03Z"}));
    assert!(held.held && !held.can_take_back());
    assert_eq!(held.delivery_label(), Some("Sending…"));
    assert!(read(json!({"delivery":"delivered","heldUntil":null})).can_take_back());
    for state in ["queued", "sending", "failed", "cancelled"] {
        assert!(!read(json!({"delivery":state})).can_take_back(), "{state}");
    }
    let asked = read(json!({"delivery":"answered","recall":"delivered"}));
    assert_eq!(asked.taken_back, Some(TakenBack::Delivered));
    assert!(!asked.can_take_back());
    let mut other = read(json!({"delivery":"delivered"}));
    other.author = RoomAuthor::Bot;
    assert!(!other.can_take_back());
}

#[test]
fn management_rooms_ask_to_wait_only_for_messages() {
    let mut draft = RoomDraft {
        id: "1".into(),
        project_id: "p".into(),
        workspace_id: None,
        text: "Go".into(),
        reply_to: None,
        target: Some(RoomTarget {
            bot: true,
            id: "b".into(),
            name: "Scout".into(),
        }),
        also_to: Vec::new(),
        start_in: None,
        remote: None,
        choice: Default::default(),
        join: None,
        attachments: Vec::new(),
        undo: true,
    };
    assert_eq!(draft.request()["undo"], true);
    draft.start_in = Some("w".into());
    assert!(draft.request().get("undo").is_none());
}

#[test]
fn management_rooms_know_each_bot_a_message_was_for() {
    let bot = |id: &str, more: Value| {
        let mut target = json!({"kind":"bot","id":id,"name":id});
        for (key, value) in more.as_object().unwrap() {
            target[key] = value.clone();
        }
        target
    };
    let read = |delivery: &str, one: Value, two: Value| {
        RoomMessage::read(&json!({"sequence":1,"id":"m","author":"user","text":"Go",
            "target":bot("a", json!({})),"delivery":delivery,
            "targets":[bot("a", one),bot("b", two)]}))
        .unwrap()
    };
    let queued = json!({"delivery":"queued"});
    let answered = json!({"delivery":"answered"});
    let same = read("queued", queued.clone(), queued.clone());
    assert!(!same.is_apart() && !same.can_take_back());
    let apart = read("queued", queued, answered.clone());
    assert!(apart.is_apart() && apart.is_any(&["queued"]) && apart.can_take_back());
    assert_eq!(apart.sent()[1].delivery_label(), "Answered");
    let asked = json!({"delivery":"answered","recall":"requested"});
    assert!(!read("answered", answered, asked).can_take_back());
}

#[test]
fn management_rooms_read_dispatch_order_when_present() {
    let read = |extra: Value| {
        let mut room = json!({"workers":[]});
        for (key, value) in extra.as_object().unwrap() {
            room[key] = value.clone();
        }
        RoomState::read(&json!({"room": room})).unwrap()
    };
    assert!(read(json!({})).dispatch_order.is_none());
    let state = read(json!({
        "features": ["dispatchOrder","leadOrder"],
        "leadOrder": [{"agent":"codex","model":"gpt-5","effort":"high"}],
        "dispatchOrder": [
            {"agent": "claude", "model": "sonnet", "effort": "high"},
            {"agent": "codex"}
        ]
    }));
    assert!(state.can("dispatchOrder"));
    assert!(state.can("leadOrder"));
    assert_eq!(state.lead_order.unwrap()[0].agent, "codex");
    let order = state.dispatch_order.unwrap();
    assert_eq!(order.len(), 2);
    assert_eq!(order[0].agent, "claude");
    assert_eq!(order[0].model.as_deref(), Some("sonnet"));
    assert_eq!(order[0].effort.as_deref(), Some("high"));
    assert_eq!(order[1].agent, "codex");
    assert_eq!(order[1].model, None);
}

#[test]
fn management_rooms_reads_host_model_detection_choices() {
    let models = AgentModels::read(&json!({
        "models": [{"id":"gpt-5","name":"GPT 5","efforts":["low"]}],
        "complete": false,
        "choosesModel": true,
        "efforts": ["low", "high"],
        "problem": "some models were unavailable"
    }))
    .unwrap();
    assert!(models.chooses_model);
    assert!(!models.complete);
    assert_eq!(models.efforts, vec!["low".to_owned(), "high".to_owned()]);
    assert_eq!(
        models.problem.as_deref(),
        Some("some models were unavailable")
    );
    assert_eq!(models.models[0].id, "gpt-5");
    assert_eq!(models.models[0].efforts.as_ref().unwrap()[0], "low");
}

#[test]
fn management_rooms_start_remote_work_with_the_same_message_id_on_retry() {
    use crate::management_center::ManagementAttachment;
    use crate::management_remote_work::RemoteRoomStart;
    let draft = RoomDraft {
        id: "message-1".into(),
        project_id: "peer:studio:app".into(),
        workspace_id: None,
        text: "Fix the app".into(),
        reply_to: None,
        target: None,
        also_to: Vec::new(),
        start_in: None,
        remote: Some(RemoteRoomStart {
            runtime_id: "studio".into(),
            project_id: "app".into(),
            workspace_id: "main".into(),
            profile_id: "codex".into(),
        }),
        choice: Default::default(),
        join: None,
        attachments: vec![
            ManagementAttachment {
                name: "notes.txt".into(),
                path: Some("C:/work/notes.txt".into()),
                id: None,
                image: false,
            },
            ManagementAttachment {
                name: "Pasted Picture 1.png".into(),
                path: None,
                id: Some("picture-upload".into()),
                image: true,
            },
        ],
        undo: true,
    };
    assert_eq!(draft.method(), "startRemoteRoomWorker");
    assert_eq!(
        draft.request(),
        json!({
            "messageId":"message-1","runtimeId":"studio","projectId":"app",
            "workspaceId":"main","profileId":"codex","text":"Fix the app",
            "attachments":[{"path":"C:/work/notes.txt"},{"id":"picture-upload"}]
        })
    );
    let retry = draft.clone().request();
    assert_eq!(retry["messageId"], "message-1");
    assert_eq!(retry["attachments"], draft.request()["attachments"]);
    assert!(draft.request().get("undo").is_none());
    let message = draft.message("now", None);
    assert_eq!(message.project_id, "peer:studio:app");
    assert_eq!(message.workspace_id.as_deref(), Some("main"));
}

#[test]
fn management_rooms_read_remote_peers_and_scoped_project_ids() {
    let state = RoomState::read(&json!({"room":{
        "workers":[],
        "changesAnnounced":true,
        "peers":[{"runtimeId":"studio","name":"Studio"}],
        "remoteProjects":[{"projectId":"peer:studio:app","runtimeId":"studio",
            "hostName":"Studio","name":"Website"}]
    }})).unwrap();
    assert!(state.changes_announced);
    assert_eq!(state.peers.len(), 1);
    assert_eq!(state.peers[0].runtime_id, "studio");
    assert_eq!(state.remote_rooms[0].project_id, "peer:studio:app");
    assert_eq!(state.remote_rooms[0].host_name, "Studio");
    let older = RoomState::read(&json!({"room":{"workers":[]}})).unwrap();
    assert!(!older.changes_announced && older.peers.is_empty() && older.remote_rooms.is_empty());
}

#[test]
fn management_rooms_reads_inbound_remote_message_source() {
    let message = RoomMessage::read(&json!({
        "sequence":1,"id":"remote-message","author":"user",
        "from":"Studio"
    })).unwrap();
    assert_eq!(message.from.as_deref(), Some("Studio"));
}

#[test]
fn management_rooms_reads_a_conversation_handed_over() {
    let mut value = json!({"sequence":1,"id":"m","author":"bot","authorName":"Slow start",
        "text":"plain","handoff":{"managementSessionId":"chat","title":"Slow start",
        "provider":"claude","botName":null,"projectName":"App","workspaceName":null,
        "userWords":["Why?","Give it to the lead"],"summary":"The disk"}});
    let handoff = RoomMessage::read(&value).unwrap().handoff.unwrap();
    assert_eq!(handoff.chat_id, "chat");
    assert_eq!(handoff.user_words, ["Why?", "Give it to the lead"]);
    assert_eq!(handoff.project_name.as_deref(), Some("App"));
    assert_eq!(handoff.workspace_name, None);
    value["handoff"]["title"] = json!(null);
    // The text says the same.
    assert_eq!(RoomMessage::read(&value).unwrap().handoff, None);
}

#[test]
fn management_rooms_reads_the_details_of_a_question() {
    let mut value = json!({"sequence":1,"id":"m","author":"bot","text":"plain",
        "question":{"open":true,"answers":null,"details":"It is slow.","items":[
            {"question":"Go on?","multiple":false,"options":[{"label":"Yes"},{"label":"No"}]}]}});
    let details = |value: &serde_json::Value| {
        let question = RoomMessage::read(value).unwrap().question.unwrap();
        question.details
    };
    assert_eq!(details(&value).as_deref(), Some("It is slow."));
    value["question"].as_object_mut().unwrap().remove("details");
    assert_eq!(details(&value), None);
}
