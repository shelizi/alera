use super::*;

fn answer(items: Value) -> Value {
    json!({"reply":{"supported":true,"reviewStamp":"stamp","headRevision":3,"revision":3,
        "deviceName":"Laptop","pending":false,"hasLead":true,"items":items,
        "purpose":{"text":"token=abc","shared":false,"share":false,
            "findings":[{"kind":"secret","line":1,"start":0,"length":9,"excerpt":"token=…"}]},
        "agent":{"wanted":null,"inUse":null}}})
}

fn item(id: &str, suggested: Value, confirm: bool) -> Value {
    json!({"id":id,"local":true,"shared":false,"change":"both","suggested":suggested,"confirm":confirm})
}

#[test]
fn lead_settings_are_applied_only_when_everything_is_decided() {
    let mut state = LeadSettingsReviewState::default();
    assert!(!state.ready());
    state.take(
        "bots-review",
        &answer(json!([
            item("asksFirst", Value::Null, true),
            item("undo", json!("shared"), false)
        ])),
    );
    assert_eq!(state.choice("undo"), Some(Side::Shared));
    assert!(!state.ready());
    state.choose("asksFirst", Side::Shared);
    assert!(!state.ready(), "it was not confirmed");
    state.confirm("asksFirst", true);
    assert!(state.ready());
    assert_eq!(
        state.request(None, true),
        json!({"reviewStamp":"stamp","revision":3,
            "choices":{"asksFirst":"shared","undo":"shared"},"sharePurpose":false,
            "confirmed":["asksFirst"],"upload":true})
    );
    state.choose("asksFirst", Side::Shared);
    assert!(!state.ready(), "another choice needs another confirmation");
}

#[test]
fn a_checked_text_keeps_the_other_choices() {
    let items = json!([
        item("purpose", Value::Null, true),
        item("undo", Value::Null, false)
    ]);
    let mut state = LeadSettingsReviewState::default();
    state.take("bots-review", &answer(items.clone()));
    assert!(!state.shows_text());
    state.choose("purpose", Side::Local);
    state.choose("undo", Side::Shared);
    assert!(state.shows_text() && state.was_only_a_note() && !state.shares_text());
    assert!(state.was_checked("token=abc\n") && !state.was_checked("other"));
    assert_eq!(state.findings(UiLocale::English).len(), 1);
    let before = state.clone();
    state.take("bots-review", &answer(items));
    state.keep_choices(&before);
    assert!(state.ready());
    assert_eq!(
        state.request(Some("other"), false)["purposeDraft"],
        "other"
    );
}

#[test]
fn an_older_host_or_server_and_a_problem_are_named() {
    let mut state = LeadSettingsReviewState::default();
    state.take("bots-review", &json!({"hostTooOld":true}));
    assert!(state.message.contains("Runtime Host"));
    state.take("bots-review", &json!({"reply":{"supported":false}}));
    assert!(state.message.starts_with("Your server is too old"));
    assert!(state.review().is_none());
    state.take("bots-review", &answer(json!([])));
    state.take("bots-apply", &json!({"error":"Review them again."}));
    assert_eq!(state.message, "Review them again.");
    assert!(state.review().is_some());
    for (reply, start) in [
        (json!({"uploaded":true}), "Saved on this computer and"),
        (json!({"pending":true}), "Saved on this computer. The"),
        (json!({"outdated":true}), "Saved on this computer, but"),
        (json!({}), "Saved on this computer."),
    ] {
        state.take("bots-apply", &json!({"reply":reply}));
        assert!(state.message.starts_with(start), "{}", state.message);
    }
}

#[test]
fn a_missing_agent_and_double_use_are_explained() {
    let zh = UiLocale::TraditionalChinese;
    let agent = json!({"id":"agent","sharedAgent":{"provider":"codex","model":"GPT","readiness":"agentMissing"}});
    let text = note(zh, &agent, "Claude Code").unwrap();
    assert!(text.contains("這台沒有安裝 Codex") && text.contains("Claude Code"));
    assert!(note(zh, &json!({"id":"wakesADay"}), "").unwrap().contains("兩倍"));
    assert_eq!(value_text(zh, &agent, Side::Shared), "Codex · GPT");
    let checks = json!({"id":"automaticChecks","local":{"enabled":true,"idleHours":4,"silentMinutes":20,
        "agents":{"claude":{"enabled":false,"minutes":50}}}});
    let text = value_text(UiLocale::English, &checks, Side::Local);
    assert!(text.contains("4 hours") && text.ends_with("Claude Code · Off · 50 minutes"));
}
