use super::super::*;
use chrono::Utc;
use serde_json::{json, Value};

const TARGET: &str = "[\"account\",\"studio\",\"key\"]";
const PROJECT: &str = "peer:studio:p1";

async fn store() -> (tempfile::TempDir, RuntimeStore) {
    let dir = tempfile::tempdir().unwrap();
    let store = RuntimeStore::open(dir.path()).await.unwrap();
    (dir, store)
}

fn new(id: &str) -> NewRemoteRoomWork {
    NewRemoteRoomWork {
        message_id: id.into(),
        target: TARGET.into(),
        runtime_id: "studio".into(),
        project_id: "p1".into(),
        host_name: "Studio".into(),
        project_name: "website".into(),
        workspace_name: "main".into(),
        profile_name: "Codex".into(),
        agent_type: "codex".into(),
        text: "Fix the page\nand test it".into(),
        body: format!("{{\"commandId\":\"{id}\"}}"),
        lead: None,
    }
}

fn event(seq: i64, state: &str) -> Value {
    json!({"seq":seq,"state":state,"report":null,"truncated":false,"at":"2026-12-30T10:00:00Z"})
}

async fn shown(store: &RuntimeStore) -> Vec<(Option<String>, String)> {
    let page = RoomPage {
        project: Some(PROJECT),
        workspace: None,
        before: None,
        limit: 60,
    };
    let messages = store.room_messages(page).await.unwrap();
    let state = |item: &RoomMessage| {
        let event = item.event.map(|event| json!(event));
        event.and_then(|event| event.as_str().map(str::to_owned))
    };
    messages
        .iter()
        .map(|item| (state(item), item.text.clone()))
        .collect()
}

async fn delivery(store: &RuntimeStore, id: &str) -> (Option<RoomDelivery>, Option<String>) {
    let message = store.room_message(id).await.unwrap().unwrap();
    (message.delivery, message.problem)
}

#[tokio::test]
async fn events_are_told_once_and_reach_the_message() {
    let (_dir, store) = store().await;
    let first = store
        .begin_remote_room_work(&new("a"), Utc::now())
        .await
        .unwrap();
    assert!(first.1);
    let again = store
        .begin_remote_room_work(&new("a"), Utc::now())
        .await
        .unwrap();
    assert_eq!((again.0.id.as_str(), again.1), ("a", false));
    let mut other = new("a");
    other.body = "{}".into();
    assert!(store
        .begin_remote_room_work(&other, Utc::now())
        .await
        .is_err());
    let sent = store.remote_room_work("a").await.unwrap().unwrap();
    assert_eq!(
        (sent.state.as_str(), sent.version, sent.open),
        ("preparing", 0, true)
    );

    // What is being sent is not asked for at the same time.
    store.begin_remote_send(TARGET, "a").await.unwrap();
    assert!(store.remote_pending(TARGET).await.unwrap().is_empty());

    let events = [event(1, "preparing"), event(2, "running")];
    store
        .save_remote_events(TARGET, "a", 0, &events)
        .await
        .unwrap();
    assert_eq!(delivery(&store, "a").await.0, Some(RoomDelivery::Delivered));
    assert_eq!(store.remote_pending(TARGET).await.unwrap().len(), 1);

    let mut report = event(5, "reported");
    report["report"] = json!("All done");
    let later = [event(3, "needsInput"), event(4, "running"), report];
    store
        .save_remote_events(TARGET, "a", 2, &later)
        .await
        .unwrap();
    store
        .save_remote_events(TARGET, "a", 2, &later)
        .await
        .unwrap();
    let told = |state: &str, text: &str| (Some(state.to_owned()), text.to_owned());
    assert_eq!(
        shown(&store).await,
        [
            (None, "Fix the page\nand test it".to_owned()),
            told("running", "Fix the page"),
            told("needsInput", ""),
            told("reported", "All done"),
        ]
    );
    assert_eq!(delivery(&store, "a").await.0, Some(RoomDelivery::Answered));
    let work = store.remote_room_work("a").await.unwrap().unwrap();
    assert_eq!(
        (work.state.as_str(), work.version, work.open),
        ("reported", 5, true)
    );
    assert_eq!(work.report.as_deref(), Some("All done"));
    assert!(work.report_message_id.is_some());

    let notices = store.room_notices(Some(0), 10).await.unwrap();
    let kinds: Vec<_> = notices
        .items
        .iter()
        .map(|notice| (notice.kind.as_str(), notice.settled))
        .collect();
    // The question was answered there.
    assert_eq!(kinds, [("question", true), ("done", false)]);
    let done = &notices.items[1];
    assert_eq!(done.project_name.as_deref(), Some("Studio / website"));
    assert_eq!(
        (done.about.as_str(), done.title.as_deref()),
        ("a", Some("Fix the page"))
    );
}

