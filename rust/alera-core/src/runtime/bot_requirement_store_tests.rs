use super::super::bot_assignment_store_tests::{id, reach, start, store};
use super::super::*;
use chrono::Duration;
use BotAssignmentState as State;
use BotRequirementState as Step;

async fn tell(store: &RuntimeStore, item: &BotAssignment, text: &str) -> String {
    let message = store
        .post_bot_instruction("Bot", item, text, None, start())
        .await
        .unwrap();
    message.id
}

/// The room keeps messages of known projects only.
async fn project(store: &RuntimeStore) {
    store
        .upsert_project(Project {
            id: "project".into(),
            name: "Project".into(),
            repo_path: "/project".into(),
            created_at: start(),
            updated_at: start(),
            kind: ProjectKind::Folder,
        })
        .await
        .unwrap();
}

#[tokio::test]
async fn queued_project_dispatch_note_is_claimed_once_and_released_on_cancel() {
    let (_dir, store) = store().await;
    project(&store).await;
    let item = reach(&store, 1, 1, &[State::Running]).await;
    let first = store
        .post_bot_instruction_with_dispatch_note(
            "Bot",
            &item,
            "Fix CI",
            None,
            Some("Keep the log."),
            start(),
        )
        .await
        .unwrap();
    let second = store
        .post_bot_instruction_with_dispatch_note(
            "Bot",
            &item,
            "Check CI",
            None,
            Some("Keep the log."),
            start(),
        )
        .await
        .unwrap();
    assert!(first
        .text
        .ends_with("Project dispatch instructions:\nKeep the log."));
    assert_eq!(second.text, "Check CI");
    store
        .move_room_message(
            &first.id,
            RoomDelivery::Queued,
            RoomDelivery::Cancelled,
            None,
        )
        .await
        .unwrap();
    let retried = store
        .post_bot_instruction_with_dispatch_note(
            "Bot",
            &item,
            "Retry CI",
            None,
            Some("Keep the log."),
            start(),
        )
        .await
        .unwrap();
    assert!(retried
        .text
        .ends_with("Project dispatch instructions:\nKeep the log."));
}

#[tokio::test]
async fn every_instruction_is_a_requirement_that_only_the_bot_finishes() {
    let (_dir, store) = store().await;
    project(&store).await;
    let item = reach(&store, 1, 1, &[State::Running]).await;
    let second = tell(&store, &item, "Add a test").await;
    let third = tell(&store, &item, "And a note").await;
    store
        .move_room_message(&third, RoomDelivery::Queued, RoomDelivery::Cancelled, None)
        .await
        .unwrap();
    let all = store.bot_requirements(&item.id).await.unwrap();
    assert_eq!(all.len(), 3);
    assert_eq!((&all[0].id, &all[0].text), (&item.id, &item.task));
    assert_eq!(all[1].delivery, Some(RoomDelivery::Queued));
    assert!(all.iter().all(|entry| entry.state == Step::NotStarted));

    let set = |id: String, state| {
        let (store, item) = (store.clone(), item.id.clone());
        async move {
            store
                .set_bot_requirement(&item, &id, state, Some("Seen"), start())
                .await
                .unwrap()
        }
    };
    assert!(set(item.id.clone(), Step::Done).await);
    assert!(set(second, Step::InProgress).await);
    assert!(!set(id(99), Step::Done).await);
    // A report changes nothing here.
    let report = BotAssignmentEvent::Reported { report: None };
    store
        .advance_bot_assignment(&item.id, report, start())
        .await
        .unwrap();
    let progress = store.bot_progress(&item.bot_id).await.unwrap()[&item.id];
    assert_eq!(
        progress,
        BotProgress {
            total: 2,
            done: 1,
            in_progress: 1,
            not_started: 0,
            not_delivered: 1
        }
    );
}

#[tokio::test]
async fn work_from_before_gets_its_task_as_the_first_requirement() {
    let (dir, store) = store().await;
    let open = reach(&store, 1, 1, &[State::Running]).await;
    let path = [State::Running, State::Reported, State::Accepted];
    let closed = reach(&store, 1, 2, &path).await;
    sqlx::query("DELETE FROM botRequirements")
        .execute(store.pool())
        .await
        .unwrap();
    drop(store);
    let store = RuntimeStore::open(dir.path()).await.unwrap();
    let state = |id: String| {
        let store = store.clone();
        async move {
            let all = store.bot_requirements(&id).await.unwrap();
            assert_eq!(all.len(), 1);
            all[0].state
        }
    };
    assert_eq!(state(open.id).await, Step::NotStarted);
    assert_eq!(state(closed.id).await, Step::Done);
}

