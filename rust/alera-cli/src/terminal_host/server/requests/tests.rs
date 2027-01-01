use super::*;
use crate::terminal_host::agent_profile_capabilities::RUNTIME_HOST_AGENT_PROFILE_LAUNCH_IDEMPOTENCY_CAPABILITY;
use crate::terminal_host::server::mobile_gateway_surface::mobile_request_allowed;

use crate::mobile_access::MOBILE_PROTOCOL_VERSION;
use crate::terminal_host::server::mobile_gateway_surface::MOBILE_HELLO_CAPABILITIES;
use crate::terminal_host::server::mobile_hello_requests::MobileHelloRequest;
use alera_core::runtime::MobileAccessSettings;
use std::net::Ipv4Addr;
use tokio::net::TcpListener;
// Only the hello-capabilities test needs this one, and importing it in the
// parent would leave it unused in every non-test build.
use crate::terminal_host::ai_assist_capabilities::{
    RUNTIME_HOST_AI_ASSIST_SPEECH_MESSAGE_CAPABILITY,
    RUNTIME_HOST_AI_ASSIST_WORKSPACE_IDENTITY_CAPABILITY,
};
use crate::terminal_host::protocol::{
    PROTOCOL_VERSION, RUNTIME_HOST_ACCOUNT_CAPABILITY,
    RUNTIME_HOST_AGENT_PROFILE_PROMPT_LAUNCH_CAPABILITY,
    RUNTIME_HOST_AI_DICTATION_BACKENDS_CAPABILITY, RUNTIME_HOST_AI_DICTATION_MODELS_CAPABILITY,
    RUNTIME_HOST_BINARY_FRAMES_CAPABILITY, RUNTIME_HOST_CLOUD_PUSH_CAPABILITY,
    RUNTIME_HOST_CODEX_RESET_CREDITS_CAPABILITY, RUNTIME_HOST_MOBILE_CLOUD_ENROLLMENT_CAPABILITY,
    RUNTIME_HOST_MOBILE_PROMPT_IMAGE_UPLOAD_CAPABILITY, RUNTIME_HOST_RESTART_CAPABILITY,
    RUNTIME_HOST_TERMINAL_DEFERRED_INPUT_CAPABILITY, RUNTIME_HOST_TERMINAL_DRIVER_CAPABILITY,
    RUNTIME_HOST_TERMINAL_RESTART_CAPABILITY,
};

fn drain_event_names(
    receiver: &mut tokio::sync::mpsc::UnboundedReceiver<crate::terminal_host::client::ClientFrame>,
) -> Vec<String> {
    let mut events = Vec::new();
    while let Ok(frame) = receiver.try_recv() {
        if let Some(value) = frame.as_json() {
            if let Some(event) = value["event"].as_str() {
                events.push(event.to_string());
            }
        }
    }
    events
}

#[tokio::test]
async fn legacy_configure_keeps_crash_reporting_disabled() {
    use crate::terminal_host::server::actor_test_harness::{local_client, test_actor};
    use crate::terminal_host::server::request_route_policy::request_route_policy;

    let dir = tempfile::tempdir().unwrap();
    let (handle, _receiver) = crate::terminal_host::client::ClientHandle::test_channels();
    let mut actor = test_actor(
        &dir,
        std::collections::HashMap::from([(1, local_client(handle))]),
        std::collections::HashMap::new(),
    )
    .await;

    assert_eq!(actor.host_status_payload()["crashReportingEnabled"], false);
    for legacy_flag in [true, false, true] {
        actor
            .handle_authenticated_request(
                1,
                "configure",
                &json!({
                    "emptyShutdownDelaySeconds": 60,
                    "detachedSessionShutdownDelaySeconds": 120,
                    "scrollbackBytes": 1000000,
                    "crashReporting": legacy_flag,
                }),
                request_route_policy("configure"),
            )
            .await
            .unwrap();
        assert_eq!(actor.host_status_payload()["crashReportingEnabled"], false);
        assert_eq!(actor.config.scrollback_bytes, 1000000);
    }
}