#[tokio::test]
async fn a_gap_in_the_events_is_refused_and_keeps_what_was_stored() {
    let (_dir, store) = store().await;
    store
        .begin_remote_room_work(&new("a"), Utc::now())
        .await
        .unwrap();
    store
        .save_remote_events(TARGET, "a", 0, &[event(1, "preparing")])
        .await
        .unwrap();
    let version = || async { store.remote_room_work("a").await.unwrap().unwrap().version };
    assert_eq!(version().await, 1);
    let before = shown(&store).await;

    let skipped = store
        .save_remote_events(TARGET, "a", 1, &[event(3, "running")])
        .await;
    assert!(skipped.unwrap_err().to_string().contains("Missing event"));

    // The first event of this batch is the next number. The skip after it
    // rolls the whole batch back, so that event is not kept either.
    let broken = [event(2, "running"), event(4, "reported")];
    let broken = store.save_remote_events(TARGET, "a", 1, &broken).await;
    assert!(broken.unwrap_err().to_string().contains("Missing event"));
    assert_eq!(version().await, 1);
    assert_eq!(shown(&store).await, before);

    let ahead = store
        .save_remote_events(TARGET, "a", 5, &[event(6, "running")])
        .await;
    assert!(ahead
        .unwrap_err()
        .to_string()
        .contains("Missing earlier events"));
    assert_eq!(version().await, 1);

    store
        .save_remote_events(TARGET, "a", 1, &[event(2, "running")])
        .await
        .unwrap();
    assert_eq!(version().await, 2);
    assert_eq!(shown(&store).await.len(), before.len() + 1);
}

#[tokio::test]
async fn a_state_of_a_newer_alera_keeps_the_room_readable() {
    let (_dir, store) = store().await;
    store
        .begin_remote_room_work(&new("a"), Utc::now())
        .await
        .unwrap();
    store
        .save_remote_events(TARGET, "a", 0, &[event(1, "dreaming")])
        .await
        .unwrap();
    assert_eq!(shown(&store).await.len(), 1);
    let work = store.remote_room_work("a").await.unwrap().unwrap();
    assert_eq!(work.state, "dreaming");
}

#[tokio::test]
async fn only_what_surely_did_not_arrive_may_be_sent_again() {
    let (_dir, store) = store().await;
    for id in ["never", "maybe"] {
        store
            .begin_remote_room_work(&new(id), Utc::now())
            .await
            .unwrap();
    }
    store.begin_remote_send(TARGET, "maybe").await.unwrap();
    let settle = |id: &'static str| {
        let store = store.clone();
        async move {
            let offline = Some("The other computer is not connected.");
            store
                .settle_remote_room_work(id, None, offline)
                .await
                .unwrap()
        }
    };
    assert!(settle("never").await && settle("maybe").await);
    let problem = Some("The other computer is not connected.".to_owned());
    assert_eq!(
        delivery(&store, "never").await,
        (Some(RoomDelivery::Failed), problem.clone())
    );
    assert_eq!(
        delivery(&store, "maybe").await,
        (Some(RoomDelivery::Uncertain), problem)
    );

    assert_eq!(store.retry_remote_room_work("maybe").await.unwrap(), None);
    let body = store.retry_remote_room_work("never").await.unwrap();
    assert_eq!(body.as_deref(), Some("{\"commandId\":\"never\"}"));
    let work = store.remote_room_work("never").await.unwrap().unwrap();
    assert_eq!(
        (work.target.as_str(), work.state.as_str()),
        (TARGET, "preparing")
    );

    // Asked later, it says that it never got it.
    store
        .remote_never_arrived(TARGET, "maybe", 1)
        .await
        .unwrap();
    assert!(store
        .settle_remote_room_work("maybe", Some(1), None)
        .await
        .unwrap());
    assert_eq!(
        delivery(&store, "maybe").await.0,
        Some(RoomDelivery::Failed)
    );
}

