#![cfg(test)]

use super::bot_assignment_store_tests::{id, reach, start, store};
use super::*;
use BotAssignmentState as State;

pub(super) async fn room() -> (tempfile::TempDir, RuntimeStore) {
    let (dir, store) = store().await;
    for project in ["project", "other"] {
        store
            .upsert_project(Project {
                id: project.into(),
                name: project.to_uppercase(),
                repo_path: dir.path().join(project).to_string_lossy().into_owned(),
                created_at: start(),
                updated_at: start(),
                kind: ProjectKind::Folder,
            })
            .await
            .unwrap();
    }
    (dir, store)
}

fn say(n: u32, text: &str, target: Option<(RoomTargetKind, String)>) -> NewRoomMessage {
    NewRoomMessage {
        id: id(5000 + n),
        project_id: Some("project".into()),
        workspace_id: None,
        text: text.into(),
        reply_to: None,
        target: target.map(|(kind, id)| RoomTarget {
            kind,
            id,
            name: "Someone".into(),
        }),
        ..Default::default()
    }
}

async fn all(store: &RuntimeStore) -> Vec<RoomMessage> {
    let page = RoomPage {
        project: Some("project"),
        limit: 100,
        ..Default::default()
    };
    store.room_messages(page).await.unwrap()
}

#[tokio::test]
async fn what_happens_to_work_is_posted_once_with_what_was_said() {
    let (_dir, store) = room().await;
    let work = reach(&store, 1, 1, &[State::Running, State::Reported]).await;
    let ask = say(
        1,
        "Add a test",
        Some((RoomTargetKind::Assignment, work.id.clone())),
    );
    let ask = store.post_room_message(ask, start()).await.unwrap();
    for (from, to) in [
        (RoomDelivery::Queued, RoomDelivery::Sending),
        (RoomDelivery::Sending, RoomDelivery::Delivered),
    ] {
        assert!(store
            .move_room_message(&ask.id, from, to, None)
            .await
            .unwrap());
    }
    for event in [
        BotAssignmentEvent::Resumed,
        BotAssignmentEvent::Reported {
            report: Some("Second".into()),
        },
        BotAssignmentEvent::Reported {
            report: Some("Repeated Hook".into()),
        },
    ] {
        store
            .advance_bot_assignment(&work.id, event, start())
            .await
            .unwrap();
    }
    let messages = all(&store).await;
    let events: Vec<_> = messages
        .iter()
        .map(|message| (message.event, message.text.as_str()))
        .collect();
    assert_eq!(
        events,
        [
            (Some(State::Running), "Fix the sidebar order"),
            (Some(State::Reported), "Done"),
            (None, "Add a test"),
            (Some(State::Reported), "Second"),
        ]
    );
    assert_eq!(messages[2].delivery, Some(RoomDelivery::Answered));
    assert_eq!(messages[3].reply_to.as_deref(), Some(&*ask.id));
    let thread = store.room_thread(&messages[3].id, 5).await.unwrap();
    assert_eq!(thread.len(), 2);
    let summaries = store.room_summaries().await.unwrap();
    let room = summaries.iter().find(|room| room.project_id == "project");
    assert_eq!(room.unwrap().unread, 3);
    let last = messages[3].sequence;
    store.mark_room_read(Some("project"), last).await.unwrap();
    store.mark_room_read(Some("project"), 1).await.unwrap();
    let summaries = store.room_summaries().await.unwrap();
    assert!(summaries.iter().all(|room| room.unread == 0));
    assert_eq!(store.room_state().await.unwrap().unread, 0);
}