#[tokio::test]
async fn soft_shutdown_counts_a_queued_runtime_mutation() {
    let dir = tempfile::tempdir().unwrap();
    let (handle, mut receiver) = crate::terminal_host::client::ClientHandle::test_channels();
    let mut actor = crate::terminal_host::server::actor_test_harness::test_actor(
        &dir,
        std::collections::HashMap::from([(
            1,
            crate::terminal_host::server::actor_test_harness::local_client(handle),
        )]),
        std::collections::HashMap::new(),
    )
    .await;
    let (inbox, mut inbox_receiver) = tokio::sync::mpsc::unbounded_channel();
    actor.inbox = inbox;

    actor
        .handle_line(
            1,
            serde_json::json!({
                "id": 1,
                "type": "tab.remove",
                "payload": {"id": "missing-tab"},
            })
            .to_string(),
        )
        .await;
    assert_eq!(actor.mutation_queue.outstanding(), 1);
    actor
        .handle_line(
            1,
            serde_json::json!({
                "id": 2,
                "type": "host.shutdown",
                "payload": {},
            })
            .to_string(),
        )
        .await;

    let response = receiver.recv().await.unwrap().as_json().unwrap();
    assert_eq!(response["id"], 2);
    assert_eq!(response["ok"], false);
    assert!(!response["error"].as_str().unwrap().is_empty());
    while let Ok(command) = inbox_receiver.try_recv() {
        assert!(!matches!(command, ServerCommand::RequestedShutdown));
    }
}

#[tokio::test]
async fn stale_tab_removal_does_not_depend_on_remote_cleanup() {
    let dir = tempfile::tempdir().unwrap();
    let (handle, mut receiver) = crate::terminal_host::client::ClientHandle::test_channels();
    let mut actor = crate::terminal_host::server::actor_test_harness::test_actor(
        &dir,
        std::collections::HashMap::from([(
            1,
            crate::terminal_host::server::actor_test_harness::local_client(handle),
        )]),
        std::collections::HashMap::new(),
    )
    .await;
    let now = chrono::Utc::now();
    actor
        .runtime_store
        .upsert_workspace_tab(alera_core::runtime::WorkspaceTabRecord {
            id: "stale-tab".to_string(),
            workspace_id: "missing-workspace".to_string(),
            kind: "terminal".to_string(),
            title: "Terminal".to_string(),
            created_at: now,
            updated_at: now,
            payload: serde_json::json!({}),
        })
        .await
        .unwrap();
    let (inbox, mut inbox_receiver) = tokio::sync::mpsc::unbounded_channel();
    actor.inbox = inbox;

    actor
        .handle_line(
            1,
            serde_json::json!({
                "id": 1,
                "type": "tab.remove",
                "payload": {"id": "stale-tab"},
            })
            .to_string(),
        )
        .await;
    // tab.remove now performs an explicit actor-owned, live-PTY/view
    // preflight before the background Store transaction. The FIRST inbox
    // event is PrepareRuntimeMutation, not necessarily MutationFinished.
    // Drive every actor command until its reply; avoid hanging forever if
    // a preflight fails or drops a completion.
    let response = tokio::time::timeout(std::time::Duration::from_secs(10), async {
        loop {
            tokio::select! {
                command = inbox_receiver.recv() => {
                    actor.handle(command.expect("runtime mutation queue is open")).await;
                }
                reply = receiver.recv() => {
                    let frame = reply.expect("client connection remains open").as_json().unwrap();
                    if frame["id"] == 1 {
                        break frame;
                    }
                }
            }
        }
    })
    .await
    .expect("stale tab removal must complete without remote cleanup");

    assert_eq!(response["ok"], true);
    assert!(actor
        .runtime_store
        .find_workspace_tab("stale-tab")
        .await
        .unwrap()
        .is_none());
}

#[tokio::test]
async fn shutdown_response_precedes_disposal_marker() {
    let dir = tempfile::tempdir().unwrap();
    let (handle, mut receiver) = crate::terminal_host::client::ClientHandle::test_channels();
    let mut actor = crate::terminal_host::server::actor_test_harness::test_actor(
        &dir,
        std::collections::HashMap::from([(
            1,
            crate::terminal_host::server::actor_test_harness::local_client(handle),
        )]),
        std::collections::HashMap::new(),
    )
    .await;
    let (inbox, mut inbox_receiver) = tokio::sync::mpsc::unbounded_channel();
    actor.inbox = inbox;

    actor
        .handle_line(
            1,
            serde_json::json!({
                "id": 1,
                "type": "host.shutdown",
                "payload": {},
            })
            .to_string(),
        )
        .await;

    let response = receiver.recv().await.unwrap().as_json().unwrap();
    assert_eq!(response["id"], 1);
    assert_eq!(response["ok"], true);
    let marker = receiver.recv().await.unwrap();
    assert!(matches!(
        marker,
        crate::terminal_host::client::ClientFrame::OrderedControl { frame, .. }
            if matches!(
                *frame,
                crate::terminal_host::client::ClientFrame::ShutdownRuntimeAfterWrite { .. }
            )
    ));
    assert!(inbox_receiver.try_recv().is_err());
}

