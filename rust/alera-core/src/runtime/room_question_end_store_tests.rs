use super::super::bot_assignment_store_tests::{id, reach, start};
use super::super::room_store_tests::room;
use super::super::*;
use BotAssignmentState as State;

fn chat(bot: u32) -> RoomChat {
    RoomChat {
        chat_id: id(10 + bot),
        project_id: None,
        bot_id: id(bot),
        posted_sequence: 0,
    }
}

async fn ask(store: &RuntimeStore, bot: u32, ask: &RoomAsk) -> String {
    store
        .ask_the_user(&chat(bot), "Lead", ask, start())
        .await
        .unwrap()
}

async fn asked(store: &RuntimeStore, id: &str) -> RoomQuestions {
    store.room_questions(id).await.unwrap().unwrap()
}

async fn waiting(store: &RuntimeStore) -> Vec<String> {
    let all = store.waiting_room_questions(50).await.unwrap();
    all.into_iter().map(|message| message.id).collect()
}

fn withdrawn(reason: &str) -> RoomQuestionEnded {
    RoomQuestionEnded {
        how: RoomQuestionEnd::Withdrawn,
        reason: Some(reason.into()),
        by: Some("Lead".into()),
    }
}

fn answer(n: u32, question: &str, target: bool) -> NewRoomMessage {
    NewRoomMessage {
        id: id(7000 + n),
        text: String::new(),
        reply_to: Some(question.into()),
        target: target.then(|| RoomTarget {
            kind: RoomTargetKind::Bot,
            id: id(1),
            name: "Lead".into(),
        }),
        ..Default::default()
    }
}

#[tokio::test]
async fn a_confirmation_says_what_it_affects() {
    let (_dir, store) = room().await;
    let push = RoomAsk::confirmation("Push main?", "Everyone gets the new version.");
    let id = ask(&store, 1, &push).await;
    let shown = asked(&store, &id).await;
    assert_eq!(shown.items[0].options.len(), 2);
    assert_eq!(
        shown.confirm.unwrap().affects,
        "Everyone gets the new version."
    );
    let text = store.room_message(&id).await.unwrap().unwrap().text;
    assert!(text.starts_with("Push main?\n\nEveryone gets the new version.\n\n- Agree"));
    let empty = RoomAsk::confirmation("Push main?", " ");
    assert!(check_room_ask(&empty).is_err());
}

#[tokio::test]
async fn a_withdrawn_question_stays_and_takes_no_answer() {
    let (_dir, store) = room().await;
    let id = ask(&store, 1, &RoomAsk::confirmation("Push main?", "All")).await;
    assert_eq!(waiting(&store).await.as_slice(), std::slice::from_ref(&id));
    let ended = withdrawn("Already pushed");
    assert!(store.end_room_question(&id, &ended, start()).await.unwrap());
    assert!(!store.end_room_question(&id, &ended, start()).await.unwrap());
    assert!(waiting(&store).await.is_empty());
    assert_eq!(asked(&store, &id).await.ended, Some(ended.clone()));
    // An older app or another device may still show the choices.
    let late = store
        .answer_room_question(answer(1, &id, false), &[vec![0]], &[], start())
        .await;
    assert!(late.is_err());
    assert_eq!(asked(&store, &id).await.answers, None);
    assert!(store.room_message(&id).await.unwrap().is_some());

    // Its Bot hears of it once.
    let bot = super::super::bot_assignment_store_tests::id(1);
    let told = store.untold_question_ends(&bot, 5).await.unwrap();
    assert_eq!((told.len(), &told[0].1), (1, &ended));
    let ids = [id];
    store.mark_question_ends_told(&ids, start()).await.unwrap();
    assert!(store
        .untold_question_ends(&bot, 5)
        .await
        .unwrap()
        .is_empty());
}

#[tokio::test]
async fn only_the_newest_question_about_the_same_matter_stays() {
    let (_dir, store) = room().await;
    let push = RoomAsk::confirmation("Push main?", "All");
    let first = ask(&store, 1, &push).await;
    let of_another = ask(&store, 2, &push).await;
    let again = ask(&store, 1, &push).await;
    assert_eq!(waiting(&store).await, [of_another.clone(), again.clone()]);
    let ended = asked(&store, &first).await.ended.unwrap();
    assert_eq!(ended.how, RoomQuestionEnd::Replaced);
    // In other words, it has to be named.
    let mut other = RoomAsk::confirmation("Push main with the fix?", "All");
    other.replaces = Some(again);
    let newest = ask(&store, 1, &other).await;
    assert_eq!(waiting(&store).await, [of_another.clone(), newest.clone()]);
    // Nobody replaces what another Bot asked.
    other.replaces = Some(of_another.clone());
    assert!(store
        .ask_the_user(&chat(1), "Lead", &other, start())
        .await
        .is_err());
    assert_eq!(waiting(&store).await, [of_another, newest]);
}

