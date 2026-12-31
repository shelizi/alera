use super::super::agent_models::{Model, Offered};
use super::super::bot_worker_dispatch_tests::Fixture;
use super::super::bot_worker_tracking_tests::{hook, working};
use super::super::terminal_model_menu_plan::user_switch_steps;
use super::super::terminal_model_picker_steps::NOT_FOUND;
use crate::terminal_host::buffer::ScrollbackBuffer;
use serde_json::json;

const NATIVE: &str = "2807512d-f440-4f4d-a575-f5763d2e0bfc";

async fn ready_terminal(agent: &str) -> (Fixture, Box<dyn FnMut() -> Option<(Vec<u8>, Vec<u8>)>>) {
    let mut fixture = working(agent).await;
    fixture
        .actor
        .runtime_store
        .set_metadata(
            "settings.agents.agentStatusHooks",
            r#"{"claude":true,"codex":true,"copilot":true,"grok":true,"agy":true,"devin":true}"#,
        )
        .await
        .unwrap();
    hook(&mut fixture, agent, NATIVE, "Stop", "").await;
    let session = fixture.actor.sessions.get_mut("recipient").unwrap();
    session.buffer = ScrollbackBuffer::new(8192, b"\x1b[2J\x1b[20;1H> \x1b[20;3H");
    let typed = session.capture_test_input();
    (fixture, typed)
}

#[tokio::test]
async fn an_unsupported_agent_has_a_reason_and_refuses_a_switch() {
    let (mut fixture, mut typed) = ready_terminal("devin").await;
    let session = fixture.actor.sessions.get_mut("recipient").unwrap();
    session.agent_identity.detected = Some("cursor");
    let view = fixture
        .actor
        .handle_terminal_model_get(
            &json!({"workspaceId":"workspace","tabId":"tab-recipient","sessionId":"recipient"}),
            true,
        )
        .await
        .unwrap();
    assert_eq!(view["agentType"], "cursor");
    assert_eq!(view["supported"]["model"], false);
    assert_eq!(view["supported"]["effort"], false);
    assert!(view["supported"]["reason"]
        .as_str()
        .unwrap()
        .contains("not verified"));

    let err = fixture
        .actor
        .handle_terminal_model_switch(
            &json!({"workspaceId":"workspace","tabId":"tab-recipient","sessionId":"recipient","model":"opus"}),
            true,
        )
        .await
        .unwrap_err();
    assert!(err.wire_message().contains("not verified"));
    assert!(typed().is_none());
}

#[tokio::test]
async fn claude_warns_defaults_persist_and_queues_while_busy_or_typing() {
    let (mut fixture, mut typed) = ready_terminal("claude").await;
    fixture.actor.rooms.models.remember(
        "claude",
        Offered {
            models: vec![Model {
                id: "opus".into(),
                name: "Opus".into(),
                efforts: None,
                cost: None,
            }],
            complete: false,
            problem: None,
        },
    );
    let view = fixture
        .actor
        .handle_terminal_model_get(
            &json!({"workspaceId":"workspace","tabId":"tab-recipient","sessionId":"recipient"}),
            true,
        )
        .await
        .unwrap();
    assert_eq!(view["supported"]["persistsDefaults"], true);
    assert_eq!(view["supported"]["model"], true);
    assert_eq!(view["supported"]["effort"], true);

    // Non-empty composer blocks immediate sending and waits safely.
    fixture.actor.sessions.get_mut("recipient").unwrap().buffer =
        ScrollbackBuffer::new(8192, b"\x1b[2J\x1b[20;1H> draft text here\x1b[20;18H");
    let queued = fixture
        .actor
        .handle_terminal_model_switch(
            &json!({"workspaceId":"workspace","tabId":"tab-recipient","sessionId":"recipient","model":"opus","effort":"high"}),
            true,
        )
        .await
        .unwrap();
    assert_eq!(queued["pending"]["status"], "queued");
    assert_eq!(queued["pending"]["waitReason"], "inputNotEmpty");
    assert!(typed().is_none());

    // Clear input line -> sends /model opus.
    fixture.actor.sessions.get_mut("recipient").unwrap().buffer =
        ScrollbackBuffer::new(8192, b"\x1b[2J\x1b[20;1H> \x1b[20;3H");
    fixture.actor.tick_terminal_model_menus().await;
    let (first, _) = typed().expect("expected /model opus once composer is empty");
    assert!(String::from_utf8_lossy(&first).contains("/model opus"));
    assert_eq!(
        user_switch_steps("claude", Some(("opus", None)), Some("high")).len(),
        2
    );

    // Cancel clears pending state cleanly.
    let cancelled = fixture
        .actor
        .handle_terminal_model_cancel(
            &json!({"workspaceId":"workspace","tabId":"tab-recipient","sessionId":"recipient"}),
            true,
        )
        .await
        .unwrap();
    assert_eq!(cancelled["cancelled"], true);
}

