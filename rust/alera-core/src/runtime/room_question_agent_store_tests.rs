use super::super::bot_assignment_store_tests::{id, start};
use super::super::room_store_tests::room;
use super::super::*;

fn chat() -> RoomChat {
    RoomChat {
        chat_id: id(11),
        project_id: None,
        bot_id: id(1),
        posted_sequence: 0,
    }
}

fn ask_to_send(words: &str) -> RoomAsk {
    RoomAsk {
        agent: Some(RoomQuestionAgent {
            project_id: "project".into(),
            tab_id: "tab".into(),
            send: Some(words.into()),
            ..Default::default()
        }),
        ..RoomAsk::confirmation("Send this?", "The Agent may push.")
    }
}

fn press(n: u32, question: &str) -> NewRoomMessage {
    NewRoomMessage {
        id: id(7000 + n),
        reply_to: Some(question.into()),
        ..Default::default()
    }
}

#[tokio::test]
async fn a_press_is_stored_once_with_who_and_what_became_of_it() {
    let (_dir, store) = room().await;
    let ask = ask_to_send("Yes, push it.");
    let question = store
        .ask_the_user(&chat(), "Lead", &ask, start())
        .await
        .unwrap();
    assert_eq!(store.open_question_tabs().await.unwrap(), ["tab"]);

    let (_, first) = store
        .agree_to_send(press(1, &question), "This computer", start())
        .await
        .unwrap();
    assert!(first);
    assert!(store.open_question_tabs().await.unwrap().is_empty());
    let (_, again) = store
        .agree_to_send(press(1, &question), "This computer", start())
        .await
        .unwrap();
    assert!(!again);
    assert!(store
        .agree_to_send(press(2, &question), "This computer", start())
        .await
        .is_err());

    assert!(store
        .finish_question_send(&question, RoomSendState::Sent, None)
        .await
        .unwrap());
    assert!(!store
        .finish_question_send(&question, RoomSendState::Failed, Some("late"))
        .await
        .unwrap());
    let shown = store.room_questions(&question).await.unwrap().unwrap();
    let agent = shown.agent.unwrap();
    assert_eq!(agent.send.as_deref(), Some("Yes, push it."));
    let sent = agent.sent.unwrap();
    assert_eq!(sent.by, "This computer");
    assert_eq!(sent.state, RoomSendState::Sent);
}

#[tokio::test]
async fn a_send_that_a_host_left_behind_is_not_claimed_either_way() {
    let (_dir, store) = room().await;
    let question = store
        .ask_the_user(&chat(), "Lead", &ask_to_send("Go."), start())
        .await
        .unwrap();
    store
        .agree_to_send(press(1, &question), "This computer", start())
        .await
        .unwrap();
    store.forget_unfinished_sends().await.unwrap();
    let shown = store.room_questions(&question).await.unwrap().unwrap();
    let sent = shown.agent.unwrap().sent.unwrap();
    assert_eq!(sent.state, RoomSendState::Unknown);
}

#[test]
fn words_with_unseen_characters_are_refused() {
    assert!(check_agent_words("line one\nline two").is_ok());
    for words in ["", "  ", "a\tb", "a\u{1b}[2J", "ok\u{202E}no", "a\u{200B}b"] {
        assert!(check_agent_words(words).is_err(), "{words:?}");
    }
}