#[tokio::test]
async fn authenticated_mobile_client_can_request_a_safe_runtime_restart() {
    let dir = tempfile::tempdir().unwrap();
    let (handle, mut receiver) = crate::terminal_host::client::ClientHandle::test_channels();
    let mut actor = crate::terminal_host::server::actor_test_harness::test_actor(
        &dir,
        std::collections::HashMap::from([(
            1,
            crate::terminal_host::server::actor_test_harness::mobile_client(handle, "phone"),
        )]),
        std::collections::HashMap::new(),
    )
    .await;
    let (inbox, mut inbox_receiver) = tokio::sync::mpsc::unbounded_channel();
    actor.inbox = inbox;

    actor
        .handle_line(
            1,
            serde_json::json!({
                "id": 1,
                "type": "host.restart",
                "payload": {"force": false},
            })
            .to_string(),
        )
        .await;

    let response = receiver.recv().await.unwrap().as_json().unwrap();
    assert_eq!(response["id"], 1);
    assert_eq!(response["ok"], true);
    assert_eq!(response["payload"]["restarting"], true);
    let marker = receiver.recv().await.unwrap();
    assert!(matches!(
        marker,
        crate::terminal_host::client::ClientFrame::OrderedControl { frame, .. }
            if matches!(
                *frame,
                crate::terminal_host::client::ClientFrame::RestartRuntimeAfterWrite { .. }
            )
    ));
    assert!(inbox_receiver.try_recv().is_err());
}

#[tokio::test]
async fn mobile_settings_update_failure_preserves_settings_gateway_and_broadcast_order() {
    let blocked_listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
    let blocked_port = blocked_listener.local_addr().unwrap().port();
    let current_probe = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
    let current_port = current_probe.local_addr().unwrap().port();
    drop(current_probe);

    let dir = tempfile::tempdir().unwrap();
    let (handle, mut receiver) = crate::terminal_host::client::ClientHandle::test_channels();
    let mut actor = crate::terminal_host::server::actor_test_harness::test_actor(
        &dir,
        std::collections::HashMap::from([(
            1,
            crate::terminal_host::server::actor_test_harness::local_client(handle),
        )]),
        std::collections::HashMap::new(),
    )
    .await;
    let current = MobileAccessSettings {
        enabled: true,
        bind_host: Ipv4Addr::LOCALHOST.to_string(),
        port: i64::from(current_port),
        ..MobileAccessSettings::default()
    };
    actor
        .apply_mobile_gateway_settings(MobileAccessSettings::default(), current.clone())
        .await
        .unwrap();
    drain_event_names(&mut receiver);

    actor
        .handle_request(
            1,
            "mobile.settings.update",
            &serde_json::json!({"port": blocked_port}),
        )
        .await
        .expect_err("blocked port should reject the settings update");

    let saved_after_failure = actor.runtime_store.mobile_access_settings().await.unwrap();
    assert_eq!(saved_after_failure.enabled, current.enabled);
    assert_eq!(
        saved_after_failure.remote_access_enabled,
        current.remote_access_enabled
    );
    assert_eq!(saved_after_failure.bind_host, current.bind_host);
    assert_eq!(saved_after_failure.port, current.port);
    assert_eq!(saved_after_failure.endpoint_mode, current.endpoint_mode);
    assert_eq!(
        saved_after_failure.netbird_endpoint,
        current.netbird_endpoint
    );
    assert_eq!(
        saved_after_failure.server_public_key_b64,
        current.server_public_key_b64
    );
    assert!(actor.mobile_gateway.is_some());
    assert!(!drain_event_names(&mut receiver)
        .iter()
        .any(|event| event == "mobileSettingsChanged"));

    drop(blocked_listener);
    let updated = actor
        .handle_request(
            1,
            "mobile.settings.update",
            &serde_json::json!({"port": blocked_port}),
        )
        .await
        .unwrap();
    assert_eq!(updated["port"], i64::from(blocked_port));
    assert!(drain_event_names(&mut receiver)
        .iter()
        .any(|event| event == "mobileSettingsChanged"));
    actor.dispose().await;
}

