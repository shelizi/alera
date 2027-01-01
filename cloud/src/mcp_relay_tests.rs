use super::*;
use crate::{
    api_models::ClientKind,
    auth::{McpCallGrantInput, RelayGrantInput},
    signing::LocalEd25519Signer,
};
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};

fn service() -> TokenService {
    TokenService::new(
        Arc::new(
            LocalEd25519Signer::from_seed_b64url(
                "fixture".into(),
                &URL_SAFE_NO_PAD.encode([9_u8; 32]),
            )
            .unwrap(),
        ),
        "https://issuer.example".into(),
        "alera-cloud".into(),
    )
}
async fn lease(
    tokens: &TokenService,
    account: Uuid,
    runtime: &str,
    role: &str,
    version: i32,
) -> String {
    let key = URL_SAFE_NO_PAD.encode([2_u8; 32]);
    tokens
        .issue_relay_grant(RelayGrantInput {
            account_id: account,
            runtime_id: runtime,
            client_id: runtime,
            role,
            key_version: version,
            client_public_key: &key,
            runtime_public_key: &key,
        })
        .await
        .unwrap()
}
async fn call(
    tokens: &TokenService,
    account: Uuid,
    runtime: &str,
    access: McpToolAccess,
) -> (Uuid, String) {
    let id = Uuid::new_v4();
    let token = tokens
        .issue_mcp_call_grant(McpCallGrantInput {
            call_id: id,
            account_id: account,
            runtime_id: runtime,
            grant_id: Uuid::new_v4(),
            client_id: "fixture-client",
            client_name: "Fixture",
            tool: "list_projects",
            access,
            can_write: false,
            args_sha256: EMPTY_ARGUMENTS_SHA256,
        })
        .await
        .unwrap();
    (id, token)
}
const EMPTY_ARGUMENTS_SHA256: &str =
    "44136fa355b3678a1146ad16f7e8649e94fb4fc21fe77e8310c060f61caaff8a";

fn decode(frame: Vec<u8>) -> Value {
    assert_eq!(&frame[..6], b"\x00\x04~mcp");
    serde_json::from_slice(&frame[6..]).unwrap()
}
fn result(id: Uuid, value: Value) -> Vec<u8> {
    encode_frame(&json!({
        "type":"mcp.result","id":id,"result":{
            "content":[{"type":"text","text":"fixture"}],"structuredContent":value,"isError":false
        }
    }), MAX_RESULT_FRAME).unwrap()
}
async fn receive(link: &mut RuntimeLink) -> Value {
    decode(
        tokio::time::timeout(Duration::from_secs(2), link.next_frame())
            .await
            .unwrap()
            .unwrap(),
    )
}

#[tokio::test]
async fn gateway_accepts_only_signed_runtime_leases_and_rejects_token_type_confusion() {
    let tokens = service();
    let relay = McpRelay::new(tokens.clone());
    let account = Uuid::new_v4();
    let token = lease(&tokens, account, "runtime", "runtime", 1).await;
    assert!(relay.register("bad-token", McpAccess::Read).is_err());
    assert!(matches!(
        relay.register(
            &lease(&tokens, account, "runtime", "mobile", 1).await,
            McpAccess::Read
        ),
        Err(RelayError::InvalidCredential)
    ));
    assert!(matches!(
        relay.register(
            &lease(&tokens, account, "runtime", "runtime", 0).await,
            McpAccess::Read
        ),
        Err(RelayError::InvalidCredential)
    ));
    let (_, mcp) = call(&tokens, account, "runtime", McpToolAccess::Read).await;
    assert!(matches!(
        relay.register(&mcp, McpAccess::Read),
        Err(RelayError::InvalidCredential)
    ));
    let normal = tokens
        .issue(
            account,
            Uuid::new_v4(),
            "runtime",
            ClientKind::Runtime,
            Utc::now(),
        )
        .await
        .unwrap();
    assert!(matches!(
        relay.register(&normal, McpAccess::Read),
        Err(RelayError::InvalidCredential)
    ));
    let mut link = relay.register(&token, McpAccess::Read).unwrap();
    link.speak_v2();
    assert!(matches!(
        relay.register(&token, McpAccess::Read),
        Err(RelayError::Replay)
    ));
    assert!(matches!(
        relay.dispatch(&normal, "{}", 1000).await,
        Err(RelayError::InvalidGrant)
    ));
    assert!(matches!(
        relay.dispatch(&token, "{}", 1000).await,
        Err(RelayError::InvalidGrant)
    ));
    relay.disconnect(account, "runtime");
    assert!(link.next_frame().await.is_none());
}

