use super::super::room_delivery::UNHEARD_WORKER;
use super::{fresh, hook, id, target, tool};
use crate::terminal_host::server::room_delivery_tests::{page, state};
use alera_core::runtime::{BotAssignmentAccepter, BotAssignmentEvent, BotWakeCause, RoomDelivery};
use chrono::Utc;
use serde_json::json;

fn propose(text: &str) -> serde_json::Value {
    let mut request = target();
    request["text"] = json!(text);
    request
}

async fn agy_ask(fixture: &mut super::Fixture, native: &str) {
    fixture
        .actor
        .handle_agent_hook_event(crate::agent_status::AgentHookEvent {
            terminal_session_id: "recipient".into(),
            workspace_id: "workspace".into(),
            tab_id: "tab-recipient".into(),
            agent_type: "agy".into(),
            event_name: Some("PreToolUse".into()),
            payload: json!({
                "hook_event_name": "PreToolUse",
                "session_id": native,
                "tool_name": "AskUserQuestion",
            }),
        })
        .await;
}

#[tokio::test]
async fn propose_agent_message_queues_for_busy_asking_typing_phone_and_unheard_agents() {
    let native = id();
    let mut fixture = fresh("agy").await;
    fixture.actor.rooms.enabled = true;
    hook(&mut fixture, "agy", &native, "PreInvocation", "").await;
    let session = fixture.actor.sessions.get_mut("recipient").unwrap();
    let instance = session.instance_id();
    let mut typed = session.capture_test_input();

    // Busy agent that does not read while working queues in order.
    let first = tool(&mut fixture, "alera.propose_agent_message", propose("one"))
        .await
        .unwrap();
    let second = tool(&mut fixture, "alera.propose_agent_message", propose("two"))
        .await
        .unwrap();
    let cancel_me = tool(&mut fixture, "alera.propose_agent_message", propose("skip"))
        .await
        .unwrap();
    for receipt in [&first, &second, &cancel_me] {
        assert_eq!(receipt["kind"], "messageQueued", "{receipt}");
        assert_eq!(receipt["deliveryStatus"], "queued", "{receipt}");
        assert!(receipt["reason"].is_string(), "{receipt}");
    }
    assert!(typed().is_none());

    let listed = tool(&mut fixture, "alera.list_sent_messages", json!({}))
        .await
        .unwrap();
    assert_eq!(listed["items"].as_array().unwrap().len(), 3);
    assert_eq!(listed["items"][0]["text"], "one");
    assert_eq!(listed["items"][1]["text"], "two");
    assert_eq!(listed["items"][2]["text"], "skip");

    let cancelled = tool(
        &mut fixture,
        "alera.cancel_sent_message",
        json!({"messageId": cancel_me["messageId"]}),
    )
    .await
    .unwrap();
    assert_eq!(cancelled["cancelled"], true);

    // Asking the user keeps queued messages out of the prompt.
    agy_ask(&mut fixture, &native).await;
    fixture.actor.handle_room_tick(Utc::now()).await;
    assert!(typed().is_none());
    let first_msg = page(&mut fixture).await["messages"][0].clone();
    assert!(first_msg["problem"].as_str().unwrap().contains("question"));

    // Phone draft holds delivery even after the agent finishes.
    hook(&mut fixture, "agy", &native, "Stop", "Done").await;
    let session = fixture.actor.sessions.get_mut("recipient").unwrap();
    session.driver = crate::terminal_host::session::SessionDriver::Mobile {
        client_id: 7,
        device_id: "phone".into(),
        device_name: "Phone".into(),
    };
    fixture
        .actor
        .rooms
        .warm
        .note_input("recipient", b"draft", false);
    fixture.actor.handle_room_tick(Utc::now()).await;
    assert!(typed().is_none());
    let first_msg = page(&mut fixture).await["messages"][0].clone();
    assert!(first_msg["problem"].as_str().unwrap().contains("phone"));

    // Clearing the phone draft delivers "one" once; "two" waits while typing.
    fixture
        .actor
        .rooms
        .warm
        .note_input("recipient", b"\r", false);
    fixture.actor.handle_room_tick(Utc::now()).await;
    let (bytes, _) = typed().unwrap();
    assert!(String::from_utf8(bytes).unwrap().contains("one"));
    assert!(typed().is_none());
    assert_eq!(
        state(&fixture, &first_msg).await,
        Some(RoomDelivery::Sending)
    );

    let first_id = first["messageId"].as_str().unwrap().to_owned();
    fixture
        .actor
        .agent_presence
        .revoke_management_input("recipient");
    fixture
        .actor
        .finish_management_agent_message("recipient", instance, "room", &first_id, None)
        .await;
    fixture.actor.handle_room_tick(Utc::now()).await;
    let (bytes, _) = typed().unwrap();
    assert!(String::from_utf8(bytes).unwrap().contains("two"));
    assert!(typed().is_none());

    // Unheard Terminal after Host takeover queues with UNHEARD_WORKER.
    let mut unheard = fresh("codex").await;
    unheard.actor.rooms.enabled = true;
    let session = unheard.actor.sessions.get_mut("recipient").unwrap();
    session.agent_identity.first_message_start = None;
    session.agent_identity.unheard = true;
    let mut typed = session.capture_test_input();
    let queued = tool(
        &mut unheard,
        "alera.propose_agent_message",
        propose("after"),
    )
    .await
    .unwrap();
    assert_eq!(queued["kind"], "messageQueued", "{queued}");
    assert_eq!(queued["reason"], UNHEARD_WORKER);
    assert!(typed().is_none());
}

