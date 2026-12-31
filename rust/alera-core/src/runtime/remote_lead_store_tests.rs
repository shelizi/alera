use super::super::bot_assignment_store_tests::{id, store};
use super::*;
use crate::runtime::{NewRemoteRoomWork, RoomTarget, RoomTargetKind, BOT_ASSIGNMENT_LIMIT};

const TARGET: &str = r#"["account","studio","key"]"#;

fn lead() -> RemoteLead {
    RemoteLead {
        bot_id: id(1),
        chat_id: id(11),
        bot_name: "Bot 1".into(),
        background: Some("Keep it small.".into()),
    }
}

async fn begin(store: &RuntimeStore, name: &str, lead: Option<RemoteLead>) -> Result<RoomMessage> {
    let origin = if lead.is_some() { "lead" } else { "user" };
    let new = NewRemoteRoomWork {
        message_id: name.into(),
        target: TARGET.into(),
        runtime_id: "studio".into(),
        project_id: "p".into(),
        host_name: "Studio".into(),
        project_name: "website".into(),
        workspace_name: "main".into(),
        profile_name: "Codex".into(),
        agent_type: "codex".into(),
        text: "Fix the page".into(),
        body: json!({"commandId":name,"origin":origin}).to_string(),
        lead,
    };
    Ok(store.begin_remote_room_work(&new, Utc::now()).await?.0)
}

fn event(seq: i64, state: &str) -> Value {
    json!({"seq":seq,"state":state,"report":null,"truncated":false,"at":"2026-12-30T10:00:00Z","age":0})
}

fn about(seq: i64, state: &str, kind: &str, detail: Value) -> Value {
    let mut event = event(seq, state);
    event["kind"] = json!(kind);
    event["detail"] = detail;
    event
}

async fn save(store: &RuntimeStore, work: &str, events: &[Value]) {
    let after = events[0]["seq"].as_i64().unwrap() - 1;
    store
        .save_remote_events(TARGET, work, after, events)
        .await
        .unwrap();
}

async fn told(store: &RuntimeStore) -> Vec<String> {
    let all = store.queued_bot_reminders().await.unwrap();
    all.into_iter().map(|item| item.body).collect()
}

fn message(name: &str, work: &str) -> NewRemoteMessage {
    NewRemoteMessage {
        command: work.into(),
        lead: None,
        body: json!({"text":"Make it blue"}),
        message: NewRoomMessage {
            id: name.into(),
            text: "Make it blue".into(),
            target: Some(RoomTarget {
                kind: RoomTargetKind::Assignment,
                id: work.into(),
                name: "Codex".into(),
            }),
            ..Default::default()
        },
        files: Vec::new(),
    }
}

async fn delivery(store: &RuntimeStore, id: &str) -> Option<RoomDelivery> {
    store.room_message(id).await.unwrap().unwrap().delivery
}

