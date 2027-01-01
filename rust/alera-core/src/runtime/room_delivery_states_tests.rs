//! What each change of the store does to a message in every state. See the
//! table in `room_delivery_states`.
#![cfg(test)]

use super::bot_assignment_store_tests::{id, reach, start};
use super::room_store_tests::room;
use super::*;
use BotAssignmentState as State;
use RoomDelivery::{
    Answered, Answering, Cancelled, Delivered, Failed, Interrupted, Queued, Sending, Uncertain,
};

const STATES: [(RoomDelivery, &str); 9] = [
    (Queued, "queued"),
    (Sending, "sending"),
    (Answering, "answering"),
    (Delivered, "delivered"),
    (Answered, "answered"),
    (Failed, "failed"),
    (Interrupted, "interrupted"),
    (Uncertain, "uncertain"),
    (Cancelled, "cancelled"),
];

#[derive(Clone, Copy, Debug)]
enum Event {
    TakenToBot,
    CourierBegins,
    Refused,
    DidNothingYet,
    PeerMessageEnded,
    RecallTold,
    HostStarts,
    BotRemoved,
    RetryElsewhere,
    DeadlinePassed,
}

/// The changes of each event. Every state that is not named stays.
const TABLE: [(Event, &[(RoomDelivery, RoomDelivery)]); 9] = [
    (Event::TakenToBot, &[(Queued, Sending)]),
    (Event::CourierBegins, &[(Queued, Sending)]),
    (Event::Refused, &[(Queued, Failed), (Sending, Failed)]),
    (Event::DidNothingYet, &[(Sending, Queued)]),
    (Event::PeerMessageEnded, &[(Queued, Failed)]),
    (Event::HostStarts, &[(Sending, Uncertain)]),
    (
        Event::BotRemoved,
        &[
            (Queued, Failed),
            (Sending, Uncertain),
            (Answering, Interrupted),
        ],
    ),
    // The other computer keeps the ID, so it does the message once.
    (
        Event::RetryElsewhere,
        &[(Failed, Queued), (Uncertain, Queued)],
    ),
    (
        Event::DeadlinePassed,
        &[(Queued, Failed), (Sending, Uncertain)],
    ),
];

async fn apply(store: &RuntimeStore, event: Event, message: &str) {
    match event {
        Event::TakenToBot => {
            store.send_room_message_to(message, &id(12)).await.unwrap();
        }
        Event::CourierBegins => {
            store.begin_remote_message(message).await.unwrap();
        }
        Event::Refused => store.refuse_remote_message(message, "No").await.unwrap(),
        Event::DidNothingYet => store.wait_remote_message(message).await.unwrap(),
        Event::PeerMessageEnded => store
            .fail_peer_message(message, "work_ended", "Ended")
            .await
            .unwrap(),
        Event::RecallTold => store.wait_for_room_answer(message).await.unwrap(),
        Event::HostStarts => store.settle_interrupted_room_messages().await.unwrap(),
        Event::BotRemoved => {
            let mut connection = store.pool().acquire().await.unwrap();
            super::room_store::forget_bot(&mut connection, &id(1))
                .await
                .unwrap();
        }
        Event::RetryElsewhere => {
            elsewhere(store, message, "2099-01-01T00:00:00Z").await;
            store.retry_remote_message(message, start()).await.unwrap();
        }
        Event::DeadlinePassed => {
            elsewhere(store, message, "2000-01-01T00:00:00Z").await;
            store.expire_remote_messages(start()).await.unwrap();
        }
    }
}

/// Makes it a message for another computer.
async fn elsewhere(store: &RuntimeStore, message: &str, deadline: &str) {
    sqlx::query("INSERT OR REPLACE INTO remoteMessages(id,command,actor,body,deadline) VALUES(?1,?1,'user','{}',?2)")
        .bind(message)
        .bind(deadline)
        .execute(store.pool())
        .await
        .unwrap();
}

async fn say(store: &RuntimeStore, n: u32, target: (RoomTargetKind, String)) -> String {
    let message = NewRoomMessage {
        id: id(7000 + n),
        project_id: Some("project".into()),
        text: "Go on".into(),
        target: Some(RoomTarget {
            kind: target.0,
            id: target.1,
            name: "Someone".into(),
        }),
        ..Default::default()
    };
    store.post_room_message(message, start()).await.unwrap().id
}

async fn put(store: &RuntimeStore, message: &str, state: &str) {
    sqlx::query("UPDATE roomMessages SET delivery=? WHERE id=?")
        .bind(state)
        .bind(message)
        .execute(store.pool())
        .await
        .unwrap();
}

async fn now(store: &RuntimeStore, message: &str) -> RoomDelivery {
    let found = store.room_message(message).await.unwrap().unwrap();
    found.delivery.unwrap()
}

