//! Connection-owned Remote MCP multiplexing. Dropping the link drops every
//! in-flight read future; only a trusted relay owner supplies configuration.
use super::{
    external_agent::{ErrorCode, ExternalDispatcher, ExternalError, IncomingCall},
    relay_runtime_auth::GrantVerifier,
    relay_wire,
    remote_mcp_catalog::CatalogError,
    remote_mcp_executor::{ExecuteError, ReadExecutor},
    remote_mcp_policy::{AdmissionError, McpAccess},
};
use futures_util::{
    future::{AbortHandle, Abortable},
    stream::FuturesUnordered,
    StreamExt,
};
use serde::Deserialize;
use serde_json::{json, Value};
use std::{
    collections::HashMap, future::Future, path::PathBuf, pin::Pin, sync::Arc, time::Duration,
};
use tokio::sync::watch;

pub(super) const MCP_CLIENT_ID: &str = "~mcp";
const MAX_IN_FLIGHT: usize = 4;
const MAX_CALL_BYTES: usize = 256 * 1024;
const MAX_EXTERNAL_RESULT_BYTES: usize = 256 * 1024;
const MAX_EXTERNAL_TIMEOUT_MS: u64 = 30_000;
const MAX_RESULT_FRAME_BYTES: usize = 1024 * 1024;
const MAX_REVOKING: usize = 64;
const MAX_GRANT_ID_BYTES: usize = 256;

#[derive(Clone)]
pub(super) struct McpRelayConfig {
    pub(super) runtime_dir: PathBuf,
    pub(super) access: watch::Receiver<McpAccess>,
    /// Answers version 2 calls. It checks the settings of each call itself.
    pub(super) external: Option<Arc<ExternalDispatcher>>,
}

#[derive(Deserialize)]
#[serde(tag = "type", deny_unknown_fields)]
enum Incoming {
    #[serde(rename = "mcp.call")]
    Call {
        id: String,
        grant: String,
        tool: String,
        #[serde(default = "empty_arguments")]
        arguments: Value,
        #[serde(default, rename = "timeoutMs")]
        timeout_ms: Option<u64>,
        #[serde(default)]
        v: Option<u8>,
        #[serde(default, rename = "argumentsJson")]
        arguments_json: Option<String>,
    },
    #[serde(rename = "mcp.revoke")]
    Revoke {
        #[serde(rename = "grantId")]
        grant_id: String,
    },
    #[serde(rename = "mcp.cancel")]
    Cancel { id: String },
}

fn empty_arguments() -> Value {
    json!({})
}
fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 128
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-_.:".contains(&b))
}

#[derive(Clone, Copy, Debug)]
struct Failure {
    code: &'static str,
    message: &'static str,
}

const CANCELLED: Failure = Failure {
    code: "cancelled",
    message: "The call was cancelled.",
};
const DISABLED: Failure = Failure {
    code: "access_denied",
    message: "Remote MCP is disabled on this runtime.",
};
const INVALID: Failure = Failure {
    code: "invalid_call",
    message: "The call request is invalid.",
};
const BUSY: Failure = Failure {
    code: "runtime_busy",
    message: "The runtime is busy; request a new grant and try again.",
};
const TIMEOUT: Failure = Failure {
    code: "timeout",
    message: "The runtime did not answer in time.",
};

/// A version 2 call is only answered with the codes of the interface.
fn external_failure(code: ErrorCode) -> Failure {
    Failure {
        code: code.as_str(),
        message: code.message(),
    }
}

fn invalid(version_two: bool) -> Failure {
    if version_two {
        external_failure(ErrorCode::InvalidArguments)
    } else {
        INVALID
    }
}