#[tokio::test]
async fn accepted_work_and_stopped_silent_agents_queue_safely() {
    let native = id();
    let mut fixture = fresh("agy").await;
    fixture.actor.rooms.enabled = true;
    hook(&mut fixture, "agy", &native, "PreInvocation", "").await;
    let followed = tool(&mut fixture, "alera.follow_agent", target())
        .await
        .unwrap();
    let work_id = followed["assignmentId"].as_str().unwrap().to_owned();
    hook(&mut fixture, "agy", &native, "Stop", "First").await;
    let store = fixture.actor.runtime_store.clone();
    store
        .advance_bot_assignment(
            &work_id,
            BotAssignmentEvent::Accepted {
                by: BotAssignmentAccepter::Bot,
                evidence: "checked".into(),
            },
            Utc::now(),
        )
        .await
        .unwrap();
    agy_ask(&mut fixture, &native).await;
    let session = fixture.actor.sessions.get_mut("recipient").unwrap();
    let mut typed = session.capture_test_input();
    let queued = tool(
        &mut fixture,
        "alera.propose_agent_message",
        propose("Follow-up on accepted"),
    )
    .await
    .unwrap();
    assert_eq!(queued["kind"], "messageQueued", "{queued}");
    assert_eq!(queued["assignmentId"], work_id);
    assert!(typed().is_none());
    hook(&mut fixture, "agy", &native, "PostToolUse", "").await;
    fixture.actor.handle_room_tick(Utc::now()).await;
    // Still busy inside agy, so wait until Stop.
    assert!(typed().is_none());
    hook(&mut fixture, "agy", &native, "Stop", "Ready").await;
    fixture.actor.handle_room_tick(Utc::now()).await;
    let (bytes, _) = typed().unwrap();
    assert!(String::from_utf8(bytes)
        .unwrap()
        .contains("Follow-up on accepted"));

    // A stopped silent agent sitting at a trust prompt must never bypass the gate.
    let mut silent = fresh("agy").await;
    silent.actor.rooms.enabled = true;
    let session = silent.actor.sessions.get_mut("recipient").unwrap();
    session.append_output(include_bytes!("first_message_samples/agy-1.ansi"));
    let mut typed = session.capture_test_input();
    let followed = tool(&mut silent, "alera.follow_agent", target())
        .await
        .unwrap();
    let queued = tool(
        &mut silent,
        "alera.message_worker",
        json!({"assignmentId": followed["assignmentId"], "text": "Do work"}),
    )
    .await
    .unwrap();
    assert_eq!(queued["kind"], "messageQueued", "{queued}");
    assert!(queued["reason"].as_str().unwrap().contains("trust"));
    assert!(typed().is_none());
    // Backdate updated_at past AFTER_INTERRUPT and verify the Stopped bypass still refuses.
    sqlx::query("UPDATE botAssignments SET updatedAt='2020-01-01T00:00:00.000Z' WHERE id=?")
        .bind(followed["assignmentId"].as_str().unwrap())
        .execute(silent.actor.runtime_store.pool())
        .await
        .unwrap();
    silent.actor.handle_room_tick(Utc::now()).await;
    assert!(typed().is_none());
}