#[tokio::test]
async fn pairing_create_restarts_unchanged_gateway_only_when_missing() {
    let probe = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
    let port = probe.local_addr().unwrap().port();
    drop(probe);

    let dir = tempfile::tempdir().unwrap();
    let (handle, mut receiver) = crate::terminal_host::client::ClientHandle::test_channels();
    let mut actor = crate::terminal_host::server::actor_test_harness::test_actor(
        &dir,
        std::collections::HashMap::from([(
            1,
            crate::terminal_host::server::actor_test_harness::local_client(handle),
        )]),
        std::collections::HashMap::new(),
    )
    .await;
    let settings = MobileAccessSettings {
        enabled: true,
        bind_host: Ipv4Addr::LOCALHOST.to_string(),
        port: i64::from(port),
        ..MobileAccessSettings::default()
    };
    actor
        .runtime_store
        .set_mobile_access_settings(settings)
        .await
        .unwrap();
    let payload = serde_json::json!({
        "endpoint": format!("ws://127.0.0.1:{port}"),
        "deviceName": "Phone",
    });

    let first = actor
        .handle_request(1, "mobile.pairing.create", &payload)
        .await
        .unwrap();
    assert!(first["pairingId"].as_str().is_some());
    assert!(actor.mobile_gateway.is_some());
    let first_events = drain_event_names(&mut receiver);
    assert!(first_events
        .iter()
        .any(|event| event == "mobileGatewayChanged"));
    assert!(first_events
        .iter()
        .any(|event| event == "mobilePairingsChanged"));

    let second = actor
        .handle_request(1, "mobile.pairing.create", &payload)
        .await
        .unwrap();
    assert!(second["pairingId"].as_str().is_some());
    assert!(actor.mobile_gateway.is_some());
    let second_events = drain_event_names(&mut receiver);
    assert!(!second_events
        .iter()
        .any(|event| event == "mobileGatewayChanged"));
    assert!(second_events
        .iter()
        .any(|event| event == "mobilePairingsChanged"));
    actor.dispose().await;
}

#[tokio::test]
async fn pairing_offer_failure_keeps_selected_settings_and_skips_pairing_broadcast() {
    let probe = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
    let port = probe.local_addr().unwrap().port();
    drop(probe);

    let dir = tempfile::tempdir().unwrap();
    let (handle, mut receiver) = crate::terminal_host::client::ClientHandle::test_channels();
    let mut actor = crate::terminal_host::server::actor_test_harness::test_actor(
        &dir,
        std::collections::HashMap::from([(
            1,
            crate::terminal_host::server::actor_test_harness::local_client(handle),
        )]),
        std::collections::HashMap::new(),
    )
    .await;
    sqlx::query(
        "CREATE TRIGGER fail_mobile_pairing_offer_insert \
         BEFORE INSERT ON mobilePairingOffers \
         BEGIN SELECT RAISE(ABORT, 'blocked pairing insert'); END",
    )
    .execute(actor.runtime_store.pool())
    .await
    .unwrap();

    actor
        .handle_request(
            1,
            "mobile.pairing.create",
            &serde_json::json!({
                "endpoint": format!("ws://127.0.0.1:{port}"),
                "deviceName": "Phone",
            }),
        )
        .await
        .expect_err("pairing offer persistence should fail");

    let saved = actor.runtime_store.mobile_access_settings().await.unwrap();
    assert!(saved.enabled);
    assert_eq!(saved.port, i64::from(port));
    assert!(actor.mobile_gateway.is_some());
    let events = drain_event_names(&mut receiver);
    assert!(events.iter().any(|event| event == "mobileGatewayChanged"));
    assert!(!events.iter().any(|event| event == "mobilePairingsChanged"));
    actor.dispose().await;
}

