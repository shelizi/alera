use tokio::net::TcpListener;
use tokio_tungstenite::tungstenite::{error::UrlError, http::header, Error};

use super::{relay_request, RelayRetryBackoff, RELAY_PRESENCE_INTERVAL};
use tokio_tungstenite::connect_async;

#[test]
fn relay_presence_refreshes_before_cloud_expiry() {
    assert!(RELAY_PRESENCE_INTERVAL < std::time::Duration::from_secs(180));
}

#[test]
fn relay_retry_backoff_resets_after_a_successful_connection() {
    let mut backoff = RelayRetryBackoff::default();

    assert!(backoff.next_delay() <= std::time::Duration::from_secs(1));
    assert!(backoff.next_delay() <= std::time::Duration::from_secs(2));
    backoff.reset();

    assert!(backoff.next_delay() <= std::time::Duration::from_secs(1));
}

#[test]
fn a_relay_close_is_retried_slowly_unless_the_frame_was_too_large() {
    use super::failure::{retry_policy, RelayClosed, RelayRejected};
    for (error, retryable) in [
        (anyhow::Error::from(RelayClosed(1007)), true),
        (anyhow::Error::from(RelayClosed(1008)), true),
        (anyhow::Error::from(RelayClosed(1009)), false),
        // A grant that does not match stays refused.
        (anyhow::Error::from(RelayRejected), false),
    ] {
        assert_eq!(retry_policy(&error).1, retryable, "{error}");
    }
}

#[test]
fn the_slow_backoff_runs_from_one_minute_to_ten_and_resets() {
    use std::time::Duration;
    let mut backoff = RelayRetryBackoff::default();
    for low in [60, 120, 240, 480, 480] {
        let delay = backoff.next_slow_delay();
        assert!(delay >= Duration::from_secs(low), "{delay:?}");
        assert!(delay <= Duration::from_secs(low * 5 / 4), "{delay:?}");
        assert!(delay <= Duration::from_secs(600), "{delay:?}");
    }
    backoff.reset();
    assert!(backoff.next_slow_delay() <= Duration::from_secs(75));
}

#[test]
fn websocket_retry_after_is_respected_only_for_retryable_failures() {
    use super::failure::retry_policy;
    use std::time::Duration;
    for (status, retry, expected) in [
        (429, "8", Some(Duration::from_secs(8))),
        (503, "3", Some(Duration::from_secs(3))),
        (503, "invalid", None),
        (403, "90", None),
    ] {
        let response = tokio_tungstenite::tungstenite::http::Response::builder()
            .status(status)
            .header("retry-after", retry)
            .body(None::<Vec<u8>>)
            .unwrap();
        let error: anyhow::Error = Error::Http(Box::new(response)).into();
        let (_, retryable, delay) = retry_policy(&error);
        assert_eq!(retryable, status != 403);
        assert_eq!(delay, expected);
    }
}

#[test]
fn relay_request_preserves_websocket_handshake_headers() {
    let request = relay_request("wss://relay.example/v1/relay/runtime", "relay-grant")
        .expect("relay request");

    assert_eq!(request.headers()[header::CONNECTION], "Upgrade");
    assert_eq!(request.headers()[header::UPGRADE], "websocket");
    assert_eq!(request.headers()[header::SEC_WEBSOCKET_VERSION], "13");
    assert!(request.headers().contains_key(header::SEC_WEBSOCKET_KEY));
    assert_eq!(
        request.headers()[header::AUTHORIZATION],
        "Bearer relay-grant"
    );
    assert_eq!(request.headers()[header::ORIGIN], "https://app.alera.build");
}

#[tokio::test]
async fn websocket_client_supports_wss() {
    let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let address = listener.local_addr().unwrap();
    let server = tokio::spawn(async move {
        let (stream, _) = listener.accept().await.unwrap();
        drop(stream);
    });

    let request = relay_request(&format!("wss://{address}"), "relay-grant").unwrap();
    let error = connect_async(request)
        .await
        .expect_err("the local test server does not complete a TLS handshake");
    server.abort();

    assert!(!matches!(error, Error::Url(UrlError::TlsFeatureNotEnabled)));
}

