//! Version 2 frames: negotiation, argument binding, limits and revocation.
use super::*;

async fn link(tokens: &TokenService, relay: &McpRelay, account: Uuid) -> RuntimeLink {
    let lease = lease(tokens, account, "runtime", "runtime", 1).await;
    relay.register(&lease, McpAccess::Full).unwrap()
}

async fn signed(tokens: &TokenService, account: Uuid, arguments: &str) -> String {
    tokens
        .issue_mcp_call_grant(McpCallGrantInput {
            call_id: Uuid::new_v4(),
            account_id: account,
            runtime_id: "runtime",
            grant_id: Uuid::new_v4(),
            client_id: "fixture-client",
            client_name: "Fixture",
            tool: "read_file",
            access: McpToolAccess::Read,
            can_write: false,
            args_sha256: &hex::encode(Sha256::digest(arguments.as_bytes())),
        })
        .await
        .unwrap()
}

#[tokio::test]
async fn a_computer_without_version_two_gets_no_call() {
    let tokens = service();
    let relay = McpRelay::new(tokens.clone());
    let account = Uuid::new_v4();
    let mut old = link(&tokens, &relay, account).await;
    let token = signed(&tokens, account, "{}").await;
    assert!(matches!(
        relay.begin(&token, "{}", 1000),
        Err(RelayError::HostOutdated)
    ));
    assert!(!relay.revoke(account, "runtime", Uuid::new_v4()));
    assert!(old.rx.try_recv().is_err());
}

#[tokio::test]
async fn a_call_carries_the_signed_argument_bytes() {
    let tokens = service();
    let relay = McpRelay::new(tokens.clone());
    let account = Uuid::new_v4();
    let mut link = link(&tokens, &relay, account).await;
    link.speak_v2();
    let arguments = r#"{"path":"a\nb"}"#;
    let token = signed(&tokens, account, arguments).await;
    assert!(matches!(
        relay.begin(&token, "{}", 1000),
        Err(RelayError::InvalidGrant)
    ));
    let pending = relay.begin(&token, arguments, 1000).unwrap();
    let frame = receive(&mut link).await;
    assert_eq!(frame["v"], 2);
    assert_eq!(frame["argumentsJson"], arguments);
    assert!(frame.get("arguments").is_none());
    drop(pending);
}

#[tokio::test]
async fn a_frame_that_escaping_makes_too_large_is_not_sent() {
    let tokens = service();
    let relay = McpRelay::new(tokens.clone());
    let account = Uuid::new_v4();
    let mut link = link(&tokens, &relay, account).await;
    link.speak_v2();
    // Under the argument limit, but every quote is escaped a second time.
    let arguments = format!("{{\"text\":\"{}\"}}", "\\\"".repeat(90 * 1024));
    assert!(arguments.len() <= MAX_ARGUMENT_BYTES);
    let token = signed(&tokens, account, &arguments).await;
    assert!(matches!(
        relay.begin(&token, &arguments, 1000),
        Err(RelayError::TooLarge)
    ));
    assert!(link.rx.try_recv().is_err());
}

#[tokio::test]
async fn a_revocation_is_confirmed_by_the_computer_or_sent_again() {
    let tokens = service();
    let relay = McpRelay::new(tokens.clone());
    let account = Uuid::new_v4();
    let grant = Uuid::new_v4();
    assert!(!relay.revoke(account, "runtime", grant));
    let mut first = link(&tokens, &relay, account).await;
    first.speak_v2();
    assert!(!relay.revoke(account, "runtime", grant));
    assert_eq!(
        receive(&mut first).await,
        json!({"type":"mcp.revoke","grantId":grant})
    );
    // Once per connection.
    assert!(!relay.revoke(account, "runtime", grant));
    assert!(first.rx.try_recv().is_err());

    let mut second = link(&tokens, &relay, account).await;
    second.speak_v2();
    assert!(!relay.revoke(account, "runtime", grant));
    assert_eq!(receive(&mut second).await["type"], "mcp.revoke");
    let answer = encode_frame(
        &json!({"type":"mcp.revoked","grantId":grant}),
        MAX_RESULT_FRAME,
    )
    .unwrap();
    assert!(second.accept_result(&answer).unwrap());
    assert!(relay.revoke(account, "runtime", grant));
}

#[test]
fn published_error_codes_are_kept_and_others_are_not() {
    use crate::mcp_public::errors::ToolError;
    let id = Uuid::new_v4();
    for (code, expected) in [
        ("stale_file", ToolError::from_code("stale_file")),
        (
            "agent_unconfirmed",
            ToolError::from_code("agent_unconfirmed"),
        ),
        ("too_large", ToolError::from_code("too_large")),
        ("made_up", None),
    ] {
        let frame = encode_frame(
            &json!({"type":"mcp.result","id":id,"error":{"code":code,"message":"x"}}),
            MAX_RESULT_FRAME,
        )
        .unwrap();
        let (_, reply) = decode_result(&frame).unwrap();
        let expected = expected.map_or(RelayError::RuntimeError, RelayError::Refused);
        assert_eq!(reply.unwrap_err(), expected, "{code}");
    }
}