#[test]
fn mobile_allowlist_includes_workspace_mutations() {
    assert!(mobile_request_allowed("workspace.setPinned"));
    assert!(mobile_request_allowed("workspace.createManaged"));
    assert!(mobile_request_allowed("workspace.storageImpact"));
    assert!(mobile_request_allowed("workspace.removeManaged"));
    assert!(mobile_request_allowed("workspaceRelation.link"));
    assert!(mobile_request_allowed("workspaceRelation.unlink"));
    assert!(mobile_request_allowed("tab.remove"));
    assert!(mobile_request_allowed("tab.rename"));
    assert!(mobile_request_allowed("tab.useAutomaticTitle"));
    assert!(mobile_request_allowed("mobile.runtimeSettings.get"));
    assert!(mobile_request_allowed("mobile.runtimeSettings.update"));
    assert!(mobile_request_allowed("agentQuota.snapshot"));
    assert!(mobile_request_allowed("agentQuota.history"));
    assert!(!mobile_request_allowed("agentQuota.restoreForecast"));
    assert!(mobile_request_allowed("agentUsage.snapshot"));
    assert!(mobile_request_allowed("agentQuota.fetchClaudeTui"));
    assert!(mobile_request_allowed("agentQuota.consumeCodexResetCredit"));
    assert!(mobile_request_allowed("cliRegistration.status"));
    assert!(mobile_request_allowed("cliRegistration.install"));
    assert!(mobile_request_allowed("agentSkill.install"));
    assert!(mobile_request_allowed("terminal.restart"));
    assert!(mobile_request_allowed("host.restart"));
    assert!(mobile_request_allowed("mobile.cloudEnrollment.create"));
    assert!(mobile_request_allowed("mobile.cloudSubscriptions.refresh"));
    assert!(mobile_request_allowed("agentProfile.list"));
    assert!(mobile_request_allowed("agentProfile.launch"));
    assert!(mobile_request_allowed("agentProfile.launchIdempotent"));
    assert!(mobile_request_allowed("mobile.agentTerminal.catalog"));
    assert!(mobile_request_allowed("mobile.agentTerminal.open"));
    assert!(mobile_request_allowed("mobile.agentTerminal.receipt"));
    assert!(!mobile_request_allowed("desktopAgentExecutables.publish"));
    assert!(mobile_request_allowed("aiText.workspaceIdentity.generate"));
    assert!(mobile_request_allowed("aiText.cancel"));
    assert!(mobile_request_allowed("mobile.promptImage.start"));
    assert!(mobile_request_allowed("mobile.promptImage.chunk"));
    assert!(mobile_request_allowed("mobile.promptImage.complete"));
    assert!(mobile_request_allowed("mobile.promptImage.cancel"));
}

#[tokio::test]
async fn prompt_file_typed_route_keeps_inline_dispatch() {
    let dir = tempfile::tempdir().unwrap();
    let (handle, _receiver) = crate::terminal_host::client::ClientHandle::test_channels();
    let mut actor = crate::terminal_host::server::actor_test_harness::test_actor(
        &dir,
        std::collections::HashMap::from([(
            1,
            crate::terminal_host::server::actor_test_harness::local_client(handle),
        )]),
        std::collections::HashMap::new(),
    )
    .await;

    let started = actor
        .handle_request(
            1,
            "mobile.promptFile.start",
            &serde_json::json!({"name": "inline.txt", "sizeBytes": 1}),
        )
        .await
        .unwrap();
    let upload_id = started["uploadId"].as_str().unwrap().to_string();
    let cancelled = actor
        .handle_request(
            1,
            "mobile.promptFile.cancel",
            &serde_json::json!({"uploadId": upload_id}),
        )
        .await
        .unwrap();
    assert_eq!(cancelled, serde_json::json!({}));
}

#[tokio::test]
async fn workspace_file_typed_route_keeps_deferred_only_dispatch() {
    let dir = tempfile::tempdir().unwrap();
    let (handle, _receiver) = crate::terminal_host::client::ClientHandle::test_channels();
    let mut actor = crate::terminal_host::server::actor_test_harness::test_actor(
        &dir,
        std::collections::HashMap::from([(
            1,
            crate::terminal_host::server::actor_test_harness::local_client(handle),
        )]),
        std::collections::HashMap::new(),
    )
    .await;

    let error = actor
        .handle_request(
            1,
            "mobile.workspaceFile.read",
            &serde_json::json!({
                "workspaceId": "missing",
                "relativePath": "README.md",
            }),
        )
        .await
        .unwrap_err();
    assert_eq!(
        error.wire_message(),
        "Unknown terminal host request: mobile.workspaceFile.read"
    );
}

