use super::super::bot_assignment_store_tests::{id, start, store};
use super::super::room_store_tests::room;
use super::super::*;
use super::*;
use BotAssignmentState as State;
use RoomDelivery::{Answered, Answering, Cancelled, Failed, Interrupted, Queued, Sending};

fn task(project: &str, text: &str) -> NewBotAssignment {
    NewBotAssignment {
        id: uuid::Uuid::new_v4().to_string(),
        bot_id: id(1),
        chat_id: id(11),
        title: None,
        task: text.into(),
        project_id: project.into(),
        workspace_id: String::new(),
        workspace_instance_id: String::new(),
        workspace_name: String::new(),
        profile_id: String::new(),
        profile_name: String::new(),
        agent_type: "claude".into(),
    }
}

/// Bot 1 leads, and Bot 2 answers in its own chat.
async fn led() -> (tempfile::TempDir, RuntimeStore, RoomChat) {
    let (dir, store) = room().await;
    store.save_room_lead(&id(1), false).await.unwrap();
    store.set_room_chat(&id(2), &id(12)).await.unwrap();
    let chat = chat(&store).await;
    (dir, store, chat)
}

async fn chat(store: &RuntimeStore) -> RoomChat {
    store.room_chats().await.unwrap().remove(0)
}

async fn give(store: &RuntimeStore, project: &str) -> (BotAssignment, RoomMessage) {
    store
        .create_bot_work(task(project, "Look at CI"), &id(2), None, start())
        .await
        .unwrap()
}

async fn read(store: &RuntimeStore, message: &str) {
    assert!(store.send_room_message_to(message, &id(12)).await.unwrap());
    let moved = store
        .move_room_message(message, Sending, Answering, None)
        .await;
    assert!(moved.unwrap());
    store.follow_bot_work(start()).await.unwrap();
}

async fn state(store: &RuntimeStore, work: &str) -> State {
    store.bot_assignment(work).await.unwrap().unwrap().state
}

async fn answer(store: &RuntimeStore, until: i64, text: &str, to: &[&str], how: RoomDelivery) {
    let said = RoomAnswer {
        bot_name: "Bot 2".into(),
        text: text.into(),
        about: None,
    };
    let to: Vec<String> = to.iter().map(|id| (*id).to_owned()).collect();
    let chat = chat(store).await;
    let posted = store.post_room_answer(&chat, until, Some(said), &to, how, None, start());
    assert!(posted.await.unwrap());
}

async fn shown(store: &RuntimeStore) -> Vec<(RoomAuthor, String, Option<State>)> {
    let page = RoomPage {
        limit: 100,
        ..Default::default()
    };
    let all = store.room_messages(page).await.unwrap();
    all.into_iter()
        .map(|m| (m.author, m.text, m.event))
        .collect()
}

async fn wakes(store: &RuntimeStore) -> Vec<BotWakeCause> {
    let all = store.queued_bot_wakes().await.unwrap();
    all.iter().map(|wake| wake.cause).collect()
}

#[tokio::test]
async fn work_for_a_bot_is_reported_once_and_checked_like_that_of_an_agent() {
    for project in ["project", ""] {
        let (_dir, store, _) = led().await;
        let (work, message) = give(&store, project).await;
        assert_eq!(
            (work.state, work.profile_name.as_str()),
            (State::Preparing, "Bot 2")
        );
        assert_eq!(work.worker_bot_id, Some(id(2)));
        // Kept for when work can be handed on.
        assert_eq!(
            (
                work.chain.origin_bot_id.as_deref(),
                work.chain.root_id.as_deref()
            ),
            (Some(id(1).as_str()), Some(work.id.as_str()))
        );
        assert_eq!(
            (&work.chain.parent_id, work.chain.depth, &work.chain.host_id),
            (&None, 1, &None)
        );
        assert_eq!(
            (message.author, message.delivery),
            (RoomAuthor::Bot, Some(Queued))
        );
        assert!(store.follow_bot_work(start()).await.unwrap().is_empty());

        read(&store, &message.id).await;
        assert_eq!(state(&store, &work.id).await, State::Running);
        answer(&store, 5, "CI is green.", &[&message.id], Answered).await;
        let work = store.bot_assignment(&work.id).await.unwrap().unwrap();
        assert_eq!(
            (work.state, work.report.as_deref()),
            (State::Reported, Some("CI is green."))
        );
        assert_eq!(wakes(&store).await, [BotWakeCause::Reported]);
        assert_eq!(
            shown(&store).await,
            [
                (RoomAuthor::Bot, "Look at CI".into(), None),
                (
                    RoomAuthor::Worker,
                    "Look at CI".into(),
                    Some(State::Running)
                ),
                (
                    RoomAuthor::Worker,
                    "CI is green.".into(),
                    Some(State::Reported)
                ),
            ]
        );
        assert!(store.follow_bot_work(start()).await.unwrap().is_empty());
        let accepted = BotAssignmentEvent::Accepted {
            by: BotAssignmentAccepter::Bot,
            evidence: "Looked myself".into(),
        };
        store
            .advance_bot_assignment(&work.id, accepted, start())
            .await
            .unwrap();
    }
}

