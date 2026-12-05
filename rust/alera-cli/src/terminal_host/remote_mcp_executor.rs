//! Bounded, signed Remote MCP read executor.
//!
//! Not yet connected to a relay or HTTP listener. Its trusted inputs (runtime
//! directory, account, runtime ID and policy receiver) must come from local
//! configuration, never the tool arguments. The relay task must run this
//! outside the Host actor to avoid waiting for the actor to answer itself.

use std::{path::Path, time::Duration};

use serde_json::Value;
use tokio::sync::{watch, Semaphore};

use super::{
    relay_runtime_auth::GrantVerifier,
    remote_mcp_catalog::{find_tool, CatalogError},
    remote_mcp_policy::{admit_verified_call, AdmissionError, CallIdentity, McpAccess},
};
use crate::runtime_host_client::RuntimeHostRpcClient;

const MAX_CONCURRENT_CALLS: usize = 4;
static CALL_PERMITS: Semaphore = Semaphore::const_new(MAX_CONCURRENT_CALLS);

#[derive(Debug, thiserror::Error)]
pub(super) enum ExecuteError {
    #[error(transparent)]
    Catalog(#[from] CatalogError),
    #[error(transparent)]
    Admission(#[from] AdmissionError),
    #[error("Remote MCP is disabled or its local policy changed.")]
    Disabled,
    #[error("The MCP call grant is invalid.")]
    InvalidGrant,
    #[error("The runtime is busy. Request a new grant and try again.")]
    Busy,
    #[error("The running runtime is unavailable.")]
    RuntimeUnavailable,
    #[error("The runtime refused the read request.")]
    HostRejected,
    #[error("The read request timed out.")]
    Timeout,
}

/// Only constructed by the trusted local relay owner. All fields except the
/// live policy are bound to that owner's account/runtime identity.
pub(super) struct ReadExecutor<'a> {
    pub(super) runtime_dir: &'a Path,
    pub(super) account_id: &'a str,
    pub(super) runtime_id: &'a str,
    pub(super) verifier: &'a GrantVerifier,
    pub(super) access: watch::Receiver<McpAccess>,
}

impl ReadExecutor<'_> {
    pub(super) async fn call(
        &self,
        id: &str,
        grant: &str,
        tool: &str,
        arguments: &Value,
    ) -> Result<Value, ExecuteError> {
        let mut access = self.access.clone();
        let policy = *access.borrow_and_update();
        if policy == McpAccess::Off || access.has_changed().is_err() {
            return Err(ExecuteError::Disabled);
        }
        let tool = find_tool(tool).ok_or(CatalogError::UnknownTool)?;
        let request = tool.prepare(arguments)?;
        // Reject excessive parallel work instead of holding an unbounded
        // queue of pending grant verification and Host requests.
        let _permit = CALL_PERMITS.try_acquire().map_err(|_| ExecuteError::Busy)?;
        let operation = async {
            let claims = self
                .verifier
                .verify_call(grant)
                .await
                .map_err(|_| ExecuteError::InvalidGrant)?;
            admit_verified_call(
                &claims,
                &CallIdentity {
                    call_id: id,
                    account_id: self.account_id,
                    runtime_id: self.runtime_id,
                    tool: tool.name,
                    catalog_access: tool.access(),
                    runtime_access: policy,
                },
            )?;

            // Never start a host or run a shell to service a remote read.
            let mut client = RuntimeHostRpcClient::connect(self.runtime_dir)
                .await
                .map_err(|_| ExecuteError::RuntimeUnavailable)?
                .ok_or(ExecuteError::RuntimeUnavailable)?;
            if claims.exp <= chrono::Utc::now().timestamp() {
                return Err(AdmissionError::Expired.into());
            }
            let raw = client
                .request_value(request.method(), request.payload())
                .await
                .map_err(|_| ExecuteError::HostRejected)?;
            request.project_result(raw).map_err(Into::into)
        };
        // Any local policy change or sender shutdown cancels outstanding reads.
        // Dropping the future on relay disconnect also releases the permit and
        // closes its one-shot connection. No automatic retry of a consumed ID.
        tokio::select! {
            biased;
            _ = access.changed() => Err(ExecuteError::Disabled),
            result = tokio::time::timeout(Duration::from_secs(tool.timeout_seconds()), operation) => {
                result.map_err(|_| ExecuteError::Timeout)?
            }
        }
    }
}

#[cfg(test)]
#[path = "remote_mcp_executor_tests.rs"]
pub(super) mod tests;