#[tokio::test]
async fn waiting_messages_change_places_only_among_themselves() {
    let (_dir, store) = store().await;
    project(&store).await;
    let item = reach(&store, 1, 1, &[State::Running]).await;
    let mut sent = Vec::new();
    for text in ["one", "two", "three"] {
        sent.push(tell(&store, &item, text).await);
    }
    let bot = item.bot_id.clone();
    // Only the first and the last change places.
    let order = [sent[2].clone(), sent[0].clone()];
    assert!(store
        .reorder_bot_messages(&bot, &item.id, &order)
        .await
        .unwrap());
    let open: Vec<_> = store.open_room_messages().await.unwrap();
    let texts: Vec<_> = open.iter().map(|message| message.text.as_str()).collect();
    assert_eq!(texts, ["three", "two", "one"]);
    let listed = store.bot_sent_messages(&bot, None, 10).await.unwrap();
    assert_eq!(listed, open);

    // Neither another Bot nor a message that left can be moved.
    assert!(!store
        .reorder_bot_messages(&id(2), &item.id, &order)
        .await
        .unwrap());
    store
        .move_room_message(&sent[2], RoomDelivery::Queued, RoomDelivery::Sending, None)
        .await
        .unwrap();
    assert!(!store
        .reorder_bot_messages(&bot, &item.id, &order)
        .await
        .unwrap());
    let twice = [sent[0].clone(), sent[0].clone()];
    assert!(store
        .reorder_bot_messages(&bot, &item.id, &twice)
        .await
        .is_err());
}

#[tokio::test]
async fn a_stall_and_a_shared_worktree_are_told_once() {
    let (_dir, store) = store().await;
    let item = reach(&store, 1, 1, &[State::Running]).await;
    let at = |minutes| start() + Duration::minutes(minutes);
    assert!(store
        .note_stalled_bot_worker(&item, at(0), at(20))
        .await
        .unwrap());
    assert!(!store
        .note_stalled_bot_worker(&item, at(0), at(21))
        .await
        .unwrap());
    let wake = store.queued_bot_wakes().await.unwrap().remove(0);
    assert_eq!(wake.cause, BotWakeCause::Stalled);
    assert!(wake.is_current(&item));
    // It is unknown whether the notice arrived, so it is not repeated.
    store
        .claim_bot_wakes(std::slice::from_ref(&wake.id), "batch", at(21))
        .await
        .unwrap();
    store.settle_interrupted_bot_wakes().await.unwrap();
    assert!(!store
        .note_stalled_bot_worker(&item, at(0), at(60))
        .await
        .unwrap());
    // It went on and stopped again.
    assert!(store
        .note_stalled_bot_worker(&item, at(30), at(60))
        .await
        .unwrap());

    assert!(store.note_shared_worktree(&[&item], at(1)).await.unwrap());
    assert!(!store.note_shared_worktree(&[&item], at(2)).await.unwrap());
    let shared = store.queued_bot_wakes().await.unwrap();
    let shared = shared
        .iter()
        .find(|wake| wake.cause == BotWakeCause::Shared);
    store.drop_bot_wake(&shared.unwrap().id).await.unwrap();
    assert!(store.note_shared_worktree(&[&item], at(3)).await.unwrap());
}

#[tokio::test]
async fn what_the_user_tells_a_worker_counts_and_is_told_to_its_bot_once() {
    let (_dir, store) = store().await;
    project(&store).await;
    let item = reach(&store, 1, 1, &[State::Running]).await;
    let say = |n: u32, minute| {
        let (store, item) = (store.clone(), item.clone());
        async move {
            let new = NewRoomMessage {
                id: id(n),
                project_id: Some(item.project_id.clone()),
                workspace_id: None,
                text: format!("add {n}"),
                reply_to: None,
                target: Some(RoomTarget {
                    kind: RoomTargetKind::Assignment,
                    id: item.id.clone(),
                    name: "Worker".into(),
                }),
                ..Default::default()
            };
            let at = start() + Duration::minutes(minute);
            store.post_room_message(new, at).await.unwrap()
        }
    };
    let told = || async {
        let all = store.user_messages_since_told(&item.id).await.unwrap();
        all.into_iter().map(|m| m.text).collect::<Vec<_>>()
    };
    tell(&store, &item, "from the Bot").await;
    say(60, 1).await;
    // Sent twice by an app that lost the answer.
    say(60, 1).await;
    say(61, 2).await;
    assert_eq!(told().await, ["add 60", "add 61"]);
    let all = store.bot_requirements(&item.id).await.unwrap();
    let texts: Vec<_> = all.iter().map(|entry| entry.text.as_str()).collect();
    assert_eq!(texts, [&*item.task, "from the Bot", "add 60", "add 61"]);
    assert_eq!(all[1].author, Some(RoomAuthor::Bot));
    assert_eq!(all[2].author, Some(RoomAuthor::User));

    let report = BotAssignmentEvent::Reported { report: None };
    store
        .advance_bot_assignment(&item.id, report, start() + Duration::minutes(3))
        .await
        .unwrap();
    let wake = store.queued_bot_wakes().await.unwrap().remove(0);
    // A message whose arrival is unknown must be told again.
    for (state, left) in [("uncertain", 3), ("delivered", 1)] {
        sqlx::query("UPDATE botWakes SET state=?,sentAt=? WHERE id=?")
            .bind(state)
            .bind(crate::runtime::store::format_timestamp(
                start() + Duration::minutes(3),
            ))
            .bind(&wake.id)
            .execute(store.pool())
            .await
            .unwrap();
        say(62, 4).await;
        assert_eq!(told().await.len(), left, "{state}");
    }
}