#[tokio::test]
async fn the_lead_is_told_once_after_someone_there_took_over() {
    let (_dir, store) = store().await;
    let shown = begin(&store, "a", Some(lead())).await.unwrap();
    assert_eq!(shown.author_name, "Bot 1");
    save(&store, "a", &[event(1, "preparing"), event(2, "running")]).await;
    assert!(!store.tell_remote_lead("a", Utc::now()).await.unwrap());

    let mut away = about(3, "running", "control", json!({"owner":"hostUser"}));
    away["age"] = json!(3600);
    save(&store, "a", &[away, event(4, "reported")]).await;
    assert!(!store.tell_remote_lead("a", Utc::now()).await.unwrap());
    let work = store.remote_room_work("a").await.unwrap().unwrap();
    assert_eq!(work.owner, Some(PeerOwner::HostUser));
    assert_eq!(work.background.as_deref(), Some("Keep it small."));

    let mut report = event(6, "reported");
    report["report"] = json!("All blue");
    let back = about(7, "reported", "control", json!({"owner":"remoteLead"}));
    save(&store, "a", &[event(5, "running"), report, back]).await;
    assert_eq!(store.untold_remote_work().await.unwrap(), ["a"]);
    assert!(store.tell_remote_lead("a", Utc::now()).await.unwrap());
    assert!(!store.tell_remote_lead("a", Utc::now()).await.unwrap());
    let all = told(&store).await;
    assert_eq!(all.len(), 1);
    assert!(all[0].contains("handed back") && all[0].contains("All blue"));

    // Accepted elsewhere before the Bot read it.
    let mut end = event(8, "accepted");
    end["detail"] = json!({"by":"hostUser"});
    save(&store, "a", &[end]).await;
    store.tell_remote_lead("a", Utc::now()).await.unwrap();
    assert!(told(&store).await.is_empty());
    let work = store.remote_room_work("a").await.unwrap().unwrap();
    assert_eq!(work.accepted_by, Some(PeerOwner::HostUser));
    let page: Vec<String> =
        sqlx::query_scalar("SELECT id FROM roomMessages WHERE assignmentId='a'")
            .fetch_all(store.pool())
            .await
            .unwrap();
    let page: Vec<&str> = page.iter().map(String::as_str).collect();
    let times = store.remote_times(&page).await.unwrap();
    assert_eq!(times.values().filter(|(_, away)| *away).count(), 1);
}

#[tokio::test]
async fn work_there_holds_a_place_of_the_bot() {
    let (_dir, store) = store().await;
    for n in 0..4 {
        begin(&store, &format!("w{n}"), Some(lead())).await.unwrap();
    }
    let error = begin(&store, "one-more", Some(lead())).await.unwrap_err();
    assert_eq!(error.to_string(), BOT_ASSIGNMENT_LIMIT);
    // Work of the user holds none.
    begin(&store, "mine", None).await.unwrap();
    save(&store, "w0", &[event(1, "stopped")]).await;
    begin(&store, "one-more", Some(lead())).await.unwrap();
}

#[tokio::test]
async fn a_message_waits_ten_minutes_and_goes_again_under_its_id() {
    let (_dir, store) = store().await;
    begin(&store, "a", None).await.unwrap();
    save(&store, "a", &[event(1, "running")]).await;
    let now = Utc::now();
    for name in ["m1", "m2"] {
        let added = store
            .add_remote_message(message(name, "a"), None, now)
            .await;
        assert!(added.unwrap().1);
    }
    let again = store
        .add_remote_message(message("m1", "a"), None, now)
        .await;
    assert!(!again.unwrap().1);
    assert_eq!(store.begin_remote_message("m1").await.unwrap(), Some(0));
    // A restart keeps it on its way, because the ID prevents a second one.
    store.settle_interrupted_room_messages().await.unwrap();
    assert_eq!(delivery(&store, "m1").await, Some(RoomDelivery::Sending));

    let before = now + Duration::minutes(9);
    assert!(store
        .expire_remote_messages(before)
        .await
        .unwrap()
        .is_empty());
    let late = now + Duration::minutes(11);
    assert_eq!(store.expire_remote_messages(late).await.unwrap().len(), 2);
    assert_eq!(delivery(&store, "m1").await, Some(RoomDelivery::Uncertain));
    assert_eq!(delivery(&store, "m2").await, Some(RoomDelivery::Failed));

    assert!(store.retry_remote_message("m1", late).await.unwrap());
    let waiting = store.remote_messages_waiting(TARGET).await.unwrap();
    assert_eq!((waiting.len(), waiting[0].attempt), (1, 1));
    store.remote_message_arrived("m1").await.unwrap();
    let done = json!({"messageId":"m1","delivery":"delivered"});
    save(&store, "a", &[about(2, "running", "message", done)]).await;
    assert_eq!(delivery(&store, "m1").await, Some(RoomDelivery::Delivered));
}

