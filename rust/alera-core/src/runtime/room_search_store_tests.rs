use super::bot_assignment_store_tests::{id, start};
use super::room_store_tests::room;
use super::*;

fn note(n: u32) -> NewRoomMessage {
    NewRoomMessage {
        id: id(n),
        project_id: Some("project".into()),
        text: format!("Note {n}"),
        ..Default::default()
    }
}

#[tokio::test]
async fn a_pinned_message_is_never_cleared_away() {
    let (_dir, store) = room().await;
    for n in [1, 2] {
        store.post_room_message(note(n), start()).await.unwrap();
    }
    store.pin_room_message(&id(1), true, start()).await.unwrap();
    sqlx::query("INSERT INTO roomMessages(id,projectId,author,authorName,text,createdAt) WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i+1 FROM n WHERE i<2100) SELECT 'many-'||i,'project','user','You','x','2026-01-01T00:00:00.000Z' FROM n")
        .execute(store.pool()).await.unwrap();
    store.post_room_message(note(3), start()).await.unwrap();
    assert!(store.room_message(&id(1)).await.unwrap().is_some());
    assert!(store.room_message(&id(2)).await.unwrap().is_none());
    store
        .pin_room_message(&id(1), false, start())
        .await
        .unwrap();
    store.post_room_message(note(4), start()).await.unwrap();
    assert!(store.room_message(&id(1)).await.unwrap().is_none());
}

#[tokio::test]
async fn a_pin_follows_words_that_become_the_answer() {
    let (_dir, store) = room().await;
    let (bot, own) = (id(100), id(200));
    store.set_room_chat(&bot, &own).await.unwrap();
    let chat = store.room_chats().await.unwrap().remove(0);
    let said = || RoomAnswer {
        bot_name: "Lead".into(),
        text: "All good".into(),
        about: None,
    };
    let step = id(300);
    let posted = store.post_room_step(&chat, &step, said(), None, start());
    assert!(posted.await.unwrap());
    store.pin_room_message(&step, true, start()).await.unwrap();
    let state = RoomDelivery::Answered;
    let answer = store.post_room_answer(&chat, 5, Some(said()), &[], state, Some(&step), start());
    assert!(answer.await.unwrap());
    let pins = store.room_pins().await.unwrap();
    assert_eq!(pins.len(), 1);
    assert_eq!(pins[0].text, "All good");
    assert_ne!(pins[0].id, step);
}