#[tokio::test]
async fn an_answer_that_is_taken_back_opens_the_question_again() {
    let (_dir, store) = room().await;
    let id = ask(&store, 1, &RoomAsk::confirmation("Push main?", "All")).await;
    let new = answer(1, &id, true);
    store
        .answer_room_question(new.clone(), &[vec![0]], &[], start())
        .await
        .unwrap();
    // Not before it was taken back.
    store.reopen_room_question(&new.id).await.unwrap();
    assert!(waiting(&store).await.is_empty());
    assert!(store
        .move_room_message(&new.id, RoomDelivery::Queued, RoomDelivery::Cancelled, None)
        .await
        .unwrap());
    store.reopen_room_question(&new.id).await.unwrap();
    let shown = asked(&store, &id).await;
    assert!(shown.open && shown.answers.is_none());
}

#[tokio::test]
async fn an_answer_in_words_is_known_as_one() {
    let (_dir, store) = room().await;
    let push = RoomAsk::confirmation("Push main?", "All");
    let question = ask(&store, 1, &push).await;
    let mut new = answer(1, &question, true);
    new.text = "Yes, but only after lunch".into();
    let post = |new: &NewRoomMessage| store.post_room_message(new.clone(), start());
    post(&new).await.unwrap();
    let shown = asked(&store, &question).await;
    let by = RoomAnsweredBy {
        id: new.id.clone(),
        text: Some(new.text.clone()),
    };
    assert_eq!(shown.answered_by, Some(by));
    assert!(!shown.open && shown.answers.is_none() && shown.ended.is_none());
    // Only the first message answered it.
    let mut later = answer(2, &question, false);
    later.text = "Thanks".into();
    post(&later).await.unwrap();
    assert_eq!(asked(&store, &question).await, shown);
    let read = store.room_questions_of(&[&question]).await.unwrap();
    assert_eq!(read[&question], shown);

    // Taken back before it left.
    store
        .move_room_message(&new.id, RoomDelivery::Queued, RoomDelivery::Cancelled, None)
        .await
        .unwrap();
    store.reopen_room_question(&new.id).await.unwrap();
    let again = asked(&store, &question).await;
    assert!(again.open && again.answered_by.is_none());

    // A choice names its message but has no words. An end without an answer
    // has no message.
    store
        .answer_room_question(answer(3, &question, true), &[vec![0]], &[], start())
        .await
        .unwrap();
    let chosen = asked(&store, &question).await.answered_by.unwrap();
    assert_eq!(chosen.text, None);
    let other = ask(&store, 1, &RoomAsk::confirmation("Tag it?", "All")).await;
    store
        .end_room_question(&other, &withdrawn("Done"), start())
        .await
        .unwrap();
    let mut late = answer(4, &other, false);
    late.text = "Too late".into();
    post(&late).await.unwrap();
    let ended = serde_json::to_value(asked(&store, &other).await).unwrap();
    assert!(ended.get("answeredBy").is_none());
}

#[tokio::test]
async fn an_answer_in_words_that_was_deleted_still_counts() {
    let (_dir, store) = room().await;
    let push = RoomAsk::confirmation("Push main?", "All");
    let question = ask(&store, 1, &push).await;
    let mut new = answer(1, &question, false);
    new.text = "Yes".into();
    store.post_room_message(new.clone(), start()).await.unwrap();
    sqlx::query("DELETE FROM roomMessages WHERE id=?")
        .bind(&new.id)
        .execute(store.pool())
        .await
        .unwrap();
    let by = asked(&store, &question).await.answered_by.unwrap();
    assert_eq!((by.id, by.text), (new.id, None));

    // Closed by a Host from before this was kept.
    let older = ask(&store, 1, &RoomAsk::confirmation("Tag it?", "All")).await;
    store.close_room_question(&older, start()).await.unwrap();
    let shown = asked(&store, &older).await;
    assert!(!shown.open && shown.answered_by.is_none());
}

#[tokio::test]
async fn questions_of_workers_wait_for_the_user_too() {
    let (_dir, store) = room().await;
    let work = reach(&store, 1, 1, &[State::Running]).await;
    let mut items = RoomAsk::confirmation("Go on?", "All").items;
    store
        .post_worker_question(&work, &items, start())
        .await
        .unwrap();
    let first = waiting(&store).await;
    items[0].question = "Really?".into();
    store
        .post_worker_question(&work, &items, start())
        .await
        .unwrap();
    let now = waiting(&store).await;
    assert_eq!((first.len(), now.len()), (1, 1));
    assert_ne!(first, now);
}
