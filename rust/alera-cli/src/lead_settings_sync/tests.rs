use super::document::{self, of_this_computer, ITEMS};
use super::merge::{decide, differences, wanted_agent, Change, Decision, Readiness, Side};
use super::text_check::{check, FindingKind};
use alera_core::runtime::{
    KeepWarmSettings, LeadAgent, LeadAgentPreference, LeadSettings, SharedLead,
};
use serde_json::{json, Value};

const SHORT: &str = "Answer short questions yourself.";

fn agent(provider: &str, model: Option<&str>) -> LeadAgent {
    LeadAgent {
        provider: provider.into(),
        model: model.map(str::to_owned),
        effort: None,
    }
}

fn settings(purpose: &str) -> LeadSettings {
    LeadSettings {
        lead: Some(SharedLead {
            bot_id: "local".into(),
            name: "Lead".into(),
            purpose: purpose.into(),
            shares_purpose: true,
            avatar: None,
            pinned: false,
            provider: Some("claude".into()),
        }),
        asks_first: true,
        undo: true,
        live_replies: false,
        wakes_a_day: 200,
        automatic_checks: KeepWarmSettings::default(),
        preference: None,
        sync_id: None,
        base: Value::Null,
        pending: Value::Null,
        fingerprint: String::new(),
    }
}

fn local(purpose: &str) -> Value {
    of_this_computer(&settings(purpose), Some(&agent("claude", None)))
}

fn shared(purpose: &str) -> Value {
    let mut document = local(purpose);
    document["lead"]["id"] = json!("0b6bd18a-7a5c-4a4e-9d0f-6b6a5e2f1c11");
    document::check(&document).unwrap();
    document
}

fn all(side: Side, local: &Value, shared: &Value, base: &Value) -> Decision {
    let found = differences(local, shared, base);
    Decision {
        choices: found
            .iter()
            .map(|item| (item.id.to_owned(), side))
            .collect(),
        share_purpose: true,
        confirmed: found
            .iter()
            .filter(|item| item.confirm)
            .map(|item| item.id.to_owned())
            .collect(),
    }
}

#[test]
fn the_first_upload_has_every_setting_and_nothing_else() {
    let local = local("mine");
    let found = differences(&local, &Value::Null, &Value::Null);
    assert_eq!(found.len(), ITEMS.len());
    assert!(found.iter().all(|item| {
        item.change == Change::NotShared && item.suggested == Some(Side::Local) && !item.confirm
    }));
    let decision = all(Side::Local, &local, &Value::Null, &Value::Null);
    let outcome = decide(&local, &Value::Null, &Value::Null, &Value::Null, &decision).unwrap();
    document::check(&outcome.document).unwrap();
    assert_eq!(outcome.document["lead"]["purpose"], "mine");
    let id = outcome.document["lead"]["id"].as_str();
    assert_eq!(outcome.change.sync_id.as_deref(), id);
    assert_ne!(id, Some("local"));
    assert!(outcome.change.purpose.is_none() && outcome.agent.is_none());
}

#[test]
fn a_change_on_one_side_is_suggested_and_on_both_sides_is_asked() {
    let base = shared("old");
    let found = differences(&local("old"), &shared("new"), &base);
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].id, "purpose");
    assert_eq!(found[0].change, Change::Elsewhere);
    assert_eq!(found[0].suggested, Some(Side::Shared));
    // It changes what the lead does, so it is confirmed without a conflict.
    assert!(found[0].confirm);

    let found = differences(&local("new"), &shared("old"), &base);
    assert_eq!(
        (found[0].change, found[0].suggested),
        (Change::Here, Some(Side::Local))
    );
    let found = differences(&local("mine"), &shared("theirs"), &base);
    assert_eq!((found[0].change, found[0].suggested), (Change::Both, None));
    // Two computers that never synchronized.
    let found = differences(&local("mine"), &shared("theirs"), &Value::Null);
    assert_eq!((found[0].change, found[0].suggested), (Change::Both, None));
    assert_eq!(
        (&found[0].local, &found[0].shared),
        (&json!("mine"), &json!("theirs"))
    );
}