#[tokio::test]
async fn a_message_does_not_outlive_the_work() {
    let (_dir, store) = store().await;
    begin(&store, "a", None).await.unwrap();
    save(&store, "a", &[event(1, "running")]).await;
    store
        .add_remote_message(message("m1", "a"), None, Utc::now())
        .await
        .unwrap();
    store
        .add_remote_message(message("m2", "a"), None, Utc::now())
        .await
        .unwrap();
    assert!(store.begin_remote_message("m2").await.unwrap().is_some());
    save(&store, "a", &[event(2, "stopped")]).await;
    assert_eq!(delivery(&store, "m1").await, Some(RoomDelivery::Failed));
    assert_eq!(store.begin_remote_message("m1").await.unwrap(), None);
    // It may have been read, so it does not go again by itself.
    let sent = store.room_message("m2").await.unwrap().unwrap();
    assert_eq!(sent.delivery, Some(RoomDelivery::Uncertain));
    assert_eq!(sent.problem, None);
    assert_eq!(store.begin_remote_message("m2").await.unwrap(), None);
}

#[tokio::test]
async fn a_question_is_shown_with_its_choices_and_closed_there() {
    let (_dir, store) = store().await;
    begin(&store, "a", None).await.unwrap();
    let items = json!([{"question":"Which color?","multiple":false,"options":[
        {"label":"Red","description":""},{"label":"Blue","description":""}]}]);
    let asked = json!({"questionId":"q","questions":items});
    save(&store, "a", &[about(1, "needsInput", "question", asked)]).await;
    let open = store.waiting_room_questions(5).await.unwrap();
    assert_eq!(open.len(), 1);
    let found = store.remote_question(&open[0].id).await.unwrap();
    assert_eq!(found, Some(("a".into(), "q".into())));
    let closed = json!({"questionId":"q"});
    save(
        &store,
        "a",
        &[about(2, "running", "questionClosed", closed)],
    )
    .await;
    assert!(store.waiting_room_questions(5).await.unwrap().is_empty());

    // What only the user there may decide comes without its words.
    let secret = json!({"questionId":"r","questions":null});
    save(&store, "a", &[about(3, "needsInput", "question", secret)]).await;
    assert!(store.waiting_room_questions(5).await.unwrap().is_empty());
}

#[tokio::test]
async fn a_message_given_up_before_it_left_needs_nothing_there() {
    let (_dir, store) = store().await;
    begin(&store, "a", None).await.unwrap();
    save(&store, "a", &[event(1, "running")]).await;
    let added = store
        .add_remote_message(message("m1", "a"), None, Utc::now())
        .await;
    added.unwrap();
    assert!(store.give_up_remote_message("m1").await.unwrap());
    assert_eq!(delivery(&store, "m1").await, Some(RoomDelivery::Cancelled));
    assert!(store.remote_withdrawals(TARGET).await.unwrap().is_empty());
    assert!(store.remote_message_targets().await.unwrap().is_empty());
    assert_eq!(store.begin_remote_message("m1").await.unwrap(), None);
    // It can be given up once only.
    assert!(!store.give_up_remote_message("m1").await.unwrap());
}

#[tokio::test]
async fn one_on_its_way_without_files_cannot_be_given_up() {
    let (_dir, store) = store().await;
    begin(&store, "a", None).await.unwrap();
    save(&store, "a", &[event(1, "running")]).await;
    let added = store
        .add_remote_message(message("m1", "a"), None, Utc::now())
        .await;
    added.unwrap();
    store.begin_remote_message("m1").await.unwrap();
    assert!(!store.give_up_remote_message("m1").await.unwrap());

    // The other computer has its start and is asked to drop it.
    store.withdraw_remote_message("m1").await.unwrap();
    assert_eq!(store.remote_withdrawals(TARGET).await.unwrap().len(), 1);
    store.remote_message_withdrawn("m1", None).await.unwrap();
    assert!(store.remote_withdrawals(TARGET).await.unwrap().is_empty());
}
