use super::super::{
    bot_assignment_store_tests::{id, reach, start},
    room_store_tests::room,
    *,
};
use super::*;

async fn waits(store: &RuntimeStore) -> Vec<(String, TitleGiven)> {
    let all = store.pending_work_titles("tab").await.unwrap();
    all.into_iter()
        .map(|title| (title.title, title.given))
        .collect()
}

#[tokio::test]
async fn a_title_waits_as_long_as_its_message() {
    let (_dir, store) = room().await;
    let message = NewRoomMessage {
        id: id(1),
        text: "Do it".into(),
        target: Some(RoomTarget {
            kind: RoomTargetKind::Bot,
            id: id(1),
            name: "Bot 1".into(),
        }),
        ..Default::default()
    };
    store.post_room_message(message, start()).await.unwrap();
    let tab = TitledWork::Tab("tab");
    let long_ago = start() - Duration::days(KEEP_DAYS + 1);
    store
        .await_work_title(tab, None, "Old", "Old", long_ago)
        .await
        .unwrap();
    store
        .await_work_title(tab, Some(&id(1)), "Do it", "First", start())
        .await
        .unwrap();
    store
        .await_work_title(tab, None, "Then this", "Second", start())
        .await
        .unwrap();
    store
        .await_work_title(tab, Some(&id(9)), "Gone", "Third", start())
        .await
        .unwrap();
    store
        .await_work_title(
            TitledWork::OfBot("work"),
            Some(&id(1)),
            "Do it",
            "Bot",
            start(),
        )
        .await
        .unwrap();
    for (delivery, given) in [
        ("queued", TitleGiven::NotYet),
        ("sending", TitleGiven::NotYet),
        ("delivered", TitleGiven::Handed),
        ("answered", TitleGiven::Answered),
        ("cancelled", TitleGiven::Never),
    ] {
        sqlx::query("UPDATE roomMessages SET delivery=? WHERE id=?")
            .bind(delivery)
            .bind(id(1))
            .execute(store.pool())
            .await
            .unwrap();
        let expected = [
            ("First".to_owned(), given),
            ("Second".to_owned(), TitleGiven::Handed),
            ("Third".to_owned(), TitleGiven::Never),
        ];
        assert_eq!(waits(&store).await, expected, "{delivery}");
        let of_bots = store.pending_titles_of_bots().await.unwrap();
        assert_eq!((of_bots.len(), of_bots[0].given), (1, given));
    }
    let all = store.pending_work_titles("tab").await.unwrap();
    store
        .settle_work_titles(&[all[0].id, all[2].id])
        .await
        .unwrap();
    assert_eq!(
        waits(&store).await,
        [("Second".to_owned(), TitleGiven::Handed)]
    );
}

#[tokio::test]
async fn a_report_keeps_the_name_its_work_had() {
    let (_dir, store) = room().await;
    let done = [BotAssignmentState::Running, BotAssignmentState::Reported];
    let work = reach(&store, 1, 1, &done).await;
    let page = RoomPage {
        limit: 10,
        ..Default::default()
    };
    let said = store.room_messages(page).await.unwrap();
    let said: Vec<&str> = said
        .iter()
        .filter(|message| message.event.is_some())
        .map(|message| &*message.id)
        .collect();
    assert!(!said.is_empty());

    // A better name for the same work.
    let named = store
        .name_assignment(&work.id, "Better\nname", false, start())
        .await
        .unwrap();
    assert_eq!(named.unwrap().title, "Better");
    assert!(store.earlier_work_titles(&said).await.unwrap().is_empty());
    assert!(store
        .name_assignment(&work.id, "Better", true, start())
        .await
        .unwrap()
        .is_none());
    assert!(store
        .name_assignment("gone", "Name", true, start())
        .await
        .unwrap()
        .is_none());
    // Other work, twice. The first name is the one that was true.
    for name in ["Next", "After that"] {
        store
            .name_assignment(&work.id, name, true, start())
            .await
            .unwrap()
            .unwrap();
    }
    let earlier = store.earlier_work_titles(&said).await.unwrap();
    assert_eq!(earlier.len(), said.len());
    assert!(earlier.values().all(|title| title == "Better"));
}
