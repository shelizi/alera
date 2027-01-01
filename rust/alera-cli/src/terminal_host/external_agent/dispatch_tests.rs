use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Instant;

use alera_core::runtime::{ExternalAgentChoice, ExternalProject};
use ed25519_dalek::{Signer, SigningKey};
use tokio::sync::mpsc::unbounded_channel;

use crate::terminal_host::relay_runtime_auth::encode;
use crate::terminal_host::remote_mcp_executor::tests::fixture_keys;

use super::super::{Claim, ExternalFuture};
use super::*;

#[derive(Default)]
struct Counting(AtomicUsize);

impl ExternalToolHandler for Counting {
    fn tools(&self) -> &'static [&'static str] {
        &["work_report", "apply_patch"]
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
            now,
        )
        .await
        .unwrap();
    let project = ExternalProject {
        project_id: "project".into(),
        allow_write: true,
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
    let context = admission::context(&agent, "grant");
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

fn signed(key: &SigningKey, call_id: &str, grant_id: &str, digest: &str) -> String {
    let now = chrono::Utc::now().timestamp();
    let header = encode(
        serde_json::to_vec(&json!({"alg":"EdDSA","typ":"mcp-call+jwt","kid":"fixture"})).unwrap(),
    );
    let claims = encode(
        serde_json::to_vec(&json!({
            "iss":"https://fixture.test","sub":"account","aud":"alera-runtime-mcp",
            "iat":now,"nbf":now-5,"exp":now+120,"jti":call_id,"accountId":"account",
            "runtimeId":"runtime","grantId":grant_id,"clientId":"client",
            "clientName":"Fixture","tool":"work_list","access":"read","argsSha256":digest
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
            grant: signed(&key, &id, grant_id, &digest),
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