fn after(changes: &[(RoomDelivery, RoomDelivery)], from: RoomDelivery) -> RoomDelivery {
    changes
        .iter()
        .find(|(was, _)| *was == from)
        .map_or(from, |(_, to)| *to)
}

#[tokio::test]
async fn each_event_changes_only_the_states_of_the_table() {
    let (_dir, store) = room().await;
    let mut n = 0;
    for (event, changes) in TABLE {
        for (from, column) in STATES {
            n += 1;
            let message = say(&store, n, (RoomTargetKind::Bot, id(1))).await;
            put(&store, &message, column).await;
            apply(&store, event, &message).await;
            assert_eq!(
                now(&store, &message).await,
                after(changes, from),
                "{event:?} from {from:?}"
            );
            // A later event must not find the messages of this one.
            put(&store, &message, "cancelled").await;
        }
    }
    for (from, column) in STATES {
        n += 1;
        let message = say(&store, n, (RoomTargetKind::Bot, id(1))).await;
        put(&store, &message, column).await;
        apply(&store, Event::RecallTold, &message).await;
        // One that did not reach its reader stays as it is.
        let kept = matches!(from, Queued | Sending | Failed | Cancelled);
        let expected = if kept { from } else { Answering };
        assert_eq!(now(&store, &message).await, expected, "from {from:?}");
    }
}

#[tokio::test]
async fn a_move_needs_the_state_it_names() {
    let (_dir, store) = room().await;
    for (n, (from, column)) in (1..).zip(STATES) {
        let message = say(&store, n, (RoomTargetKind::Bot, id(1))).await;
        put(&store, &message, column).await;
        let moved = store.move_room_message(&message, Queued, Cancelled, None);
        assert_eq!(moved.await.unwrap(), from == Queued, "from {from:?}");
        let expected = after(&[(Queued, Cancelled)], from);
        assert_eq!(now(&store, &message).await, expected);
    }
}

#[tokio::test]
async fn stopping_work_ends_what_is_on_its_way() {
    let (_dir, store) = room().await;
    let changes = [
        (Queued, Cancelled),
        (Sending, Uncertain),
        (Answering, Interrupted),
    ];
    for (n, (from, column)) in (1..).zip(STATES) {
        let work = reach(&store, 1, n, &[State::Running]).await;
        let message = say(&store, n, (RoomTargetKind::Assignment, work.id.clone())).await;
        put(&store, &message, column).await;
        store.stop_bot_work(&work.id, start()).await.unwrap();
        assert_eq!(
            now(&store, &message).await,
            after(&changes, from),
            "from {from:?}"
        );
    }
}

#[tokio::test]
async fn a_worker_that_ended_takes_no_waiting_message() {
    let (_dir, store) = room().await;
    let changes = [(Queued, Failed), (Sending, Uncertain)];
    let work = reach(&store, 1, 1, &[State::Running]).await;
    for (n, (from, column)) in (1..).zip(STATES) {
        let message = say(&store, n, (RoomTargetKind::Assignment, work.id.clone())).await;
        put(&store, &message, column).await;
        store
            .fail_unsent_assignment_messages(&work.id, "Not sent", "Unknown", start())
            .await
            .unwrap();
        assert_eq!(
            now(&store, &message).await,
            after(&changes, from),
            "from {from:?}"
        );
        put(&store, &message, "cancelled").await;
    }
}

#[tokio::test]
async fn only_an_answering_message_is_answered_by_a_turn() {
    let (_dir, store) = room().await;
    store.set_room_chat(&id(1), &id(11)).await.unwrap();
    let chat = store.room_chats().await.unwrap().remove(0);
    for (n, (from, column)) in (1..).zip(STATES) {
        let message = say(&store, n, (RoomTargetKind::Bot, id(1))).await;
        put(&store, &message, column).await;
        let answer = RoomAnswer {
            bot_name: "Bot 1".into(),
            text: "Done".into(),
            about: None,
        };
        let asked = [message.clone()];
        let posted = store.post_early_room_answer(&chat, answer, &asked, start());
        assert_eq!(posted.await.unwrap(), from == Answering, "from {from:?}");
        let expected = after(&[(Answering, Answered)], from);
        assert_eq!(now(&store, &message).await, expected);
    }
}

#[tokio::test]
async fn an_uncertain_message_is_not_sent_again_here() {
    let (_dir, store) = room().await;
    let message = say(&store, 1, (RoomTargetKind::Bot, id(1))).await;
    put(&store, &message, "sending").await;
    store.settle_interrupted_room_messages().await.unwrap();
    assert_eq!(now(&store, &message).await, Uncertain);
    let unused = id(12);
    let taken = store.send_room_message_to(&message, &unused);
    assert!(!taken.await.unwrap());
    let retried = store.move_room_message(&message, Failed, Queued, None);
    assert!(!retried.await.unwrap());
    assert_eq!(now(&store, &message).await, Uncertain);
}

