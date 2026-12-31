use super::super::bot_wake_queue_tests::{report, sent, tick, waiting, waking};
use super::super::bot_worker_dispatch_tests::Fixture;
use super::super::room_delivery_tests::{post, room, state};
use crate::management_agent::keeping::{Heard, HeardTurn};
use alera_core::runtime::{ManagementStoredEvent, RoomDelivery};
use chrono::{Duration, Utc};
use serde_json::{json, Value};
use std::collections::HashMap;

fn heard(
    fixture: &Fixture,
    messages: &[&Value],
    turn: Option<HeardTurn>,
) -> HashMap<String, Heard> {
    let ids = messages.iter().map(|message| message["id"].as_str());
    let messages = ids.map(|id| id.unwrap().to_owned()).collect();
    let unsent = Default::default();
    let got = Heard {
        messages,
        unsent,
        stopped: Default::default(),
        turn,
    };
    HashMap::from([(fixture.chat.clone(), got)])
}

fn turn(origin: Option<&str>, began: i64) -> Option<HeardTurn> {
    Some(HeardTurn {
        generation: "generation".into(),
        id: "turn".into(),
        began: began as u64,
        read: json!({"kind":"userPrompt","origin":origin,"text":"x"}),
    })
}

#[tokio::test]
async fn a_message_that_was_just_sent_is_known_to_have_arrived_or_not() {
    use RoomDelivery::{Answering, Queued, Sending, Uncertain};
    // What was written down, what the Bot has, and what it is then.
    for (before, arrived, after) in [
        (Sending, true, Answering),
        (Sending, false, Queued),
        (Answering, true, Answering),
        (Answering, false, Queued),
    ] {
        let mut fixture = room().await;
        let bot = json!({"target":{"kind":"bot","id":fixture.bot}});
        let message = post(&mut fixture, "Go on", bot).await.unwrap();
        let store = fixture.actor.runtime_store.clone();
        let id = message["id"].as_str().unwrap();
        store
            .move_room_message(id, Answering, before, None)
            .await
            .unwrap();
        let has: &[&Value] = if arrived { &[&message] } else { &[] };
        let heard = heard(&fixture, has, None);
        fixture
            .actor
            .settle_heard_room_messages(&heard)
            .await
            .unwrap();
        store.settle_interrupted_room_messages().await.unwrap();
        assert_eq!(state(&fixture, &message).await, Some(after));
    }

    // Its history also tells, and without the Bot nothing is known.
    for (survives, after) in [(true, Answering), (false, Uncertain)] {
        let mut fixture = room().await;
        let bot = json!({"target":{"kind":"bot","id":fixture.bot}});
        let message = post(&mut fixture, "Go on", bot).await.unwrap();
        let store = fixture.actor.runtime_store.clone();
        let id = message["id"].as_str().unwrap();
        store
            .move_room_message(id, Answering, Sending, None)
            .await
            .unwrap();
        let event = json!({"kind":"userPrompt","origin":"room","text":"x","message":id});
        store
            .append_management_history(
                &fixture.chat,
                &fixture.generation,
                &[ManagementStoredEvent { cursor: 1, event }],
            )
            .await
            .unwrap();
        let mut heard = heard(&fixture, &[], None);
        if !survives {
            heard.clear();
        }
        fixture
            .actor
            .settle_heard_room_messages(&heard)
            .await
            .unwrap();
        store.settle_interrupted_room_messages().await.unwrap();
        assert_eq!(state(&fixture, &message).await, Some(after));
    }
}