fn failure(error: ExecuteError) -> Failure {
    match error {
        ExecuteError::Catalog(CatalogError::UnknownTool) => Failure {
            code: "tool_unavailable",
            message: "This runtime does not provide that tool.",
        },
        ExecuteError::Catalog(CatalogError::InvalidArguments) => Failure {
            code: "invalid_arguments",
            message: "Tool arguments do not match the schema.",
        },
        ExecuteError::Catalog(CatalogError::InvalidResponse | CatalogError::ResultTooLarge) => {
            Failure {
                code: "invalid_result",
                message: "The runtime result is invalid or too large.",
            }
        }
        ExecuteError::Admission(AdmissionError::AccessDenied) | ExecuteError::Disabled => DISABLED,
        ExecuteError::Admission(AdmissionError::Capacity) | ExecuteError::Busy => BUSY,
        ExecuteError::Admission(_) | ExecuteError::InvalidGrant => Failure {
            code: "call_grant_invalid",
            message: "The call grant is invalid, expired or already used.",
        },
        ExecuteError::RuntimeUnavailable => Failure {
            code: "runtime_offline",
            message: "The running runtime is unavailable.",
        },
        ExecuteError::HostRejected => Failure {
            code: "runtime_error",
            message: "The runtime refused the read request.",
        },
        ExecuteError::Timeout => TIMEOUT,
    }
}

type Outcome = Result<Value, Failure>;
/// The id of a call, or none for a revocation, and what to send back.
type Answer = (Option<String>, anyhow::Result<Option<Vec<u8>>>);
type PendingCall = Pin<Box<dyn Future<Output = Answer> + Send>>;

pub(super) struct McpLink {
    config: Option<McpRelayConfig>,
    account_id: String,
    runtime_id: String,
    verifier: GrantVerifier,
    pending: HashMap<String, AbortHandle>,
    calls: FuturesUnordered<PendingCall>,
    /// Revocations in `calls`, which do not count as calls.
    revoking: usize,
}

impl McpLink {
    pub(super) fn new(
        config: Option<McpRelayConfig>,
        account_id: String,
        runtime_id: String,
        verifier: GrantVerifier,
    ) -> Self {
        Self {
            config,
            account_id,
            runtime_id,
            verifier,
            pending: HashMap::new(),
            calls: FuturesUnordered::new(),
            revoking: 0,
        }
    }

    pub(super) fn has_pending(&self) -> bool {
        !self.pending.is_empty() || self.revoking > 0
    }

    /// An oversized control frame is a protocol violation. Never allocate
    /// unbounded tasks or parse oversized input.
    pub(super) fn handle_frame(&mut self, payload: &[u8]) -> anyhow::Result<Option<Vec<u8>>> {
        if payload.len() > MAX_CALL_BYTES {
            anyhow::bail!("remote MCP call frame exceeds supported size");
        }
        let message = match serde_json::from_slice::<Incoming>(payload) {
            Ok(message) => message,
            Err(_) => {
                return readable_call_id(payload)
                    .filter(|(id, _)| !self.pending.contains_key(id))
                    .map(|(id, version_two)| result_frame(&id, Err(invalid(version_two))))
                    .transpose()
            }
        };
        match message {
            Incoming::Cancel { id } => {
                if valid_id(&id) {
                    if let Some(handle) = self.pending.get(&id) {
                        handle.abort();
                    }
                }
                Ok(None)
            }
            Incoming::Revoke { grant_id } => {
                self.start_revoke(grant_id);
                Ok(None)
            }
            Incoming::Call {
                id,
                grant,
                tool,
                arguments,
                timeout_ms,
                v,
                arguments_json,
            } => {
                if !valid_id(&id) {
                    return Ok(None);
                }
                // In-flight duplicates cannot replace or settle the original.
                if self.pending.contains_key(&id) {
                    return Ok(None);
                }
                if grant.is_empty()
                    || grant.len() > 16 * 1024
                    || !valid_id(&tool)
                    || !arguments.is_object()
                    || timeout_ms.is_some_and(|v| v == 0 || v > 600_000)
                {
                    return Ok(Some(result_frame(&id, Err(invalid(v == Some(2))))?));
                }
                if v == Some(2) {
                    return self.start_external(id, grant, tool, arguments_json, timeout_ms);
                }
                let Some(mut config) = self
                    .config
                    .clone()
                    .filter(|c| c.access.has_changed().is_ok())
                else {
                    return Ok(Some(result_frame(&id, Err(DISABLED))?));
                };
                if *config.access.borrow_and_update() == McpAccess::Off {
                    return Ok(Some(result_frame(&id, Err(DISABLED))?));
                }
                if self.pending.len() >= MAX_IN_FLIGHT {
                    return Ok(Some(result_frame(&id, Err(BUSY))?));
                }
                let (abort, registration) = AbortHandle::new_pair();
                self.pending.insert(id.clone(), abort);
                let account_id = self.account_id.clone();
                let runtime_id = self.runtime_id.clone();
                let verifier = self.verifier.clone();
                let deadline = tokio::time::Instant::now()
                    + Duration::from_millis(timeout_ms.unwrap_or(15_000).min(15_000));
                let mut lifecycle = config.access.clone();
                // No detached Tokio tasks can outlive the relay connection.
                self.calls.push(Box::pin(async move {
                    let call = async {
                        let executor = ReadExecutor {
                            runtime_dir: &config.runtime_dir, account_id: &account_id,
                            runtime_id: &runtime_id, verifier: &verifier, access: config.access,
                        };
                        tokio::select! {
                            biased;
                            _ = lifecycle.changed() => Err(DISABLED),
                            _ = tokio::time::sleep_until(deadline) => Err(TIMEOUT),
                            result = executor.call(&id, &grant, &tool, &arguments) => result.map_err(failure),
                        }
                    };
                    let outcome = Abortable::new(call, registration).await.unwrap_or(Err(CANCELLED));
                    let frame = result_frame(&id, outcome).map(Some);
                    (Some(id), frame)
                }));
                Ok(None)
            }
        }
    }

