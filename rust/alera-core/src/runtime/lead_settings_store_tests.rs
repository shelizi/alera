use super::super::*;
use chrono::Utc;
use serde_json::{json, Value};

const LEAD: &str = "5f0f6b0e-3b0a-4c55-9a53-1f3f5b8d2a01";
const OTHER: &str = "5f0f6b0e-3b0a-4c55-9a53-1f3f5b8d2a02";

async fn store() -> (tempfile::TempDir, RuntimeStore) {
    let directory = tempfile::tempdir().unwrap();
    let store = RuntimeStore::open_for_test(directory.path()).await.unwrap();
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
    (directory, store)
}

async fn with_lead(store: &RuntimeStore) {
    let bot = |id: &str, name: &str| ManagementBot {
        id: id.into(),
        name: name.into(),
        purpose: format!("the purpose of {name}"),
        ..ManagementBot::default()
    };
    let bots = [bot(LEAD, "lead"), bot(OTHER, "other")];
    let added = store.edit_management_bots(None, |all| {
        all.bots.extend(bots);
        Ok(())
    });
    added.await.unwrap();
    store.save_room_lead(LEAD, true).await.unwrap();
}

fn agent(provider: &str) -> LeadAgent {
    LeadAgent {
        provider: provider.into(),
        model: Some("large".into()),
        effort: None,
    }
}

#[tokio::test]
async fn only_the_chosen_settings_of_the_lead_change() {
    let (_directory, store) = store().await;
    with_lead(&store).await;
    let before = store.lead_settings("account").await.unwrap();
    assert!(!before.lead.as_ref().unwrap().shares_purpose);
    let bots = store.management_bots().await.unwrap();

    let change = LeadSettingsChange {
        purpose: Some("shared".into()),
        asks_first: Some(false),
        undo: Some(false),
        wakes_a_day: Some(50),
        sync_id: Some("shared-lead".into()),
        base: json!({"revision":3}),
        ..Default::default()
    };
    let changed = store.apply_lead_settings("account", &before.fingerprint, change);
    assert!(changed.await.unwrap());

    let after = store.lead_settings("account").await.unwrap();
    let lead = after.lead.clone().unwrap();
    assert_eq!(
        (lead.purpose.as_str(), lead.name.as_str()),
        ("shared", "lead")
    );
    assert!(lead.shares_purpose);
    assert!(!after.asks_first && !after.undo);
    assert_eq!(
        (after.wakes_a_day, after.live_replies),
        (50, before.live_replies)
    );
    assert_eq!(after.sync_id.as_deref(), Some("shared-lead"));
    assert_eq!(after.base["revision"], 3);
    let now = store.management_bots().await.unwrap();
    assert_eq!(now.bots.len(), 2);
    assert_eq!(now.bot(OTHER), bots.bot(OTHER));
    let backup = store
        .get_metadata("configuration.bots.backup.account")
        .await;
    let backup: Value = serde_json::from_str(&backup.unwrap().unwrap()).unwrap();
    assert_eq!(backup["lead"]["purpose"], "the purpose of lead");
}

#[tokio::test]
async fn a_change_after_the_review_applies_nothing() {
    let (_directory, store) = store().await;
    with_lead(&store).await;
    let reviewed = store.lead_settings("account").await.unwrap();
    store.set_bot_wakes_a_day(77).await.unwrap();
    let change = LeadSettingsChange {
        name: Some("New".into()),
        ..Default::default()
    };
    let refused = store.apply_lead_settings("account", &reviewed.fingerprint, change);
    assert!(refused.await.is_err());
    let after = store.lead_settings("account").await.unwrap();
    assert_eq!(after.lead.unwrap().name, "lead");
    assert!(store.lead_settings("another").await.is_err());
}

#[tokio::test]
async fn an_invalid_part_takes_the_whole_change_back() {
    let (_directory, store) = store().await;
    with_lead(&store).await;
    let before = store.lead_settings("account").await.unwrap();
    let change = LeadSettingsChange {
        name: Some("New".into()),
        live_replies: Some(!before.live_replies),
        wakes_a_day: Some(1),
        ..Default::default()
    };
    let refused = store.apply_lead_settings("account", &before.fingerprint, change);
    assert!(refused.await.is_err());
    let after = store.lead_settings("account").await.unwrap();
    assert_eq!(before, after);
}