const LUNA: &str = "  Select Model and Effort\r\n\r\n  1. GPT-6.3-Astra          Our most capable model.\r\n› 2. GPT-6-Luna (current)   Fast and affordable.\r\n\r\n  enter select · esc back";
const HIGH: &str = "  Select Reasoning Level for GPT-6-Luna\r\n\r\n› 1. Low    Fast\r\n  2. High (current)   Deep\r\n\r\n  enter session · esc back";
const DONE: &str = "• Model changed to gpt-6-luna low\r\n\r\n› \r\n\r\n  ? for shortcuts";

fn codex_offers(fixture: &mut Fixture, id: &str, name: &str) {
    fixture.actor.rooms.models.remember(
        "codex",
        Offered {
            models: vec![Model {
                id: id.into(),
                name: name.into(),
                efforts: Some(vec!["low".into(), "high".into()]),
                cost: None,
            }],
            complete: true,
            problem: None,
        },
    );
}

/// Shows a screen below an earlier message and lets the Host look at it.
async fn look(fixture: &mut Fixture, screen: &str) {
    let drawn = format!("\x1b[2J\x1b[1;1H› Earlier words\r\n\r\n{screen}");
    fixture.actor.sessions.get_mut("recipient").unwrap().buffer =
        ScrollbackBuffer::new(8192, drawn.as_bytes());
    tokio::time::sleep(std::time::Duration::from_millis(280)).await;
    fixture.actor.tick_terminal_model_menus().await;
}

async fn view(fixture: &Fixture) -> serde_json::Value {
    let owner = json!({"workspaceId":"workspace","tabId":"tab-recipient","sessionId":"recipient"});
    let view = fixture.actor.handle_terminal_model_get(&owner, false).await;
    view.unwrap()
}

async fn switch(fixture: &mut Fixture, model: &str, effort: &str) {
    let asked = json!({"workspaceId":"workspace","tabId":"tab-recipient","sessionId":"recipient","model":model,"effort":effort});
    let done = fixture.actor.handle_terminal_model_switch(&asked, false);
    done.await.unwrap();
}

#[tokio::test]
async fn codex_takes_model_and_level_in_one_go() {
    let (mut fixture, mut typed) = ready_terminal("codex").await;
    codex_offers(&mut fixture, "gpt-6-luna", "GPT-6-Luna");
    switch(&mut fixture, "gpt-6-luna", "low").await;
    let (open, _) = typed().expect("the menu is opened");
    assert!(String::from_utf8_lossy(&open).contains("/model"));

    look(&mut fixture, LUNA).await;
    assert!(typed().is_none(), "a screen seen once is not confirmed");
    look(&mut fixture, LUNA).await;
    assert_eq!(typed().unwrap().0, b"\r");
    look(&mut fixture, HIGH).await;
    look(&mut fixture, HIGH).await;
    assert_eq!(typed().unwrap().0, b"\r");
    assert_eq!(view(&fixture).await["pending"]["status"], "picking");
    look(&mut fixture, DONE).await;
    look(&mut fixture, DONE).await;
    assert!(typed().is_none(), "nothing is sent to a closed menu");
    let view = view(&fixture).await;
    assert_eq!(view["lastResult"]["status"], "confirmed");
    assert_eq!(view["current"]["model"], "gpt-6-luna");
    assert_eq!(view["current"]["effort"], "low");
}

#[tokio::test]
async fn a_menu_without_the_model_is_closed_and_nothing_changed() {
    let (mut fixture, mut typed) = ready_terminal("codex").await;
    codex_offers(&mut fixture, "gpt-5.2", "GPT-5.2");
    switch(&mut fixture, "gpt-5.2", "low").await;
    let _ = typed().expect("the menu is opened");
    look(&mut fixture, LUNA).await;
    look(&mut fixture, LUNA).await;
    assert!(typed().is_none());
    look(&mut fixture, LUNA).await;
    assert_eq!(typed().unwrap().0, b"\x1b");
    assert!(view(&fixture).await["pending"].is_object());
    look(&mut fixture, "› \r\n\r\n  ? for shortcuts").await;
    let view = view(&fixture).await;
    assert_eq!(view["lastResult"]["status"], "failed");
    assert_eq!(view["lastResult"]["unchanged"], true);
    assert_eq!(view["lastResult"]["reason"], NOT_FOUND);
    assert_eq!(view["current"]["source"], "unknown");
}

#[tokio::test]
async fn a_cancelled_switch_closes_the_menu_first() {
    let (mut fixture, mut typed) = ready_terminal("codex").await;
    codex_offers(&mut fixture, "gpt-6-luna", "GPT-6-Luna");
    switch(&mut fixture, "gpt-6-luna", "low").await;
    let _ = typed().expect("the menu is opened");
    let owner = json!({"workspaceId":"workspace","tabId":"tab-recipient","sessionId":"recipient"});
    let cancelled = fixture.actor.handle_terminal_model_cancel(&owner, false);
    assert_eq!(cancelled.await.unwrap()["cancelled"], true);
    // The menu opens only now.
    look(&mut fixture, LUNA).await;
    assert_eq!(typed().unwrap().0, b"\x1b");
    tokio::time::sleep(std::time::Duration::from_millis(1500)).await;
    look(&mut fixture, DONE).await;
    assert_eq!(view(&fixture).await["lastResult"]["status"], "cancelled");
}
