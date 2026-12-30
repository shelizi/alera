use super::agent_models::{Model, Offered};
use super::bot_worker_dispatch_tests::Fixture;
use super::bot_worker_tracking_tests::{hook, working};
use super::terminal_model_menu_plan::user_switch_steps;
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
async fn devin_returns_disabled_menu_with_reason_and_refuses_switch() {
    let (mut fixture, mut typed) = ready_terminal("devin").await;
    let view = fixture
        .actor
        .handle_terminal_model_get(
            &json!({"workspaceId":"workspace","tabId":"tab-recipient","sessionId":"recipient"}),
            true,
        )
        .await
        .unwrap();
    assert_eq!(view["agentType"], "devin");
    assert_eq!(view["supported"]["model"], false);
    assert_eq!(view["supported"]["effort"], false);
    assert!(view["supported"]["reason"]
        .as_str()
        .unwrap()
        .contains("config.json"));

    let err = fixture
        .actor
        .handle_terminal_model_switch(
            &json!({"workspaceId":"workspace","tabId":"tab-recipient","sessionId":"recipient","model":"opus"}),
            true,
        )
        .await
        .unwrap_err();
    assert!(err.wire_message().contains("config.json"));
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

#[tokio::test]
async fn codex_picker_refuses_blind_enter_on_mismatch_and_sends_esc() {
    let (mut fixture, mut typed) = ready_terminal("codex").await;
    fixture.actor.rooms.models.remember(
        "codex",
        Offered {
            models: vec![Model {
                id: "gpt-5.2".into(),
                name: "GPT-5.2".into(),
                efforts: Some(vec!["medium".into(), "high".into()]),
            }],
            complete: true,
            problem: None,
        },
    );
    let _ = fixture
        .actor
        .handle_terminal_model_switch(
            &json!({"workspaceId":"workspace","tabId":"tab-recipient","sessionId":"recipient","model":"gpt-5.2"}),
            false,
        )
        .await
        .unwrap();
    let (open_bytes, _) = typed().expect("expected /model open command");
    assert!(String::from_utf8_lossy(&open_bytes).contains("/model"));
    let _ = typed();

    // Simulate picker opening without the requested target.
    fixture.actor.sessions.get_mut("recipient").unwrap().buffer = ScrollbackBuffer::new(
        8192,
        b"\x1b[2J\x1b[1;1HSelect model\r\n> gpt-4.1\r\n  o3-mini\r\n",
    );
    // Drive immediately after cooldown.
    tokio::time::sleep(std::time::Duration::from_millis(280)).await;
    fixture.actor.tick_terminal_model_menus().await;
    let (esc_bytes, _) = typed().expect("expected Esc on mismatch, never Enter");
    assert_eq!(esc_bytes, b"\x1b");
    let after = fixture
        .actor
        .handle_terminal_model_get(
            &json!({"workspaceId":"workspace","tabId":"tab-recipient","sessionId":"recipient"}),
            false,
        )
        .await
        .unwrap();
    assert_eq!(after["lastResult"]["status"], "failed");
    assert!(after["lastResult"]["reason"]
        .as_str()
        .unwrap()
        .contains("not found"));
}
