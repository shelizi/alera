#![cfg(test)]

use super::{facts_of_cache, unfinished, Facts, Renewals, Settings};
use crate::terminal_host::server::lead_fresh_state::Mode;
use chrono::{Duration, Utc};
use serde_json::json;

fn long_and_expired() -> Facts {
    Facts {
        expired: true,
        expiring: true,
        tokens: Some(150_000),
        ..Facts::default()
    }
}

#[test]
fn only_an_expired_and_long_conversation_is_left_for_its_cache() {
    let settings = Settings::default();
    assert_eq!(settings.reason(&long_and_expired()), Some("expired"));
    let small = Facts {
        tokens: Some(40_000),
        ..long_and_expired()
    };
    assert_eq!(settings.reason(&small), None);
    let kept = Facts {
        expired: false,
        expiring: false,
        ..long_and_expired()
    };
    assert_eq!(settings.reason(&kept), None);
}

#[test]
fn unfinished_work_keeps_its_conversation_whatever_else_is_true() {
    let settings = Settings::default();
    let facts = Facts {
        unfinished: true,
        ..long_and_expired()
    };
    assert_eq!(settings.label(&facts), ("afterDone", Some("expired")));
    let used = Facts {
        jobs: 20,
        compactions: 20,
        hours: 100,
        unfinished: true,
        ..Facts::default()
    };
    assert_eq!(settings.label(&used), ("usable", None));
}

#[test]
fn counts_and_age_stand_alone_when_nothing_can_be_read() {
    let settings = Settings::default();
    let with = |compactions, jobs, hours| Facts {
        compactions,
        jobs,
        hours,
        ..Facts::default()
    };
    assert_eq!(settings.reason(&with(5, 7, 23)), None);
    assert_eq!(settings.reason(&with(6, 0, 0)), Some("compactions"));
    assert_eq!(settings.reason(&with(0, 8, 0)), Some("jobs"));
    assert_eq!(settings.reason(&with(0, 0, 24)), Some("age"));
    let none = Settings {
        content_tokens: 0,
        compactions: 0,
        jobs: 0,
        hours: 0,
        ..settings
    };
    assert_eq!(none.reason(&with(99, 99, 999)), None);
    assert_eq!(none.reason(&long_and_expired()), None);
}

#[test]
fn the_label_says_what_the_lead_would_else_count() {
    let settings = Settings::default();
    assert_eq!(
        settings.label(&long_and_expired()),
        ("due", Some("expired"))
    );
    let soon = Facts {
        expired: false,
        ..long_and_expired()
    };
    assert_eq!(settings.label(&soon), ("expiring", None));
    let off = Settings {
        mode: Mode::Off,
        ..settings
    };
    assert_eq!(off.label(&long_and_expired()), ("usable", None));
}

#[test]
fn a_cache_that_is_being_kept_or_is_unknown_is_not_expired() {
    let now = Utc::now();
    let past = (now - Duration::minutes(1)).to_rfc3339();
    let cache = json!({"expiresAt":past,"contextTokens":150_000});
    assert!(facts_of_cache(&cache, now).expired);
    let kept = json!({"expiresAt":past,"keeping":true});
    assert!(!facts_of_cache(&kept, now).expired);
    let unknown = facts_of_cache(&serde_json::Value::Null, now);
    assert!(!unknown.expired && unknown.tokens.is_none());
}

#[test]
fn an_older_store_takes_the_defaults() {
    let read: Renewals = serde_json::from_str("{}").unwrap();
    assert_eq!(read.settings, Settings::default());
    assert_eq!(read.settings.mode, Mode::Auto);
    assert!(read.tabs.is_empty());
}

#[tokio::test]
async fn only_work_that_ended_for_good_is_over() {
    use crate::terminal_host::server::bot_worker_tracking_tests::working;
    use alera_core::runtime::BotAssignmentState as State;
    let fixture = working("claude").await;
    let store = fixture.actor.runtime_store.clone();
    let mut item = store.bot_assignment("assignment").await.unwrap().unwrap();
    for (state, open) in [
        (State::Preparing, true),
        (State::Running, true),
        (State::NeedsInput, true),
        (State::Reported, true),
        (State::Stopped, false),
        (State::Uncertain, true),
        (State::Accepted, false),
        (State::Failed, false),
        (State::Lost, false),
    ] {
        item.state = state;
        assert_eq!(unfinished(&item, false), open, "{state:?}");
    }
    item.state = State::Stopped;
    assert!(unfinished(&item, true));
}

#[tokio::test]
async fn the_first_work_of_a_tab_counts_although_it_is_older_than_the_tab() {
    use crate::terminal_host::server::bot_worker_tracking_tests::working;
    let fixture = working("claude").await;
    let store = fixture.actor.runtime_store.clone();
    let item = store.bot_assignment("assignment").await.unwrap().unwrap();
    let tab = item.tab_id.clone().unwrap();
    // As a launch does it: the assignment first, then the tab.
    let mut record = store.find_workspace_tab(&tab).await.unwrap().unwrap();
    record.created_at = item.created_at + Duration::milliseconds(5);
    store.remove_workspace_tab(&tab).await.unwrap();
    store.upsert_workspace_tab(record).await.unwrap();

    let mut all = Renewals::default();
    let facts = fixture
        .actor
        .renewal_facts(&all, &tab, &json!(null), Utc::now())
        .await
        .unwrap();
    assert_eq!(facts.jobs, 1);

    // A conversation Alera began anew does not count what came before it.
    all.tabs.entry(tab.clone()).or_default().since = Some(Utc::now());
    let facts = fixture
        .actor
        .renewal_facts(&all, &tab, &json!(null), Utc::now())
        .await
        .unwrap();
    assert_eq!(facts.jobs, 0);
}