#[test]
fn a_default_gives_way_to_what_a_user_wrote() {
    let texts: Vec<String> = serde_json::from_str(include_str!(
        "../../../alera-core/src/runtime/lead_default_instructions.json"
    ))
    .unwrap();
    for other in &texts {
        assert!(differences(&local(&texts[0]), &shared(other), &Value::Null).is_empty());
    }
    let found = differences(&local(&texts[1]), &shared(SHORT), &Value::Null);
    assert_eq!(found[0].suggested, Some(Side::Shared));
    let found = differences(&local(SHORT), &shared(""), &Value::Null);
    assert_eq!(found[0].suggested, Some(Side::Local));
}

#[test]
fn every_difference_needs_a_choice_and_risky_ones_a_confirmation() {
    let (local, mut theirs) = (local("mine"), shared("theirs"));
    theirs["groupChat"]["asksFirst"] = json!(false);
    let base = Value::Null;
    let found = differences(&local, &theirs, &base);
    assert!(found.iter().all(|item| item.confirm) && found.len() == 2);

    let refused = |decision: &Decision| decide(&local, &theirs, &theirs, &base, decision).is_err();
    let mut decision = all(Side::Shared, &local, &theirs, &base);
    assert!(!refused(&decision));
    decision.confirmed.remove("asksFirst");
    assert!(refused(&decision));
    decision.choices.remove("asksFirst");
    assert!(refused(&decision));
    let mut decision = all(Side::Shared, &local, &theirs, &base);
    decision.choices.insert("undo".into(), Side::Local);
    assert!(refused(&decision));

    // Asking more often is no risk.
    let mut careful = local.clone();
    careful["groupChat"]["asksFirst"] = json!(false);
    let found = differences(&careful, &shared("mine"), &base);
    assert!(found.len() == 1 && !found[0].confirm);
}

#[test]
fn taking_the_shared_side_keeps_one_lead() {
    let (local, theirs) = (local("mine"), shared("theirs"));
    let base = Value::Null;
    let decision = all(Side::Shared, &local, &theirs, &base);
    let outcome = decide(&local, &theirs, &theirs, &base, &decision).unwrap();
    assert_eq!(outcome.document, theirs);
    assert_eq!(outcome.change.purpose.as_deref(), Some("theirs"));
    assert_eq!(
        outcome.change.sync_id.as_deref(),
        theirs["lead"]["id"].as_str()
    );
}

#[test]
fn a_purpose_that_is_kept_back_never_leaves() {
    let base = Value::Null;
    let local = local("mine");
    let mut decision = all(Side::Local, &local, &base, &base);
    decision.share_purpose = false;
    let first = decide(&local, &base, &base, &base, &decision).unwrap();
    assert!(first.document["lead"].get("purpose").is_none());
    assert!(!first.document.to_string().contains("mine"));
    document::check(&first.document).unwrap();
    // The next time it is not suggested again.
    let found = differences(&local, &first.document, &first.document);
    assert_eq!(found[0].suggested, Some(Side::Shared));

    let theirs = shared("theirs");
    let mut decision = all(Side::Local, &local, &theirs, &base);
    decision.share_purpose = false;
    let kept = decide(&local, &theirs, &theirs, &base, &decision).unwrap();
    assert_eq!(kept.document["lead"]["purpose"], "theirs");
}

#[test]
fn a_computer_without_a_lead_keeps_the_shared_one() {
    let mut own = settings("");
    own.lead = None;
    own.wakes_a_day = 50;
    let local = of_this_computer(&own, None);
    let theirs = shared("theirs");
    let found = differences(&local, &theirs, &Value::Null);
    assert_eq!(
        found.iter().map(|item| item.id).collect::<Vec<_>>(),
        ["wakesADay"]
    );
    let decision = all(Side::Local, &local, &theirs, &Value::Null);
    let outcome = decide(&local, &theirs, &theirs, &Value::Null, &decision).unwrap();
    assert_eq!(outcome.document["lead"], theirs["lead"]);
    assert_eq!(outcome.document["groupChat"]["wakesADay"], 50);
    assert!(outcome.change.sync_id.is_none());
}

#[test]
fn an_older_version_becomes_the_newest_one() {
    let (old, head) = (shared("old"), shared("new"));
    let local = local("new");
    let decision = all(Side::Shared, &local, &old, &head);
    let outcome = decide(&local, &head, &old, &head, &decision).unwrap();
    assert_eq!(outcome.document["lead"]["purpose"], "old");
    assert_eq!(outcome.change.purpose.as_deref(), Some("old"));
}

