use super::*;
use crate::terminal_host::{
    protocol::{
        PROTOCOL_VERSION, RUNTIME_HOST_BOOTSTRAP_CAPABILITY, RUNTIME_HOST_CAPABILITY,
        RUNTIME_HOST_MANAGED_WORKSPACE_CAPABILITY,
    },
    relay_runtime_auth::encode,
};
use ed25519_dalek::{Signer, SigningKey};
use serde_json::json;
use std::sync::Arc;
use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader},
    net::TcpListener,
    sync::{mpsc, Notify},
};
use uuid::Uuid;

pub(in crate::terminal_host) fn signed_call(
    key: &SigningKey,
    id: &str,
    runtime: &str,
    tool: &str,
    access: &str,
) -> String {
    let now = chrono::Utc::now().timestamp();
    let header = encode(
        serde_json::to_vec(&json!({"alg":"EdDSA","typ":"mcp-call+jwt","kid":"fixture"})).unwrap(),
    );
    let claims = encode(
        serde_json::to_vec(&json!({
            "iss":"https://fixture.test","sub":"fixture-account","aud":"alera-runtime-mcp",
            "iat":now,"nbf":now-5,"exp":now+120,"jti":id,"accountId":"fixture-account",
            "runtimeId":runtime,"grantId":"fixture-grant","clientId":"fixture-client",
            "clientName":"Fixture","tool":tool,"access":access,"canWrite":false
        }))
        .unwrap(),
    );
    let input = format!("{header}.{claims}");
    format!("{input}.{}", encode(key.sign(input.as_bytes()).to_bytes()))
}

pub(in crate::terminal_host) async fn fixture_keys(
    key: &SigningKey,
) -> (GrantVerifier, tokio::task::JoinHandle<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let body = json!({"keys":[{"kty":"OKP","crv":"Ed25519","alg":"EdDSA","kid":"fixture","x":encode(key.verifying_key().to_bytes())}]}).to_string();
    let task = tokio::spawn(async move {
        while let Ok((mut socket, _)) = listener.accept().await {
            let mut request = [0; 4096];
            if socket.read(&mut request).await.unwrap_or(0) == 0 {
                continue;
            }
            let response = format!(
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            let _ = socket.write_all(response.as_bytes()).await;
        }
    });
    (
        GrantVerifier::with_url(
            "https://fixture.test".into(),
            format!("http://{address}/jwks"),
        )
        .unwrap(),
        task,
    )
}

pub(in crate::terminal_host) async fn fixture_host(
    root: &Path,
) -> (
    mpsc::Receiver<Value>,
    Arc<Notify>,
    mpsc::Receiver<()>,
    tokio::task::JoinHandle<()>,
) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    tokio::fs::write(root.join("runtime-host.json"), json!({
        "protocolVersion":PROTOCOL_VERSION,
        "port":listener.local_addr().unwrap().port(),
        "token":"fixture-host-token",
        "runtimeCapabilities":[RUNTIME_HOST_CAPABILITY,RUNTIME_HOST_BOOTSTRAP_CAPABILITY,RUNTIME_HOST_MANAGED_WORKSPACE_CAPABILITY]
    }).to_string()).await.unwrap();
    let (sent, received) = mpsc::channel(16);
    let (closed, disconnected) = mpsc::channel(16);
    let release = Arc::new(Notify::new());
    let release_task = release.clone();
    let task = tokio::spawn(async move {
        while let Ok((socket, _)) = listener.accept().await {
            let sent = sent.clone();
            let release = release_task.clone();
            let closed = closed.clone();
            tokio::spawn(async move {
                let (reader, mut writer) = socket.into_split();
                let mut lines = BufReader::new(reader).lines();
                let hello: Value =
                    serde_json::from_str(&lines.next_line().await.unwrap().unwrap()).unwrap();
                assert_eq!(hello["type"], "hello");
                assert_eq!(hello["payload"]["token"], "fixture-host-token");
                assert_eq!(hello["payload"]["clientKind"], "cli");
                writer
                    .write_all(
                        format!("{}\n", json!({"id":hello["id"],"ok":true,"payload":{}}))
                            .as_bytes(),
                    )
                    .await
                    .unwrap();
                let Ok(Some(line)) = lines.next_line().await else {
                    return;
                };
                let request: Value = serde_json::from_str(&line).unwrap();
                let _ = sent.send(request.clone()).await;
                let response = match request["type"].as_str() {
                    Some("agentProfile.list") => {
                        json!({"id":request["id"],"ok":true,"payload":{"items":[{"id":"profile","name":"Example","agentType":"codex","command":"SECRET","managedConfig":{"token":"SECRET"}}]}})
                    }
                    Some("project.list") => {
                        tokio::select! {
                            _ = release.notified() => {},
                            _ = lines.next_line() => { let _ = closed.send(()).await; return; }
                        }
                        json!({"id":request["id"],"ok":true,"payload":[{"id":"project","repoPath":"SECRET"}]})
                    }
                    Some("terminal.read") => {
                        json!({"id":request["id"],"ok":false,"error":"PRIVATE HOST ERROR: SECRET"})
                    }
                    _ => panic!("unexpected method"),
                };
                let _ = writer.write_all(format!("{response}\n").as_bytes()).await;
            });
        }
    });
    (received, release, disconnected, task)
}

