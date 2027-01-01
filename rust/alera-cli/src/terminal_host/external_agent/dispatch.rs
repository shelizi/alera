//! Admission, idempotency, audit and routing of one call to its handler.

use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::{Arc, LazyLock, Mutex};

use alera_core::runtime::{
    ExternalAuditEntry, ExternalRequestKey, ExternalRequestRecord, RuntimeStore,
};
use serde_json::{json, Map, Value};
use tokio::sync::mpsc::UnboundedSender;
use tokio::sync::Semaphore;

use super::super::relay_runtime_auth::GrantVerifier;
use super::super::server::ServerCommand;
use super::admission::{self, internal, profile_of, sha256_hex, GuardedClaims, IncomingCall};
use super::{
    files, tools, work, CallContext, ClaimCheck, ErrorCode, ExternalAccess, ExternalError,
    ExternalToolHandler,
};

/// A stored result above this is not kept, and a repeat answers that the
/// outcome is unknown.
const MAX_STORED_RESULT_BYTES: usize = 32 * 1024;
const MAX_AUDIT_PATH_CHARS: usize = 512;
const CHANGING_FILE_TOOLS: [&str; 2] = ["apply_patch", "commit"];
/// Calls whose work may run at once.
const RUNNING_CALLS: usize = 4;

pub(in crate::terminal_host) struct ExternalDispatcher {
    store: RuntimeStore,
    inbox: UnboundedSender<ServerCommand>,
    handlers: Vec<Arc<dyn ExternalToolHandler>>,
    claims: Arc<dyn ClaimCheck>,
    slots: Arc<Semaphore>,
}

/// The keys of the calls this process is running. A `started` record that is
/// not here was left by an earlier process, so its outcome is unknown.
static RUNNING: LazyLock<Mutex<HashSet<(String, String, String)>>> =
    LazyLock::new(Default::default);

struct Running((String, String, String));

impl Running {
    fn take(key: &ExternalRequestKey) -> Option<Self> {
        let key = (
            key.assignment_id.clone(),
            key.tool.clone(),
            key.request_id.clone(),
        );
        let mut running = RUNNING.lock().unwrap_or_else(|error| error.into_inner());
        running.insert(key.clone()).then(|| Self(key))
    }

    fn holds(key: &ExternalRequestKey) -> bool {
        let running = RUNNING.lock().unwrap_or_else(|error| error.into_inner());
        running.contains(&(
            key.assignment_id.clone(),
            key.tool.clone(),
            key.request_id.clone(),
        ))
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        let mut running = RUNNING.lock().unwrap_or_else(|error| error.into_inner());
        running.remove(&self.0);
    }
}

impl ExternalDispatcher {
    pub(in crate::terminal_host) fn new(
        store: RuntimeStore,
        inbox: UnboundedSender<ServerCommand>,
        runtime_dir: PathBuf,
    ) -> Self {
        let work = Arc::new(work::WorkTools {
            store: store.clone(),
        });
        let claims: Arc<dyn ClaimCheck> = Arc::new(GuardedClaims {
            store: store.clone(),
            inner: work.clone(),
        });
        let files = Arc::new(files::FileTools {
            claims: claims.clone(),
            store: store.clone(),
            runtime_dir,
        });
        let commands = Arc::new(super::commands::CommandTools {
            claims: claims.clone(),
            store: store.clone(),
        });
        let handlers: Vec<Arc<dyn ExternalToolHandler>> = vec![work, files, commands];
        Self::with_parts(store, inbox, handlers, claims)
    }

    pub(super) fn with_parts(
        store: RuntimeStore,
        inbox: UnboundedSender<ServerCommand>,
        handlers: Vec<Arc<dyn ExternalToolHandler>>,
        claims: Arc<dyn ClaimCheck>,
    ) -> Self {
        Self {
            store,
            inbox,
            handlers,
            claims,
            slots: Arc::new(Semaphore::new(RUNNING_CALLS)),
        }
    }

    /// A call that may change something goes on when its caller stops waiting,
    /// and the same requestId then gets its result.
    pub(in crate::terminal_host) async fn call(
        self: Arc<Self>,
        call: IncomingCall,
        verifier: GrantVerifier,
    ) -> Result<Value, ExternalError> {
        let claims = admission::verify(&call, &verifier).await?;
        let mut pending_is_new = false;
        let admitted = admission::admit(&self.store, &call, &claims, &mut pending_is_new).await;
        if pending_is_new {
            let _ = self.inbox.send(ServerCommand::ExternalAccessChanged);
        }
        let admitted = match admitted {
            Ok(admitted) => admitted,
            Err(error) => {
                let agent = self.store.active_external_agent(&claims.grant_id).await;
                let agent = agent.ok().flatten().map(|agent| agent.agent_id);
                let entry = audit_entry(
                    &agent.unwrap_or_default(),
                    &claims.grant_id,
                    &call.tool,
                    error.code.as_str(),
                );
                self.record(entry).await;
                return Err(error);
            }
        };
        let context = admission::context(&admitted.agent, &claims.grant_id, claims.can_write);
        self.execute(context, call.tool, admitted.arguments).await
    }

