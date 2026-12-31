use super::super::bot_assignment_store_tests::{id, start};
use super::super::room_store_tests::room;
use super::super::*;

fn note(n: u32) -> NewRoomMessage {
    NewRoomMessage {
        id: id(n),
        project_id: Some("project".into()),
        text: format!("Note {n}"),
        ..Default::default()
    }
}

#[tokio::test]
async fn every_message_stays_however_many_follow() {
    let (_dir, store) = room().await;
    store.post_room_message(note(1), start()).await.unwrap();
    sqlx::query("INSERT INTO roomMessages(id,projectId,author,authorName,text,createdAt) WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i+1 FROM n WHERE i<5000) SELECT 'many-'||i,'project','user','You','x','2026-01-01T00:00:00.000Z' FROM n")
        .execute(store.pool()).await.unwrap();
    store.post_room_message(note(2), start()).await.unwrap();
    assert!(store.room_message(&id(1)).await.unwrap().is_some());
    let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM roomMessages")
        .fetch_one(store.pool())
        .await
        .unwrap();
    assert_eq!(count, 5002);
    // The oldest page is reached as well, with and without the project.
    let first = store.room_message(&id(1)).await.unwrap().unwrap();
    for project in [None, Some("project")] {
        let page = RoomPage {
            project,
            before: Some(first.sequence + 3),
            limit: 50,
            ..Default::default()
        };
        let page = store.room_messages(page).await.unwrap();
        assert_eq!(page.len(), 3);
        assert!(page.iter().any(|message| message.id == id(1)));
    }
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

#[tokio::test]
async fn fuzzy_room_search_preference_is_saved_and_defaults_off() {
    let (_dir, store) = room().await;
    assert!(!store.room_search_fuzzy().await.unwrap());
    store.set_room_search_fuzzy(true).await.unwrap();
    assert!(store.room_search_fuzzy().await.unwrap());
    store.set_room_search_fuzzy(false).await.unwrap();
    assert!(!store.room_search_fuzzy().await.unwrap());
}

#[tokio::test]
async fn texts_to_compare_keep_filters_and_a_fixed_snapshot() {
    let (_dir, store) = room().await;
    let mut exact = note(1);
    exact.text = "release notes".into();
    store.post_room_message(exact, start()).await.unwrap();
    let mut typo = note(2);
    typo.text = "relase notes".into();
    store.post_room_message(typo, start()).await.unwrap();
    let snapshot = store.latest_room_sequence().await.unwrap();
    let mut later = note(3);
    later.text = "release after snapshot".into();
    store.post_room_message(later, start()).await.unwrap();
    let search = RoomSearch {
        text: Some("release".into()),
        project: Some("project".into()),
        ..Default::default()
    };
    let texts = store.room_search_texts(&search, snapshot, 200).await;
    let texts = texts.unwrap();
    let words: Vec<&str> = texts.iter().map(|(_, text)| text.as_str()).collect();
    assert_eq!(words, ["relase notes", "release notes"]);
    let one = store.room_search_texts(&search, snapshot, 1).await.unwrap();
    assert_eq!(one, texts[..1]);
    let older = store.room_search_texts(&search, one[0].0 - 1, 200).await;
    assert_eq!(older.unwrap(), texts[1..]);
    let elsewhere = RoomSearch {
        project: Some("other".into()),
        ..Default::default()
    };
    let none = store.room_search_texts(&elsewhere, snapshot, 200).await;
    assert!(none.unwrap().is_empty());

    let wanted = [texts[1].0, 9_999, texts[0].0];
    let messages = store.room_messages_at(&wanted).await.unwrap();
    let ids: Vec<&str> = messages.iter().map(|message| message.id.as_str()).collect();
    assert_eq!(ids, [id(1), id(2)]);
}
