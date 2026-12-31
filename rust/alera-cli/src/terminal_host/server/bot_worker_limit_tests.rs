use super::super::bot_worker_dispatch_tests::Fixture;
use super::super::bot_worker_limit::Memory;
use super::super::room_delivery_tests::{add_phone, call, from_phone, let_phone, room};
use alera_core::runtime::ManagementMobileAccess;
use serde_json::{json, Value};

const GB: u64 = 1024 * 1024 * 1024;

fn memory(available: u64, total: u64) -> Memory {
    Memory {
        available: available * GB / 10,
        total: total * GB,
    }
}

#[tokio::test]
async fn the_limit_is_4_until_the_user_chooses_another_one() {
    let mut fixture = room().await;
    for (request, expected) in [
        (json!({}), json!(4)),
        (json!({"limit":3}), json!(4)),
        (json!({"limit":"6"}), json!(4)),
        (json!({"limit":6}), json!(6)),
        (json!({"limit":null}), Value::Null),
        // A missing limit does not mean none.
        (json!({}), Value::Null),
        (json!({"limit":2}), json!(2)),
    ] {
        let _ = call(&mut fixture, "setBotWorkerLimit", request.clone()).await;
        let rooms = call(&mut fixture, "rooms", json!({})).await.unwrap();
        assert_eq!(rooms["room"]["workerLimit"], expected, "{request}");
        assert!(rooms["room"]
            .as_object()
            .unwrap()
            .contains_key("workerLimit"));
        let bot = json!({"botId":fixture.bot});
        let work = call(&mut fixture, "botWork", bot).await.unwrap();
        assert_eq!(work["maxWorkers"], expected, "{request}");
    }
}

#[tokio::test]
async fn a_phone_sets_the_limit_only_as_far_as_the_desktop_allows() {
    let mut fixture = room().await;
    add_phone(&mut fixture).await;
    for (access, allowed) in [
        (ManagementMobileAccess::Disabled, false),
        (ManagementMobileAccess::ReadOnly, false),
        (ManagementMobileAccess::Control, true),
        (ManagementMobileAccess::Review, true),
    ] {
        let_phone(&fixture, access).await;
        let set = from_phone(&mut fixture, "setBotWorkerLimit", json!({"limit":8})).await;
        assert_eq!(set.is_ok(), allowed, "{access:?} {set:?}");
    }
}

#[test]
fn low_memory_depends_on_the_size_of_the_computer() {
    // Tenths of a GB that are free, and all GB.
    for (available, total, low) in [
        (19, 8, true),
        (21, 8, false),
        (19, 16, true),
        (21, 16, false),
        (31, 32, true),
        (33, 32, false),
        (59, 64, true),
        (61, 64, false),
        (61, 128, false),
        (0, 0, false),
    ] {
        assert_eq!(
            memory(available, total).is_low(),
            low,
            "{available} {total}"
        );
    }
}

#[tokio::test]
async fn a_bot_asks_the_user_before_a_worker_starts_with_low_memory() {
    let mut fixture = Fixture::new(false).await;
    fixture.actor.rooms.memory = Some(memory(35, 64));
    let error = fixture.propose().await.unwrap_err();
    assert!(error.contains("3.5 GB of 64 GB are free"), "{error}");
    assert!(error.contains("despiteLowMemory"), "{error}");
    let agreed = json!({"despiteLowMemory":true});
    let proposal = fixture.propose_with(agreed).await.unwrap();
    assert_eq!(proposal["status"], "pendingApproval", "{proposal}");
    fixture.actor.rooms.memory = Some(memory(300, 64));
    fixture.propose().await.unwrap();
}
