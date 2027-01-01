use super::*;
use crate::terminal_host::remote_mcp_executor::tests::{fixture_host, fixture_keys, signed_call};
use ed25519_dalek::SigningKey;
use uuid::Uuid;

fn decode(frame: Vec<u8>) -> Value {
    let (id, payload) = relay_wire::unwrap(&frame).unwrap();
    assert_eq!(id, MCP_CLIENT_ID);
    serde_json::from_slice(payload).unwrap()
}
fn call(key: &SigningKey, id: &str, tool: &str, timeout_ms: u64) -> Vec<u8> {
    serde_json::to_vec(&json!({
        "type":"mcp.call", "id":id, "grant":signed_call(key,id,"fixture-runtime",tool,"read"),
        "tool":tool, "arguments":{}, "timeoutMs":timeout_ms
    }))
    .unwrap()
}
fn cancel(id: &str) -> Vec<u8> {
    serde_json::to_vec(&json!({"type":"mcp.cancel","id":id})).unwrap()
}
fn link(config: Option<McpRelayConfig>, verifier: GrantVerifier) -> McpLink {
    McpLink::new(
        config,
        "fixture-account".into(),
        "fixture-runtime".into(),
        verifier,
    )
}
async fn answer(link: &mut McpLink) -> Value {
    decode(
        tokio::time::timeout(Duration::from_secs(5), link.next_result())
            .await
            .unwrap()
            .unwrap()
            .unwrap(),
    )
}

#[tokio::test]
async fn relay_mcp_disabled_invalid_and_oversized_frames_are_bounded() {
    let key = SigningKey::from_bytes(&[18; 32]);
    let (verifier, server) = fixture_keys(&key).await;
    let mut link = link(None, verifier);
    let id = Uuid::new_v4().to_string();
    assert_eq!(
        decode(
            link.handle_frame(&call(&key, &id, "list_projects", 15000))
                .unwrap()
                .unwrap()
        )["error"]["code"],
        "access_denied"
    );
    let bad = serde_json::to_vec(&json!({"type":"mcp.call","id":id,"grant":7})).unwrap();
    let reply = decode(link.handle_frame(&bad).unwrap().unwrap());
    assert_eq!(reply["id"], id);
    assert_eq!(reply["error"]["code"], "invalid_call");
    assert!(link.handle_frame(&vec![0; MAX_CALL_BYTES + 1]).is_err());
    assert!(link.handle_frame(&cancel("unknown")).unwrap().is_none());
    assert!(!link.has_pending());
    server.abort();
}

#[tokio::test]
async fn relay_mcp_queue_is_bounded_and_duplicates_do_not_replace_original() {
    let key = SigningKey::from_bytes(&[18; 32]);
    let (verifier, server) = fixture_keys(&key).await;
    let root = tempfile::tempdir().unwrap();
    let (_set, access) = watch::channel(McpAccess::Read);
    let mut link = link(
        Some(McpRelayConfig {
            runtime_dir: root.path().to_owned(),
            access,
            external: None,
        }),
        verifier,
    );
    let ids: Vec<_> = (0..MAX_IN_FLIGHT)
        .map(|_| Uuid::new_v4().to_string())
        .collect();
    for id in &ids {
        assert!(link
            .handle_frame(&call(&key, id, "list_projects", 15000))
            .unwrap()
            .is_none());
    }
    assert!(link
        .handle_frame(&call(&key, &ids[0], "list_agent_profiles", 15000))
        .unwrap()
        .is_none());
    let busy = Uuid::new_v4().to_string();
    assert_eq!(
        decode(
            link.handle_frame(&call(&key, &busy, "list_projects", 15000))
                .unwrap()
                .unwrap()
        )["error"]["code"],
        "runtime_busy"
    );
    // Cancellation before the futures are first polled must never start RPC.
    for id in &ids {
        assert!(link.handle_frame(&cancel(id)).unwrap().is_none());
    }
    let mut completed = Vec::new();
    for _ in &ids {
        let reply = answer(&mut link).await;
        assert_eq!(reply["error"]["code"], "cancelled");
        completed.push(reply["id"].as_str().unwrap().to_owned());
    }
    completed.sort();
    let mut expected = ids;
    expected.sort();
    assert_eq!(completed, expected);
    assert!(!link.has_pending());
    assert!(!root.path().join("runtime-host.json").exists());
    server.abort();
}