    pub(super) async fn next_result(&mut self) -> anyhow::Result<Option<Vec<u8>>> {
        let Some((id, frame)) = self.calls.next().await else {
            return Ok(None);
        };
        match id {
            Some(id) => {
                self.pending.remove(&id);
            }
            None => self.revoking -= 1,
        }
        frame
    }

    fn external(&self) -> Option<Arc<ExternalDispatcher>> {
        self.config.as_ref()?.external.clone()
    }

    /// The cloud hears of a revocation only after it is stored here, and sends
    /// it again after a reconnect until then. An unknown grant is stored too.
    fn start_revoke(&mut self, grant_id: String) {
        let Some(external) = self.external() else {
            return;
        };
        if grant_id.is_empty()
            || grant_id.len() > MAX_GRANT_ID_BYTES
            || self.revoking >= MAX_REVOKING
        {
            return;
        }
        // Its own task, so that a lost connection does not stop the write.
        let name = grant_id.clone();
        let revocation = tokio::spawn(async move { external.revoke_grant(&name).await });
        self.revoking += 1;
        self.calls.push(Box::pin(async move {
            let frame = match revocation.await {
                Ok(true) => revoked_frame(&grant_id).map(Some),
                _ => Ok(None),
            };
            (None, frame)
        }));
    }

    fn start_external(
        &mut self,
        id: String,
        grant: String,
        tool: String,
        arguments_json: Option<String>,
        timeout_ms: Option<u64>,
    ) -> anyhow::Result<Option<Vec<u8>>> {
        let Some(external) = self.external() else {
            return Ok(Some(result_frame(&id, Err(DISABLED))?));
        };
        let Some(arguments_json) = arguments_json else {
            return Ok(Some(result_frame(&id, Err(invalid(true)))?));
        };
        if self.pending.len() >= MAX_IN_FLIGHT {
            return Ok(Some(result_frame(&id, Err(BUSY))?));
        }
        let (abort, registration) = AbortHandle::new_pair();
        self.pending.insert(id.clone(), abort);
        let call = IncomingCall {
            call_id: id.clone(),
            account_id: self.account_id.clone(),
            runtime_id: self.runtime_id.clone(),
            grant,
            tool,
            arguments_json,
        };
        let verifier = self.verifier.clone();
        let timeout = timeout_ms
            .unwrap_or(MAX_EXTERNAL_TIMEOUT_MS)
            .min(MAX_EXTERNAL_TIMEOUT_MS);
        // Dropping or aborting this stops a read. A change goes on in the
        // task the dispatcher started.
        self.calls.push(Box::pin(async move {
            let call = tokio::time::timeout(
                Duration::from_millis(timeout),
                external.call(call, verifier),
            );
            let frame = match Abortable::new(call, registration).await {
                // A change that had begun goes on, as after a timeout.
                Err(_) => result_frame(&id, Err(external_failure(ErrorCode::Timeout))),
                Ok(Err(_)) => result_frame(&id, Err(external_failure(ErrorCode::Timeout))),
                Ok(Ok(outcome)) => external_frame(&id, outcome),
            };
            (Some(id), frame.map(Some))
        }));
        Ok(None)
    }
}

