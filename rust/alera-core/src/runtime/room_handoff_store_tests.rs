use super::super::{room_store_tests::room, RoomAuthor};
use super::*;

const LEAD: &str = "10000000-0000-4000-8000-000000000001";
const CHAT: &str = "10000000-0000-4000-8000-000000000002";

fn handoff() -> RoomHandoff {
    RoomHandoff {
        management_session_id: CHAT.into(),
        title: "Slow start".into(),
        provider: ManagementProvider::Claude,
        bot_name: None,
        project_name: Some("PROJECT".into()),
        workspace_name: None,
        user_words: vec!["Let the lead do this".into()],
        summary: "The start is slow".into(),
    }
}

fn lead() -> RoomTarget {
    RoomTarget {
        kind: RoomTargetKind::Bot,
        id: LEAD.into(),
        name: "Lead".into(),
    }
}

async fn give(store: &RuntimeStore, turn: &str) -> Option<HandedOver> {
    let project = Some("project");
    store
        .hand_to_lead(
            &handoff(),
            turn,
            "In words",
            &lead(),
            project,
            None,
            Utc::now(),
        )
        .await
        .unwrap()
}

#[tokio::test]
async fn one_turn_hands_over_once_and_only_to_the_lead() {
    let (_dir, store) = room().await;
    assert!(give(&store, "one").await.is_none(), "nobody leads");
    assert!(store.open_room_messages().await.unwrap().is_empty());
    store.save_room_lead(LEAD, false).await.unwrap();

    let first = give(&store, "one").await.unwrap();
    let again = give(&store, "one").await.unwrap();
    assert!(!first.known && again.known);
    assert_eq!(first.message.id, again.message.id);
    assert_eq!(first.message.author, RoomAuthor::Bot);
    assert_eq!(first.message.author_id, None);
    assert_eq!(first.message.author_name, "Slow start");
    assert_eq!(first.message.text, "In words");
    assert_eq!(first.message.delivery, Some(RoomDelivery::Queued));
    let next = give(&store, "two").await.unwrap();
    assert!(!next.known);

    let open = store.open_room_messages().await.unwrap();
    assert_eq!(open.len(), 2);
    let ids = [first.message.id.as_str(), "unknown"];
    let stored = store.room_handoffs(&ids).await.unwrap();
    assert_eq!(stored.len(), 1);
    assert_eq!(stored[&first.message.id], handoff());
}
