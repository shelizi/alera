//! One message of the user for several Bots.
use super::super::super::room_delivery_tests::{answer, call, page, post, prompts};
use super::Team;
use serde_json::{json, Value};

async fn both(more: Value) -> (Team, String, String) {
    let mut team = Team::new().await;
    // Nothing runs yet.
    let agent = &team.fixture.actor.management_agent;
    agent.test_end_turn(&team.lead_generation);
    let mut named = json!({"target":{"kind":"bot","id":team.fixture.bot},
        "alsoTo":[team.helper,team.helper,team.fixture.bot]});
    for (key, value) in more.as_object().unwrap() {
        named[key] = value.clone();
    }
    let sent = post(&mut team.fixture, "What do you think?", named)
        .await
        .unwrap();
    let id = sent["id"].as_str().unwrap().to_owned();
    let store = &team.fixture.actor.runtime_store;
    let copies = store.room_copies(&[&id]).await.unwrap();
    assert_eq!(copies[&id].len(), 1);
    let copy = copies[&id][0].id.clone();
    (team, id, copy)
}

fn states(message: &Value) -> Vec<(&str, &str)> {
    let targets = message["targets"].as_array().unwrap();
    targets
        .iter()
        .map(|target| {
            assert_eq!(target["kind"], "bot");
            (
                target["name"].as_str().unwrap(),
                target["delivery"].as_str().unwrap(),
            )
        })
        .collect()
}

#[tokio::test]
async fn each_bot_reads_and_answers_the_message_on_its_own() {
    let (mut team, id, copy) = both(json!({})).await;
    let lead = prompts(&team.fixture).remove(0);
    let lead = lead["text"].as_str().unwrap();
    assert!(
        lead.contains("The same message went to Bot Helper."),
        "{lead}"
    );
    let helper = team.read_by_helper().remove(0);
    let helper = helper["text"].as_str().unwrap();
    assert!(
        helper.contains("The same message went to Bot Scout."),
        "{helper}"
    );
    assert!(helper.ends_with("What do you think?"));

    team.end(&copy, "Ship it.", "end_turn").await;
    let shown = page(&mut team.fixture).await;
    let messages = shown["messages"].as_array().unwrap();
    assert_eq!(messages.len(), 2);
    assert_eq!(
        states(&messages[0]),
        [("Scout", "answering"), ("Helper", "answered")]
    );
    // It answers what everyone sees, not the copy.
    assert_eq!(messages[1]["authorName"], "Helper");
    assert_eq!(messages[1]["replyTo"], json!(id));
    assert_eq!(messages[1]["quote"]["text"], "What do you think?");

    answer(&mut team.fixture, 1, Some("room"), "Wait a day.").await;
    let shown = page(&mut team.fixture).await;
    let messages = shown["messages"].as_array().unwrap();
    assert_eq!(messages.len(), 3);
    assert_eq!(messages[2]["replyTo"], json!(id));
    let related = call(
        &mut team.fixture,
        "roomRelations",
        json!({"messageId":messages[1]["id"]}),
    )
    .await
    .unwrap();
    assert_eq!(related["messages"].as_array().unwrap().len(), 3);
}

#[tokio::test]
async fn undo_and_take_back_concern_all_of_them() {
    let (mut team, id, _) = both(json!({"undo":true})).await;
    assert!(prompts(&team.fixture).is_empty() && team.read_by_helper().is_empty());
    let message = json!({"messageId":id});
    let undone = call(&mut team.fixture, "cancelRoomMessage", message.clone())
        .await
        .unwrap();
    assert_eq!(
        states(&undone["message"]),
        [("Scout", "cancelled"), ("Helper", "cancelled")]
    );
    // Nothing is left to undo.
    for method in ["cancelRoomMessage", "recallRoomMessage"] {
        let again = call(&mut team.fixture, method, message.clone()).await;
        assert!(again.is_err());
    }

    // Send Now ends the wait for both.
    let (mut team, id, _) = both(json!({"undo":true})).await;
    let message = json!({"messageId":id});
    call(&mut team.fixture, "sendRoomMessageNow", message)
        .await
        .unwrap();
    team.fixture
        .actor
        .handle_room_tick(chrono::Utc::now())
        .await;
    assert_eq!(prompts(&team.fixture).len(), 1);
    assert_eq!(team.read_by_helper().len(), 1);

    let (mut team, id, _) = both(json!({})).await;
    let message = json!({"messageId":id});
    let asked = call(&mut team.fixture, "recallRoomMessage", message)
        .await
        .unwrap();
    for target in asked["message"]["targets"].as_array().unwrap() {
        assert_eq!(target["recall"], "requested");
    }
}

#[tokio::test]
async fn only_known_bots_can_get_a_message_together() {
    let mut team = Team::new().await;
    let lead = json!({"kind":"bot","id":team.fixture.bot});
    let unknown = uuid::Uuid::new_v4().to_string();
    let many: Vec<_> = (0..10).map(|_| team.helper.clone()).collect();
    for wrong in [
        json!({"alsoTo":[team.helper]}),
        json!({"alsoTo":[team.helper],"note":true}),
        json!({"alsoTo":[team.helper],"target":{"kind":"assignment","id":unknown}}),
        json!({"alsoTo":[unknown],"target":lead}),
        json!({"alsoTo":many,"target":lead}),
    ] {
        assert!(post(&mut team.fixture, "Hi", wrong).await.is_err());
    }
    // Nothing of a refused message is stored.
    assert_eq!(page(&mut team.fixture).await["messages"], json!([]));
}