#[tokio::test]
async fn close_and_agent_exit_notify_bot_while_restart_preserves_queue() {
    let native = id();
    // 1. Terminal close marks queued as failed and notifies the Bot.
    let mut closed = fresh("agy").await;
    closed.actor.rooms.enabled = true;
    hook(&mut closed, "agy", &native, "PreInvocation", "").await;
    let queued = tool(&mut closed, "alera.propose_agent_message", propose("Wait"))
        .await
        .unwrap();
    let msg_id = queued["messageId"].as_str().unwrap();
    closed
        .actor
        .handle_session_exit("recipient".into(), 1)
        .await;
    let store = closed.actor.runtime_store.clone();
    let msg = store.room_message(msg_id).await.unwrap().unwrap();
    assert_eq!(msg.delivery, Some(RoomDelivery::Failed));
    assert!(msg.problem.as_deref().unwrap().contains("Terminal closed"));
    let wakes = store.queued_bot_wakes().await.unwrap();
    assert!(wakes
        .iter()
        .any(|wake| wake.cause == BotWakeCause::Undelivered
            && wake.message_id.as_deref() == Some(msg_id)));

    // 2. Agent exit (SessionEnd) marks queued as failed and notifies the Bot.
    let mut exited = fresh("claude").await;
    exited.actor.rooms.enabled = true;
    hook(&mut exited, "claude", &native, "PermissionRequest", "").await;
    let queued = tool(&mut exited, "alera.propose_agent_message", propose("Wait"))
        .await
        .unwrap();
    let msg_id = queued["messageId"].as_str().unwrap();
    hook(&mut exited, "claude", &native, "SessionEnd", "").await;
    let store = exited.actor.runtime_store.clone();
    let msg = store.room_message(msg_id).await.unwrap().unwrap();
    assert_eq!(msg.delivery, Some(RoomDelivery::Failed));
    assert!(msg.problem.as_deref().unwrap().contains("Agent ended"));
    let wakes = store.queued_bot_wakes().await.unwrap();
    assert!(wakes
        .iter()
        .any(|wake| wake.cause == BotWakeCause::Undelivered
            && wake.message_id.as_deref() == Some(msg_id)));

    // 3. Host restart keeps queued messages intact and turns sending into uncertain.
    let mut restart = fresh("agy").await;
    restart.actor.rooms.enabled = true;
    hook(&mut restart, "agy", &native, "PreInvocation", "").await;
    let sending = tool(
        &mut restart,
        "alera.propose_agent_message",
        propose("In flight"),
    )
    .await
    .unwrap();
    let queued = tool(&mut restart, "alera.propose_agent_message", propose("Next"))
        .await
        .unwrap();
    let sending_id = sending["messageId"].as_str().unwrap();
    let queued_id = queued["messageId"].as_str().unwrap();
    let store = restart.actor.runtime_store.clone();
    store
        .move_room_message(
            sending_id,
            RoomDelivery::Queued,
            RoomDelivery::Sending,
            None,
        )
        .await
        .unwrap();
    restart.actor.dispose().await;
    // dispose() must not fail queued messages.
    assert_eq!(
        store
            .room_message(queued_id)
            .await
            .unwrap()
            .unwrap()
            .delivery,
        Some(RoomDelivery::Queued)
    );
    store.settle_interrupted_room_messages().await.unwrap();
    assert_eq!(
        store
            .room_message(sending_id)
            .await
            .unwrap()
            .unwrap()
            .delivery,
        Some(RoomDelivery::Uncertain)
    );
    assert_eq!(
        store
            .room_message(queued_id)
            .await
            .unwrap()
            .unwrap()
            .delivery,
        Some(RoomDelivery::Queued)
    );
}

