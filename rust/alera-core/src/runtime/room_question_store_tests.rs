use super::bot_assignment_store_tests::{id, reach, start, store};
use super::room_store_tests::room;
use super::*;
use BotAssignmentState as State;

fn question(multiple: bool, labels: &[&str]) -> RoomQuestion {
    RoomQuestion {
        question: "Which?".into(),
        multiple,
        options: labels
            .iter()
            .map(|label| RoomOption {
                label: (*label).into(),
                description: String::new(),
            })
            .collect(),
    }
}

fn answer(n: u32, question: &str) -> NewRoomMessage {
    NewRoomMessage {
        id: id(7000 + n),
        project_id: Some("project".into()),
        workspace_id: None,
        text: String::new(),
        reply_to: Some(question.into()),
        target: None,
        ..Default::default()
    }
}

fn follow(bot: u32, n: u32) -> (NewBotAssignment, FollowedTerminal) {
    let new = NewBotAssignment {
        id: id(1000 + n),
        bot_id: id(bot),
        chat_id: id(10 + bot),
        title: None,
        task: "Fix CI".into(),
        project_id: "project".into(),
        workspace_id: "workspace-1".into(),
        workspace_instance_id: "instance-1".into(),
        workspace_name: "Workspace 1".into(),
        profile_id: String::new(),
        profile_name: "Claude Code".into(),
        agent_type: "claude".into(),
    };
    let terminal = FollowedTerminal {
        tab_id: format!("tab-{n}"),
        session_id: format!("own-{n}"),
        session_instance: 1,
        conversation_id: None,
        native_id: None,
        activity: FollowedActivity::Working,
    };
    (new, terminal)
}

#[test]
fn only_questions_that_can_be_shown_are_accepted() {
    let yes_no = question(false, &["Yes", "No"]);
    assert!(check_room_questions(&[yes_no.clone()]).is_ok());
    assert!(check_room_questions(&[]).is_err());
    assert!(check_room_questions(&vec![yes_no.clone(); 5]).is_err());
    for labels in [
        &["Yes"][..],
        &["Yes", " Yes "],
        &["Yes", ""],
        &["Yes", "a\nb"],
    ] {
        assert!(check_room_questions(&[question(false, labels)]).is_err());
    }
    let mut long = yes_no;
    long.question = "?".repeat(1001);
    assert!(check_room_questions(&[long]).is_err());
}

#[tokio::test]
async fn a_repeated_answer_is_the_same_message_and_another_one_is_refused() {
    let (_dir, store) = room().await;
    let work = reach(&store, 1, 1, &[State::Running]).await;
    let asked = [question(false, &["A", "B"]), question(true, &["C", "D"])];
    assert!(store
        .post_worker_question(&work, &asked, start())
        .await
        .unwrap());
    assert!(!store
        .post_worker_question(&work, &asked, start())
        .await
        .unwrap());
    let page = RoomPage {
        project: Some("project"),
        limit: 100,
        ..Default::default()
    };
    let shown = store.room_messages(page).await.unwrap();
    let shown = shown.last().unwrap();
    assert_eq!(shown.text, "Which?\n\n- A\n- B\n\nWhich?\n\n- C\n- D");
    let answers = [vec![1], vec![0, 1]];
    let (first, new) = store
        .answer_room_question(answer(1, &shown.id), &answers, &[], start())
        .await
        .unwrap();
    assert!(new);
    assert_eq!(first.text, "Which? B\nWhich? C, D");
    let (again, new) = store
        .answer_room_question(answer(1, &shown.id), &answers, &[], start())
        .await
        .unwrap();
    assert_eq!((again.id, new), (first.id, false));
    let other = store.answer_room_question(answer(2, &shown.id), &answers, &[], start());
    assert!(other.await.is_err());
    let kept = store.room_questions(&shown.id).await.unwrap().unwrap();
    assert_eq!((kept.open, kept.answers), (false, Some(answers.to_vec())));
}