#[tokio::test]
async fn a_message_the_user_stopped_is_not_sent_again() {
    let (_dir, store) = room().await;
    let work = reach(&store, 1, 1, &[State::Running]).await;
    let message = say(&store, 1, (RoomTargetKind::Assignment, work.id.clone())).await;
    store.stop_bot_work(&work.id, start()).await.unwrap();
    let unused = id(12);
    let taken = store.send_room_message_to(&message, &unused);
    assert!(!taken.await.unwrap());
    store.settle_interrupted_room_messages().await.unwrap();
    assert_eq!(now(&store, &message).await, Cancelled);
}

#[tokio::test]
async fn a_turn_that_did_not_finish_interrupts_only_what_it_answers() {
    let (_dir, store) = room().await;
    store.set_room_chat(&id(1), &id(11)).await.unwrap();
    for (n, (from, column)) in (1..).zip(STATES) {
        let chat = store.room_chats().await.unwrap().remove(0);
        let message = say(&store, n, (RoomTargetKind::Bot, id(1))).await;
        put(&store, &message, column).await;
        let asked = [message.clone()];
        let until = i64::from(n);
        store
            .post_room_answer(&chat, until, None, &asked, Interrupted, None, start())
            .await
            .unwrap();
        let expected = after(&[(Answering, Interrupted)], from);
        assert_eq!(now(&store, &message).await, expected, "from {from:?}");
    }
}

#[test]
fn each_event_takes_and_gives_the_states_of_the_table() {
    use RoomDeliveryEvent as E;
    let rules: [(E, &[RoomDelivery], RoomDelivery); 23] = [
        (E::Taken, &[Queued], Sending),
        (E::CourierTakes, &[Queued, Sending], Sending),
        (E::RemoteWorkRetried, &[Failed], Sending),
        (E::BotTook, &[Sending], Answering),
        (E::NotSent, &[Sending], Queued),
        (E::Written, &[Sending], Delivered),
        (E::SendFailed, &[Sending], Failed),
        (E::SendUnknown, &[Sending], Uncertain),
        (E::Unreachable, &[Queued], Failed),
        (E::RemoteRefused, &[Queued, Sending], Failed),
        (E::TurnAnswered, &[Answering], Answered),
        (E::TurnBroke, &[Answering], Interrupted),
        (E::QuotaRefused, &[Answering], Queued),
        (E::ReportAnswered, &[Delivered], Answered),
        (E::TakenBack, &[Queued], Cancelled),
        (E::Dropped, &[Failed], Cancelled),
        (E::Withdrawn, &[Queued, Sending], Cancelled),
        (E::Retried, &[Failed], Queued),
        (E::RetriedElsewhere, &[Failed, Uncertain], Queued),
        (E::RemoteProgress, &[Sending, Uncertain, Failed], Delivered),
        (
            E::RemoteReported,
            &[Sending, Uncertain, Failed, Delivered],
            Answered,
        ),
        (E::HeardStopped, &[Sending, Answering], Interrupted),
        (E::HeardUnsent, &[Sending, Answering], Queued),
        (
            E::IgnoreSettled,
            &[Answering, Delivered, Answered, Interrupted, Uncertain],
            Answering,
        ),
    ];
    for (event, from, to) in rules {
        assert_eq!(event.rule(), (Some(from), Some(to)), "{event:?}");
    }
    for (event, to) in [
        (E::PeerTaskStarts, Some(Sending)),
        (E::PeerTaskCancelled, Some(Cancelled)),
        (E::PeerTaskFailed, Some(Failed)),
        (E::Explained, None),
    ] {
        assert_eq!(event.rule(), (None, to), "{event:?}");
    }
}

#[tokio::test]
async fn what_was_on_its_way_when_work_stopped_is_not_sent_again() {
    let (_dir, store) = room().await;
    let work = reach(&store, 1, 1, &[State::Running]).await;
    let message = say(&store, 1, (RoomTargetKind::Assignment, work.id.clone())).await;
    put(&store, &message, "sending").await;
    store.stop_bot_work(&work.id, start()).await.unwrap();
    let unused = id(12);
    let taken = store.send_room_message_to(&message, &unused);
    assert!(!taken.await.unwrap());
    let retried = store.change_room_delivery(&message, RoomDeliveryEvent::Retried.change());
    assert!(!retried.await.unwrap());
    store.settle_interrupted_room_messages().await.unwrap();
    assert_eq!(now(&store, &message).await, Uncertain);
}