#[tokio::test]
async fn gateway_routes_by_signed_account_runtime_and_settles_only_originating_socket() {
    let tokens = service();
    let relay = McpRelay::new(tokens.clone());
    let a = Uuid::new_v4();
    let b = Uuid::new_v4();
    let mut first = relay
        .register(
            &lease(&tokens, a, "shared-id", "runtime", 1).await,
            McpAccess::Read,
        )
        .unwrap();
    first.speak_v2();
    let mut other = relay
        .register(
            &lease(&tokens, b, "shared-id", "runtime", 1).await,
            McpAccess::Read,
        )
        .unwrap();
    other.speak_v2();
    let (id, token) = call(&tokens, a, "shared-id", McpToolAccess::Read).await;
    let pending = relay.begin(&token, "{}", 15000).unwrap();
    let request = receive(&mut first).await;
    assert_eq!(request["type"], "mcp.call");
    assert_eq!(request["id"], id.to_string());
    assert_eq!(request["grant"], token);
    assert_eq!(request["tool"], "list_projects");
    assert_eq!(request["argumentsJson"], "{}");
    assert!(other.rx.try_recv().is_err());
    assert!(!other
        .accept_result(&result(id, json!({"wrong":true})))
        .unwrap());
    let reply = result(id, json!({"items":[1,2]}));
    assert!(first.accept_result(&reply).unwrap());
    assert!(!first.accept_result(&reply).unwrap());
    assert_eq!(
        pending.wait().await.unwrap()["structuredContent"],
        json!({"items":[1,2]})
    );
    assert!(matches!(
        relay.begin(&token, "{}", 1000),
        Err(RelayError::Replay)
    ));
}

#[tokio::test]
async fn gateway_replacement_and_drop_never_remove_new_connection_or_transfer_pending_calls() {
    let tokens = service();
    let relay = McpRelay::new(tokens.clone());
    let account = Uuid::new_v4();
    let mut old = relay
        .register(
            &lease(&tokens, account, "runtime", "runtime", 1).await,
            McpAccess::Read,
        )
        .unwrap();
    old.speak_v2();
    let (old_id, token) = call(&tokens, account, "runtime", McpToolAccess::Read).await;
    let pending = relay.begin(&token, "{}", 15000).unwrap();
    assert_eq!(receive(&mut old).await["id"], old_id.to_string());

    let mut new = relay
        .register(
            &lease(&tokens, account, "runtime", "runtime", 1).await,
            McpAccess::Read,
        )
        .unwrap();
    new.speak_v2();
    assert_eq!(pending.wait().await.unwrap_err(), RelayError::Offline);
    assert!(old.next_frame().await.is_none());
    assert!(matches!(
        relay.begin(&token, "{}", 1000),
        Err(RelayError::Replay)
    ));
    let (new_id, token) = call(&tokens, account, "runtime", McpToolAccess::Read).await;
    let pending = relay.begin(&token, "{}", 15000).unwrap();
    assert_eq!(receive(&mut new).await["id"], new_id.to_string());
    assert_eq!(
        old.accept_result(&result(new_id, json!({"wrong":true})))
            .unwrap_err(),
        RelayError::Offline
    );
    drop(old);
    assert!(new
        .accept_result(&result(new_id, json!({"right":true})))
        .unwrap());
    assert_eq!(
        pending.wait().await.unwrap()["structuredContent"],
        json!({"right":true})
    );
    let (_, token) = call(&tokens, account, "runtime", McpToolAccess::Read).await;
    let pending = relay.begin(&token, "{}", 15000).unwrap();
    drop(new);
    assert_eq!(pending.wait().await.unwrap_err(), RelayError::Offline);
    assert!(matches!(
        relay.begin(&token, "{}", 1000),
        Err(RelayError::Replay)
    ));
}