#[tokio::test]
async fn a_report_leaves_open_what_it_does_not_answer() {
    let (_dir, store) = room().await;
    let work = reach(&store, 1, 1, &[State::Running]).await;
    let mut sent = Vec::new();
    for (n, text) in [(1, "OK"), (2, "Say OK when the\nbuild is fixed")] {
        let target = Some((RoomTargetKind::Assignment, work.id.clone()));
        let ask = say(n, text, target);
        let ask = store.post_room_message(ask, start()).await.unwrap();
        for (from, to) in [
            (RoomDelivery::Queued, RoomDelivery::Sending),
            (RoomDelivery::Sending, RoomDelivery::Delivered),
        ] {
            let moved = store.move_room_message(&ask.id, from, to, None).await;
            assert!(moved.unwrap());
        }
        sent.push(ask.id);
    }
    let open = store.delivered_assignment_messages(&work.id).await;
    let open: Vec<_> = open.unwrap().into_iter().map(|sent| sent.id).collect();
    assert_eq!(open, sent);
    let report = |text: &str| BotAssignmentEvent::Reported {
        report: Some(text.into()),
    };
    let delivery = |id: String| {
        let store = store.clone();
        async move { store.room_message(&id).await.unwrap().unwrap().delivery }
    };

    let left = Unanswered::Messages(&open[1..]);
    store
        .advance_leaving_unanswered(&work.id, report("OK"), left, start())
        .await
        .unwrap();
    assert_eq!(
        delivery(sent[0].clone()).await,
        Some(RoomDelivery::Answered)
    );
    assert_eq!(
        delivery(sent[1].clone()).await,
        Some(RoomDelivery::Delivered)
    );
    let last = all(&store).await.pop().unwrap();
    assert_eq!(last.reply_to.as_deref(), Some(&*sent[0]));

    for (unanswered, now) in [
        (Unanswered::All, RoomDelivery::Delivered),
        (Unanswered::Messages(&[]), RoomDelivery::Answered),
    ] {
        store
            .advance_bot_assignment(&work.id, BotAssignmentEvent::Resumed, start())
            .await
            .unwrap();
        store
            .advance_leaving_unanswered(&work.id, report("Next"), unanswered, start())
            .await
            .unwrap();
        assert_eq!(delivery(sent[1].clone()).await, Some(now));
    }
}

#[tokio::test]
async fn work_that_goes_on_takes_only_what_was_not_read_before() {
    let (_dir, store) = room().await;
    let old = reach(&store, 1, 1, &[State::Running]).await;
    let mut sent = Vec::new();
    for text in ["Fix the build", "Now the docs"] {
        let message = store.post_bot_instruction("Bot", &old, text, None, start());
        let message = message.await.unwrap().id;
        for (from, to) in [
            (RoomDelivery::Queued, RoomDelivery::Sending),
            (RoomDelivery::Sending, RoomDelivery::Delivered),
        ] {
            let moved = store.move_room_message(&message, from, to, None).await;
            assert!(moved.unwrap());
        }
        sent.push(message);
    }
    store
        .advance_leaving_unanswered(
            &old.id,
            BotAssignmentEvent::Reported {
                report: Some("OK".into()),
            },
            Unanswered::Messages(&sent),
            start(),
        )
        .await
        .unwrap();
    let accept = BotAssignmentEvent::Accepted {
        by: BotAssignmentAccepter::User,
        evidence: "Seen".into(),
    };
    store
        .advance_bot_assignment(&old.id, accept, start())
        .await
        .unwrap();

    let begun = ContinuedTurn::Begun(&sent[..1]);
    let new = store
        .continue_accepted_assignment(&old.id, Some("Now the docs"), begun, start())
        .await
        .unwrap()
        .unwrap();
    for (work, message) in [(&old.id, &sent[0]), (&new.id, &sent[1])] {
        let stored = store.room_message(message).await.unwrap().unwrap();
        assert_eq!(stored.delivery, Some(RoomDelivery::Delivered));
        assert_eq!(&stored.target.unwrap().id, work);
        let asked = store.bot_requirements(work).await.unwrap();
        let asked: Vec<_> = asked
            .into_iter()
            .filter_map(|asked| asked.message_id)
            .collect();
        assert_eq!(&asked, std::slice::from_ref(message));
    }
}

#[tokio::test]
async fn reading_everything_reads_each_project() {
    let (_dir, store) = room().await;
    reach(&store, 1, 1, &[State::Running, State::Reported]).await;
    assert_eq!(store.room_state().await.unwrap().unread, 2);
    let last = all(&store).await.last().unwrap().sequence;
    store.mark_room_read(None, last).await.unwrap();
    assert_eq!(store.room_state().await.unwrap().unread, 0);
    let summaries = store.room_summaries().await.unwrap();
    assert!(summaries.iter().all(|room| room.unread == 0));
}

