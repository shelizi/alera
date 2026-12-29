use super::bot_worker_dispatch_tests::Fixture;
use super::room_delivery_tests::{call, room};
use crate::management_agent::known_options;
use crate::management_bot_instructions::conversation_folder;
use crate::terminal_host::host_error::HostError;
use alera_core::management_acp::ManagementProvider;
use alera_core::runtime::{LeadAgent, LeadAgentPreference, LeadSettingsChange, LocalAleraAccount};
use chrono::Utc;
use serde_json::{json, Value};

fn agent(provider: &str, model: Option<&str>) -> LeadAgent {
    LeadAgent {
        provider: provider.into(),
        model: model.map(str::to_owned),
        effort: None,
    }
}

/// The fixture leads with Codex. Only Codex and Claude count as installed.
async fn wanting(wanted: LeadAgent) -> Fixture {
    let mut fixture = room().await;
    let bot = json!({"projectId":"project","botId":fixture.bot});
    call(&mut fixture, "setRoomLead", bot).await.unwrap();
    let models: Vec<_> = serde_json::from_value(json!([
        {"id":"model","name":"Model","category":"model","currentValue":"m1",
            "options":[{"value":"m1","name":"First"},{"value":"m2","name":"Second"}]},
    ]))
    .unwrap();
    let folder = conversation_folder(&fixture.actor.runtime_dir, &fixture.chat);
    for provider in [ManagementProvider::Claude, ManagementProvider::Codex] {
        known_options::write(&folder, provider, &models).unwrap();
    }
    let store = fixture.actor.runtime_store.clone();
    let revision = store.management_preferences().await.unwrap().revision;
    let installed = vec![ManagementProvider::Claude, ManagementProvider::Codex];
    fixture.actor.management_agent.installed =
        Some((tokio::time::Instant::now(), revision, installed));
    let account = LocalAleraAccount {
        account_id: "account".into(),
        email: "user@example.test".into(),
        providers: vec![],
        runtime_id: "runtime".into(),
        cloud_base_url: "https://example.test".into(),
        signed_in_at: Utc::now(),
        access_token_expires_at: Utc::now(),
        push_subscription_count: 0,
    };
    store.set_alera_account(&account).await.unwrap();
    let before = store.lead_settings("account").await.unwrap();
    let change = LeadSettingsChange {
        agent: Some(LeadAgentPreference {
            bot_id: fixture.bot.clone(),
            wanted,
            seen: Some(agent("codex", None)),
        }),
        ..Default::default()
    };
    let applied = store.apply_lead_settings("account", &before.fingerprint, change);
    applied.await.unwrap();
    fixture
}

async fn preference(fixture: &Fixture) -> Option<LeadAgentPreference> {
    let store = &fixture.actor.runtime_store;
    store.lead_agent_preference(&fixture.bot).await.unwrap()
}

/// The user archives the conversation, so the next message opens another.
async fn next_chat(fixture: &mut Fixture) -> (String, ManagementProvider) {
    fixture.actor.management_agent = Default::default();
    let store = fixture.actor.runtime_store.clone();
    let revision = store.management_preferences().await.unwrap().revision;
    let installed = vec![ManagementProvider::Claude, ManagementProvider::Codex];
    fixture.actor.management_agent.installed =
        Some((tokio::time::Instant::now(), revision, installed));
    sqlx::query("UPDATE managementSessions SET archived=1 WHERE id=?")
        .bind(&fixture.chat)
        .execute(store.pool())
        .await
        .unwrap();
    let bot = fixture.bot.clone();
    let chat = fixture.actor.room_chat(&bot, "Lead").await.unwrap();
    assert_ne!(chat, fixture.chat);
    let record = store.management_session(&chat).await.unwrap().unwrap();
    (chat, record.provider)
}