#[tokio::test]
async fn signed_remote_reads_use_authenticated_host_and_never_bypass_live_policy() {
    let root = tempfile::tempdir().unwrap();
    let key = SigningKey::from_bytes(&[17; 32]);
    let (verifier, jwks_task) = fixture_keys(&key).await;
    let (mut requests, release, _disconnected, host_task) = fixture_host(root.path()).await;
    let (set_access, access) = watch::channel(McpAccess::Off);
    let executor = ReadExecutor {
        runtime_dir: root.path(),
        account_id: "fixture-account",
        runtime_id: "fixture-runtime",
        verifier: &verifier,
        access,
    };
    let id = Uuid::new_v4().to_string();
    let token = signed_call(&key, &id, "fixture-runtime", "list_agent_profiles", "read");
    assert!(matches!(
        executor
            .call(&id, &token, "list_agent_profiles", &json!({}))
            .await,
        Err(ExecuteError::Disabled)
    ));
    set_access.send(McpAccess::Read).unwrap();
    assert!(matches!(
        executor
            .call(&id, &token, "write_terminal", &json!({}))
            .await,
        Err(ExecuteError::Catalog(CatalogError::UnknownTool))
    ));
    assert!(matches!(
        executor
            .call(
                &id,
                &token,
                "list_agent_profiles",
                &json!({"method":"write"})
            )
            .await,
        Err(ExecuteError::Catalog(CatalogError::InvalidArguments))
    ));
    let wrong = signed_call(&key, &id, "other-runtime", "list_agent_profiles", "read");
    assert!(matches!(
        executor
            .call(&id, &wrong, "list_agent_profiles", &json!({}))
            .await,
        Err(ExecuteError::Admission(AdmissionError::IdentityMismatch))
    ));
    let wrong = signed_call(
        &key,
        &id,
        "fixture-runtime",
        "list_agent_profiles",
        "execute",
    );
    assert!(matches!(
        executor
            .call(&id, &wrong, "list_agent_profiles", &json!({}))
            .await,
        Err(ExecuteError::Admission(AdmissionError::AccessDenied))
    ));
    assert!(matches!(
        executor
            .call(&id, "bad-token", "list_agent_profiles", &json!({}))
            .await,
        Err(ExecuteError::InvalidGrant)
    ));
    assert!(requests.try_recv().is_err());
    let result = executor
        .call(&id, &token, "list_agent_profiles", &json!({}))
        .await
        .unwrap();
    assert_eq!(
        result["items"],
        json!([{"id":"profile","name":"Example","agentType":"codex"}])
    );
    assert!(!result.to_string().contains("SECRET"));
    assert_eq!(requests.recv().await.unwrap()["type"], "agentProfile.list");
    assert!(matches!(
        executor
            .call(&id, &token, "list_agent_profiles", &json!({}))
            .await,
        Err(ExecuteError::Admission(AdmissionError::Replayed))
    ));
    assert!(requests.try_recv().is_err());

    let id = Uuid::new_v4().to_string();
    let token = signed_call(&key, &id, "fixture-runtime", "read_terminal", "read");
    let error = executor
        .call(
            &id,
            &token,
            "read_terminal",
            &json!({"handle":"terminal-1","maxBytes":4096}),
        )
        .await
        .unwrap_err();
    assert!(matches!(error, ExecuteError::HostRejected));
    assert!(!error.to_string().contains("SECRET"));
    let read = requests.recv().await.unwrap();
    assert_eq!(read["type"], "terminal.read");
    assert_eq!(
        read["payload"],
        json!({"sessionId":"terminal-1","maxBytes":4096})
    );

    // Stop an outstanding read as soon as local consent is withdrawn.
    let id = Uuid::new_v4().to_string();
    let token = signed_call(&key, &id, "fixture-runtime", "list_projects", "read");
    let args = json!({});
    let (result, _) = tokio::join!(executor.call(&id, &token, "list_projects", &args), async {
        assert_eq!(requests.recv().await.unwrap()["type"], "project.list");
        set_access.send(McpAccess::Off).unwrap();
    });
    assert!(matches!(result, Err(ExecuteError::Disabled)));
    release.notify_waiters();
    assert!(requests.try_recv().is_err());

    // A missing Host is not started, and no control file is created.
    set_access.send(McpAccess::Read).unwrap();
    let missing = root.path().join("no-host");
    let offline = ReadExecutor {
        runtime_dir: &missing,
        ..executor
    };
    let id = Uuid::new_v4().to_string();
    let token = signed_call(&key, &id, "fixture-runtime", "list_projects", "read");
    assert!(matches!(
        offline.call(&id, &token, "list_projects", &json!({})).await,
        Err(ExecuteError::RuntimeUnavailable)
    ));
    assert!(!missing.exists());
    host_task.abort();
    jwks_task.abort();
}