#[tokio::test]
async fn relay_mcp_cancel_and_disconnect_close_live_rpc_and_reconnect_rejects_replay() {
    let key = SigningKey::from_bytes(&[19; 32]);
    let (verifier, jwks) = fixture_keys(&key).await;
    let root = tempfile::tempdir().unwrap();
    let (mut requests, _release, mut closed, host) = fixture_host(root.path()).await;
    let (_set, access) = watch::channel(McpAccess::Read);
    let config = McpRelayConfig {
        runtime_dir: root.path().to_owned(),
        access,
        external: None,
    };
    let mut mcp = link(Some(config.clone()), verifier.clone());

    let id = Uuid::new_v4().to_string();
    let bytes = call(&key, &id, "list_agent_profiles", 15000);
    assert!(mcp.handle_frame(&bytes).unwrap().is_none());
    let response = answer(&mut mcp).await;
    assert_eq!(requests.recv().await.unwrap()["type"], "agentProfile.list");
    assert_eq!(
        response["result"]["structuredContent"]["items"][0]["id"],
        "profile"
    );
    assert!(!response.to_string().contains("SECRET"));

    // Poll a real read until the test Host receives it, then cancel.
    let id = Uuid::new_v4().to_string();
    let bytes = call(&key, &id, "list_projects", 15000);
    mcp.handle_frame(&bytes).unwrap();
    {
        let read = mcp.next_result();
        tokio::pin!(read);
        tokio::select! {
            value = &mut read => panic!("read completed early: {value:?}"),
            request = requests.recv() => assert_eq!(request.unwrap()["type"],"project.list"),
            _ = tokio::time::sleep(Duration::from_secs(5)) => panic!("read did not reach Host"),
        }
    }
    mcp.handle_frame(&cancel(&id)).unwrap();
    assert_eq!(answer(&mut mcp).await["error"]["code"], "cancelled");
    assert!(tokio::time::timeout(Duration::from_secs(5), closed.recv())
        .await
        .unwrap()
        .is_some());

    let id = Uuid::new_v4().to_string();
    let bytes = call(&key, &id, "list_projects", 15000);
    mcp.handle_frame(&bytes).unwrap();
    {
        let read = mcp.next_result();
        tokio::pin!(read);
        tokio::select! {
            value = &mut read => panic!("read completed early: {value:?}"),
            request = requests.recv() => assert_eq!(request.unwrap()["type"],"project.list"),
            _ = tokio::time::sleep(Duration::from_secs(5)) => panic!("read did not reach Host"),
        }
    }
    drop(mcp); // Same lifetime as the relay WebSocket.
    assert!(tokio::time::timeout(Duration::from_secs(5), closed.recv())
        .await
        .unwrap()
        .is_some());
    let mut mcp = link(Some(config), verifier);
    mcp.handle_frame(&bytes).unwrap();
    assert_eq!(
        answer(&mut mcp).await["error"]["code"],
        "call_grant_invalid"
    );
    assert!(requests.try_recv().is_err());
    host.abort();
    jwks.abort();
}

#[tokio::test]
async fn relay_mcp_deadline_and_policy_change_apply_before_execution() {
    let key = SigningKey::from_bytes(&[20; 32]);
    let (verifier, jwks) = fixture_keys(&key).await;
    let root = tempfile::tempdir().unwrap();
    let (mut requests, _release, _closed, host) = fixture_host(root.path()).await;
    let (set, access) = watch::channel(McpAccess::Read);
    let mut mcp = link(
        Some(McpRelayConfig {
            runtime_dir: root.path().to_owned(),
            access,
            external: None,
        }),
        verifier,
    );
    let id = Uuid::new_v4().to_string();
    mcp.handle_frame(&call(&key, &id, "list_projects", 1))
        .unwrap();
    tokio::time::sleep(Duration::from_millis(20)).await;
    assert_eq!(answer(&mut mcp).await["error"]["code"], "timeout");
    let id = Uuid::new_v4().to_string();
    mcp.handle_frame(&call(&key, &id, "list_projects", 15000))
        .unwrap();
    set.send(McpAccess::Off).unwrap();
    set.send(McpAccess::Read).unwrap();
    assert_eq!(answer(&mut mcp).await["error"]["code"], "access_denied");
    assert!(requests.try_recv().is_err());
    host.abort();
    jwks.abort();
}

#[test]
fn relay_mcp_result_encoding_respects_frame_limit() {
    let value = json!({"text":"x".repeat(MAX_RESULT_FRAME_BYTES)});
    let frame = result_frame("large", Ok(value)).unwrap();
    assert!(frame.len() <= MAX_RESULT_FRAME_BYTES);
    assert_eq!(decode(frame)["error"]["code"], "result_too_large");
}
