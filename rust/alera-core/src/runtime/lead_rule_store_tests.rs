use super::super::bot_assignment_store_tests::{id, start};
use super::super::room_store_tests::room;
use super::super::*;

const BOT: &str = "lead";

async fn said(store: &RuntimeStore, n: u32, text: &str) -> String {
    let message = NewRoomMessage {
        id: id(9000 + n),
        project_id: Some("project".into()),
        text: text.into(),
        ..Default::default()
    };
    store.post_room_message(message, start()).await.unwrap();
    id(9000 + n)
}

fn rule(topic: &str, text: &str, source: &str) -> NewLeadRule {
    NewLeadRule {
        topic: topic.into(),
        text: text.into(),
        source_message_id: source.into(),
        replaces: Vec::new(),
    }
}

#[tokio::test]
async fn a_new_rule_about_the_same_matter_takes_the_place_of_the_old_one() {
    let (_dir, store) = room().await;
    let source = said(&store, 1, "Do not push.").await;
    let (first, replaced) = store
        .add_lead_rule(BOT, rule("Pushing", "Never push.", &source), start())
        .await
        .unwrap();
    assert!(replaced.is_empty());
    let (second, replaced) = store
        .add_lead_rule(BOT, rule("pushing", "Ask first.", &source), start())
        .await
        .unwrap();
    assert_eq!(replaced, [first]);
    let active = store.lead_rules(BOT, false).await.unwrap();
    assert_eq!(active.len(), 1);
    assert_eq!(active[0].id, second);
    assert_eq!(store.lead_rules(BOT, true).await.unwrap().len(), 2);
    assert!(store.retire_lead_rule(BOT, &second).await.unwrap());
    assert!(store.lead_rules(BOT, false).await.unwrap().is_empty());
}

#[tokio::test]
async fn a_rule_needs_words_of_the_user_and_the_total_has_a_limit() {
    let (_dir, store) = room().await;
    let unknown = store
        .add_lead_rule(BOT, rule("A", "B", &id(1)), start())
        .await;
    assert_eq!(unknown.unwrap_err().to_string(), LEAD_RULE_SOURCE_UNKNOWN);
    let source = said(&store, 1, "Rules.").await;
    let long = "x".repeat(300);
    let mut refused = None;
    for n in 0..40 {
        let added = store
            .add_lead_rule(BOT, rule(&format!("topic {n}"), &long, &source), start())
            .await;
        if let Err(error) = added {
            refused = Some(error.to_string());
            break;
        }
    }
    assert_eq!(refused.unwrap(), LEAD_RULES_FULL);
}