#[tokio::test]
async fn without_a_lead_only_the_group_chat_changes() {
    let (_directory, store) = store().await;
    let before = store.lead_settings("account").await.unwrap();
    assert!(before.lead.is_none());
    let change = LeadSettingsChange {
        name: Some("Lead".into()),
        ..Default::default()
    };
    let refused = store.apply_lead_settings("account", &before.fingerprint, change);
    assert!(refused.await.is_err());
    let change = LeadSettingsChange {
        live_replies: Some(true),
        ..Default::default()
    };
    let applied = store.apply_lead_settings("account", &before.fingerprint, change);
    assert!(!applied.await.unwrap());
    let after = store.lead_settings("account").await.unwrap();
    assert!(after.live_replies && after.lead.is_none());
    assert!(store.management_bots().await.unwrap().bots.is_empty());
}

#[tokio::test]
async fn only_the_waiting_upload_is_finished_or_dropped() {
    let (_directory, store) = store().await;
    let before = store.lead_settings("account").await.unwrap();
    let change = LeadSettingsChange {
        pending: json!({"operationId":"one"}),
        ..Default::default()
    };
    let applied = store.apply_lead_settings("account", &before.fingerprint, change);
    applied.await.unwrap();
    let revision = json!({"revision":1});
    let other = store.lead_settings_published("account", "two", &revision);
    assert!(other.await.is_err());
    store
        .drop_lead_settings_upload("account", "two")
        .await
        .unwrap();
    let waiting = store.lead_settings("account").await.unwrap();
    assert_eq!(waiting.pending["operationId"], "one");
    store
        .lead_settings_published("account", "one", &revision)
        .await
        .unwrap();
    let done = store.lead_settings("account").await.unwrap();
    assert!(done.pending.is_null());
    assert_eq!(done.base, revision);
}

#[tokio::test]
async fn the_shared_agent_belongs_to_one_lead() {
    let (_directory, store) = store().await;
    with_lead(&store).await;
    let before = store.lead_settings("account").await.unwrap();
    let change = LeadSettingsChange {
        agent: Some(LeadAgentPreference {
            bot_id: LEAD.into(),
            wanted: agent("codex"),
            seen: Some(agent("claude")),
        }),
        ..Default::default()
    };
    let applied = store.apply_lead_settings("account", &before.fingerprint, change);
    applied.await.unwrap();
    assert!(store.lead_agent_preference(OTHER).await.unwrap().is_none());
    store.forget_lead_agent(OTHER).await.unwrap();
    store.lead_agent_seen(LEAD, &agent("kimi")).await.unwrap();
    let known = store.lead_agent_preference(LEAD).await.unwrap().unwrap();
    assert_eq!(known.wanted, agent("codex"));
    assert_eq!(known.seen, Some(agent("kimi")));
    store.forget_lead_agent(LEAD).await.unwrap();
    assert!(store.lead_agent_preference(LEAD).await.unwrap().is_none());
}

#[test]
fn every_default_text_counts_as_a_default() {
    for known in [
        "",
        "  ",
        "Answer short questions yourself. For work on a project, make a short plan",
    ] {
        assert_eq!(is_default_lead_instructions(known), known.trim().is_empty());
    }
    let texts: Vec<String> =
        serde_json::from_str(include_str!("lead_default_instructions.json")).unwrap();
    assert_eq!(texts.len(), 28);
    for text in &texts {
        assert!(is_default_lead_instructions(&format!("{text}\n")));
        assert!(!is_default_lead_instructions(&format!("{text} And more.")));
    }
    assert!(is_default_lead_name("組長") && !is_default_lead_name("Boss"));
}

/// A new default that is not added to the list would look like a text of the
/// user, and every other computer would be asked about it.
#[test]
fn the_defaults_of_the_app_are_known() {
    let source = include_str!(
        "../../../../packages/alera_management_ui/lib/src/management_lead_settings.dart"
    );
    let (_, text) = source
        .split_once("const managementLeadInstructions =")
        .unwrap();
    let (text, _) = text.split_once(';').unwrap();
    let text: String = text
        .lines()
        .map(|line| line.trim())
        .map(|line| line.trim_matches(['\'', '"']))
        .collect();
    assert!(text.len() > 100);
    assert!(is_default_lead_instructions(&text), "{text}");
    let folder = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../packages/alera_management_ui/l10n/management_strings"
    );
    let catalog = std::fs::read_dir(folder).unwrap().find_map(|file| {
        let file = std::fs::read_to_string(file.unwrap().path()).unwrap();
        let entries: serde_json::Value = serde_json::from_str(&file).unwrap();
        entries.get(text.as_str()).cloned()
    });
    let translations = catalog
        .as_ref()
        .and_then(|value| value.as_array())
        .expect("the current default is translated");
    assert_eq!(translations.len(), 3);
    for value in
        std::iter::once(text.as_str()).chain(translations.iter().filter_map(|value| value.as_str()))
    {
        assert!(value.encode_utf16().count() <= 500, "{value}");
        assert!(is_default_lead_instructions(value), "{value}");
    }
}
