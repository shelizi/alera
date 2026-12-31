use super::super::bot_assignment_store_tests::{id, reach, start, store};
use super::super::room_store_tests::room;
use super::super::*;
use crate::management_acp::ManagementProvider;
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

async fn empty_room() -> (tempfile::TempDir, RuntimeStore) {
    let (directory, store) = room().await;
    store
        .edit_management_bots(None, |all| {
            all.bots.clear();
            Ok(())
        })
        .await
        .unwrap();
    (directory, store)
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
    assert_eq!((again.id, new), (first.id.clone(), false));
    let other = store.answer_room_question(answer(2, &shown.id), &answers, &[], start());
    assert!(other.await.is_err());
    let kept = store.room_questions(&shown.id).await.unwrap().unwrap();
    assert_eq!((kept.open, kept.answers), (false, Some(answers.to_vec())));
    assert_eq!(
        kept.answered_by,
        Some(super::super::RoomAnsweredBy {
            id: first.id.clone(),
            text: None,
        })
    );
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
    super::super::room_store::migrate_rooms(store.pool())
        .await
        .unwrap();
    let id: String = sqlx::query_scalar("SELECT messageId FROM roomQuestions")
        .fetch_one(store.pool())
        .await
        .unwrap();
    let kept = store.room_questions(&id).await.unwrap().unwrap();
    assert_eq!((kept.open, kept.own), (true, None));
}

#[tokio::test]
async fn a_bot_creation_is_applied_with_its_answer_once_even_after_restart() {
    let (directory, store) = empty_room().await;
    let lead_id = id(8100);
    let lead_chat = id(8101);
    store
        .create_management_session(&lead_chat, ManagementProvider::Codex, "Lead", true)
        .await
        .unwrap();
    store
        .edit_management_bots(None, |all| {
            all.bots.push(ManagementBot {
                id: lead_id.clone(),
                name: "Lead".into(),
                session_ids: vec![lead_chat.clone()],
                own_session_ids: vec![lead_chat.clone()],
                ..Default::default()
            });
            Ok(())
        })
        .await
        .unwrap();
    store.set_room_chat(&lead_id, &lead_chat).await.unwrap();
    let chat = store.room_chats().await.unwrap().remove(0);
    let proposal = RoomBotCreationProposal {
        bot_id: id(8102),
        home_session_id: id(8103),
        name: "Helper".into(),
        purpose: "Review changes".into(),
        avatar: "review".into(),
        provider: "codex".into(),
        model: Some("model-two".into()),
        effort: Some("high".into()),
    };
    let mut ask = RoomAsk::confirmation("Create Helper?", "It will review changes.");
    ask.confirm.as_mut().unwrap().bot_creation = Some(proposal.clone());
    let question = store
        .ask_the_user(&chat, "Lead", &ask, start())
        .await
        .unwrap();

    assert_eq!(store.management_bots().await.unwrap().bots.len(), 1);
    let make_answer = |n| NewRoomMessage {
        id: id(n),
        project_id: Some("project".into()),
        text: String::new(),
        reply_to: Some(question.clone()),
        ..Default::default()
    };
    let (first, inserted) = store
        .answer_bot_creation_question(make_answer(8104), true, start())
        .await
        .unwrap();
    assert!(inserted);
    assert_eq!(first.text, "Bot \"Helper\" was created.");
    let all = store.management_bots().await.unwrap();
    assert_eq!(all.bots.len(), 2);
    let created = all.bot(&proposal.bot_id).unwrap();
    assert_eq!(created.name, proposal.name);
    assert_eq!(created.purpose, proposal.purpose);
    assert_eq!(created.avatar.as_deref(), Some(proposal.avatar.as_str()));
    assert_eq!(
        created.provider.as_deref(),
        Some(proposal.provider.as_str())
    );
    assert_eq!(
        (&created.model, &created.effort),
        (&proposal.model, &proposal.effort)
    );

    let (again, inserted) = store
        .answer_bot_creation_question(make_answer(8105), true, start())
        .await
        .unwrap();
    assert_eq!((again.id, inserted), (first.id.clone(), false));
    drop(store);
    let restarted = RuntimeStore::open(directory.path()).await.unwrap();
    let (after_restart, inserted) = restarted
        .answer_bot_creation_question(make_answer(8106), true, start())
        .await
        .unwrap();
    assert_eq!((after_restart.id, inserted), (first.id, false));
    assert_eq!(restarted.management_bots().await.unwrap().bots.len(), 2);
}