#[tokio::test]
async fn groups_of_projects_become_one() {
    let (dir, store) = room().await;
    let bot = Some((RoomTargetKind::Bot, id(1)));
    let ask = store
        .post_room_message(say(1, "Status?", bot), start())
        .await
        .unwrap();
    // The tables as they were when each project had its own group.
    for statement in [
        "DROP TABLE roomMessageCopies",
        "DROP TABLE roomMessages",
        "DROP TABLE roomChats",
        "DROP TABLE roomState",
        "CREATE TABLE roomMessages (sequence INTEGER PRIMARY KEY AUTOINCREMENT,id TEXT NOT NULL UNIQUE,projectId TEXT NOT NULL REFERENCES projects(id) ON DELETE CASCADE,workspaceId TEXT,author TEXT NOT NULL,authorId TEXT,authorName TEXT NOT NULL,text TEXT NOT NULL,replyTo TEXT,event TEXT,assignmentId TEXT,turnSequence INTEGER,targetKind TEXT,targetId TEXT,targetName TEXT,delivery TEXT,problem TEXT,createdAt TEXT NOT NULL,UNIQUE(assignmentId,event,turnSequence))",
        "CREATE TABLE roomChats (chatId TEXT PRIMARY KEY,projectId TEXT NOT NULL REFERENCES projects(id) ON DELETE CASCADE,botId TEXT NOT NULL,postedSequence INTEGER NOT NULL DEFAULT 0,UNIQUE(projectId,botId))",
        "INSERT INTO rooms(projectId,leadBotId) VALUES('project','lead'),('other',NULL)",
    ] {
        sqlx::query(statement).execute(store.pool()).await.unwrap();
    }
    sqlx::query("INSERT INTO roomMessages(sequence,id,projectId,author,authorName,text,targetKind,targetId,targetName,delivery,createdAt) VALUES(7,?,'project','user','You','Status?','bot',?,'Scout','answering',?)")
        .bind(&ask.id).bind(id(1)).bind(ask.created_at.to_rfc3339())
        .execute(store.pool()).await.unwrap();
    sqlx::query(
        "INSERT INTO roomChats(chatId,projectId,botId,postedSequence) VALUES(?,'project',?,3)",
    )
    .bind(id(11))
    .bind(id(1))
    .execute(store.pool())
    .await
    .unwrap();
    // Twice, as with the next start.
    for _ in 0..2 {
        super::room_store::migrate_rooms(store.pool())
            .await
            .unwrap();
    }
    let kept = store.room_message(&ask.id).await.unwrap().unwrap();
    assert_eq!((kept.sequence, &*kept.text), (7, "Status?"));
    assert_eq!(kept.chat_id, Some(id(11)));
    let lead = store.room_state().await.unwrap().lead_bot_id;
    assert_eq!(lead.as_deref(), Some("lead"));
    // Its workers may still report there, beside the chat for everything.
    store.set_room_chat(&id(1), &id(12)).await.unwrap();
    store.set_room_chat(&id(1), &id(13)).await.unwrap();
    let chats = store.room_chats().await.unwrap();
    let chats: Vec<_> = chats
        .iter()
        .map(|chat| (chat.chat_id.clone(), chat.project_id.as_deref()))
        .collect();
    assert_eq!(chats, [(id(11), Some("project")), (id(13), None)]);
    let mut general = say(2, "For all projects", None);
    general.project_id = None;
    let general = store.post_room_message(general, start()).await.unwrap();
    assert!(general.sequence > 7);
    assert_eq!(all(&store).await.len(), 1);
    drop(dir);
}

#[tokio::test]
async fn an_app_can_repeat_a_message_but_not_change_it() {
    let (_dir, store) = room().await;
    let first = store.post_room_message(say(1, "Hi", None), start()).await;
    let again = store.post_room_message(say(1, "Hi", None), start()).await;
    assert_eq!(first.unwrap(), again.unwrap());
    let changed = store.post_room_message(say(1, "Ho", None), start()).await;
    assert!(changed.is_err());
    let mut gone = say(2, "Hi", None);
    gone.reply_to = Some(id(5009));
    assert!(store.post_room_message(gone, start()).await.is_err());
    assert_eq!(all(&store).await.len(), 1);
}