#[tokio::test]
async fn relay_mcp_websocket_routes_reserved_calls_and_disconnects_live_reads() {
    use super::*;
    use crate::terminal_host::remote_mcp_executor::tests::{
        fixture_host, fixture_keys, signed_call,
    };
    use crate::terminal_host::remote_mcp_policy::McpAccess;
    use ed25519_dalek::SigningKey;
    use futures_util::SinkExt;
    use serde_json::json;
    use tokio::sync::watch;
    use tokio_tungstenite::{
        accept_hdr_async,
        tungstenite::handshake::server::{Request, Response},
    };
    use uuid::Uuid;

    struct Account(RelayGrant);
    impl RelayAccount for Account {
        fn relay_identity(
            &self,
        ) -> futures_util::future::BoxFuture<'_, anyhow::Result<IdentityKeyPair>> {
            Box::pin(async { Ok(IdentityKeyPair::from_private([2; 32])) })
        }
        fn relay_grant(&self) -> futures_util::future::BoxFuture<'_, anyhow::Result<RelayGrant>> {
            Box::pin(async { Ok(self.0.clone()) })
        }
    }
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let key = SigningKey::from_bytes(&[21; 32]);
    let (verifier, jwks) = fixture_keys(&key).await;
    let root = tempfile::tempdir().unwrap();
    let (mut requests, _release, mut closed, host) = fixture_host(root.path()).await;
    let (_set, access) = watch::channel(McpAccess::Read);
    let config = McpRelayConfig {
        runtime_dir: root.path().to_owned(),
        access,
        external: None,
    };
    let grant = RelayGrant {
        grant: format!(
            "fixture.{}.fixture",
            encode(serde_json::to_vec(&json!({"exp":chrono::Utc::now().timestamp()+120})).unwrap())
        ),
        relay_url: format!("ws://{address}/relay"),
        expires_in: 120,
        account_id: "fixture-account".into(),
        runtime_id: "fixture-runtime".into(),
        client_id: "fixture-runtime".into(),
        client_kind: "runtime".into(),
        client_key_version: 1,
        client_public_key: encode(IdentityKeyPair::from_private([2; 32]).public_bytes()),
        runtime_public_key: None,
    };
    let audience = RelayAudience::phones_only(root.path()).await;
    let (inbox, mut commands) = mpsc::unbounded_channel();
    let transport = tokio::spawn(async move {
        let mut backoff = RelayRetryBackoff::default();
        connect_and_serve(
            &audience,
            &Account(grant),
            "fixture-runtime",
            &inbox,
            &Arc::new(AtomicU64::new(1)),
            &verifier,
            &mut backoff,
            1,
            Some(config),
            &mut RelayHealth::default(),
        )
        .await
    });
    let (stream, _) = tokio::time::timeout(Duration::from_secs(5), listener.accept())
        .await
        .unwrap()
        .unwrap();
    let mut socket = accept_hdr_async(stream, |request: &Request, mut response: Response| {
        if request
            .headers()
            .get(header::SEC_WEBSOCKET_PROTOCOL)
            .is_some()
        {
            response.headers_mut().insert(
                header::SEC_WEBSOCKET_PROTOCOL,
                header::HeaderValue::from_static(CONTROL_PROTOCOL),
            );
        }
        Ok(response)
    })
    .await
    .unwrap();

    let send_call = |id: &str, tool: &str| {
        let payload = serde_json::to_vec(&json!({
            "type":"mcp.call","id":id,
            "grant":signed_call(&key,id,"fixture-runtime",tool,"read"),
            "tool":tool,"arguments":{},"timeoutMs":15000
        }))
        .unwrap();
        Message::Binary(relay_wire::wrap(MCP_CLIENT_ID, &payload).unwrap().into())
    };
    let id = Uuid::new_v4().to_string();
    socket
        .send(send_call(&id, "list_agent_profiles"))
        .await
        .unwrap();
    let frame = tokio::time::timeout(Duration::from_secs(5), socket.next())
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    let Message::Binary(bytes) = frame else {
        panic!("expected binary MCP result");
    };
    let (client, payload) = relay_wire::unwrap(&bytes).unwrap();
    let result: serde_json::Value = serde_json::from_slice(payload).unwrap();
    assert_eq!(client, MCP_CLIENT_ID);
    assert_eq!(result["id"], id);
    assert_eq!(
        result["result"]["structuredContent"]["items"][0]["id"],
        "profile"
    );
    assert_eq!(requests.recv().await.unwrap()["type"], "agentProfile.list");

    let id = Uuid::new_v4().to_string();
    socket.send(send_call(&id, "list_projects")).await.unwrap();
    assert_eq!(
        tokio::time::timeout(Duration::from_secs(5), requests.recv())
            .await
            .unwrap()
            .unwrap()["type"],
        "project.list"
    );
    socket.close(None).await.unwrap();
    assert!(tokio::time::timeout(Duration::from_secs(5), transport)
        .await
        .unwrap()
        .unwrap()
        .is_err());
    assert!(tokio::time::timeout(Duration::from_secs(5), closed.recv())
        .await
        .unwrap()
        .is_some());
    while let Ok(command) = commands.try_recv() {
        assert!(!matches!(
            command,
            ServerCommand::RelayClientConnected { .. }
        ));
    }
    host.abort();
    jwks.abort();
}