#[test]
fn mobile_allowlist_still_excludes_raw_and_admin_mutations() {
    assert!(!mobile_request_allowed("workspace.upsert"));
    assert!(!mobile_request_allowed("workspace.remove"));
    assert!(!mobile_request_allowed("tab.upsert"));
    assert!(!mobile_request_allowed("tab.removeForWorkspace"));
    assert!(!mobile_request_allowed("project.upsert"));
    assert!(!mobile_request_allowed("sshTarget.upsert"));
    assert!(!mobile_request_allowed("mobile.settings.update"));
    assert!(!mobile_request_allowed("mobile.device.revoke"));
    assert!(!mobile_request_allowed("mobile.device.delete"));
    assert!(!mobile_request_allowed("mobile.device.rename"));
    assert!(!mobile_request_allowed("runtimeMetadata.set"));
    assert!(!mobile_request_allowed("browser.capabilities"));
    assert!(!mobile_request_allowed("browser.tabs.open"));
    assert!(!mobile_request_allowed("browser.driver.register"));
    assert!(!mobile_request_allowed("codex.tab.create"));
    assert!(!mobile_request_allowed("codex.thread.open"));
    assert!(!mobile_request_allowed("codex.thread.list"));
    assert!(!mobile_request_allowed("codex.turn.start"));
    assert!(!mobile_request_allowed("codex.response"));
    assert!(!mobile_request_allowed("account.status"));
    assert!(!mobile_request_allowed("account.signIn.start"));
    assert!(!mobile_request_allowed("account.signOut"));
    assert!(!mobile_request_allowed("terminal.pulse.status"));
    assert!(!mobile_request_allowed("terminal.pulse.configure"));
}

#[test]
fn mobile_allowlist_includes_high_level_project_management() {
    for request in [
        "hostDirectory.roots",
        "hostDirectory.list",
        "project.register",
        "project.rename",
        "project.remove.preview",
        "project.remove",
        "project.clone.start",
        "project.clone.list",
        "project.clone.cancel",
        "projectConfig.effective",
        "projectConfig.upsert",
        "projectConfig.remove",
    ] {
        assert!(
            mobile_request_allowed(request),
            "{request} should be allowed"
        );
    }
}

#[test]
fn terminal_read_cursor_advances_across_trimmed_scrollback() {
    assert_eq!(terminal_read_window(0, 4, None, 4), (0, 0, 4));
    assert_eq!(terminal_read_window(2, 6, Some(4), 4), (4, 4, 6));
    assert_eq!(terminal_read_window(8, 12, Some(4), 4), (4, 8, 12));
}

#[test]
fn terminal_text_pages_do_not_split_valid_utf8_scalars() {
    let bytes = "aé🙂z".as_bytes();
    let mut cursor = 0;
    let mut text = String::new();
    while cursor < bytes.len() as u64 {
        let (_, start, next) = terminal_read_window(0, bytes.len() as u64, Some(cursor), 1);
        let (start, next) = align_terminal_text_window(bytes, 0, start, next);
        assert!(next > cursor);
        text.push_str(std::str::from_utf8(&bytes[start as usize..next as usize]).unwrap());
        cursor = next;
    }
    assert_eq!(text, "aé🙂z");
    assert!(!text.contains('\u{fffd}'));
}

#[test]
fn terminal_text_window_skips_an_explicit_cursor_inside_a_scalar() {
    let bytes = "aéz".as_bytes();
    assert_eq!(align_terminal_text_window(bytes, 0, 2, 3), (3, 3));
    assert_eq!(align_terminal_text_window(&[0x80, b'a'], 0, 0, 1), (0, 1));
}

#[test]
fn bounded_terminal_pages_match_legacy_alignment_for_wrapped_binary_history() {
    use crate::terminal_host::buffer::ScrollbackBuffer;
    let mut random = 0x1234_5678_u32;
    let mut data = Vec::new();
    for i in 0..320 {
        random ^= random << 13;
        random ^= random >> 17;
        random ^= random << 5;
        data.push(random as u8);
        if i % 17 == 0 {
            data.extend_from_slice("a\u{00e9}\u{4e2d}\u{1f600}z".as_bytes());
        }
        if i % 31 == 0 {
            data.extend_from_slice(&[0xf0, 0xc2, 0xc2, 0x80, 0x80, 0xff]);
        }
    }
    data.extend_from_slice(&[0xf0, 0x9f]);
    // Force a physical ring wrap at different offsets, including inside
    // valid scalars. The logical stream is the same in every case.
    for wrapped in [0, 1, 2, 3, 7, 79, data.len() - 1] {
        let mut seed = vec![b'x'; wrapped];
        seed.extend_from_slice(&data[..data.len() - wrapped]);
        let mut buffer = ScrollbackBuffer::new(data.len(), &seed);
        buffer.append(&data[data.len() - wrapped..]);
        assert_eq!(buffer.to_bytes(), data);
        let base = 12_345;
        for start in 0..=data.len() {
            for limit in [0, 1, 2, 3, 4, 7, 19, 63, data.len()] {
                let end = (start + limit).min(data.len());
                let (old_start, old_end) =
                    align_terminal_text_window(&data, base, base + start as u64, base + end as u64);
                let (page, actual_start, actual_end) =
                    read_terminal_text_page(&buffer, base, base + start as u64, base + end as u64);
                assert_eq!((actual_start, actual_end), (old_start, old_end));
                assert_eq!(
                    page,
                    data[(old_start - base) as usize..(old_end - base) as usize]
                );
            }
        }
    }
}