fn revoked_frame(grant_id: &str) -> anyhow::Result<Vec<u8>> {
    let message = json!({"type":"mcp.revoked","grantId":grant_id});
    relay_wire::wrap(MCP_CLIENT_ID, &serde_json::to_vec(&message)?)
}

/// The id of a call that could not be read, and whether it was of version 2.
fn readable_call_id(payload: &[u8]) -> Option<(String, bool)> {
    #[derive(Deserialize)]
    struct Header {
        #[serde(rename = "type")]
        kind: String,
        id: String,
        #[serde(default)]
        v: Option<Value>,
    }
    let header = serde_json::from_slice::<Header>(payload).ok()?;
    let version_two = header.v.as_ref().and_then(Value::as_u64) == Some(2);
    (header.kind == "mcp.call" && valid_id(&header.id)).then_some((header.id, version_two))
}

/// An error is a code and its fixed sentence. One that names written paths is
/// sent as a failed tool result, so that the paths are not lost.
fn external_frame(id: &str, outcome: Result<Value, ExternalError>) -> anyhow::Result<Vec<u8>> {
    match outcome {
        Ok(result) if result.to_string().len() > MAX_EXTERNAL_RESULT_BYTES => {
            result_frame(id, Err(external_failure(ErrorCode::TooLarge)))
        }
        // Escaping can still make the frame too large.
        Ok(result) => bounded_frame(id, Ok(result), ErrorCode::TooLarge.as_str()),
        Err(error) if error.applied.is_empty() => result_frame(
            id,
            Err(Failure {
                code: error.code.as_str(),
                message: error.code.message(),
            }),
        ),
        Err(error) => {
            let content = error.to_json();
            let message = json!({
                "type": "mcp.result", "id": id, "result": {
                    "content": [{"type":"text","text": content.to_string()}],
                    "structuredContent": content, "isError": true
                }
            });
            relay_wire::wrap(MCP_CLIENT_ID, &serde_json::to_vec(&message)?)
        }
    }
}

fn result_frame(id: &str, outcome: Outcome) -> anyhow::Result<Vec<u8>> {
    bounded_frame(id, outcome, "result_too_large")
}

fn bounded_frame(id: &str, outcome: Outcome, too_large: &str) -> anyhow::Result<Vec<u8>> {
    let message = match outcome {
        Ok(result) => json!({
            "type": "mcp.result", "id": id, "result": {
                "content": [{"type":"text","text": serde_json::to_string(&result)?}],
                "structuredContent": result, "isError": false
            }
        }),
        Err(error) => {
            json!({"type":"mcp.result","id":id,"error":{"code":error.code,"message":error.message}})
        }
    };
    let mut payload = serde_json::to_vec(&message)?;
    if payload.len() + MCP_CLIENT_ID.len() + 2 > MAX_RESULT_FRAME_BYTES {
        payload = serde_json::to_vec(&json!({
            "type":"mcp.result","id":id,"error":{"code":too_large,"message":"The tool output was too large to return."}
        }))?;
    }
    relay_wire::wrap(MCP_CLIENT_ID, &payload)
}

#[cfg(test)]
#[path = "relay_mcp_tests.rs"]
mod tests;
