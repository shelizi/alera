use super::super::actor_test_harness::mobile_client;
use super::super::bot_worker_dispatch_tests::Fixture;
use super::super::room_delivery_tests::room;
use super::super::*;
use crate::terminal_host::client::ClientHandle;
use alera_core::runtime::{ManagementMobileAccess, MobileDevice, MobileDevicePermission};
use serde_json::{json, Value};

const REQUEST: &str = "mobile.management.roomNotices";

async fn allow(fixture: &Fixture, access: ManagementMobileAccess) {
    let store = &fixture.actor.runtime_store;
    let stored = store.management_preferences().await.unwrap();
    let mut preferences = stored.preferences;
    preferences.mobile_access = access;
    store
        .compare_and_set_management_preferences(stored.revision, preferences)
        .await
        .unwrap();
}

async fn ask(fixture: &mut Fixture, client: u64, payload: Value) -> Result<Value, String> {
    fixture
        .actor
        .handle_mobile_management_request(client, REQUEST, &payload)
        .await
        .map_err(|error| error.to_string())
}

/// The names of the events a phone got.
macro_rules! heard {
    ($events:expr) => {{
        let mut names = Vec::new();
        while let Ok(frame) = $events.try_recv() {
            names.push(
                frame.as_json().unwrap()["event"]
                    .as_str()
                    .unwrap()
                    .to_owned(),
            );
        }
        names
    }};
}

#[tokio::test]
async fn a_phone_hears_once_that_there_is_more_and_asks_for_what_it_missed() {
    let mut fixture = room().await;
    fixture
        .actor
        .runtime_store
        .upsert_mobile_device(MobileDevice {
            id: "phone".into(),
            display_name: "Phone".into(),
            token_hash: "hash".into(),
            public_key_b64: None,
            permission: MobileDevicePermission::FullControl,
            paired_at: chrono::Utc::now(),
            last_seen_at: None,
            last_ip: None,
            revoked_at: None,
        })
        .await
        .unwrap();
    let (quiet, mut quiet_events) = ClientHandle::test_channels();
    let (shown, mut shown_events) = ClientHandle::test_channels();
    fixture
        .actor
        .clients
        .insert(21, mobile_client(quiet, "phone"));
    fixture
        .actor
        .clients
        .insert(22, mobile_client(shown, "phone"));

    allow(&fixture, ManagementMobileAccess::Disabled).await;
    assert!(ask(&mut fixture, 21, json!({})).await.is_err());
    allow(&fixture, ManagementMobileAccess::ReadOnly).await;
    assert!(ask(&mut fixture, 21, json!({"after":-1})).await.is_err());
    assert!(ask(&mut fixture, 21, json!({"other":1})).await.is_err());
    let start = ask(&mut fixture, 21, json!({"only":true})).await.unwrap();
    assert_eq!(start["items"], json!([]));
    ask(&mut fixture, 22, json!({})).await.unwrap();

    let store = fixture.actor.runtime_store.clone();
    let chat = store.room_chats().await.unwrap().remove(0);
    let answer = alera_core::runtime::RoomAnswer {
        bot_name: "Lead".into(),
        text: "Done.".into(),
        about: None,
    };
    let state = alera_core::runtime::RoomDelivery::Answered;
    let until = chat.posted_sequence + 1;
    let now = chrono::Utc::now();
    assert!(store
        .post_room_answer(&chat, until, Some(answer), &[], state, None, now)
        .await
        .unwrap());
    fixture.actor.notice_room(None);
    fixture.actor.tell_notice_followers().await;
    fixture.actor.tell_notice_followers().await;
    assert_eq!(heard!(quiet_events), ["roomNoticesChanged"]);
    assert_eq!(heard!(shown_events), ["roomsChanged", "roomNoticesChanged"]);

    let news = ask(
        &mut fixture,
        21,
        json!({"after":start["latest"],"only":true}),
    )
    .await
    .unwrap();
    assert_eq!(news["items"][0]["kind"], "reply");
    assert_eq!(news["items"][0]["text"], "Done.");
    let again = ask(
        &mut fixture,
        21,
        json!({"after":news["latest"],"only":true}),
    )
    .await
    .unwrap();
    assert_eq!(again["items"], json!([]));
}