#[tokio::test]
async fn only_the_lead_gives_work_and_one_at_a_time() {
    let (_dir, store, _) = led().await;
    let refused = |new, worker: String| {
        let store = store.clone();
        async move {
            let made = store.create_bot_work(new, &worker, None, start()).await;
            made.unwrap_err().to_string()
        }
    };
    let other = NewBotAssignment {
        bot_id: id(2),
        chat_id: id(12),
        ..task("", "x")
    };
    assert_eq!(refused(other, id(1)).await, NOT_THE_LEAD);
    assert_eq!(refused(task("", "x"), id(1)).await, NOT_THE_LEAD);
    assert_eq!(refused(task("", "x"), id(9)).await, NO_BOT);
    give(&store, "").await;
    assert_eq!(refused(task("", "x"), id(2)).await, BOT_ALREADY_WORKS);
    store.pause_bot_dispatch(&id(1)).await.unwrap();
    let (work, _) = {
        let open = store.bot_work_under_way().await.unwrap();
        (open[0].clone(), ())
    };
    store.stop_bot_work(&work.id, start()).await.unwrap();
    assert_eq!(refused(task("", "x"), id(2)).await, BOT_WORK_PAUSED);
}

#[tokio::test]
async fn the_answer_to_a_further_message_is_no_report_while_the_work_goes_on() {
    let (_dir, store, chat) = led().await;
    let (work, first) = give(&store, "project").await;
    read(&store, &first.id).await;
    let more = store
        .post_bot_instruction("Bot 1", &work, "Also Linux", None, start())
        .await
        .unwrap();
    read(&store, &more.id).await;
    let early = RoomAnswer {
        bot_name: "Bot 2".into(),
        text: "Will do.".into(),
        about: None,
    };
    assert!(store
        .post_early_room_answer(&chat, early, &[more.id], start())
        .await
        .unwrap());
    assert_eq!(state(&store, &work.id).await, State::Running);
    assert_eq!(wakes(&store).await, [BotWakeCause::Answered]);
    answer(&store, 5, "Both are green.", &[&first.id], Answered).await;
    assert_eq!(state(&store, &work.id).await, State::Reported);
}

#[tokio::test]
async fn a_question_of_the_bot_keeps_its_work_open_until_the_user_answers() {
    let (_dir, store, chat) = led().await;
    let (work, first) = give(&store, "").await;
    read(&store, &first.id).await;
    let option = |label: &str| RoomOption {
        label: label.into(),
        description: String::new(),
    };
    let asks = [RoomQuestion {
        question: "Which?".into(),
        options: vec![option("A"), option("B")],
        multiple: false,
    }];
    let question = store
        .ask_in_room(&chat, "Bot 2", &asks, start())
        .await
        .unwrap();
    let shown = store.room_message(&question).await.unwrap().unwrap();
    assert_eq!(
        (shown.author, shown.assignment_id.as_deref()),
        (RoomAuthor::Worker, Some(&*work.id))
    );
    answer(&store, 5, "I asked.", &[&first.id], Answered).await;
    assert_eq!(state(&store, &work.id).await, State::NeedsInput);

    let reply = NewRoomMessage {
        id: id(7001),
        reply_to: Some(question.clone()),
        target: Some(RoomTarget {
            kind: RoomTargetKind::Assignment,
            id: work.id.clone(),
            name: "Bot 2".into(),
        }),
        ..Default::default()
    };
    let (reply, _) = store
        .answer_room_question(reply, &[vec![0]], &[], start())
        .await
        .unwrap();
    read(&store, &reply.id).await;
    assert_eq!(state(&store, &work.id).await, State::Running);
    answer(&store, 9, "Used A.", &[&reply.id], Answered).await;
    assert_eq!(state(&store, &work.id).await, State::Reported);
}

#[tokio::test]
async fn work_that_never_arrived_or_broke_off_is_told_and_never_begun_again() {
    for (to, then) in [
        (Failed, State::Failed),
        (Cancelled, State::Stopped),
        (RoomDelivery::Uncertain, State::Uncertain),
    ] {
        let (_dir, store, _) = led().await;
        let (work, message) = give(&store, "").await;
        store
            .move_room_message(&message.id, Queued, to, Some("Why"))
            .await
            .unwrap();
        assert_eq!(store.follow_bot_work(start()).await.unwrap()[0].state, then);
        assert!(store.follow_bot_work(start()).await.unwrap().is_empty());
        assert_eq!(state(&store, &work.id).await, then);
    }
    // The turn ended by itself, or the program did.
    for by_turn in [true, false] {
        let (_dir, store, _) = led().await;
        let (work, message) = give(&store, "").await;
        read(&store, &message.id).await;
        if by_turn {
            answer(&store, 5, "I was at", &[&message.id], Interrupted).await;
        } else {
            store
                .move_room_message(&message.id, Answering, Interrupted, None)
                .await
                .unwrap();
            store.follow_bot_work(start()).await.unwrap();
        }
        assert_eq!(state(&store, &work.id).await, State::Stopped);
        assert_eq!(wakes(&store).await, [BotWakeCause::Interrupted]);
        // The lead can let it go on.
        let more = store
            .post_bot_instruction("Bot 1", &work, "Go on", None, start())
            .await
            .unwrap();
        read(&store, &more.id).await;
        assert_eq!(state(&store, &work.id).await, State::Running);
    }
}

