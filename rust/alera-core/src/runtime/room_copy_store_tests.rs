use super::super::{
    bot_assignment_store_tests::{id, start},
    room_store_tests::room,
    *,
};

fn to(bot: u32) -> RoomTarget {
    RoomTarget {
        kind: RoomTargetKind::Bot,
        id: id(bot),
        name: format!("Bot {bot}"),
    }
}

fn asked() -> NewRoomMessage {
    NewRoomMessage {
        id: id(1),
        project_id: Some("project".into()),
        text: "What do you think?".into(),
        target: Some(to(100)),
        ..Default::default()
    }
}

/// Of the store after two more Bots were named.
async fn asked_three() -> (tempfile::TempDir, RuntimeStore, Vec<RoomMessage>) {
    let (dir, store) = room().await;
    let others = [to(101), to(102)];
    for _ in 0..2 {
        // A repeated request is the same message.
        store
            .post_room_message_to_all(asked(), &others, true, start())
            .await
            .unwrap();
    }
    let copies = store.room_copies(&[&id(1)]).await.unwrap();
    let copies = copies.into_values().next().unwrap();
    (dir, store, copies)
}

#[tokio::test]
async fn each_bot_gets_a_message_and_the_chat_shows_one() {
    let (_dir, store, copies) = asked_three().await;
    let names: Vec<_> = copies
        .iter()
        .map(|copy| &*copy.target.as_ref().unwrap().name)
        .collect();
    assert_eq!(names, ["Bot 101", "Bot 102"]);
    assert_eq!(store.open_room_messages().await.unwrap().len(), 3);
    assert_eq!(store.room_holds(start()).await.unwrap().len(), 3);

    let page = RoomPage {
        limit: 10,
        ..Default::default()
    };
    let shown = store.room_messages(page).await.unwrap();
    assert_eq!((shown.len(), &*shown[0].id), (1, &*id(1)));
    let search = RoomSearch {
        text: Some("think".into()),
        limit: 10,
        ..Default::default()
    };
    assert_eq!(store.search_room_messages(&search).await.unwrap().len(), 1);
    let summaries = store.room_summaries().await.unwrap();
    let last = summaries.iter().find_map(|room| room.last_message.clone());
    assert_eq!(last.unwrap().id, id(1));
    let originals = store.room_originals(&[&copies[0].id, &id(1)]).await;
    assert_eq!(originals.unwrap(), [(copies[0].id.clone(), id(1))].into());
}

#[tokio::test]
async fn the_answers_of_all_bots_belong_to_the_message() {
    let (_dir, store, copies) = asked_three().await;
    for (n, about) in [(2, id(1)), (3, copies[1].id.clone())] {
        let answer = NewRoomMessage {
            id: id(n),
            text: "I agree".into(),
            reply_to: Some(about),
            ..Default::default()
        };
        store.post_room_message(answer, start()).await.unwrap();
    }
    for from in [1, 2, 3] {
        let story = store.room_relations(&id(from), 10).await.unwrap();
        let ids: Vec<_> = story.into_iter().map(|item| item.id).collect();
        assert_eq!(ids, [id(1), id(2), id(3)]);
    }
}

#[tokio::test]
async fn a_bot_is_not_told_of_what_it_got_itself() {
    let (_dir, store, _) = asked_three().await;
    let later = start() + chrono::TimeDelta::minutes(1);
    let listed = |bot: u32| {
        let store = store.clone();
        async move {
            store.mark_room_outline(&id(bot + 100), 0).await.unwrap();
            let outline = store
                .room_outline(&id(bot), &id(bot + 100), &[], 30, later)
                .await;
            outline.unwrap().messages.len()
        }
    };
    assert_eq!(listed(100).await, 0);
    assert_eq!(listed(102).await, 0);
    assert_eq!(listed(103).await, 1);
}

#[tokio::test]
async fn copies_go_and_stay_with_their_message() {
    let (_dir, store, copies) = asked_three().await;
    let (queued, answered) = (RoomDelivery::Queued, RoomDelivery::Answered);
    let many = || async {
        sqlx::query("INSERT INTO roomMessages(id,projectId,author,authorName,text,createdAt) WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i+1 FROM n WHERE i<2100) SELECT lower(hex(randomblob(16))),'project','user','You','x','2026-01-01T00:00:00.000Z' FROM n")
            .execute(store.pool())
            .await
            .unwrap();
    };
    let note = |n| NewRoomMessage {
        id: id(n),
        target: None,
        ..asked()
    };
    for message in [&id(1), &copies[0].id] {
        let moved = store.move_room_message(message, queued, answered, None);
        assert!(moved.await.unwrap());
    }
    // One Bot did not get it yet.
    many().await;
    store.post_room_message(note(2), start()).await.unwrap();
    assert!(store.room_message(&id(1)).await.unwrap().is_some());
    assert_eq!(store.room_copies(&[&id(1)]).await.unwrap()[&id(1)].len(), 2);

    let last = store.move_room_message(&copies[1].id, queued, answered, None);
    assert!(last.await.unwrap());
    store.post_room_message(note(3), start()).await.unwrap();
    for message in [&id(1), &copies[0].id, &copies[1].id] {
        assert!(store.room_message(message).await.unwrap().is_none());
    }
}

#[tokio::test]
async fn an_answer_to_several_messages_belongs_to_each_of_them() {
    let (_dir, store) = room().await;
    for n in [1, 2, 3] {
        let ask = NewRoomMessage {
            id: id(n),
            ..asked()
        };
        store.post_room_message(ask, start()).await.unwrap();
        for to in [RoomDelivery::Sending, RoomDelivery::Answering] {
            let from = store.room_message(&id(n)).await.unwrap().unwrap().delivery;
            store
                .move_room_message(&id(n), from.unwrap(), to, None)
                .await
                .unwrap();
        }
    }
    store.set_room_chat(&id(100), &id(11)).await.unwrap();
    let chat = store.room_chats().await.unwrap().remove(0);
    let answer = RoomAnswer {
        bot_name: "Bot".into(),
        text: "Yes to all".into(),
        about: None,
    };
    let all = [id(1), id(2), id(3)];
    let posted = store
        .post_early_room_answer(&chat, answer.clone(), &all, start())
        .await;
    assert!(posted.unwrap());
    let page = RoomPage {
        limit: 10,
        ..Default::default()
    };
    let last = store.room_messages(page).await.unwrap().pop().unwrap();
    assert_eq!(
        (&*last.text, last.reply_to.as_deref()),
        ("Yes to all", Some(&*id(3)))
    );
    let also = store.room_also_answered(&[&last.id, &id(1)]).await.unwrap();
    assert_eq!(also, [(last.id.clone(), vec![id(1), id(2)])].into());
    for asked in &all {
        let story = store.room_relations(asked, 10).await.unwrap();
        let ids: Vec<_> = story.iter().map(|item| &item.id).collect();
        assert_eq!(ids, [asked, &last.id]);
    }
    assert_eq!(store.room_relations(&last.id, 10).await.unwrap().len(), 4);
}
