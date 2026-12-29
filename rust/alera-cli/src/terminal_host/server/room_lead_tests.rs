use super::bot_worker_dispatch_tests::Fixture;
use super::room_delivery_tests::{answer, call, post, room, state};
use crate::management_agent::known_options;
use crate::management_bot_instructions::conversation_folder;
use alera_core::management_acp::ManagementProvider;
use alera_core::runtime::RoomDelivery;
use serde_json::{json, Value};

/// Both Agents said earlier what they offer, so no real one is started.
fn offer(fixture: &Fixture) {
    let options = serde_json::from_value::<Vec<_>>(json!([
        {"id":"effort","name":"Effort","category":"thought_level","currentValue":"low",
            "options":[{"value":"low","name":"Low"},{"value":"high","name":"High"}]},
        {"id":"model","name":"Model","category":"model","currentValue":"m1",
            "options":[{"value":"m1","name":"First"},{"value":"m2","name":"Second"}]},
    ]));
    let folder = conversation_folder(&fixture.actor.runtime_dir, &fixture.chat);
    for provider in [ManagementProvider::Claude, ManagementProvider::Codex] {
        known_options::write(&folder, provider, options.as_ref().unwrap()).unwrap();
    }
}

fn current(answer: &Value, id: &str) -> Value {
    let options = answer["configOptions"].as_array().unwrap();
    options.iter().find(|o| o["id"] == id).unwrap()["currentValue"].clone()
}

#[tokio::test]
async fn the_model_of_the_lead_can_be_chosen_before_it_runs() {
    let mut fixture = room().await;
    let ask = |provider: &str| json!({"provider":provider});
    assert!(call(&mut fixture, "roomLeadOptions", json!({}))
        .await
        .is_err());
    let known = call(&mut fixture, "roomLeadOptions", ask("claude")).await;
    assert_eq!(known.unwrap()["configOptions"], json!([]));
    offer(&fixture);
    let known = call(&mut fixture, "roomLeadOptions", ask("claude")).await;
    assert_eq!(current(&known.unwrap(), "model"), "m1");

    fixture.actor.management_agent = Default::default();
    let bot = json!({"projectId":"project","botId":fixture.bot});
    call(&mut fixture, "setRoomLead", bot).await.unwrap();
    let save = |provider: &str, model: &str| {
        json!({"name":"Lead","instructions":"","provider":provider,"asksFirst":false,
            "model":model})
    };
    let refused = call(&mut fixture, "saveRoomLead", save("claude", "m3")).await;
    assert!(refused.is_err());
    let rooms = call(&mut fixture, "rooms", json!({})).await.unwrap();
    assert_eq!(rooms["room"]["lead"]["provider"], "codex");
    assert_eq!(rooms["room"]["lead"]["choosesModel"], true);
    assert_eq!(rooms["room"]["lead"]["modelName"], "First");

    let lead = call(&mut fixture, "saveRoomLead", save("claude", "m2"))
        .await
        .unwrap();
    assert_eq!(
        (&lead["modelName"], &lead["effortName"]),
        (&json!("Second"), &json!("Low"))
    );
    let high = json!({"configId":"effort","value":"high"});
    let now = call(&mut fixture, "setRoomLeadOption", high).await.unwrap();
    assert_eq!(
        (current(&now, "model"), current(&now, "effort")),
        (json!("m2"), json!("high"))
    );
    let wrong = json!({"configId":"effort","value":"most"});
    assert!(call(&mut fixture, "setRoomLeadOption", wrong)
        .await
        .is_err());
    // The other Agent keeps its own choices.
    let other = call(&mut fixture, "roomLeadOptions", ask("codex"))
        .await
        .unwrap();
    assert_eq!(
        (current(&other, "model"), &other["current"]),
        (json!("m1"), &json!(false))
    );
    // Nothing has to be loaded, so asking for it starts nothing.
    let load = json!({"load":true});
    let mine = call(&mut fixture, "roomLeadOptions", load).await.unwrap();
    assert_eq!(
        (&mine["loading"], &mine["phase"]),
        (&json!(false), &Value::Null)
    );
}