    pub(super) async fn execute(
        self: Arc<Self>,
        context: CallContext,
        tool: String,
        arguments: Map<String, Value>,
    ) -> Result<Value, ExternalError> {
        // Held by the work itself, not by whoever waits for it: a call that
        // timed out or was cancelled goes on reading or writing.
        let slot = self
            .slots
            .clone()
            .try_acquire_owned()
            .map_err(|_| ErrorCode::RuntimeBusy)?;
        let run = async move {
            let _slot = slot;
            let mut assignment = None;
            let result = self.run(&context, &tool, &arguments, &mut assignment).await;
            let code = result
                .as_ref()
                .err()
                .map_or("ok", |error| error.code.as_str());
            let mut entry = audit_entry(&context.agent_id, &context.grant_id, &tool, code);
            entry.assignment_id = assignment;
            entry.path = audit_path(&arguments);
            self.record(entry).await;
            result
        };
        tokio::spawn(run)
            .await
            .unwrap_or_else(|_| Err(ErrorCode::Internal.into()))
    }

    /// For `mcp.revoke`. True once it is stored, and calls of the grant are
    /// refused from then on.
    pub(in crate::terminal_host) async fn revoke_grant(&self, grant_id: &str) -> bool {
        if let Err(error) = self
            .store
            .revoke_external_grant(grant_id, chrono::Utc::now())
            .await
        {
            tracing::warn!(%error, "external grant could not be revoked");
            return false;
        }
        let _ = self.inbox.send(ServerCommand::ExternalAccessChanged);
        // The cloud hears of it only once the changes that had begun are done.
        super::drain_worktree_locks().await;
        true
    }

    async fn record(&self, entry: ExternalAuditEntry) {
        if let Err(error) = self
            .store
            .add_external_audit(&entry, chrono::Utc::now())
            .await
        {
            tracing::warn!(%error, "external agent audit failed");
        }
    }

    async fn run(
        &self,
        context: &CallContext,
        tool: &str,
        arguments: &Map<String, Value>,
        assignment: &mut Option<String>,
    ) -> Result<Value, ExternalError> {
        let handler = self
            .handlers
            .iter()
            .find(|handler| handler.tools().contains(&tool))
            .ok_or(ErrorCode::InvalidArguments)?;
        let Some(claim_id) = arguments.get("claimId").and_then(Value::as_str) else {
            return handler.call(context, tool, arguments).await;
        };
        let claim_hash = sha256_hex(claim_id.as_bytes());
        let request_id = arguments.get("requestId").and_then(Value::as_str);
        let args_sha256 = arguments_digest(arguments);
        // Before the claim: a report ends its claim, and its answer may be lost.
        if let Some(request_id) = request_id {
            let record = self
                .store
                .external_request_by_claim(&claim_hash, tool, request_id)
                .await
                .map_err(internal)?;
            if let Some(record) = record {
                if self.still_own(context, &record.assignment_id).await? {
                    *assignment = Some(record.assignment_id.clone());
                    let key = key(&record.assignment_id, tool, request_id);
                    return replay(&key, &record, &args_sha256);
                }
            }
        }
        let claim = self.claims.claim(context, claim_id).await?;
        *assignment = Some(claim.assignment_id.clone());
        if CHANGING_FILE_TOOLS.contains(&tool)
            && (context.access == ExternalAccess::Read || !claim.writable)
        {
            return Err(ErrorCode::WriteDisabled.into());
        }
        let Some(request_id) = request_id else {
            return handler.call(context, tool, arguments).await;
        };
        let key = key(&claim.assignment_id, tool, request_id);
        // The same requestId with the claim taken after a lost one.
        if let Some(record) = self.store.external_request(&key).await.map_err(internal)? {
            return replay(&key, &record, &args_sha256);
        }
        let _running = Running::take(&key).ok_or(ErrorCode::InProgress)?;
        let started = self
            .store
            .begin_external_request(&key, &claim_hash, &args_sha256, context.now)
            .await
            .map_err(internal)?;
        if !started {
            return Err(ErrorCode::InProgress.into());
        }
        let result = handler.call(context, tool, arguments).await;
        let stored = match &result {
            Ok(value) => Some(json!({ "ok": value }).to_string()),
            Err(error) if error.applied.is_empty() && changed_nothing(error.code) => None,
            Err(error) => Some(
                json!({ "error": { "code": error.code.as_str(), "applied": error.applied } })
                    .to_string(),
            ),
        };
        let kept = match stored {
            Some(stored) => {
                let stored = (stored.len() <= MAX_STORED_RESULT_BYTES).then_some(stored);
                self.store
                    .finish_external_request(&key, "done", stored.as_deref())
                    .await
            }
            None => self.store.forget_external_request(&key).await,
        };
        if let Err(error) = kept {
            tracing::warn!(%error, "external request result was not stored");
        }
        result
    }