#[tokio::test]
async fn an_answer_and_the_place_it_was_read_to_are_stored_together() {
    let (_dir, store) = room().await;
    let bot = Some((RoomTargetKind::Bot, id(1)));
    let ask = store
        .post_room_message(say(1, "Status?", bot), start())
        .await
        .unwrap();
    for (from, to) in [
        (RoomDelivery::Queued, RoomDelivery::Sending),
        (RoomDelivery::Sending, RoomDelivery::Answering),
    ] {
        assert!(store
            .move_room_message(&ask.id, from, to, None)
            .await
            .unwrap());
    }
    store.set_room_chat(&id(1), &id(11)).await.unwrap();
    let chat = store.room_chats().await.unwrap().remove(0);
    let answer = || {
        Some(RoomAnswer {
            bot_name: "Bot 1".into(),
            text: "All good".into(),
            about: None,
        })
    };
    let asked = [ask.id.clone()];
    let state = RoomDelivery::Answered;
    let post = |until| store.post_room_answer(&chat, until, answer(), &asked, state, None, start());
    assert!(post(7).await.unwrap());
    // The same turn again, as after a restart.
    assert!(!post(7).await.unwrap());
    let messages = all(&store).await;
    assert_eq!(messages.len(), 2);
    assert_eq!(messages[0].delivery, Some(RoomDelivery::Answered));
    assert_eq!(messages[1].reply_to.as_deref(), Some(&*ask.id));

    // It was answered, so nothing said during a turn answers it again.
    let early = answer().unwrap();
    let again = store.post_early_room_answer(&chat, early, &asked, start());
    assert!(!again.await.unwrap());
    assert_eq!(all(&store).await.len(), 2);

    let bot = Some((RoomTargetKind::Bot, id(1)));
    let late = store
        .post_room_message(say(2, "And now?", bot), start())
        .await;
    store
        .edit_management_bots(None, |all| {
            all.bots.remove(0);
            Ok(())
        })
        .await
        .unwrap();
    let late = store
        .room_message(&late.unwrap().id)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(late.delivery, Some(RoomDelivery::Failed));
    assert!(store.room_chats().await.unwrap().is_empty());
}

#[tokio::test]
async fn words_on_the_way_are_stored_once_and_give_way_to_the_answer() {
    let (_dir, store) = room().await;
    assert!(!store.room_state().await.unwrap().live_replies);
    store.set_room_live_replies(true).await.unwrap();
    assert!(store.room_state().await.unwrap().live_replies);
    let ask = store
        .post_room_message(say(1, "Fix it", None), start())
        .await
        .unwrap();
    store.set_room_chat(&id(1), &id(9)).await.unwrap();
    let chat = store.room_chats().await.unwrap().remove(0);
    let said = |text: &str| RoomAnswer {
        bot_name: "Lead".into(),
        text: text.into(),
        about: None,
    };
    for (step, text) in [(id(20), "I look."), (id(21), "Done.")] {
        for new in [true, false] {
            let posted = store.post_room_step(&chat, &step, said(text), Some(&ask.id), start());
            assert_eq!(posted.await.unwrap(), new);
        }
    }
    let last = id(21);
    let asked = [ask.id.clone()];
    let state = RoomDelivery::Answered;
    let answer = Some(said("Done."));
    assert!(store
        .post_room_answer(&chat, 5, answer, &asked, state, Some(&last), start())
        .await
        .unwrap());
    let texts: Vec<_> = all(&store).await.into_iter().map(|m| m.text).collect();
    assert_eq!(texts, ["Fix it", "I look.", "Done."]);
}

/// Asked with each look at the Bots, so it must not read all messages.
#[tokio::test]
async fn the_last_message_of_the_user_is_found_without_reading_the_others() {
    let (_dir, store) = room().await;
    assert_eq!(store.last_message_of_the_user().await.unwrap(), None);
    let at = |minutes| start() + chrono::Duration::minutes(minutes);
    let bot = || Some((RoomTargetKind::Bot, id(1)));
    for (n, target, when) in [(1, bot(), 5), (2, bot(), 3), (3, None, 9)] {
        store
            .post_room_message(say(n, "Go on", target), at(when))
            .await
            .unwrap();
    }
    assert_eq!(store.last_message_of_the_user().await.unwrap(), Some(at(5)));
    let plan: Vec<(i64, i64, i64, String)> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "EXPLAIN QUERY PLAN {}",
        super::keep_warm_store::LAST_USER_MESSAGE
    )))
    .fetch_all(store.pool())
    .await
    .unwrap();
    assert!(
        plan.iter()
            .any(|step| step.3.contains("INDEX roomMessageUserIdx")),
        "{plan:?}"
    );
}

/// Asked while an event of a worker is written, however many messages there are.
#[tokio::test]
async fn the_message_of_a_work_is_found_without_reading_the_others() {
    let (_dir, store) = room().await;
    let plan: Vec<(i64, i64, i64, String)> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "EXPLAIN QUERY PLAN {}",
        super::room_store::LAST_TOLD
    )))
    .bind("work")
    .fetch_all(store.pool())
    .await
    .unwrap();
    assert!(
        plan.iter()
            .any(|step| step.3.contains("INDEX roomMessageWorkIdx")),
        "{plan:?}"
    );
}
