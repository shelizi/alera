use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Instant;

use alera_core::runtime::{ExternalAgentChoice, ExternalProject};
use ed25519_dalek::{Signer, SigningKey};
use tokio::sync::mpsc::unbounded_channel;

use crate::terminal_host::relay_mcp::{McpLink, McpRelayConfig, MCP_CLIENT_ID};
use crate::terminal_host::relay_runtime_auth::encode;
use crate::terminal_host::relay_wire;
use crate::terminal_host::remote_mcp_executor::tests::fixture_keys;
use crate::terminal_host::remote_mcp_policy::McpAccess;

use super::super::{Claim, ExternalFuture};
use super::*;

#[derive(Default)]
struct Counting(AtomicUsize);

impl ExternalToolHandler for Counting {
    fn tools(&self) -> &'static [&'static str] {
        &["work_list", "work_report", "apply_patch"]
    }

    fn call<'a>(
        &'a self,
        _context: &'a CallContext,
        _tool: &'a str,
        _arguments: &'a Map<String, Value>,
    ) -> ExternalFuture<'a, Value> {
        let call = self.0.fetch_add(1, Ordering::SeqCst) + 1;
        Box::pin(async move { Ok(json!({ "call": call })) })
    }
}

/// Only `good` is a claim.
struct OneClaim(bool);

impl ClaimCheck for OneClaim {
    fn claim<'a>(
        &'a self,
        _context: &'a CallContext,
        claim_id: &'a str,
    ) -> ExternalFuture<'a, Claim> {
        Box::pin(async move {
            if claim_id != "good" {
                return Err(ErrorCode::ClaimInvalid.into());
            }
            Ok(Claim {
                assignment_id: "assignment".into(),
                worktree: "worktree".into(),
                base_commit: "base".into(),
                branch: "branch".into(),
                writable: self.0,
            })
        })
    }
}

fn arguments(claim: &str, request: &str, summary: &str) -> Map<String, Value> {
    let value = json!({ "claimId": claim, "requestId": request, "summary": summary });
    value.as_object().unwrap().clone()
}

#[test]
fn the_digest_ignores_the_claim_and_the_order_of_fields() {
    let first = arguments("one", "request-1", "done");
    let second = arguments("two", "request-1", "done");
    assert_eq!(arguments_digest(&first), arguments_digest(&second));
    let other = arguments("one", "request-1", "other");
    assert_ne!(arguments_digest(&first), arguments_digest(&other));
}

#[test]
fn an_unfinished_record_of_an_earlier_process_is_unknown() {
    let key = key("earlier", "commit", "request-1");
    let mut record = ExternalRequestRecord {
        assignment_id: "earlier".into(),
        args_sha256: "same".into(),
        state: "started".into(),
        result: None,
    };
    let code =
        |record: &ExternalRequestRecord, digest| replay(&key, record, digest).unwrap_err().code;
    assert_eq!(code(&record, "same"), ErrorCode::OutcomeUnknown);
    assert_eq!(code(&record, "other"), ErrorCode::IdempotencyConflict);
    {
        let _running = Running::take(&key).unwrap();
        assert_eq!(code(&record, "same"), ErrorCode::InProgress);
    }
    record.state = "done".into();
    record.result = Some(json!({ "error": { "code": "stale_file" } }).to_string());
    assert_eq!(code(&record, "same"), ErrorCode::StaleFile);
}

#[test]
fn the_rate_is_limited_for_each_agent() {
    let now = Instant::now();
    for _ in 0..admission::CALLS_A_MINUTE {
        assert!(admission::take_rate("rate-test", now));
    }
    assert!(!admission::take_rate("rate-test", now));
    assert!(admission::take_rate("another-agent", now));
    let later = now + std::time::Duration::from_secs(60);
    assert!(admission::take_rate("rate-test", later));
}

#[test]
fn the_audit_keeps_paths_and_nothing_else() {
    let value = json!({"claimId":"secret","changes":[
        {"op":"create","path":"a.txt","content":"private"}]});
    let path = audit_path(value.as_object().unwrap());
    assert_eq!(path.as_deref(), Some("a.txt"));
}