fn chosen(fixture: &Fixture, chat: &str, provider: ManagementProvider) -> Option<String> {
    let folder = conversation_folder(&fixture.actor.runtime_dir, chat);
    known_options::explicit(&folder, chat, provider).0
}

#[tokio::test]
async fn the_shared_agent_starts_with_the_next_conversation() {
    let mut fixture = wanting(agent("claude", Some("m2"))).await;
    let bot = fixture.bot.clone();
    // The conversation that exists keeps its Agent.
    let current = fixture.actor.room_chat(&bot, "Lead").await.unwrap();
    assert_eq!(current, fixture.chat);
    fixture.actor.follow_lead_agent().await.unwrap();
    assert_eq!(
        preference(&fixture).await.unwrap().wanted,
        agent("claude", Some("m2"))
    );

    let (chat, provider) = next_chat(&mut fixture).await;
    assert_eq!(provider, ManagementProvider::Claude);
    assert_eq!(chosen(&fixture, &chat, provider).as_deref(), Some("m2"));
    let known = preference(&fixture).await.unwrap();
    assert_eq!(known.seen, Some(known.wanted));
}

#[tokio::test]
async fn a_missing_model_or_agent_leaves_what_this_computer_has() {
    let mut fixture = wanting(agent("claude", Some("gone"))).await;
    let (chat, provider) = next_chat(&mut fixture).await;
    assert_eq!(provider, ManagementProvider::Claude);
    assert_eq!(chosen(&fixture, &chat, provider), None);
    let known = preference(&fixture).await.unwrap();
    assert_eq!(known.wanted, agent("claude", Some("gone")));
    assert_eq!(known.seen, Some(agent("claude", None)));

    let mut fixture = wanting(agent("kimi", None)).await;
    let (_, provider) = next_chat(&mut fixture).await;
    assert_eq!(provider, ManagementProvider::Codex);
    assert_eq!(
        preference(&fixture).await.unwrap().wanted,
        agent("kimi", None)
    );
}

#[tokio::test]
async fn another_choice_of_the_user_replaces_only_an_agent_that_is_here() {
    let mut fixture = wanting(agent("claude", None)).await;
    let folder = conversation_folder(&fixture.actor.runtime_dir, &fixture.chat);
    known_options::choose(&folder, &fixture.chat, "model", "m2").unwrap();
    fixture.actor.show_lead_changes().await;
    assert_eq!(preference(&fixture).await, None);

    let mut fixture = wanting(agent("kimi", None)).await;
    let folder = conversation_folder(&fixture.actor.runtime_dir, &fixture.chat);
    known_options::choose(&folder, &fixture.chat, "model", "m2").unwrap();
    fixture.actor.show_lead_changes().await;
    let known = preference(&fixture).await.unwrap();
    assert_eq!(known.wanted, agent("kimi", None));
    assert_eq!(known.seen, Some(agent("codex", Some("m2"))));
}

#[tokio::test]
async fn a_newer_version_is_shown_to_the_computer_only() {
    let mut fixture = room().await;
    let rooms = call(&mut fixture, "rooms", json!({})).await.unwrap();
    assert_eq!(rooms["room"]["settingsNews"], Value::Null);
    let news = &mut fixture.actor.rooms.settings_news;
    // Without a private server nothing was asked.
    assert!(news.never_looked());
    news.pretend_to_look();
    let found = json!({"revision":2,"deviceName":"Laptop"});
    fixture.actor.lead_settings_news_found(Ok(found.clone()));
    let rooms = call(&mut fixture, "rooms", json!({})).await.unwrap();
    assert_eq!(rooms["room"]["settingsNews"], found);
    let away = Err(HostError::state("away"));
    fixture.actor.lead_settings_news_found(away);
    let rooms = call(&mut fixture, "rooms", json!({})).await.unwrap();
    assert_eq!(rooms["room"]["settingsNews"], Value::Null);
    fixture.actor.lead_settings_applied().await;
    assert!(fixture.actor.rooms.settings_news.never_looked());
}
