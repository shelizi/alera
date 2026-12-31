use super::super::bot_assignment_store_tests::{id, start, store};
use super::*;
use crate::runtime::{BotAssignmentAccepter, BotAssignmentEvent as Event, NewBotAssignment};
use chrono::Duration;

const SOURCE: &str = r#"["account","mini","key"]"#;

/// Work another computer gave out, with its Agent running.
async fn begin(store: &RuntimeStore, n: u32, origin: Option<&str>) -> String {
    let work = id(1000 + n);
    let mut body = json!({"commandId":id(n),"background":"The user wants it small."});
    if let Some(origin) = origin {
        body["origin"] = json!(origin);
    }
    let body = body.to_string();
    let new = NewBotAssignment {
        id: work.clone(),
        bot_id: USER_ASSIGNMENTS.into(),
        chat_id: String::new(),
        title: None,
        task: "Fix the page".into(),
        project_id: String::new(),
        workspace_id: String::new(),
        workspace_instance_id: String::new(),
        workspace_name: String::new(),
        profile_id: "worker".into(),
        profile_name: "Codex".into(),
        agent_type: "codex".into(),
    };
    let message = NewRoomMessage {
        id: id(2000 + n),
        text: "Fix the page".into(),
        ..Default::default()
    };
    store
        .create_scoped_assignment(new, message, start(), Some((SOURCE, &id(n), &body)))
        .await
        .unwrap()
        .unwrap();
    let begun = Event::Started {
        tab_id: "tab".into(),
        session_id: "session".into(),
        session_instance: 1,
    };
    store
        .advance_bot_assignment(&work, begun, start())
        .await
        .unwrap();
    work
}

async fn say(store: &RuntimeStore, work: &str, n: u32, by: PeerActor, attempt: i64) -> bool {
    let room = id(3000 + n);
    let message = PeerMessage {
        source: SOURCE.into(),
        message: id(4000 + n),
        room: room.clone(),
        assignment: work.into(),
        by,
        body: format!("words {n}"),
        attempt,
    };
    let new = NewPeerMessage {
        message,
        text: "Make it blue",
        files: &[],
        answers: false,
    };
    let shown = NewRoomMessage {
        id: room,
        text: "Make it blue".into(),
        ..Default::default()
    };
    store
        .add_peer_message(&new, shown, start())
        .await
        .unwrap()
        .1
}

async fn events(store: &RuntimeStore, work: &str) -> Vec<Value> {
    let (mut all, mut after) = (Vec::new(), 0);
    loop {
        let page = store.peer_events(work, after).await.unwrap();
        let page = page["events"].as_array().unwrap().clone();
        let Some(last) = page.last() else { return all };
        after = last["seq"].as_i64().unwrap();
        all.extend(page);
    }
}

async fn kinds(store: &RuntimeStore, work: &str) -> Vec<String> {
    let name = |event: &Value| event["kind"].as_str().map(str::to_owned);
    events(store, work).await.iter().filter_map(name).collect()
}

#[tokio::test]
async fn an_older_computer_sees_what_it_always_saw() {
    let (_dir, store) = store().await;
    let work = begin(&store, 1, None).await;
    assert!(store.peer_control(&work).await.unwrap().is_none());
    assert!(store
        .set_peer_owner(&work, PeerOwner::HostUser, None, start())
        .await
        .is_err());
    for event in events(&store, &work).await {
        let mut fields: Vec<_> = event.as_object().unwrap().keys().cloned().collect();
        fields.sort();
        assert_eq!(fields, ["at", "report", "seq", "state", "truncated"]);
    }
}