#[tokio::test]
async fn cancelling_a_bot_creation_never_saves_the_frozen_draft() {
    let (_directory, store) = empty_room().await;
    let lead_id = id(8200);
    let lead_chat = id(8201);
    store
        .create_management_session(&lead_chat, ManagementProvider::Codex, "Lead", true)
        .await
        .unwrap();
    store
        .edit_management_bots(None, |all| {
            all.bots.push(ManagementBot {
                id: lead_id.clone(),
                name: "Lead".into(),
                session_ids: vec![lead_chat.clone()],
                own_session_ids: vec![lead_chat.clone()],
                ..Default::default()
            });
            Ok(())
        })
        .await
        .unwrap();
    store.set_room_chat(&lead_id, &lead_chat).await.unwrap();
    let chat = store.room_chats().await.unwrap().remove(0);
    let proposal = RoomBotCreationProposal {
        bot_id: id(8202),
        home_session_id: id(8203),
        name: "Cancelled".into(),
        purpose: String::new(),
        avatar: "bot".into(),
        provider: "codex".into(),
        model: None,
        effort: None,
    };
    let mut ask = RoomAsk::confirmation("Create Cancelled?", "The Bot will be saved.");
    ask.confirm.as_mut().unwrap().bot_creation = Some(proposal);
    let question = store
        .ask_the_user(&chat, "Lead", &ask, start())
        .await
        .unwrap();
    let answer = NewRoomMessage {
        id: id(8204),
        project_id: Some("project".into()),
        text: String::new(),
        reply_to: Some(question.clone()),
        ..Default::default()
    };
    let (cancelled, _) = store
        .answer_bot_creation_question(answer, false, start())
        .await
        .unwrap();
    assert_eq!(
        cancelled.text,
        "Bot creation for \"Cancelled\" was cancelled."
    );
    assert_eq!(store.management_bots().await.unwrap().bots.len(), 1);
    let asked = store.room_questions(&question).await.unwrap().unwrap();
    assert_eq!((asked.open, asked.answers), (false, Some(vec![vec![1]])));
}

#[tokio::test]
async fn a_stale_bot_name_or_limit_refuses_the_frozen_creation_atomically() {
    let (_directory, store) = empty_room().await;
    let lead_id = id(8300);
    let lead_chat = id(8301);
    store
        .create_management_session(&lead_chat, ManagementProvider::Codex, "Lead", true)
        .await
        .unwrap();
    store
        .edit_management_bots(None, |all| {
            all.bots.push(ManagementBot {
                id: lead_id.clone(),
                name: "Lead".into(),
                session_ids: vec![lead_chat.clone()],
                own_session_ids: vec![lead_chat.clone()],
                ..Default::default()
            });
            Ok(())
        })
        .await
        .unwrap();
    store.set_room_chat(&lead_id, &lead_chat).await.unwrap();
    let chat = store.room_chats().await.unwrap().remove(0);
    let proposal = RoomBotCreationProposal {
        bot_id: id(8302),
        home_session_id: id(8303),
        name: "Helper".into(),
        purpose: String::new(),
        avatar: "bot".into(),
        provider: "codex".into(),
        model: None,
        effort: None,
    };
    let mut ask = RoomAsk::confirmation("Create Helper?", "The Bot will be saved.");
    ask.confirm.as_mut().unwrap().bot_creation = Some(proposal.clone());
    let question = store
        .ask_the_user(&chat, "Lead", &ask, start())
        .await
        .unwrap();
    let answer = |n| NewRoomMessage {
        id: id(n),
        project_id: Some("project".into()),
        text: String::new(),
        reply_to: Some(question.clone()),
        ..Default::default()
    };

    store
        .edit_management_bots(None, |all| {
            all.bots.push(ManagementBot {
                id: id(8304),
                name: "helper".into(),
                ..Default::default()
            });
            Ok(())
        })
        .await
        .unwrap();
    assert!(store
        .answer_bot_creation_question(answer(8305), true, start())
        .await
        .is_err());
    assert!(store.room_questions(&question).await.unwrap().unwrap().open);
    store
        .edit_management_bots(None, |all| {
            all.bots.retain(|bot| bot.id != id(8304));
            for n in 0..(MAX_MANAGEMENT_BOTS - 1) {
                all.bots.push(ManagementBot {
                    id: id(8400 + n as u32),
                    name: format!("Filler {n}"),
                    ..Default::default()
                });
            }
            Ok(())
        })
        .await
        .unwrap();
    assert_eq!(
        store.management_bots().await.unwrap().bots.len(),
        MAX_MANAGEMENT_BOTS
    );
    assert!(store
        .answer_bot_creation_question(answer(8306), true, start())
        .await
        .is_err());
    assert!(store.room_questions(&question).await.unwrap().unwrap().open);
}