#[test]
fn an_unknown_document_is_refused() {
    let good = shared("text");
    for (pointer, value) in [
        ("/schemaVersion", json!(2)),
        ("/lead/name", json!("")),
        ("/lead/name", json!("two\nlines")),
        ("/lead/purpose", json!("a".repeat(501))),
        ("/lead/avatar", json!("../x")),
        ("/lead/id", json!("local")),
        ("/lead/agent", json!(["claude", null, null])),
        ("/groupChat/wakesADay", json!(5000)),
        ("/groupChat/automaticChecks/idleHours", json!(0)),
        ("/groupChat", json!({"memory":"x"})),
    ] {
        let mut bad = good.clone();
        *bad.pointer_mut(pointer).unwrap() = value;
        assert!(document::check(&bad).is_err(), "{pointer}");
    }
}

#[test]
fn a_stand_in_for_a_missing_agent_is_not_shared() {
    let preference = LeadAgentPreference {
        bot_id: "local".into(),
        wanted: agent("codex", Some("large")),
        seen: Some(agent("claude", None)),
    };
    let missing = |_: &LeadAgent| Readiness::AgentMissing;
    let ready = |_: &LeadAgent| Readiness::Ready;
    let wanted = |in_use: Option<LeadAgent>, is: &dyn Fn(&LeadAgent) -> Readiness| {
        wanted_agent(Some(&preference), in_use.as_ref(), is).unwrap()
    };
    // Not used yet, because the conversation goes on.
    assert_eq!(
        wanted(Some(agent("claude", None)), &ready),
        preference.wanted
    );
    assert_eq!(wanted(None, &ready), preference.wanted);
    assert_eq!(
        wanted(Some(agent("kimi", None)), &missing),
        preference.wanted
    );
    // The user could have the shared one, and chose another.
    assert_eq!(
        wanted(Some(agent("kimi", None)), &ready),
        agent("kimi", None)
    );
    assert_eq!(wanted_agent(None, None, ready), None);
}

#[test]
fn keys_passwords_and_folders_are_found() {
    use FindingKind::{Path, Secret, UrlPassword};
    for (text, kind) in [
        ("Use sk-proj-abcdefghijklmnop please", Secret),
        ("ghp_abcdefghijklmnopqrstuvwxyz0123456789", Secret),
        ("-----BEGIN OPENSSH PRIVATE KEY-----", Secret),
        ("密碼是 hunter2024，別忘了", Secret),
        ("API key: abcd1234", Secret),
        ("Bearer abcdefghijklmnop", Secret),
        ("x 9f8e7d6c5b4a39281706f5e4d3c2b1a0ffee", Secret),
        ("https://user:pass@example.test/x", UrlPassword),
        ("http://example.test/?a=1&token=abc", UrlPassword),
        (r"看 C:\Users\someone\notes", Path),
        ("看E:/work/alera。然後", Path),
        (r"\\server\share\folder", Path),
        ("in /home/someone/x", Path),
        ("(/Users/someone/x)", Path),
        ("~/notes/a.md", Path),
        (r"%USERPROFILE%\x", Path),
    ] {
        let found = check(text);
        assert_eq!(found.len(), 1, "{text}: {found:?}");
        assert_eq!(found[0].kind, kind, "{text}");
    }
    let found = check("第一行\n看 E:/work/alera。然後");
    assert_eq!((found[0].line, found[0].start, found[0].length), (2, 6, 13));
    assert_eq!(found[0].excerpt, "E:/work/alera");
}

#[test]
fn ordinary_instructions_have_no_findings() {
    let texts: Vec<String> = serde_json::from_str(include_str!(
        "../../../alera-core/src/runtime/lead_default_instructions.json"
    ))
    .unwrap();
    for text in texts.iter().map(String::as_str).chain([
        "Keep the token count low and/or ask. See https://example.test/docs/home/page.",
        "密碼相關的問題先問我。Ratio 3/4, src/home/file.rs, 10:30.",
        "Never share a password or an API key with anyone.",
    ]) {
        assert!(check(text).is_empty(), "{text}: {:?}", check(text));
    }
}