#[tokio::test]
async fn taking_over_ends_what_the_lead_wrote_and_giving_back_restores_it() {
    let (_dir, store) = store().await;
    let work = begin(&store, 1, Some("lead")).await;
    let control = store.peer_control(&work).await.unwrap().unwrap();
    assert_eq!(control.owner, PeerOwner::RemoteLead);
    assert_eq!(
        control.background.as_deref(),
        Some("The user wants it small.")
    );
    assert!(say(&store, &work, 1, PeerActor::Lead, 0).await);
    assert!(say(&store, &work, 2, PeerActor::User, 0).await);
    let take = || store.set_peer_owner(&work, PeerOwner::HostUser, None, start());
    assert!(take().await.unwrap());
    assert!(!take().await.unwrap());

    let lead = store.room_message(&id(3001)).await.unwrap().unwrap();
    let user = store.room_message(&id(3002)).await.unwrap().unwrap();
    assert_eq!(lead.delivery, Some(RoomDelivery::Failed));
    assert_eq!(user.delivery, Some(RoomDelivery::Queued));
    assert_eq!(kinds(&store, &work).await, ["message", "control"]);

    let lead = (id(1), id(11));
    let named = Some((lead.0.as_str(), lead.1.as_str()));
    assert!(store
        .set_peer_owner(&work, PeerOwner::HostLead, named, start())
        .await
        .unwrap());
    assert_eq!(store.queued_bot_reminders().await.unwrap().len(), 1);
    assert!(store
        .set_peer_owner(&work, PeerOwner::RemoteLead, None, start())
        .await
        .unwrap());
    assert!(store.queued_bot_reminders().await.unwrap().is_empty());
    let item = store.bot_assignment(&work).await.unwrap().unwrap();
    assert_eq!(item.bot_id, USER_ASSIGNMENTS);
}

#[tokio::test]
async fn a_message_that_comes_again_waits_only_when_someone_asked_for_it() {
    let (_dir, store) = store().await;
    let work = begin(&store, 1, Some("user")).await;
    assert!(say(&store, &work, 1, PeerActor::User, 0).await);
    assert!(!say(&store, &work, 1, PeerActor::User, 0).await);
    assert_eq!(store.waiting_peer_messages(&work).await.unwrap(), 1);
    store
        .fail_peer_message(&id(3001), "not_allowed", "Not allowed.")
        .await
        .unwrap();
    // The network repeats it, and then the user does.
    assert!(!say(&store, &work, 1, PeerActor::User, 0).await);
    assert_eq!(store.waiting_peer_messages(&work).await.unwrap(), 0);
    assert!(say(&store, &work, 1, PeerActor::User, 1).await);
    let told = events(&store, &work).await.pop().unwrap();
    assert_eq!(told["detail"]["reason"], "not_allowed");
    assert_eq!(told["detail"]["messageId"], id(4001));
}

#[tokio::test]
async fn the_last_event_says_who_accepted() {
    let (_dir, store) = store().await;
    for (n, by, told) in [
        (1, None, "hostUser"),
        (2, Some(PeerOwner::RemoteLead), "remoteLead"),
    ] {
        let work = begin(&store, n, Some("lead")).await;
        let report = Event::Reported {
            report: Some("Done".into()),
        };
        let accept = Event::Accepted {
            by: BotAssignmentAccepter::User,
            evidence: "Accepted by the user.".into(),
        };
        store
            .advance_bot_assignment(&work, report, start())
            .await
            .unwrap();
        store.note_peer_accepter(&work, by).await.unwrap();
        store
            .advance_bot_assignment(&work, accept, start())
            .await
            .unwrap();
        let last = events(&store, &work).await.pop().unwrap();
        assert_eq!(
            (last["state"].as_str(), last["detail"]["by"].as_str()),
            (Some("accepted"), Some(told))
        );
        // Nobody takes over what is finished.
        assert!(store
            .set_peer_owner(&work, PeerOwner::HostUser, None, start())
            .await
            .is_err());
    }
}

#[tokio::test]
async fn forgotten_work_is_told_once_and_stays_here() {
    let (_dir, store) = store().await;
    let work = begin(&store, 1, Some("lead")).await;
    let report = Event::Reported { report: None };
    store
        .advance_bot_assignment(&work, report, start())
        .await
        .unwrap();
    let late = start() + Duration::hours(1);
    let remind = || store.remind_of_peer_work(late - Duration::minutes(30), late);
    assert_eq!(remind().await.unwrap(), 0);
    store
        .set_peer_owner(&work, PeerOwner::HostUser, None, start())
        .await
        .unwrap();
    assert_eq!(remind().await.unwrap(), 1);
    assert_eq!(remind().await.unwrap(), 0);
    assert_eq!(kinds(&store, &work).await, ["control", "reminder"]);
    let control = store.peer_control(&work).await.unwrap().unwrap();
    assert_eq!(control.owner, PeerOwner::HostUser);
}