#[tokio::test]
async fn followed_agents_take_no_slot_and_have_one_bot() {
    let (_dir, store) = room().await;
    for n in 1..=20 {
        let (new, terminal) = follow(1, n);
        let item = store.follow_agent(new, terminal, start()).await.unwrap();
        assert!(item.is_followed());
    }
    let (new, terminal) = follow(1, 21);
    assert!(store.follow_agent(new, terminal, start()).await.is_err());
    let (new, terminal) = follow(2, 1);
    let taken = NewBotAssignment {
        id: id(1100),
        ..new
    };
    assert!(store.follow_agent(taken, terminal, start()).await.is_err());
    // Two workers still fit, also in the same worktree.
    reach(&store, 1, 1001, &[State::Running]).await;
    store
        .check_bot_dispatch(&id(1), "workspace-1")
        .await
        .unwrap();

    assert!(!store.unfollow_agent(Some(&id(2)), &id(1001)).await.unwrap());
    assert!(!store.unfollow_agent(Some(&id(1)), &id(2001)).await.unwrap());
    assert!(store.unfollow_agent(Some(&id(1)), &id(1001)).await.unwrap());
}

#[tokio::test]
async fn an_older_database_gets_the_questions() {
    let (dir, store) = store().await;
    sqlx::query("DROP TABLE roomQuestions")
        .execute(store.pool())
        .await
        .unwrap();
    drop(store);
    let store = RuntimeStore::open(dir.path()).await.unwrap();
    assert!(store.room_questions("none").await.unwrap().is_none());
}

#[tokio::test]
async fn an_own_answer_is_kept_with_its_question() {
    let (_dir, store) = room().await;
    let work = reach(&store, 1, 1, &[State::Running]).await;
    let asked = [question(false, &["A", "B"]), question(true, &["C", "D"])];
    store
        .post_worker_question(&work, &asked, start())
        .await
        .unwrap();
    let page = RoomPage {
        project: Some("project"),
        limit: 100,
        ..Default::default()
    };
    let shown = store.room_messages(page).await.unwrap();
    let shown = shown.last().unwrap().id.clone();
    let own = |text: &str| Some(text.to_owned());
    for (choices, own) in [
        // One choice or own words, not both.
        ([vec![0], vec![0]], vec![own("E"), None]),
        ([vec![], vec![0]], vec![own("  "), None]),
        ([vec![], vec![0]], vec![None, None]),
        ([vec![], vec![0]], vec![own("E")]),
        ([vec![], vec![0]], vec![own(&"E".repeat(2001)), None]),
        ([vec![], vec![0]], vec![own("\u{1b}[A"), None]),
    ] {
        let refused = store.answer_room_question(answer(1, &shown), &choices, &own, start());
        assert!(refused.await.is_err(), "{choices:?} {own:?}");
    }
    let choices = [vec![], vec![1]];
    let own = [own(" E\r\nand F "), own("G")];
    let text = store
        .room_answer_text(&shown, &choices, &own)
        .await
        .unwrap();
    let (sent, _) = store
        .answer_room_question(answer(1, &shown), &choices, &own, start())
        .await
        .unwrap();
    assert_eq!(sent.text, text);
    assert_eq!(
        text,
        "Which? Other (typed by the user): E\n  and F\nWhich? D, Other (typed by the user): G"
    );
    let kept = store.room_questions(&shown).await.unwrap().unwrap();
    assert_eq!(kept.answers, Some(choices.to_vec()));
    assert_eq!(
        kept.own,
        Some(vec![Some("E\nand F".into()), Some("G".into())])
    );
}

#[tokio::test]
async fn questions_from_before_own_answers_are_still_read() {
    let (_dir, store) = room().await;
    let work = reach(&store, 1, 1, &[State::Running]).await;
    store
        .post_worker_question(&work, &[question(false, &["A", "B"])], start())
        .await
        .unwrap();
    sqlx::query("ALTER TABLE roomQuestions DROP COLUMN own")
        .execute(store.pool())
        .await
        .unwrap();
    super::room_store::migrate_rooms(store.pool())
        .await
        .unwrap();
    let id: String = sqlx::query_scalar("SELECT messageId FROM roomQuestions")
        .fetch_one(store.pool())
        .await
        .unwrap();
    let kept = store.room_questions(&id).await.unwrap().unwrap();
    assert_eq!((kept.open, kept.own), (true, None));
}
