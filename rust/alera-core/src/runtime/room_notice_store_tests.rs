use super::super::bot_assignment_store_tests::{id, reach, start};
use super::super::room_store_tests::room;
use super::super::*;
use BotAssignmentState as State;

fn said(text: &str) -> RoomAnswer {
    RoomAnswer {
        bot_name: "Lead".into(),
        text: text.into(),
        about: None,
    }
}

fn kinds(notices: &RoomNotices) -> Vec<&str> {
    notices.items.iter().map(|item| &*item.kind).collect()
}

#[tokio::test]
async fn work_is_told_when_it_needs_the_user_ends_or_fails_and_not_before() {
    let (_dir, store) = room().await;
    reach(&store, 1, 1, &[State::Running]).await;
    assert_eq!(store.latest_room_notice().await.unwrap(), 0);
    let asks = reach(&store, 1, 2, &[State::Running, State::NeedsInput]).await;
    reach(
        &store,
        2,
        3,
        &[State::Running, State::Reported, State::Accepted],
    )
    .await;
    reach(&store, 2, 4, &[State::Failed]).await;
    reach(&store, 2, 5, &[State::Running, State::Lost]).await;
    reach(&store, 2, 6, &[State::Running, State::Stopped]).await;

    let notices = store.room_notices(Some(0), 50).await.unwrap();
    assert_eq!(kinds(&notices), ["question", "done", "failed", "failed"]);
    assert_eq!((notices.latest, notices.earlier), (4, 0));
    let first = &notices.items[0];
    assert_eq!(first.about, asks.id);
    assert_eq!(first.title.as_deref(), Some(&*asks.title));
    assert_eq!(first.project_name.as_deref(), Some("PROJECT"));
    assert!(!first.settled);
}

#[tokio::test]
async fn only_the_answer_of_a_bot_is_told_and_not_its_steps() {
    let (_dir, store) = room().await;
    store.set_room_chat(&id(1), &id(9)).await.unwrap();
    let chat = store.room_chats().await.unwrap().remove(0);
    let step = id(20);
    store
        .post_room_step(&chat, &step, said("I look."), None, start())
        .await
        .unwrap();
    assert_eq!(store.latest_room_notice().await.unwrap(), 0);
    let answer = Some(said("Done."));
    let state = RoomDelivery::Answered;
    assert!(store
        .post_room_answer(&chat, 5, answer, &[], state, None, start())
        .await
        .unwrap());
    let notices = store.room_notices(Some(0), 50).await.unwrap();
    assert_eq!(kinds(&notices), ["reply"]);
    assert_eq!(notices.items[0].text, "Done.");
    let shown = store.room_message(&notices.items[0].message_id).await;
    assert_eq!(shown.unwrap().unwrap().text, "Done.");
}

#[tokio::test]
async fn a_phone_that_was_away_gets_the_newest_and_the_number_of_the_others() {
    let (_dir, store) = room().await;
    for n in 1..=5 {
        reach(&store, 1 + n % 2, n, &[State::Failed]).await;
    }
    let notices = store.room_notices(Some(1), 3).await.unwrap();
    let sequences: Vec<_> = notices.items.iter().map(|item| item.sequence).collect();
    assert_eq!(sequences, [3, 4, 5]);
    assert_eq!(notices.earlier, 1);
    // A new phone begins here, and so does one that knew another database.
    for after in [None, Some(5), Some(900)] {
        let nothing = store.room_notices(after, 3).await.unwrap();
        assert_eq!(
            (nothing.latest, nothing.items.len(), nothing.earlier),
            (5, 0, 0)
        );
    }
}

#[tokio::test]
async fn what_was_read_or_answered_elsewhere_is_settled() {
    let (_dir, store) = room().await;
    store.set_room_chat(&id(1), &id(9)).await.unwrap();
    let chat = store.room_chats().await.unwrap().remove(0);
    let option = |label: &str| RoomOption {
        label: label.into(),
        description: String::new(),
    };
    let question = [RoomQuestion {
        question: "Which?".into(),
        options: vec![option("A"), option("B")],
        multiple: false,
    }];
    let asked = store
        .ask_in_room(&chat, "Lead", &question, start())
        .await
        .unwrap();
    let settled = |notices: RoomNotices| -> Vec<bool> {
        notices.items.iter().map(|item| item.settled).collect()
    };
    let notices = store.room_notices(Some(0), 50).await.unwrap();
    assert_eq!(kinds(&notices), ["question"]);
    assert_eq!(settled(notices), [false]);
    assert!(store.close_room_question(&asked, start()).await.unwrap());
    let failed = reach(&store, 1, 1, &[State::Failed]).await;
    let notices = store.room_notices(Some(0), 50).await.unwrap();
    assert_eq!(notices.items[1].about, failed.id);
    assert_eq!(settled(notices), [true, false]);
    store.mark_room_read(None, 1000).await.unwrap();
    let notices = store.room_notices(Some(0), 50).await.unwrap();
    assert_eq!(settled(notices), [true, true]);
}
