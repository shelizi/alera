use std::sync::{Arc, Mutex};

use alera_core::runtime::{LocalAleraAccount, RuntimeStore};
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine as _};
use chrono::{Duration, Utc};
use serde_json::{json, Value};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};

use super::super::devices::device_proof;
use super::super::AccessSession;
use crate::terminal_host::alera_account::cloud_base_url::PRIVATE_CLOUD_CONSENT_KEY;
use crate::terminal_host::alera_account::credential_store::StoredAccountCredential;
use crate::terminal_host::alera_account::AleraAccountService;
use crate::terminal_host::relay_crypto::IdentityKeyPair;

#[derive(Clone, Copy)]
enum Server {
    /// Answers the challenge request with its status and body.
    Challenge(u16, &'static str),
    AsksForProof,
}

/// The grant bodies the server received.
type Grants = Arc<Mutex<Vec<Value>>>;

fn challenge_key() -> IdentityKeyPair {
    IdentityKeyPair::from_private([2; 32])
}

async fn serve(
    listener: tokio::net::TcpListener,
    base: String,
    runtime: String,
    server: Server,
    grants: Grants,
) {
    loop {
        let (socket, _) = listener.accept().await.unwrap();
        let mut socket = BufReader::new(socket);
        let mut first = String::new();
        socket.read_line(&mut first).await.unwrap();
        let mut length = 0;
        loop {
            let mut header = String::new();
            assert!(socket.read_line(&mut header).await.unwrap() > 0);
            if header == "\r\n" {
                break;
            }
            if let Some((name, value)) = header.split_once(':') {
                if name.eq_ignore_ascii_case("content-length") {
                    length = value.trim().parse::<usize>().unwrap();
                }
            }
        }
        let mut body = vec![0; length];
        socket.read_exact(&mut body).await.unwrap();
        let body: Value = serde_json::from_slice(&body).unwrap();
        let path = first.split_whitespace().nth(1).unwrap();
        let (status, answer) = match path {
            "/v1/relay/identity" => (
                200,
                json!({"clientId":runtime,"clientKind":"runtime",
                    "publicKey":body["publicKey"],"keyVersion":body["keyVersion"]})
                .to_string(),
            ),
            "/v1/relay/grants/challenge" => match server {
                Server::Challenge(status, answer) => (status, answer.to_owned()),
                Server::AsksForProof => (
                    200,
                    json!({"challengeId":"fixture-challenge",
                        "publicKey":URL_SAFE_NO_PAD.encode(challenge_key().public_bytes())})
                    .to_string(),
                ),
            },
            "/v1/relay/grants" => {
                grants.lock().unwrap().push(body);
                let relay = base.replacen("http", "ws", 1);
                (
                    200,
                    json!({"grant":"fixture","relayUrl":format!("{relay}/v1/relay/{runtime}"),
                        "expiresIn":120,"accountId":"private","runtimeId":runtime,
                        "clientId":runtime,"clientKind":"runtime","clientKeyVersion":1,
                        "clientPublicKey":"fixture"})
                    .to_string(),
                )
            }
            other => panic!("unexpected request {other}"),
        };
        let response = format!(
            "HTTP/1.1 {status} Fixture\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{answer}",
            answer.len()
        );
        socket
            .get_mut()
            .write_all(response.as_bytes())
            .await
            .unwrap();
    }
}

/// A signed-in Host against a loopback server, with isolated credentials.
async fn host(server: Server) -> (AleraAccountService, Grants, tempfile::TempDir) {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let dir = tempfile::tempdir().unwrap();
    let store = RuntimeStore::open_for_test(dir.path()).await.unwrap();
    let mut service =
        AleraAccountService::with_base_url(dir.path().to_path_buf(), store.clone(), base.clone())
            .await
            .unwrap();
    service.isolate_test_credentials();
    store
        .set_metadata(PRIVATE_CLOUD_CONSENT_KEY, &base)
        .await
        .unwrap();
    store
        .set_alera_account(&LocalAleraAccount {
            account_id: "private".into(),
            email: "private@example.test".into(),
            providers: vec![],
            runtime_id: service.runtime_id().into(),
            cloud_base_url: base.clone(),
            signed_in_at: Utc::now(),
            access_token_expires_at: Utc::now() + Duration::hours(1),
            push_subscription_count: 0,
        })
        .await
        .unwrap();
    service
        .credentials
        .save(&StoredAccountCredential {
            account_id: Some("private".into()),
            refresh_token: "fixture-only".into(),
            relay_private_key_b64: None,
            relay_key_version: 1,
        })
        .await
        .unwrap();
    *service.session.lock().await = Some(AccessSession {
        token: "test-local-token".into(),
        expires_at: Utc::now() + Duration::hours(1),
    });
    let grants = Grants::default();
    tokio::spawn(serve(
        listener,
        base,
        service.runtime_id().to_owned(),
        server,
        grants.clone(),
    ));
    (service, grants, dir)
}

#[tokio::test]
async fn a_grant_carries_the_proof_of_the_relay_key() {
    let (service, grants, _dir) = host(Server::AsksForProof).await;
    service.relay_grant().await.unwrap();
    let identity = service.relay_identity().await.unwrap();
    let expected = device_proof(
        &identity,
        &challenge_key().public_bytes(),
        &[
            "fixture-challenge",
            "private",
            service.runtime_id(),
            "relay-grant",
            service.runtime_id(),
            "runtime",
        ],
    )
    .unwrap();
    assert_eq!(
        grants.lock().unwrap()[0]["deviceProof"],
        json!({"challengeId":"fixture-challenge","proof":expected})
    );
}

#[tokio::test]
async fn an_older_server_is_asked_without_a_proof() {
    for server in [
        // No such route.
        Server::Challenge(404, ""),
        // Nobody approved this computer yet; the grant request says so itself.
        Server::Challenge(403, r#"{"error":{"code":"relay_disabled","message":"no"}}"#),
    ] {
        let (service, grants, _dir) = host(server).await;
        service.relay_grant().await.unwrap();
        let sent = grants.lock().unwrap()[0].clone();
        assert_eq!(sent, json!({"runtimeId":service.runtime_id()}));
    }
}

#[tokio::test]
async fn a_failing_challenge_is_not_answered_by_leaving_the_proof_out() {
    let (service, grants, _dir) = host(Server::Challenge(503, "")).await;
    assert!(service.relay_grant().await.is_err());
    assert!(grants.lock().unwrap().is_empty());
}