    /// Whether the work of a stored answer is still this Agent's to read.
    async fn still_own(
        &self,
        context: &CallContext,
        assignment_id: &str,
    ) -> Result<bool, ExternalError> {
        let assignment = self
            .store
            .bot_assignment(assignment_id)
            .await
            .map_err(internal)?
            .filter(|assignment| assignment.profile_id == profile_of(&context.agent_id));
        let Some(assignment) = assignment else {
            return Ok(false);
        };
        Ok(self
            .store
            .external_project(&assignment.project_id)
            .await
            .map_err(internal)?
            .is_some())
    }
}

/// Refusals that may be gone the next time, so the requestId stays free.
fn changed_nothing(code: ErrorCode) -> bool {
    code.retryable()
        || matches!(
            code,
            ErrorCode::ExternalDisabled
                | ErrorCode::AccessDenied
                | ErrorCode::WriteDisabled
                | ErrorCode::ProjectNotShared
                | ErrorCode::ClaimInvalid
                | ErrorCode::LeaseExpired
                | ErrorCode::WaitingForAnswer
                | ErrorCode::WorkClosed
                | ErrorCode::CommandsDisabled
        )
}

fn key(assignment_id: &str, tool: &str, request_id: &str) -> ExternalRequestKey {
    ExternalRequestKey {
        assignment_id: assignment_id.to_owned(),
        tool: tool.to_owned(),
        request_id: request_id.to_owned(),
    }
}

fn replay(
    key: &ExternalRequestKey,
    record: &ExternalRequestRecord,
    args_sha256: &str,
) -> Result<Value, ExternalError> {
    if record.args_sha256 != args_sha256 {
        return Err(ErrorCode::IdempotencyConflict.into());
    }
    if record.state == "started" && Running::holds(key) {
        return Err(ErrorCode::InProgress.into());
    }
    let mut stored: Value = record
        .result
        .as_deref()
        .filter(|_| record.state == "done")
        .and_then(|result| serde_json::from_str(result).ok())
        .ok_or(ErrorCode::OutcomeUnknown)?;
    if let Some(error) = stored.get("error") {
        let code = error["code"]
            .as_str()
            .and_then(ErrorCode::parse)
            .unwrap_or(ErrorCode::Internal);
        let applied = serde_json::from_value(error["applied"].clone()).unwrap_or_default();
        return Err(ExternalError { code, applied });
    }
    Ok(stored["ok"].take())
}

/// Without the claimId, which is another one after the work was claimed again.
fn arguments_digest(arguments: &Map<String, Value>) -> String {
    fn sorted(value: &Value) -> Value {
        match value {
            Value::Object(fields) => {
                let mut names: Vec<&String> = fields.keys().collect();
                names.sort();
                Value::Array(
                    names
                        .into_iter()
                        .map(|name| json!([name, sorted(&fields[name])]))
                        .collect(),
                )
            }
            Value::Array(items) => json!({ "items": items.iter().map(sorted).collect::<Vec<_>>() }),
            other => other.clone(),
        }
    }
    let mut arguments = arguments.clone();
    arguments.remove("claimId");
    sha256_hex(sorted(&Value::Object(arguments)).to_string().as_bytes())
}

fn audit_entry(agent_id: &str, grant_id: &str, tool: &str, code: &str) -> ExternalAuditEntry {
    ExternalAuditEntry {
        agent_id: agent_id.to_owned(),
        grant_id: grant_id.to_owned(),
        // A name the caller made up would make every failure a new row.
        tool: match tools().iter().any(|spec| spec.name == tool) {
            true => tool.to_owned(),
            false => "unknown".to_owned(),
        },
        code: code.to_owned(),
        ..Default::default()
    }
}

/// The paths a call names, never anything it carries.
fn audit_path(arguments: &Map<String, Value>) -> Option<String> {
    let mut paths = Vec::new();
    paths.extend(arguments.get("path").and_then(Value::as_str));
    for change in arguments
        .get("changes")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        paths.extend(change["path"].as_str());
    }
    for path in arguments
        .get("paths")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        paths.extend(path.as_str());
    }
    let joined: String = paths
        .join(", ")
        .chars()
        .take(MAX_AUDIT_PATH_CHARS)
        .collect();
    (!joined.is_empty()).then_some(joined)
}

#[cfg(test)]
#[path = "end_to_end_tests.rs"]
mod end_to_end_tests;
#[cfg(test)]
#[path = "dispatch_tests.rs"]
mod tests;