#[test]
fn bounded_terminal_page_extends_only_unsettled_malformed_suffix() {
    use crate::terminal_host::buffer::ScrollbackBuffer;
    let mut data = b"prefix".to_vec();
    data.extend(std::iter::repeat_n(0xc2, 8192));
    data.extend_from_slice(b"z");
    let buffer = ScrollbackBuffer::new(data.len(), &data);
    let (page, start, next) = read_terminal_text_page(&buffer, 0, 0, 7);
    assert_eq!((start, next), (0, data.len() as u64));
    assert_eq!(page, data);
}

#[test]
fn mobile_hello_advertises_deferred_terminal_input() {
    // Without this the phone feature-detects a host that cannot split a prompt
    // from its Enter, falls back to one write, and agent TUIs read the trailing
    // CR inside the burst as a literal newline instead of a submit.
    assert!(MOBILE_HELLO_CAPABILITIES.contains(&RUNTIME_HOST_TERMINAL_DEFERRED_INPUT_CAPABILITY));
    assert!(MOBILE_HELLO_CAPABILITIES.contains(&RUNTIME_HOST_BINARY_FRAMES_CAPABILITY));
    assert!(MOBILE_HELLO_CAPABILITIES.contains(&RUNTIME_HOST_TERMINAL_DRIVER_CAPABILITY));
    assert!(MOBILE_HELLO_CAPABILITIES.contains(&RUNTIME_HOST_TERMINAL_RESTART_CAPABILITY));
    assert!(MOBILE_HELLO_CAPABILITIES.contains(&RUNTIME_HOST_RESTART_CAPABILITY));
    assert!(MOBILE_HELLO_CAPABILITIES.contains(&RUNTIME_HOST_MOBILE_CLOUD_ENROLLMENT_CAPABILITY));
    assert!(MOBILE_HELLO_CAPABILITIES.contains(&RUNTIME_HOST_MOBILE_PROMPT_IMAGE_UPLOAD_CAPABILITY));
    assert!(MOBILE_HELLO_CAPABILITIES.contains(&RUNTIME_HOST_AI_DICTATION_MODELS_CAPABILITY));
    assert!(MOBILE_HELLO_CAPABILITIES.contains(&RUNTIME_HOST_AI_DICTATION_BACKENDS_CAPABILITY));
    assert!(mobile_request_allowed("mobile.aiDictation.capabilities"));
}

#[test]
fn mobile_hello_accepts_an_additive_cloud_device_id() {
    let hello: MobileHelloRequest = serde_json::from_value(serde_json::json!({
        "protocolVersion": MOBILE_PROTOCOL_VERSION,
        "deviceId": "pairing-device",
        "deviceToken": "pairing-token",
        "cloudDeviceId": "installation-device",
    }))
    .unwrap();
    assert_eq!(
        hello.cloud_device_id.as_deref(),
        Some("installation-device")
    );

    let legacy: MobileHelloRequest = serde_json::from_value(serde_json::json!({
        "protocolVersion": MOBILE_PROTOCOL_VERSION,
        "deviceId": "pairing-device",
        "deviceToken": "pairing-token",
    }))
    .unwrap();
    assert_eq!(legacy.cloud_device_id, None);
}

