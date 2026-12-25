use super::bot_assignment_store_tests::{id, reach, start, store};
use super::*;
use BotAssignmentState as State;

async fn room() -> (tempfile::TempDir, RuntimeStore) {
    let (dir, store) = store().await;
    for project in ["project", "other"] {
        store
            .upsert_project(Project {
                id: project.into(),
                name: project.to_uppercase(),
                repo_path: dir.path().join(project).to_string_lossy().into_owned(),
                created_at: start(),
                updated_at: start(),
                kind: ProjectKind::Folder,
            })
            .await
            .unwrap();
    }
    (dir, store)
}

fn say(n: u32, text: &str, target: Option<(RoomTargetKind, String)>) -> NewRoomMessage {
    NewRoomMessage {
        id: id(5000 + n),
        project_id: "project".into(),
        workspace_id: None,
        text: text.into(),
        reply_to: None,
        target: target.map(|(kind, id)| RoomTarget {
            kind,
            id,
            name: "Someone".into(),
        }),
    }
}

async fn all(store: &RuntimeStore) -> Vec<RoomMessage> {
    let page = RoomPage {
        project: Some("project"),
        limit: 100,
        ..Default::default()
    };
    store.room_messages(page).await.unwrap()
}

#[tokio::test]
async fn what_happens_to_work_is_posted_once_with_what_was_said() {
    let (_dir, store) = room().await;
    let work = reach(&store, 1, 1, &[State::Running, State::Reported]).await;
    let ask = say(
        1,
        "Add a test",
        Some((RoomTargetKind::Assignment, work.id.clone())),
    );
    let ask = store.post_room_message(ask, start()).await.unwrap();
    for (from, to) in [
        (RoomDelivery::Queued, RoomDelivery::Sending),
        (RoomDelivery::Sending, RoomDelivery::Delivered),
    ] {
        assert!(store
            .move_room_message(&ask.id, from, to, None)
            .await
            .unwrap());
    }
    for event in [
        BotAssignmentEvent::Resumed,
        BotAssignmentEvent::Reported {
            report: Some("Second".into()),
        },
        BotAssignmentEvent::Reported {
            report: Some("Repeated Hook".into()),
        },
    ] {
        store
            .advance_bot_assignment(&work.id, event, start())
            .await
            .unwrap();
    }
    let messages = all(&store).await;
    let events: Vec<_> = messages
        .iter()
        .map(|message| (message.event, message.text.as_str()))
        .collect();
    assert_eq!(
        events,
        [
            (Some(State::Running), "Fix the sidebar order"),
            (Some(State::Reported), "Done"),
            (None, "Add a test"),
            (Some(State::Reported), "Second"),
        ]
    );
    assert_eq!(messages[2].delivery, Some(RoomDelivery::Answered));
    assert_eq!(messages[3].reply_to.as_deref(), Some(&*ask.id));
    let thread = store.room_thread(&messages[3].id, 5).await.unwrap();
    assert_eq!(thread.len(), 2);
    let summaries = store.room_summaries().await.unwrap();
    let room = summaries.iter().find(|room| room.project_id == "project");
    assert_eq!(room.unwrap().unread, 3);
    let last = messages[3].sequence;
    store.mark_room_read("project", last).await.unwrap();
    store.mark_room_read("project", 1).await.unwrap();
    let summaries = store.room_summaries().await.unwrap();
    assert!(summaries.iter().all(|room| room.unread == 0));
}

#[tokio::test]
async fn an_app_can_repeat_a_message_but_not_change_it() {
    let (_dir, store) = room().await;
    let first = store.post_room_message(say(1, "Hi", None), start()).await;
    let again = store.post_room_message(say(1, "Hi", None), start()).await;
    assert_eq!(first.unwrap(), again.unwrap());
    let changed = store.post_room_message(say(1, "Ho", None), start()).await;
    assert!(changed.is_err());
    let mut elsewhere = say(2, "Hi", None);
    elsewhere.project_id = "other".into();
    elsewhere.reply_to = Some(id(5001));
    assert!(store.post_room_message(elsewhere, start()).await.is_err());
    assert_eq!(all(&store).await.len(), 1);
}

#[tokio::test]
async fn an_answer_and_the_place_it_was_read_to_are_stored_together() {
    let (_dir, store) = room().await;
    let bot = Some((RoomTargetKind::Bot, id(1)));
    let ask = store
        .post_room_message(say(1, "Status?", bot), start())
        .await
        .unwrap();
    for (from, to) in [
        (RoomDelivery::Queued, RoomDelivery::Sending),
        (RoomDelivery::Sending, RoomDelivery::Answering),
    ] {
        assert!(store
            .move_room_message(&ask.id, from, to, None)
            .await
            .unwrap());
    }
    store
        .set_room_chat("project", &id(1), &id(11))
        .await
        .unwrap();
    let chat = store.room_chats().await.unwrap().remove(0);
    let answer = || {
        Some(RoomAnswer {
            bot_name: "Bot 1".into(),
            text: "All good".into(),
        })
    };
    let question = Some((&*ask.id, RoomDelivery::Answered));
    let post = |until| store.post_room_answer(&chat, until, answer(), question, start());
    assert!(post(7).await.unwrap());
    // The same turn again, as after a restart.
    assert!(!post(7).await.unwrap());
    let messages = all(&store).await;
    assert_eq!(messages.len(), 2);
    assert_eq!(messages[0].delivery, Some(RoomDelivery::Answered));
    assert_eq!(messages[1].reply_to.as_deref(), Some(&*ask.id));

    store.set_room_lead("project", Some(&id(1))).await.unwrap();
    let bot = Some((RoomTargetKind::Bot, id(1)));
    let late = store
        .post_room_message(say(2, "And now?", bot), start())
        .await;
    store
        .edit_management_bots(None, |all| {
            all.bots.remove(0);
            Ok(())
        })
        .await
        .unwrap();
    let late = store
        .room_message(&late.unwrap().id)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(late.delivery, Some(RoomDelivery::Failed));
    assert_eq!(store.room_lead("project").await.unwrap(), None);
    assert!(store.room_chats().await.unwrap().is_empty());
}