async fn dispatcher(
    writable: bool,
) -> (
    tempfile::TempDir,
    Arc<ExternalDispatcher>,
    Arc<Counting>,
    CallContext,
) {
    let dir = tempfile::tempdir().unwrap();
    let store = RuntimeStore::open_for_test(dir.path()).await.unwrap();
    let now = chrono::Utc::now();
    store
        .see_external_grant("grant", "Dot", true, now)
        .await
        .unwrap();
    let agent = store
        .confirm_external_grant(
            "grant",
            ExternalAgentChoice::New {
                agent_id: "agent".into(),
                display_name: "Dot".into(),
            },
            true,
            now,
        )
        .await
        .unwrap();
    let project = ExternalProject {
        project_id: "project".into(),
        allow_write: true,
        allow_commands: false,
    };
    store
        .set_external_access(0, true, &[project], &[], now)
        .await
        .unwrap();
    sqlx::query("INSERT INTO botAssignments(id,botId,chatId,title,task,projectId,workspaceId,workspaceInstanceId,workspaceName,profileId,profileName,agentType,state,createdAt,updatedAt) VALUES('assignment','user','chat','Title','Task','project','workspace','instance','name','external:agent','Dot','external','running',?,?)")
        .bind(now.to_rfc3339())
        .bind(now.to_rfc3339())
        .execute(store.pool())
        .await
        .unwrap();
    let handler = Arc::new(Counting::default());
    let claims = Arc::new(GuardedClaims {
        store: store.clone(),
        inner: Arc::new(OneClaim(writable)),
    });
    let (inbox, _commands) = unbounded_channel();
    let handlers: Vec<Arc<dyn ExternalToolHandler>> = vec![handler.clone()];
    let dispatcher = Arc::new(ExternalDispatcher::with_parts(
        store, inbox, handlers, claims,
    ));
    let context = admission::context(&agent, "grant", true);
    (dir, dispatcher, handler, context)
}