#[tokio::test]
async fn restored_and_resumed_agents_queue_and_deliver_in_order_once() {
    use super::super::room_delivery::OPENING_WORKER;

    let codex_idle = include_bytes!("first_message_samples/codex-3.ansi");
    let grok_idle = include_bytes!("first_message_samples/grok-1.ansi");
    let review = include_bytes!("first_message_samples/codex-1.ansi");
    let trust = include_bytes!("first_message_samples/agy-1.ansi");

    // 1. Resumed Codex/Grok without SessionStart wait while loading, explain exact blockers,
    //    then deliver message 1 once via verified idle screen and hold message 2 until hook report.
    for (agent, idle_bytes) in [("codex", &codex_idle[..]), ("grok", &grok_idle[..])] {
        let native = id();
        let mut fixture = fresh(agent).await;
        fixture.actor.rooms.enabled = true;
        let session = fixture.actor.sessions.get_mut("recipient").unwrap();
        let instance = session.instance_id();
        session.agent_identity.first_message_start = None;
        session.agent_identity.resumed = Some(agent);
        session.agent_identity.unheard = true;
        session.agent_identity.detected = None;
        fixture
            .actor
            .rooms
            .reopened
            .insert("recipient".into(), None);
        let mut typed = session.capture_test_input();

        let first = tool(
            &mut fixture,
            "alera.propose_agent_message",
            propose("first"),
        )
        .await
        .unwrap();
        let second = tool(
            &mut fixture,
            "alera.propose_agent_message",
            propose("second"),
        )
        .await
        .unwrap();
        let first_id = first["messageId"].as_str().unwrap().to_owned();
        let second_id = second["messageId"].as_str().unwrap().to_owned();
        assert_eq!(first["reason"], OPENING_WORKER, "{agent}");
        assert!(typed().is_none(), "{agent}");

        // Exact blockers surface even while reopened / unheard.
        for (bytes, expected_sub) in [
            (&review[..], "review Hooks"),
            (&trust[..], "trust this project"),
            (&b"Sign in to continue"[..], "sign in"),
            (
                &b"Rate limit exceeded\r\n> 1. Upgrade to Pro\r\n2. Switch model"[..],
                "quota menu",
            ),
            (&b"Do you want to proceed?"[..], "confirmation"),
        ] {
            let session = fixture.actor.sessions.get_mut("recipient").unwrap();
            session.buffer = crate::terminal_host::buffer::ScrollbackBuffer::new(65536, &[]);
            session.append_output(bytes);
            session.agent_identity.detected = Some(agent);
            fixture.actor.handle_room_tick(Utc::now()).await;
            let msg = fixture
                .actor
                .runtime_store
                .room_message(&first_id)
                .await
                .unwrap()
                .unwrap();
            assert_eq!(msg.delivery, Some(RoomDelivery::Queued), "{agent}");
            assert!(
                msg.problem.as_deref().unwrap_or("").contains(expected_sub),
                "{agent}: {:?}",
                msg.problem
            );
            assert!(typed().is_none(), "{agent}");
        }

        // Plain shell (detected = None) stays blocked even if idle bytes sit in buffer.
        let session = fixture.actor.sessions.get_mut("recipient").unwrap();
        session.buffer = crate::terminal_host::buffer::ScrollbackBuffer::new(65536, &[]);
        session.append_output(idle_bytes);
        session.agent_identity.detected = None;
        fixture.actor.handle_room_tick(Utc::now()).await;
        assert!(typed().is_none(), "{agent}");

        // Once the real Agent process is detected with an idle composer, message 1 delivers once.
        fixture
            .actor
            .sessions
            .get_mut("recipient")
            .unwrap()
            .agent_identity
            .detected = Some(agent);
        fixture.actor.handle_room_tick(Utc::now()).await;
        let (bytes, _) = typed().expect("first message delivered");
        assert!(
            String::from_utf8(bytes).unwrap().contains("first"),
            "{agent}"
        );
        assert!(typed().is_none(), "{agent}");
        fixture
            .actor
            .agent_presence
            .revoke_management_input("recipient");
        fixture
            .actor
            .finish_management_agent_message("recipient", instance, "room", &first_id, None)
            .await;

        // Message 2 waits until the Agent reports via hook (no duplicate unverified send).
        fixture.actor.handle_room_tick(Utc::now()).await;
        assert!(typed().is_none(), "{agent}");
        let second_msg = fixture
            .actor
            .runtime_store
            .room_message(&second_id)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(second_msg.delivery, Some(RoomDelivery::Queued), "{agent}");
        assert!(
            second_msg
                .problem
                .as_deref()
                .unwrap_or("")
                .contains("already submitted"),
            "{agent}: {:?}",
            second_msg.problem
        );

        // First prompt / stop hook marks the Agent idle again, releasing message 2 in order.
        if agent == "codex" {
            let rollouts = fixture.dir.path().join("sessions/2026/12/30");
            std::fs::create_dir_all(&rollouts).unwrap();
            let rollout = rollouts.join(format!("rollout-2026-12-30T10-00-00-{native}.jsonl"));
            let meta =
                json!({"type":"session_meta","payload":{"id":native,"cwd":fixture.dir.path()}});
            std::fs::write(&rollout, format!("{meta}\n")).unwrap();
            for (name, extra) in [
                ("UserPromptSubmit", json!({"prompt":"first"})),
                ("Stop", json!({"lastAssistantMessage":"Done"})),
            ] {
                let mut payload = extra;
                payload["hook_event_name"] = json!(name);
                payload["session_id"] = json!(native);
                payload["transcript_path"] = json!(rollout);
                payload["cwd"] = json!(fixture.dir.path());
                fixture
                    .actor
                    .handle_agent_hook_event(crate::agent_status::AgentHookEvent {
                        terminal_session_id: "recipient".into(),
                        workspace_id: "workspace".into(),
                        tab_id: "tab-recipient".into(),
                        agent_type: agent.into(),
                        event_name: Some(name.into()),
                        payload,
                    })
                    .await;
            }
        } else {
            hook(&mut fixture, agent, &native, "UserPromptSubmit", "first").await;
            hook(&mut fixture, agent, &native, "Stop", "Done").await;
        }
        fixture.actor.rooms.reopened.remove("recipient");
        fixture.actor.handle_room_tick(Utc::now()).await;
        let (bytes, _) = typed().expect("second message delivered");
        assert!(
            String::from_utf8(bytes).unwrap().contains("second"),
            "{agent}"
        );
        assert!(typed().is_none(), "{agent}");
        let first_msg = fixture
            .actor
            .runtime_store
            .room_message(&first_id)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(first_msg.delivery, Some(RoomDelivery::Answered), "{agent}");
    }

    // 2. Hook-resumable Agents become ready on SessionStart(source=resume) and deliver once in order.
    for (agent, event_name, payload) in [
        ("claude", "SessionStart", json!({"source":"resume"})),
        ("grok", "session_start", json!({"source":"load"})),
        ("vibe", "session_start", json!({"source":"resume"})),
        ("copilot", "SessionStart", json!({"source":"resume"})),
        ("cursor", "sessionStart", json!({"source":"resume"})),
        ("devin", "SessionStart", json!({"source":"resume"})),
        ("amp", "session.start", json!({"source":"resume"})),
        (
            "pi",
            "session_start",
            json!({"source":"resume","inputReady":true}),
        ),
    ] {
        let native = id();
        let mut fixture = fresh(agent).await;
        fixture.actor.rooms.enabled = true;
        fixture
            .actor
            .runtime_store
            .set_metadata(
                "settings.agents.agentStatusHooks",
                &format!(r#"{{"{agent}":true}}"#),
            )
            .await
            .unwrap();
        let session = fixture.actor.sessions.get_mut("recipient").unwrap();
        session.agent_identity.first_message_start = None;
        session.agent_identity.resumed = Some(agent);
        let mut typed = session.capture_test_input();

        let queued = tool(&mut fixture, "alera.propose_agent_message", propose("go"))
            .await
            .unwrap();
        let msg_id = queued["messageId"].as_str().unwrap().to_owned();
        assert!(typed().is_none(), "{agent}");

        let mut payload = payload;
        payload["session_id"] = json!(native);
        fixture
            .actor
            .handle_agent_hook_event(crate::agent_status::AgentHookEvent {
                terminal_session_id: "recipient".into(),
                workspace_id: "workspace".into(),
                tab_id: "tab-recipient".into(),
                agent_type: agent.into(),
                event_name: Some(event_name.into()),
                payload,
            })
            .await;
        assert!(
            fixture.actor.agent_presence.takes_message("recipient"),
            "{agent} should take messages after resume hook"
        );
        // follow_terminal records a silent Agent as Stopped, so room delivery waits AFTER_INTERRUPT (1500ms).
        tokio::time::sleep(std::time::Duration::from_millis(1600)).await;
        fixture.actor.handle_room_tick(Utc::now()).await;
        let (bytes, _) = typed().unwrap_or_else(|| panic!("{agent} should receive queued message"));
        assert!(String::from_utf8(bytes).unwrap().contains("go"), "{agent}");
        assert!(typed().is_none(), "{agent}");
        let msg = fixture
            .actor
            .runtime_store
            .room_message(&msg_id)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(msg.delivery, Some(RoomDelivery::Sending), "{agent}");
    }

    // 3. Agents without resumable SessionStart hooks or verified idle captures fail closed.
    for agent in ["agy", "opencode", "opencode2", "fx"] {
        let native = id();
        let mut fixture = fresh(agent).await;
        fixture.actor.rooms.enabled = true;
        fixture
            .actor
            .runtime_store
            .set_metadata(
                "settings.agents.agentStatusHooks",
                &format!(r#"{{"{agent}":true}}"#),
            )
            .await
            .unwrap();
        let session = fixture.actor.sessions.get_mut("recipient").unwrap();
        session.agent_identity.first_message_start = None;
        session.agent_identity.resumed = Some(agent);
        fixture
            .actor
            .rooms
            .reopened
            .insert("recipient".into(), None);
        let mut typed = session.capture_test_input();
        let queued = tool(&mut fixture, "alera.propose_agent_message", propose("go"))
            .await
            .unwrap();
        assert_eq!(queued["reason"], OPENING_WORKER, "{agent}");
        fixture
            .actor
            .handle_agent_hook_event(crate::agent_status::AgentHookEvent {
                terminal_session_id: "recipient".into(),
                workspace_id: "workspace".into(),
                tab_id: "tab-recipient".into(),
                agent_type: agent.into(),
                event_name: Some("SessionStart".into()),
                payload: json!({"session_id": native, "source": "resume"}),
            })
            .await;
        assert!(
            fixture.actor.agent_presence.get("recipient").is_none(),
            "{agent} must not mark ready from unverified SessionStart"
        );
        fixture.actor.handle_room_tick(Utc::now()).await;
        assert!(typed().is_none(), "{agent} must fail closed");
    }
}

#[tokio::test]
async fn recovered_grok_lists_as_unknown_and_accepts_message_and_terminal_input() {
    let grok_idle = include_bytes!("first_message_samples/grok-1.ansi");
    let mut fixture = fresh("grok").await;
    fixture.actor.rooms.enabled = true;
    let session = fixture.actor.sessions.get_mut("recipient").unwrap();
    session.recovered = true;
    session.agent_identity.unheard = true;
    session.agent_identity.resumed = None;
    session.agent_identity.first_message_start = None;
    session.agent_identity.declared = Some("grok".into());
    session.agent_identity.detected = Some("grok");
    session.append_output(grok_idle);
    let mut typed = session.capture_test_input();

    let agents = tool(&mut fixture, "alera.list_agents", json!({}))
        .await
        .unwrap();
    assert_eq!(agents["items"][0]["agent"], "grok");
    assert_eq!(agents["items"][0]["state"], "unknown");
    let presence = fixture.actor.agent_presence_items();
    assert_eq!(presence[0]["agentType"], "grok");
    assert_eq!(presence[0]["agentState"], "unknown");
    assert_eq!(presence[0]["canSteer"], false);

    // 1. Direct terminal submit succeeds for recovered idle Grok once.
    let mut request = target();
    request["mode"] = json!("submit");
    request["text"] = json!("from terminal");
    let receipt = tool(&mut fixture, "alera.propose_terminal_input", request)
        .await
        .unwrap();
    let (bytes, enter) = typed().unwrap_or_else(|| panic!("{receipt}"));
    assert!(String::from_utf8(bytes).unwrap().contains("from terminal"));
    assert_eq!(enter, b"\r");
    assert!(typed().is_none());

    // 2. Fresh recovered Grok also accepts propose_agent_message directly.
    let mut fixture = fresh("grok").await;
    fixture.actor.rooms.enabled = true;
    let session = fixture.actor.sessions.get_mut("recipient").unwrap();
    session.recovered = true;
    session.agent_identity.unheard = true;
    session.agent_identity.resumed = None;
    session.agent_identity.first_message_start = None;
    session.agent_identity.declared = Some("grok".into());
    session.agent_identity.detected = Some("grok");
    session.append_output(grok_idle);
    let mut typed = session.capture_test_input();
    let receipt = tool(
        &mut fixture,
        "alera.propose_agent_message",
        propose("from message"),
    )
    .await
    .unwrap();
    let (bytes, enter) = typed().unwrap_or_else(|| panic!("{receipt}"));
    assert!(String::from_utf8(bytes).unwrap().contains("from message"));
    assert_eq!(enter, b"\r");
    assert!(typed().is_none());

    // 3. Recovered Grok with declared = None cannot bypass guard via raw terminal input.
    let mut manual = fresh("grok").await;
    manual.actor.rooms.enabled = true;
    let session = manual.actor.sessions.get_mut("recipient").unwrap();
    session.recovered = true;
    session.agent_identity.unheard = true;
    session.agent_identity.declared = None;
    session.agent_identity.detected = Some("grok");
    session.agent_identity.first_message_start = None;
    session.append_output(grok_idle);
    let mut typed = session.capture_test_input();
    let mut request = target();
    request["mode"] = json!("submit");
    request["text"] = json!("raw bypass");
    assert!(tool(&mut manual, "alera.propose_terminal_input", request)
        .await
        .is_err());
    assert!(typed().is_none());
}

#[tokio::test]
async fn recovered_agy_accepts_verified_idle_screen_once_and_refuses_blockers() {
    let agy_idle = include_bytes!("first_message_samples/agy-idle.ansi");
    let agy_trust = include_bytes!("first_message_samples/agy-1.ansi");
    let agy_loading = include_bytes!("first_message_samples/agy-loading.ansi");
    let agy_tos = include_bytes!("first_message_samples/agy-tos.ansi");

    let mut fixture = fresh("agy").await;
    fixture.actor.rooms.enabled = true;
    let session = fixture.actor.sessions.get_mut("recipient").unwrap();
    session.recovered = true;
    session.agent_identity.unheard = true;
    session.agent_identity.resumed = None;
    session.agent_identity.first_message_start = None;
    session.agent_identity.declared = Some("agy".into());
    session.agent_identity.detected = Some("agy");
    let mut typed = session.capture_test_input();

    for (label, raw) in [
        ("trust", &agy_trust[..]),
        ("loading", &agy_loading[..]),
        ("tos", &agy_tos[..]),
    ] {
        let session = fixture.actor.sessions.get_mut("recipient").unwrap();
        session.buffer = crate::terminal_host::buffer::ScrollbackBuffer::new(65536, &[]);
        session.append_output(raw);
        let receipt = tool(&mut fixture, "alera.propose_agent_message", propose("hi"))
            .await
            .unwrap();
        assert_eq!(receipt["kind"], "messageQueued", "{label}: {receipt}");
        assert!(typed().is_none(), "{label}");
        // Clear message before next negative sample so the test stays isolated.
        sqlx::query("DELETE FROM roomMessages")
            .execute(fixture.actor.runtime_store.pool())
            .await
            .unwrap();
    }

    let session = fixture.actor.sessions.get_mut("recipient").unwrap();
    session.buffer = crate::terminal_host::buffer::ScrollbackBuffer::new(65536, &[]);
    session.append_output(agy_idle);
    let receipt = tool(
        &mut fixture,
        "alera.propose_agent_message",
        propose("ship it"),
    )
    .await
    .unwrap();
    let (bytes, enter) = typed().unwrap_or_else(|| panic!("{receipt}"));
    assert!(String::from_utf8(bytes).unwrap().contains("ship it"));
    assert_eq!(enter, b"\r");
    assert!(typed().is_none());
}