#[test]
fn account_and_push_capabilities_are_additive_and_not_mobile_admin_verbs() {
    assert_eq!(PROTOCOL_VERSION, 4);
    assert_eq!(RUNTIME_HOST_ACCOUNT_CAPABILITY, "aleraAccountV1");
    assert_eq!(
        RUNTIME_HOST_CLOUD_PUSH_CAPABILITY,
        "cloudPushNotificationsV1"
    );
    assert!(MOBILE_HELLO_CAPABILITIES.contains(&RUNTIME_HOST_MOBILE_CLOUD_ENROLLMENT_CAPABILITY));
    assert!(!MOBILE_HELLO_CAPABILITIES.contains(&RUNTIME_HOST_ACCOUNT_CAPABILITY));
    assert!(MOBILE_HELLO_CAPABILITIES.contains(&RUNTIME_HOST_CODEX_RESET_CREDITS_CAPABILITY));
    assert!(
        MOBILE_HELLO_CAPABILITIES.contains(&RUNTIME_HOST_AI_ASSIST_WORKSPACE_IDENTITY_CAPABILITY)
    );
    assert!(MOBILE_HELLO_CAPABILITIES.contains(&RUNTIME_HOST_AI_ASSIST_SPEECH_MESSAGE_CAPABILITY));
    assert!(
        MOBILE_HELLO_CAPABILITIES.contains(&RUNTIME_HOST_AGENT_PROFILE_PROMPT_LAUNCH_CAPABILITY)
    );
    assert!(MOBILE_HELLO_CAPABILITIES
        .contains(&RUNTIME_HOST_AGENT_PROFILE_LAUNCH_IDEMPOTENCY_CAPABILITY));
    assert!(MOBILE_HELLO_CAPABILITIES.contains(&crate::terminal_host::agent_profile_capabilities::RUNTIME_HOST_MOBILE_AGENT_TERMINAL_CAPABILITY));
}

#[test]
fn soft_shutdown_busy_message_includes_agents() {
    assert_eq!(host_shutdown_busy_message(0, 0, 0, false), None);
    assert_eq!(
        host_shutdown_busy_message(2, 1, 0, false).as_deref(),
        Some(
            "Runtime host has 2 active agent(s), 1 active terminal session(s), 0 active background job(s), and 0 active push subscription(s). Retry with --force to stop it."
        )
    );
    assert_eq!(
        host_shutdown_busy_message(1, 0, 0, false).as_deref(),
        Some(
            "Runtime host has 1 active agent(s), 0 active terminal session(s), 0 active background job(s), and 0 active push subscription(s). Retry with --force to stop it."
        )
    );
    assert!(host_shutdown_busy_message(0, 0, 0, true)
        .unwrap()
        .contains("1 active push subscription"));
}

#[tokio::test]
async fn a_preview_tab_is_kept_only_with_something_a_browser_may_open() {
    use crate::terminal_host::server::actor_test_harness::{local_client, test_actor};

    let dir = tempfile::tempdir().unwrap();
    let (handle, mut receiver) = crate::terminal_host::client::ClientHandle::test_channels();
    let mut actor = test_actor(
        &dir,
        std::collections::HashMap::from([(1, local_client(handle))]),
        std::collections::HashMap::new(),
    )
    .await;
    let cases = [
        (
            serde_json::json!({"source":"file","value":"a/b.html"}),
            true,
        ),
        (
            serde_json::json!({"source":"url","value":"http://localhost:3000/","pinned":true}),
            true,
        ),
        (
            serde_json::json!({"source":"file","value":"../b.html"}),
            false,
        ),
        (
            serde_json::json!({"source":"url","value":"file:///b.html"}),
            false,
        ),
        (serde_json::json!({}), false),
    ];
    for (id, (payload, kept)) in cases.into_iter().enumerate() {
        let tab_id = format!("preview-{id}");
        let now = chrono::Utc::now();
        let tab = alera_core::runtime::WorkspaceTabRecord {
            id: tab_id.clone(),
            workspace_id: "workspace".into(),
            kind: "webPreview".into(),
            title: "Preview".into(),
            created_at: now,
            updated_at: now,
            payload: payload.clone(),
        };
        let line = serde_json::json!({"id":id,"type":"tab.upsert","payload":tab});
        actor.handle_line(1, line.to_string()).await;
        let reply = loop {
            let frame = receiver.recv().await.unwrap().as_json().unwrap();
            if frame["id"] == id {
                break frame;
            }
        };
        assert_eq!(reply["ok"], kept, "{payload}: {reply}");
        let stored = actor.runtime_store.find_workspace_tab(&tab_id).await;
        assert_eq!(
            stored.unwrap().map(|tab| tab.payload),
            kept.then_some(payload)
        );
    }
}