#[tokio::test]
async fn gateway_access_and_argument_limits_are_fail_closed() {
    let tokens = service();
    let relay = McpRelay::new(tokens.clone());
    let account = Uuid::new_v4();
    let (_id, read) = call(&tokens, account, "runtime", McpToolAccess::Read).await;
    let (_, execute) = call(&tokens, account, "runtime", McpToolAccess::Execute).await;
    assert!(matches!(
        relay.begin(&read, "{}", 1000),
        Err(RelayError::Offline)
    ));
    let _disabled = relay
        .register(
            &lease(&tokens, account, "runtime", "runtime", 1).await,
            McpAccess::Off,
        )
        .unwrap();
    _disabled.speak_v2();
    assert!(matches!(
        relay.begin(&read, "{}", 1000),
        Err(RelayError::AccessDenied)
    ));
    let mut enabled = relay
        .register(
            &lease(&tokens, account, "runtime", "runtime", 1).await,
            McpAccess::Read,
        )
        .unwrap();
    enabled.speak_v2();
    assert!(matches!(
        relay.begin(&execute, "{}", 1000),
        Err(RelayError::AccessDenied)
    ));
    let oversized = format!("{{\"text\":\"{}\"}}", "x".repeat(MAX_ARGUMENT_BYTES));
    assert!(matches!(
        relay.begin(&read, &oversized, 1000),
        Err(RelayError::TooLarge)
    ));
    for (args, timeout) in [("[]", 1000), ("{}", 0), ("{}", 30_001)] {
        assert!(matches!(
            relay.begin(&read, args, timeout),
            Err(RelayError::InvalidArguments)
        ));
    }
    assert!(enabled.rx.try_recv().is_err());
    let pending = relay.begin(&read, "{}", 1000).unwrap();
    assert_eq!(receive(&mut enabled).await["type"], "mcp.call");
    drop(pending);
    assert_eq!(receive(&mut enabled).await["type"], "mcp.cancel");
}

#[tokio::test]
async fn gateway_timeout_and_dropped_caller_deliver_cancel_and_ignore_late_results() {
    let tokens = service();
    let relay = McpRelay::new(tokens.clone());
    let account = Uuid::new_v4();
    let mut link = relay
        .register(
            &lease(&tokens, account, "runtime", "runtime", 1).await,
            McpAccess::Read,
        )
        .unwrap();
    link.speak_v2();
    let (id, token) = call(&tokens, account, "runtime", McpToolAccess::Read).await;
    let pending = relay.begin(&token, "{}", 10).unwrap();
    assert_eq!(receive(&mut link).await["id"], id.to_string());
    assert_eq!(pending.wait().await.unwrap_err(), RelayError::Timeout);
    assert_eq!(
        receive(&mut link).await,
        json!({"type":"mcp.cancel","id":id})
    );
    assert!(!link.accept_result(&result(id, json!({}))).unwrap());

    let (id, token) = call(&tokens, account, "runtime", McpToolAccess::Read).await;
    let dispatch = relay.dispatch(&token, "{}", 15000);
    {
        tokio::pin!(dispatch);
        tokio::select! {
            value = &mut dispatch => panic!("call completed early: {value:?}"),
            frame = receive(&mut link) => assert_eq!(frame["id"],id.to_string()),
        }
    } // Dropped future cancels through PendingCall's RAII guard.
    assert_eq!(
        receive(&mut link).await,
        json!({"type":"mcp.cancel","id":id})
    );
    assert!(!link.accept_result(&result(id, json!({}))).unwrap());
}