#[tokio::test]
async fn a_host_that_ended_knows_what_never_left() {
    let (_dir, store) = store().await;
    for id in ["never", "maybe"] {
        store
            .begin_remote_room_work(&new(id), Utc::now())
            .await
            .unwrap();
    }
    store.begin_remote_send(TARGET, "maybe").await.unwrap();
    assert!(store.begin_remote_room_stop("maybe").await.unwrap());
    assert!(!store.begin_remote_room_stop("maybe").await.unwrap());
    store.settle_interrupted_room_messages().await.unwrap();
    assert_eq!(
        delivery(&store, "never").await.0,
        Some(RoomDelivery::Failed)
    );
    assert_eq!(
        delivery(&store, "maybe").await.0,
        Some(RoomDelivery::Uncertain)
    );
    assert_eq!(store.remote_pending(TARGET).await.unwrap().len(), 1);
    assert!(
        !store
            .remote_room_work("maybe")
            .await
            .unwrap()
            .unwrap()
            .stopping
    );
    let open = store.latest_remote_room_work(None, true, 10).await.unwrap();
    assert_eq!(open.len(), 1);
    let all = store
        .latest_remote_room_work(Some(PROJECT), false, 10)
        .await;
    assert_eq!(all.unwrap().len(), 2);
    let projects = store.remote_room_projects().await.unwrap();
    assert_eq!(projects.len(), 1);
    assert_eq!(projects[0].project, remote_project_key("studio", "p1"));
}

#[tokio::test]
async fn work_without_a_message_stays_out_of_the_group_chat() {
    let (_dir, store) = store().await;
    store.remember_remote(TARGET, "a", "{}").await.unwrap();
    store
        .save_remote_events(TARGET, "a", 0, &[event(1, "running")])
        .await
        .unwrap();
    assert!(store.last_room_event("a").await.unwrap().is_none());
    assert!(store.remote_room_projects().await.unwrap().is_empty());
}

#[tokio::test]
async fn an_old_answer_does_not_change_a_later_attempt() {
    let (_dir, store) = store().await;
    store
        .begin_remote_room_work(&new("a"), Utc::now())
        .await
        .unwrap();
    let first = store.begin_remote_send(TARGET, "a").await.unwrap();
    store
        .settle_remote_room_work("a", None, Some("Away"))
        .await
        .unwrap();
    // Two questions leave. One answer comes, and the user sends it again.
    let asked = store.remote_pending(TARGET).await.unwrap();
    assert_eq!(asked, [("a".to_owned(), 0, first)]);
    let late = || async {
        store
            .remote_never_arrived(TARGET, "a", first)
            .await
            .unwrap();
        let settled = store.settle_remote_room_work("a", Some(first), None).await;
        let away = Some("The other computer does not know this work.");
        let told = store.set_remote_room_contact("a", Some(first), away).await;
        (settled.unwrap(), told.unwrap())
    };
    assert_eq!(late().await, (true, true));
    assert!(store.retry_remote_room_work("a").await.unwrap().is_some());

    // The other answer finds it before, while and after it is sent.
    assert_eq!(late().await, (false, false));
    assert_eq!(delivery(&store, "a").await.0, Some(RoomDelivery::Sending));
    let second = store.begin_remote_send(TARGET, "a").await.unwrap();
    assert!(second > first);
    assert_eq!(late().await, (false, false));
    let work = store.remote_room_work("a").await.unwrap().unwrap();
    assert_eq!(
        (work.open, work.attempt, work.contact_problem),
        (true, second, None)
    );
    store
        .settle_remote_room_work("a", None, Some("Away"))
        .await
        .unwrap();
    assert_eq!(late().await, (false, false));
    assert_eq!(delivery(&store, "a").await.0, Some(RoomDelivery::Uncertain));
    assert_eq!(
        store.remote_pending(TARGET).await.unwrap(),
        [("a".to_owned(), 0, second)]
    );
}

#[tokio::test]
async fn work_out_of_reach_is_not_asked_for_any_more() {
    let (_dir, store) = store().await;
    for id in ["a", "b"] {
        store
            .begin_remote_room_work(&new(id), Utc::now())
            .await
            .unwrap();
        store.begin_remote_send(TARGET, id).await.unwrap();
        store
            .save_remote_events(TARGET, id, 0, &[event(1, "running")])
            .await
            .unwrap();
    }
    store.remote_out_of_reach(TARGET, "a").await.unwrap();
    let asked = store.remote_pending(TARGET).await.unwrap();
    assert_eq!(asked, [("b".to_owned(), 1, 1)]);
    let work = store.remote_room_work("a").await.unwrap().unwrap();
    assert!(work.open && work.out_of_reach);
    assert_eq!(work.state, "running");
}