#[tokio::test]
async fn a_busy_lead_keeps_its_model() {
    let mut fixture = room().await;
    offer(&fixture);
    let bot = json!({"projectId":"project","botId":fixture.bot});
    call(&mut fixture, "setRoomLead", bot).await.unwrap();
    post(&mut fixture, "Plan the release", json!({}))
        .await
        .unwrap();
    let second = json!({"configId":"model","value":"m2"});
    assert!(call(&mut fixture, "setRoomLeadOption", second)
        .await
        .is_err());
    let save = json!({"name":"Other","instructions":"","provider":"codex","asksFirst":false,
        "model":"m2"});
    assert!(call(&mut fixture, "saveRoomLead", save).await.is_err());
    let rooms = call(&mut fixture, "rooms", json!({})).await.unwrap();
    assert_eq!(rooms["room"]["lead"]["name"], "Scout");
}

#[tokio::test]
async fn the_lead_stays_the_same_when_its_agent_changes() {
    let mut fixture = room().await;
    offer(&fixture);
    let rooms = call(&mut fixture, "rooms", json!({})).await.unwrap();
    assert_eq!(rooms["room"].get("lead"), Some(&Value::Null));
    let bot = json!({"projectId":"project","botId":fixture.bot});
    call(&mut fixture, "setRoomLead", bot).await.unwrap();
    let chat = fixture.chat.clone();
    let save = |provider: &str, asks: bool| {
        json!({"name":"Lead","instructions":"Plan first.",
        "provider":provider,"asksFirst":asks})
    };
    let first = post(&mut fixture, "Plan the release", json!({}))
        .await
        .unwrap();
    // It works on an answer, so nothing changes yet.
    assert!(call(&mut fixture, "saveRoomLead", save("claude", true))
        .await
        .is_err());
    let rooms = call(&mut fixture, "rooms", json!({})).await.unwrap();
    assert_eq!(rooms["room"]["lead"]["name"], "Scout");
    answer(&mut fixture, 1, Some("room"), "Three steps.").await;
    assert_eq!(state(&fixture, &first).await, Some(RoomDelivery::Answered));

    fixture.actor.management_agent = Default::default();
    let choices = fixture.actor.runtime_dir.join("management-agent-choices");
    std::fs::create_dir_all(&choices).unwrap();
    let file = choices.join(format!("management-agent-{chat}.json"));
    std::fs::write(&file, br#"{"model":"m2"}"#).unwrap();
    let lead = call(&mut fixture, "saveRoomLead", save("claude", true))
        .await
        .unwrap();
    assert_eq!(lead["id"], json!(fixture.bot));
    assert_eq!(lead["chatId"], json!(chat));
    assert_eq!(
        (&lead["provider"], &lead["asksFirst"]),
        (&json!("claude"), &json!(true))
    );
    assert_eq!(lead["models"], json!({"codex":"Second"}));
    let messages = call(&mut fixture, "roomMessages", json!({})).await.unwrap()["messages"].clone();
    let last = messages.as_array().unwrap().last().unwrap();
    assert_eq!(last["text"], "Codex → Claude Code");
    let home =
        crate::management_bot_instructions::conversation_folder(&fixture.actor.runtime_dir, &chat);
    let text = std::fs::read_to_string(home.join("AGENTS.md")).unwrap();
    assert!(text.contains("Plan first.") && text.contains("Before you start a worker"));
    let kept = fixture
        .actor
        .runtime_dir
        .join("management-agent-handoffs")
        .join(&chat);
    let brief = std::fs::read_to_string(kept).unwrap();
    assert!(brief.contains("Three steps."), "{brief}");

    // What was chosen before comes back by itself.
    let lead = call(&mut fixture, "saveRoomLead", save("codex", false))
        .await
        .unwrap();
    assert_eq!(lead["provider"], "codex");
    assert!(std::fs::read_to_string(&file).unwrap().contains("m2"));
    let text = std::fs::read_to_string(home.join("AGENTS.md")).unwrap();
    assert!(text.contains("without asking first"));

    let note = post(&mut fixture, "Only for me", json!({"note":true}))
        .await
        .unwrap();
    assert_eq!(note["delivery"], Value::Null);
}

#[tokio::test]
async fn a_lead_can_be_set_up_without_a_bot() {
    let mut fixture = room().await;
    offer(&fixture);
    let new = json!({"name":"Lead","instructions":"","provider":"claude","asksFirst":false});
    let lead = call(&mut fixture, "saveRoomLead", new).await.unwrap();
    assert_ne!(lead["id"], json!(fixture.bot));
    assert!(lead["chatId"].is_string());
    let long =
        json!({"name":"Lead","instructions":"x".repeat(501),"provider":"claude","asksFirst":false});
    assert!(call(&mut fixture, "saveRoomLead", long).await.is_err());
}

async fn find(fixture: &mut Fixture, agents: &[ManagementProvider]) {
    let store = &fixture.actor.runtime_store;
    let revision = store.management_preferences().await.unwrap().revision;
    let now = tokio::time::Instant::now();
    fixture.actor.management_agent.installed = Some((now, revision, agents.to_vec()));
}

#[tokio::test]
async fn an_app_that_starts_gets_one_lead_and_claude_comes_first() {
    use ManagementProvider::{Claude, Codex, Vibe};
    let mut fixture = room().await;
    fixture.actor.management_agent = Default::default();
    let ask = |name: &str| json!({"name":name,"instructions":"Lead"});
    let bots = fixture.actor.bots().await.unwrap().bots.len();

    find(&mut fixture, &[]).await;
    let none = call(&mut fixture, "ensureRoomLead", ask("Lead")).await;
    assert_eq!(none.unwrap()["lead"], Value::Null);
    let rooms = call(&mut fixture, "rooms", json!({})).await.unwrap();
    let missing = &rooms["room"]["leadMissing"];
    assert!(missing["looking"] == true && missing["problems"].is_array());
    // Claude may be found a moment later than the others.
    find(&mut fixture, &[Vibe, Codex]).await;
    let none = call(&mut fixture, "ensureRoomLead", ask("Lead")).await;
    assert_eq!(none.unwrap()["lead"], Value::Null);
    find(&mut fixture, &[Codex, Vibe, Claude]).await;
    let first = call(&mut fixture, "ensureRoomLead", ask("Lead")).await;
    let first = first.unwrap()["lead"].clone();
    assert_eq!((&first["provider"], &first["name"]), (&json!("claude"), &json!("Lead")));

    let rooms = call(&mut fixture, "rooms", json!({})).await.unwrap();
    assert!(rooms["room"].get("leadMissing").is_none());

    // Another app with another language changes nothing.
    find(&mut fixture, &[Codex]).await;
    let second = call(&mut fixture, "ensureRoomLead", ask("Chef")).await;
    assert_eq!(second.unwrap()["lead"]["name"], "Lead");
    assert_eq!(fixture.actor.bots().await.unwrap().bots.len(), bots + 1);

    let mut fixture = room().await;
    fixture.actor.management_agent = Default::default();
    find(&mut fixture, &[Vibe, Codex]).await;
    let long_ago = tokio::time::Instant::now() - std::time::Duration::from_secs(21);
    fixture.actor.rooms.lead.without_claude = Some(long_ago);
    find(&mut fixture, &[]).await;
    let none = call(&mut fixture, "ensureRoomLead", ask("Lead")).await;
    assert_eq!(none.unwrap()["lead"], Value::Null);
    let rooms = call(&mut fixture, "rooms", json!({})).await.unwrap();
    assert_eq!(rooms["room"]["leadMissing"]["looking"], false);
    find(&mut fixture, &[Vibe, Codex]).await;
    let lead = call(&mut fixture, "ensureRoomLead", ask("Lead")).await;
    assert_eq!(lead.unwrap()["lead"]["provider"], "codex");
}