#[tokio::test]
async fn gateway_full_queue_refuses_calls_and_keeps_the_connection() {
    let tokens = service();
    let relay = McpRelay::new(tokens.clone());
    let account = Uuid::new_v4();
    let mut link = relay
        .register(
            &lease(&tokens, account, "runtime", "runtime", 1).await,
            McpAccess::Read,
        )
        .unwrap();
    link.speak_v2();
    let mut pending = Vec::new();
    for _ in 0..MAX_PENDING_PER_LINK {
        let (_, token) = call(&tokens, account, "runtime", McpToolAccess::Read).await;
        pending.push(relay.begin(&token, "{}", 15000).unwrap());
    }
    let (_, token) = call(&tokens, account, "runtime", McpToolAccess::Read).await;
    assert!(matches!(
        relay.begin(&token, "{}", 15000),
        Err(RelayError::Busy)
    ));
    // Every cancellation fits behind its call, and revocations still go out.
    drop(pending);
    assert_eq!(link.rx.len(), 2 * MAX_PENDING_PER_LINK);
    assert!(!relay.revoke(account, "runtime", Uuid::new_v4()));
    assert_eq!(link.rx.len(), 2 * MAX_PENDING_PER_LINK + 1);
    // While nothing is read, more calls are refused instead of queued.
    for _ in 0..MAX_OUTBOUND {
        let (_, token) = call(&tokens, account, "runtime", McpToolAccess::Read).await;
        assert!(matches!(
            relay.begin(&token, "{}", 15000),
            Err(RelayError::Busy)
        ));
    }
    assert!(relay.test_connection_id(account, "runtime").is_some());
    while link.rx.try_recv().is_ok() {}

    // Even a cancellation that finds no room gives up only its own call.
    let (_, token) = call(&tokens, account, "runtime", McpToolAccess::Read).await;
    let pending = relay.begin(&token, "{}", 15000).unwrap();
    {
        let state = relay.0.state.lock().unwrap();
        let connection = state.links.get(&link.key).unwrap();
        while connection.tx.try_send(Vec::new()).is_ok() {}
    }
    drop(pending);
    assert!(relay.test_connection_id(account, "runtime").is_some());
    while link.rx.try_recv().is_ok() {}
    let (id, token) = call(&tokens, account, "runtime", McpToolAccess::Read).await;
    let _next = relay.begin(&token, "{}", 15000).unwrap();
    assert_eq!(receive(&mut link).await["id"], id.to_string());
}

#[tokio::test]
async fn gateway_renewal_binds_identity_and_key_and_expiry_settles_pending_reads() {
    let tokens = service();
    let relay = McpRelay::new(tokens.clone());
    let account = Uuid::new_v4();
    let first = lease(&tokens, account, "runtime", "runtime", 1).await;
    let mut link = relay.register(&first, McpAccess::Read).unwrap();
    link.speak_v2();
    assert_eq!(link.renew(&first).unwrap_err(), RelayError::Replay);
    assert_eq!(
        link.renew(&lease(&tokens, Uuid::new_v4(), "runtime", "runtime", 1).await)
            .unwrap_err(),
        RelayError::InvalidCredential
    );
    assert_eq!(
        link.renew(&lease(&tokens, account, "runtime", "runtime", 2).await)
            .unwrap_err(),
        RelayError::InvalidCredential
    );
    // Existing leases have second resolution; issue a genuinely later one.
    tokio::time::sleep(Duration::from_millis(1100)).await;
    let later = lease(&tokens, account, "runtime", "runtime", 1).await;
    link.renew(&later).unwrap();
    assert_eq!(link.renew(&later).unwrap_err(), RelayError::Replay);
    let (_, token) = call(&tokens, account, "runtime", McpToolAccess::Read).await;
    let pending = relay.begin(&token, "{}", 15000).unwrap();
    {
        let mut state = relay.0.state.lock().unwrap();
        let connection = state.links.get_mut(&link.key).unwrap();
        connection.expires = Utc::now().timestamp();
        connection
            .status
            .send_replace(LinkStatus::Live(connection.expires));
    }
    assert!(link.next_frame().await.is_none());
    assert_eq!(pending.wait().await.unwrap_err(), RelayError::Offline);
}

#[path = "mcp_relay_v2_tests.rs"]
mod v2;

#[test]
fn gateway_result_frames_reject_foreign_channels_malformed_results_and_oversize() {
    let id = Uuid::new_v4();
    let good = result(id, json!({}));
    assert!(decode_result(&good).is_ok());
    let mut foreign = good.clone();
    foreign[2] = b'a';
    assert!(decode_result(&foreign).is_err());
    assert!(decode_result(&vec![0; MAX_RESULT_FRAME + 1]).is_err());
    for data in [
        json!({"type":"mcp.result","id":id}),
        json!({"type":"mcp.result","id":id,"result":{"content":[]},"error":{"code":"timeout"}}),
        json!({"type":"mcp.result","id":id,"result":"bad"}),
        json!({"type":"mcp.result","id":Uuid::nil(),"result":{"content":[]}}),
        json!({"type":"mcp.call","id":id,"result":{"content":[]}}),
    ] {
        assert!(decode_result(&encode_frame(&data, MAX_RESULT_FRAME).unwrap()).is_err());
    }
    let (_, reply) = decode_result(&encode_frame(&json!({
        "type":"mcp.result","id":id,"error":{"code":"runtime_error","message":"secret path and token"}
    }), MAX_RESULT_FRAME).unwrap()).unwrap();
    assert_eq!(reply.unwrap_err(), RelayError::RuntimeError);
}