#[tokio::test]
async fn a_repeat_gets_the_first_result_until_the_grant_is_revoked() {
    let (_dir, dispatcher, handler, context) = dispatcher(true).await;
    let report = |claim: &str, request: &str| {
        dispatcher.clone().execute(
            context.clone(),
            "work_report".into(),
            arguments(claim, request, "done"),
        )
    };
    assert_eq!(report("good", "request-1").await.unwrap()["call"], 1);
    assert_eq!(report("good", "request-1").await.unwrap()["call"], 1);
    assert_eq!(handler.0.load(Ordering::SeqCst), 1);
    let refused = report("gone", "request-2").await.unwrap_err();
    assert_eq!(refused.code, ErrorCode::ClaimInvalid);
    dispatcher.revoke_grant("grant").await;
    // A new request of a revoked grant does not reach the handler.
    let revoked = report("good", "request-3").await.unwrap_err();
    assert_eq!(revoked.code, ErrorCode::AccessDenied);
    assert_eq!(handler.0.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn a_read_only_project_refuses_file_changes() {
    let (_dir, dispatcher, handler, context) = dispatcher(false).await;
    let refused = dispatcher
        .execute(
            context,
            "apply_patch".into(),
            arguments("good", "request-1", ""),
        )
        .await
        .unwrap_err();
    assert_eq!(refused.code, ErrorCode::WriteDisabled);
    assert_eq!(handler.0.load(Ordering::SeqCst), 0);
}

fn signed(
    key: &SigningKey,
    call_id: &str,
    grant_id: &str,
    digest: &str,
    (account, runtime): (&str, &str),
) -> String {
    let now = chrono::Utc::now().timestamp();
    let header = encode(
        serde_json::to_vec(&json!({"alg":"EdDSA","typ":"mcp-call+jwt","kid":"fixture"})).unwrap(),
    );
    let claims = encode(
        serde_json::to_vec(&json!({
            "iss":"https://fixture.test","sub":account,"aud":"alera-runtime-mcp",
            "iat":now,"nbf":now-5,"exp":now+120,"jti":call_id,"accountId":account,
            "runtimeId":runtime,"grantId":grant_id,"clientId":"client",
            "clientName":"Fixture","tool":"work_list","access":"read","canWrite":true,"argsSha256":digest
        }))
        .unwrap(),
    );
    let input = format!("{header}.{claims}");
    format!("{input}.{}", encode(key.sign(input.as_bytes()).to_bytes()))
}

#[tokio::test]
async fn a_call_needs_the_switch_the_digest_and_a_confirmed_grant() {
    let (_dir, dispatcher, _handler, _context) = dispatcher(true).await;
    let key = SigningKey::from_bytes(&[23; 32]);
    let (verifier, server) = fixture_keys(&key).await;
    let call = |grant_id: &str, digest: String| {
        let id = uuid::Uuid::new_v4().to_string();
        let call = IncomingCall {
            grant: signed(&key, &id, grant_id, &digest, ("account", "runtime")),
            call_id: id,
            account_id: "account".into(),
            runtime_id: "runtime".into(),
            tool: "work_list".into(),
            arguments_json: "{}".into(),
        };
        dispatcher.clone().call(call, verifier.clone())
    };
    let digest = sha256_hex(b"{}");
    let wrong = call("grant", sha256_hex(b"{ }")).await.unwrap_err();
    assert_eq!(wrong.code, ErrorCode::CallGrantInvalid);
    let unknown = call("new-grant", digest.clone()).await.unwrap_err();
    assert_eq!(unknown.code, ErrorCode::AgentUnconfirmed);
    dispatcher.store.disable_external_access().await.unwrap();
    let off = call("grant", digest).await.unwrap_err();
    assert_eq!(off.code, ErrorCode::ExternalDisabled);
    server.abort();
}

#[tokio::test]
async fn the_access_of_a_call_is_the_stricter_of_the_agent_and_the_grant() {
    let (_dir, dispatcher, handler, context) = dispatcher(true).await;
    dispatcher
        .store
        .update_external_agent("agent", None, Some(false), None)
        .await
        .unwrap();
    let mut agent = dispatcher
        .store
        .external_agent("agent")
        .await
        .unwrap()
        .unwrap();
    let narrowed = admission::context(&agent, "grant", true);
    assert_eq!(narrowed.access, ExternalAccess::Read);
    agent.can_write = true;
    let read_only = admission::context(&agent, "grant", false);
    assert_eq!(read_only.access, ExternalAccess::Read);
    // A context made before the Agent was narrowed writes nothing either.
    assert_eq!(context.access, ExternalAccess::Write);
    let refused = dispatcher
        .execute(
            context,
            "apply_patch".into(),
            arguments("good", "request-1", ""),
        )
        .await
        .unwrap_err();
    assert_eq!(refused.code, ErrorCode::WriteDisabled);
    assert_eq!(handler.0.load(Ordering::SeqCst), 0);
}

#[tokio::test]
async fn version_two_frames_go_through_the_relay_link() {
    let (dir, dispatcher, handler, _context) = dispatcher(true).await;
    let key = SigningKey::from_bytes(&[24; 32]);
    let (verifier, server) = fixture_keys(&key).await;
    let mut link = McpLink::new(
        Some(McpRelayConfig {
            runtime_dir: dir.path().to_owned(),
            access: tokio::sync::watch::channel(McpAccess::Off).1,
            external: Some(dispatcher.clone()),
        }),
        "account".into(),
        "runtime".into(),
        verifier,
    );
    let call = |grant: &str, arguments: Option<&str>| {
        let id = uuid::Uuid::new_v4().to_string();
        let digest = sha256_hex(arguments.unwrap_or("{}").as_bytes());
        let mut frame = json!({
            "type":"mcp.call","v":2,"id":id,"tool":"work_list","timeoutMs":15000,
            "grant":signed(&key, &id, grant, &digest, ("account", "runtime")),
        });
        if let Some(arguments) = arguments {
            frame["argumentsJson"] = json!(arguments);
        }
        serde_json::to_vec(&frame).unwrap()
    };

    assert!(link
        .handle_frame(&call("grant", Some("{}")))
        .unwrap()
        .is_none());
    let reply = answer(&mut link).await;
    assert_eq!(reply["type"], "mcp.result");
    assert_eq!(reply["result"]["structuredContent"]["call"], 1);

    let missing = link.handle_frame(&call("grant", None)).unwrap().unwrap();
    assert_eq!(decode(&missing)["error"]["code"], "invalid_arguments");
    let unreadable = json!({"type":"mcp.call","v":2,"id":"unreadable","grant":7});
    let reply = link
        .handle_frame(&serde_json::to_vec(&unreadable).unwrap())
        .unwrap()
        .unwrap();
    assert_eq!(decode(&reply)["error"]["code"], "invalid_arguments");

    let cancelled = call("grant", Some("{}"));
    let id = decode_call(&cancelled);
    assert!(link.handle_frame(&cancelled).unwrap().is_none());
    let cancel = serde_json::to_vec(&json!({"type":"mcp.cancel","id":id})).unwrap();
    assert!(link.handle_frame(&cancel).unwrap().is_none());
    assert_eq!(answer(&mut link).await["error"]["code"], "timeout");

    for grant in ["grant", "never-seen"] {
        let revoke = json!({"type":"mcp.revoke","grantId":grant});
        assert!(link
            .handle_frame(&serde_json::to_vec(&revoke).unwrap())
            .unwrap()
            .is_none());
        let reply = answer(&mut link).await;
        assert_eq!(reply, json!({"type":"mcp.revoked","grantId":grant}));
    }
    assert!(!link.has_pending());
    assert!(link
        .handle_frame(&call("grant", Some("{}")))
        .unwrap()
        .is_none());
    assert_eq!(answer(&mut link).await["error"]["code"], "access_denied");
    assert_eq!(handler.0.load(Ordering::SeqCst), 1);
    server.abort();
}

fn decode(frame: &[u8]) -> Value {
    let (id, payload) = relay_wire::unwrap(frame).unwrap();
    assert_eq!(id, MCP_CLIENT_ID);
    serde_json::from_slice(payload).unwrap()
}

fn decode_call(payload: &[u8]) -> String {
    let frame: Value = serde_json::from_slice(payload).unwrap();
    frame["id"].as_str().unwrap().to_owned()
}

async fn answer(link: &mut McpLink) -> Value {
    let frame = tokio::time::timeout(std::time::Duration::from_secs(5), link.next_result())
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    decode(&frame)
}

/// Every call waits until the test lets it go.
struct Slow(Arc<tokio::sync::Semaphore>);

impl ExternalToolHandler for Slow {
    fn tools(&self) -> &'static [&'static str] {
        &["work_list"]
    }

    fn call<'a>(
        &'a self,
        _context: &'a CallContext,
        _tool: &'a str,
        _arguments: &'a Map<String, Value>,
    ) -> ExternalFuture<'a, Value> {
        Box::pin(async move {
            let _go = self.0.acquire().await;
            Ok(json!({}))
        })
    }
}

