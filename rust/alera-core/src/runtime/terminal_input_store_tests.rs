use super::super::bot_assignment_store_tests::{reach, start, store};
use super::super::*;
use BotAssignmentState as State;

#[tokio::test]
async fn typed_words_are_a_requirement_of_the_user_and_wake_the_bot_once() {
    let (_dir, store) = store().await;
    let item = reach(&store, 1, 1, &[State::Running, State::Reported]).await;
    let first = store
        .record_typed_words(&item.id, "部署", start())
        .await
        .unwrap();
    store
        .record_typed_words(&item.id, "再看一次", start())
        .await
        .unwrap();
    let all = store.bot_requirements(&item.id).await.unwrap();
    assert_eq!(all.len(), 3);
    assert_eq!(all[1].message_id.as_deref(), Some(first.id.as_str()));
    assert_eq!(all[1].author, Some(RoomAuthor::User));
    let wakes = store.queued_bot_wakes().await.unwrap();
    let typed = wakes
        .iter()
        .filter(|wake| wake.cause == BotWakeCause::UserTyped)
        .count();
    assert_eq!(typed, 1);
}

#[tokio::test]
async fn an_answer_in_the_terminal_says_nothing_of_the_user() {
    let (_dir, store) = store().await;
    let item = reach(&store, 1, 1, &[State::Running]).await;
    store.record_terminal_answer(&item, start()).await.unwrap();
    assert_eq!(store.bot_requirements(&item.id).await.unwrap().len(), 1);
    let wakes = store.queued_bot_wakes().await.unwrap();
    assert!(wakes
        .iter()
        .any(|wake| wake.cause == BotWakeCause::TerminalAnswered && wake.is_current(&item)));
}