#[tokio::test]
async fn what_a_stopped_bot_still_says_is_no_report() {
    let (_dir, store, _) = led().await;
    let (work, message) = give(&store, "").await;
    read(&store, &message.id).await;
    store.stop_bot_work(&work.id, start()).await.unwrap();
    assert!(store.follow_bot_work(start()).await.unwrap().is_empty());
    answer(&store, 5, "Done anyway.", &[&message.id], Answered).await;
    assert_eq!(state(&store, &work.id).await, State::Stopped);
    assert!(wakes(&store).await.is_empty());
    assert_eq!(shown(&store).await.last().unwrap().1, "Done anyway.");
}

#[tokio::test]
async fn a_removed_bot_leaves_no_work_open() {
    let (_dir, store, _) = led().await;
    let (work, message) = give(&store, "").await;
    read(&store, &message.id).await;
    store
        .edit_management_bots(None, |all| {
            all.bots.retain(|bot| bot.id != id(2));
            Ok(())
        })
        .await
        .unwrap();
    store.follow_bot_work(start()).await.unwrap();
    assert_eq!(state(&store, &work.id).await, State::Stopped);
}

#[tokio::test]
async fn a_store_without_a_lead_gives_no_work() {
    let (_dir, store) = store().await;
    let made = store
        .create_bot_work(task("", "x"), &id(2), None, start())
        .await;
    assert_eq!(made.unwrap_err().to_string(), NOT_THE_LEAD);
}

fn note(n: u32, text: &str) -> NewRoomMessage {
    NewRoomMessage {
        id: id(8000 + n),
        text: text.into(),
        ..Default::default()
    }
}

#[tokio::test]
async fn an_outline_has_what_is_new_and_what_the_bot_does_not_know_yet() {
    let (_dir, store, chat) = led().await;
    let to = |n: u32, bot: u32, text: &str| NewRoomMessage {
        target: Some(RoomTarget {
            kind: RoomTargetKind::Bot,
            id: id(bot),
            name: "B".into(),
        }),
        ..note(n, text)
    };
    let texts = |outline: &RoomOutline| {
        outline
            .messages
            .iter()
            .map(|m| m.text.clone())
            .collect::<Vec<_>>()
    };
    let look = |without: Vec<String>, limit: i64| {
        let (store, chat) = (store.clone(), chat.chat_id.clone());
        async move {
            let without: Vec<&str> = without.iter().map(String::as_str).collect();
            store
                .room_outline(&id(2), &chat, &without, limit, start())
                .await
                .unwrap()
        }
    };
    for n in 0..4 {
        store
            .post_room_message(note(n, &format!("Note {n}")), start())
            .await
            .unwrap();
    }
    store
        .post_room_message(to(10, 2, "To you"), start())
        .await
        .unwrap();
    store
        .post_room_message(to(11, 1, "To the lead"), start())
        .await
        .unwrap();
    let gone = store
        .post_room_message(to(12, 1, "Taken back"), start())
        .await
        .unwrap();
    store
        .move_room_message(&gone.id, Queued, Cancelled, None)
        .await
        .unwrap();
    let asked = store
        .post_room_message(to(13, 1, "Please forget"), start())
        .await
        .unwrap();
    store.ask_to_ignore(&asked.id, start()).await.unwrap();
    store
        .post_room_bot_note(&id(2), "Bot 2", "My own", start())
        .await
        .unwrap();

    let all = look(vec![id(8000)], 30).await;
    assert_eq!(texts(&all), ["Note 1", "Note 2", "Note 3", "To the lead"]);
    let few = look(vec![], 2).await;
    assert_eq!(
        (texts(&few), few.earlier),
        (vec!["Note 3".into(), "To the lead".into()], 3)
    );

    store
        .mark_room_outline(&chat.chat_id, all.until)
        .await
        .unwrap();
    assert!(look(vec![], 30).await.messages.is_empty());
    // One that can still be undone comes next time, with all after it.
    let held = store
        .post_held_room_message(to(20, 1, "Maybe"), start())
        .await
        .unwrap();
    store
        .post_room_message(note(21, "After"), start())
        .await
        .unwrap();
    let nothing = look(vec![], 30).await;
    assert!(nothing.messages.is_empty());
    store
        .mark_room_outline(&chat.chat_id, nothing.until)
        .await
        .unwrap();
    store.end_room_hold(&held.id).await.unwrap();
    assert_eq!(texts(&look(vec![], 30).await), ["Maybe", "After"]);

    // Its own work, on both sides of it, is told in another way.
    let (_, message) = give(&store, "").await;
    read(&store, &message.id).await;
    assert_eq!(look(vec![], 30).await.messages.len(), 2);
}