#[tokio::test]
async fn work_nobody_waits_for_still_takes_its_place() {
    let dir = tempfile::tempdir().unwrap();
    let store = RuntimeStore::open_for_test(dir.path()).await.unwrap();
    let (inbox, _commands) = unbounded_channel();
    let gate = Arc::new(tokio::sync::Semaphore::new(0));
    let dispatcher = Arc::new(ExternalDispatcher::with_parts(
        store,
        inbox,
        vec![Arc::new(Slow(gate.clone()))],
        Arc::new(OneClaim(true)),
    ));
    let call = || {
        let context = CallContext {
            agent_id: "agent".into(),
            grant_id: "grant".into(),
            access: ExternalAccess::Write,
            now: chrono::Utc::now(),
        };
        dispatcher
            .clone()
            .execute(context, "work_list".into(), Map::new())
    };
    let soon = std::time::Duration::from_millis(50);
    for _ in 0..RUNNING_CALLS {
        assert!(tokio::time::timeout(soon, call()).await.is_err());
    }
    assert_eq!(call().await.unwrap_err().code, ErrorCode::RuntimeBusy);
    gate.add_permits(RUNNING_CALLS + 1);
    while dispatcher.slots.available_permits() < RUNNING_CALLS {
        tokio::time::sleep(soon).await;
    }
    assert!(call().await.is_ok());
}