#[tokio::test]
async fn a_message_the_bot_never_got_waits_to_be_sent_again() {
    use RoomDelivery::{Answering, Queued};
    // Told by the Bot that goes on, or by the history of an earlier one.
    for from_history in [false, true] {
        let mut fixture = room().await;
        let bot = json!({"target":{"kind":"bot","id":fixture.bot}});
        let message = post(&mut fixture, "Go on", bot).await.unwrap();
        let store = fixture.actor.runtime_store.clone();
        let id = message["id"].as_str().unwrap();
        let mut events = vec![json!({"kind":"userPrompt","origin":"room","message":id})];
        if from_history {
            events.push(json!({"kind":"turnInterrupted","unsent":true,"message":id}));
        }
        let events = events.into_iter().zip(1..);
        let events: Vec<_> = events
            .map(|(event, cursor)| ManagementStoredEvent { cursor, event })
            .collect();
        store
            .append_management_history(&fixture.chat, &fixture.generation, &events)
            .await
            .unwrap();
        let mut heard = heard(&fixture, &[], None);
        if !from_history {
            let got = heard.get_mut(&fixture.chat).unwrap();
            got.messages.insert(id.to_owned());
            got.unsent.insert(id.to_owned());
        }
        assert_eq!(state(&fixture, &message).await, Some(Answering));
        fixture
            .actor
            .settle_heard_room_messages(&heard)
            .await
            .unwrap();
        assert_eq!(state(&fixture, &message).await, Some(Queued));
    }
}

#[tokio::test]
async fn a_message_that_was_stopped_before_it_left_is_not_sent_again() {
    use RoomDelivery::{Answering, Interrupted, Sending};
    for before in [Sending, Answering] {
        let mut fixture = room().await;
        let bot = json!({"target":{"kind":"bot","id":fixture.bot}});
        let message = post(&mut fixture, "Delete it", bot).await.unwrap();
        let store = fixture.actor.runtime_store.clone();
        let id = message["id"].as_str().unwrap();
        store
            .move_room_message(id, Answering, before, None)
            .await
            .unwrap();
        let mut heard = heard(&fixture, &[], None);
        let got = heard.get_mut(&fixture.chat).unwrap();
        got.stopped.insert(id.to_owned());
        fixture
            .actor
            .settle_heard_room_messages(&heard)
            .await
            .unwrap();
        assert_eq!(state(&fixture, &message).await, Some(Interrupted));
    }
}

#[tokio::test]
async fn the_group_chat_says_which_bot_kept_its_earlier_tools() {
    let mut fixture = room().await;
    let (chat, bot) = (fixture.chat.clone(), fixture.bot.clone());
    for chat in [chat.as_str(), "unknown"] {
        let note = "It goes on.";
        fixture.actor.post_tools_note(chat, note).await.unwrap();
    }
    let pool = fixture.actor.runtime_store.pool();
    let notes: Vec<String> =
        sqlx::query_scalar("SELECT authorId FROM roomMessages WHERE text='It goes on.'")
            .fetch_all(pool)
            .await
            .unwrap();
    assert_eq!(notes, [bot]);
}

#[tokio::test]
async fn a_notice_that_did_not_arrive_is_sent_again_and_another_is_not() {
    let start = Utc::now();
    let sent_at = start + Duration::seconds(20);
    let later = sent_at.timestamp_millis() + 3;
    let mut own = turn(Some("wake"), later);
    own.as_mut().unwrap().read["background"] = json!(true);
    for (turn, again) in [
        (turn(Some("wake"), later), false),
        // The notice before this one, a message of the user, and nothing.
        (turn(Some("wake"), later - 5_000), true),
        (turn(None, later), true),
        // The program went on by itself before it read the notice.
        (own, true),
        (None, true),
    ] {
        let mut fixture = waking().await;
        report(&fixture, 1, "Done", start).await;
        let store = fixture.actor.runtime_store.clone();
        let wake = store.queued_bot_wakes().await.unwrap().remove(0);
        store
            .claim_bot_wakes(&[wake.id], "batch", sent_at)
            .await
            .unwrap();
        let heard = heard(&fixture, &[], turn);
        fixture.actor.settle_heard_wakes(&heard).await.unwrap();
        store.settle_interrupted_bot_wakes().await.unwrap();
        assert_eq!(waiting(&fixture).await.len(), usize::from(again));
        for after in [30, 33] {
            tick(&mut fixture, start + Duration::seconds(after)).await;
        }
        assert_eq!(sent(&fixture).len(), usize::from(again));
    }
}
