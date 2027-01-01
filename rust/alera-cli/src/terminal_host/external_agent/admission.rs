//! Whether a call may be made at all: its signed grant, the settings of this
//! computer, the confirmed Agent, the rate and the schema. A claim is checked
//! again here each time it is used.

use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, LazyLock, Mutex};
use std::time::{Duration, Instant};

use alera_core::runtime::{ExternalAgent, ExternalStanding, RuntimeStore};
use serde_json::{Map, Value};
use sha2::{Digest, Sha256};

use super::super::relay_runtime_auth::{CallGrantClaims, GrantKeysUnavailable, GrantVerifier};
use super::super::remote_mcp_policy::{
    admit_verified_call, AdmissionError, CallIdentity, McpAccess, ToolAccess,
};
use super::{
    tools, CallContext, Claim, ClaimCheck, ErrorCode, ExternalAccess, ExternalError,
    ExternalFuture, ToolSpec,
};

pub(super) const CALLS_A_MINUTE: usize = 60;

/// The relay gives this for each `mcp.call` of version 2.
pub(in crate::terminal_host) struct IncomingCall {
    pub(in crate::terminal_host) call_id: String,
    pub(in crate::terminal_host) account_id: String,
    pub(in crate::terminal_host) runtime_id: String,
    pub(in crate::terminal_host) grant: String,
    pub(in crate::terminal_host) tool: String,
    pub(in crate::terminal_host) arguments_json: String,
}

pub(super) fn sha256_hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

/// The signature first, then the digest. Nothing of the arguments is parsed
/// before both hold.
pub(super) async fn verify(
    call: &IncomingCall,
    verifier: &GrantVerifier,
) -> Result<CallGrantClaims, ExternalError> {
    let claims = verifier.verify_call(&call.grant).await.map_err(|error| {
        if error.is::<GrantKeysUnavailable>() {
            ErrorCode::RuntimeBusy
        } else {
            ErrorCode::CallGrantInvalid
        }
    })?;
    let digest = sha256_hex(call.arguments_json.as_bytes());
    if claims.args_sha256.as_deref() != Some(digest.as_str()) {
        return Err(ErrorCode::CallGrantInvalid.into());
    }
    Ok(claims)
}

pub(super) struct Admitted {
    pub(super) agent: ExternalAgent,
    pub(super) arguments: Map<String, Value>,
}

/// `pending_is_new` is set when the user of this computer should be told about
/// a connection that waits.
pub(super) async fn admit(
    store: &RuntimeStore,
    call: &IncomingCall,
    claims: &CallGrantClaims,
    pending_is_new: &mut bool,
) -> Result<Admitted, ExternalError> {
    let spec = tools()
        .iter()
        .find(|spec| spec.name == call.tool)
        .ok_or(ErrorCode::InvalidArguments)?;
    if call.arguments_json.len() > spec.max_argument_bytes {
        return Err(ErrorCode::TooLarge.into());
    }
    let settings = store.external_settings().await.map_err(internal)?;
    if !settings.enabled {
        return Err(ErrorCode::ExternalDisabled.into());
    }
    admit_verified_call(
        claims,
        &CallIdentity {
            call_id: &call.call_id,
            account_id: &call.account_id,
            runtime_id: &call.runtime_id,
            tool: &call.tool,
            catalog_access: spec.access,
            runtime_access: McpAccess::Full,
        },
    )
    .map_err(|error| match error {
        AdmissionError::AccessDenied => ErrorCode::AccessDenied,
        AdmissionError::Capacity => ErrorCode::RuntimeBusy,
        _ => ErrorCode::CallGrantInvalid,
    })?;
    let standing = store
        .see_external_grant(
            &claims.grant_id,
            &claims.client_name,
            spec.access == ToolAccess::Execute,
            chrono::Utc::now(),
        )
        .await
        .map_err(internal)?;
    let agent = match standing {
        ExternalStanding::Active(agent) => agent,
        ExternalStanding::Pending { new } => {
            *pending_is_new = new;
            return Err(ErrorCode::AgentUnconfirmed.into());
        }
        ExternalStanding::Refused => return Err(ErrorCode::AccessDenied.into()),
    };
    if !take_rate(&agent.agent_id, Instant::now()) {
        return Err(ErrorCode::RateLimited.into());
    }
    let arguments = parse_arguments(spec, &call.arguments_json)?;
    Ok(Admitted { agent, arguments })
}

fn parse_arguments(spec: &ToolSpec, json: &str) -> Result<Map<String, Value>, ExternalError> {
    static VALIDATORS: LazyLock<HashMap<&'static str, jsonschema::Validator>> =
        LazyLock::new(|| {
            tools()
                .iter()
                .map(|spec| {
                    let validator = jsonschema::validator_for(&spec.input_schema)
                        .expect("the tool schemas are valid");
                    (spec.name.as_str(), validator)
                })
                .collect()
        });
    let value: Value = serde_json::from_str(json).map_err(|_| ErrorCode::InvalidArguments)?;
    let valid = VALIDATORS
        .get(spec.name.as_str())
        .is_some_and(|validator| validator.is_valid(&value));
    match value {
        Value::Object(arguments) if valid => Ok(arguments),
        _ => Err(ErrorCode::InvalidArguments.into()),
    }
}

/// A second limit beside the one of the cloud.
pub(super) fn take_rate(agent_id: &str, now: Instant) -> bool {
    static CALLS: LazyLock<Mutex<HashMap<String, VecDeque<Instant>>>> =
        LazyLock::new(Default::default);
    let mut calls = CALLS.lock().unwrap_or_else(|error| error.into_inner());
    let recent = calls.entry(agent_id.to_owned()).or_default();
    while recent
        .front()
        .is_some_and(|at| now.duration_since(*at) >= Duration::from_secs(60))
    {
        recent.pop_front();
    }
    if recent.len() >= CALLS_A_MINUTE {
        return false;
    }
    recent.push_back(now);
    true
}

/// The access is the stricter one of the Agent and of the signed call.
pub(super) fn context(agent: &ExternalAgent, grant_id: &str, call: ToolAccess) -> CallContext {
    CallContext {
        agent_id: agent.agent_id.clone(),
        grant_id: grant_id.to_owned(),
        access: if agent.can_write && call == ToolAccess::Execute {
            ExternalAccess::Write
        } else {
            ExternalAccess::Read
        },
        now: chrono::Utc::now(),
    }
}

pub(super) fn internal(error: anyhow::Error) -> ExternalError {
    tracing::warn!(%error, "external agent store failed");
    ErrorCode::Internal.into()
}

pub(super) fn profile_of(agent_id: &str) -> String {
    format!("external:{agent_id}")
}

/// What F answers, narrowed by what this computer allows right now. Tools call
/// this again while they hold the worktree lock, so a revocation, a changed
/// project or a turned off switch stops the next change.
pub(super) struct GuardedClaims {
    pub(super) store: RuntimeStore,
    pub(super) inner: Arc<dyn ClaimCheck>,
}

impl ClaimCheck for GuardedClaims {
    fn claim<'a>(
        &'a self,
        context: &'a CallContext,
        claim_id: &'a str,
    ) -> ExternalFuture<'a, Claim> {
        Box::pin(async move {
            if !self
                .store
                .external_settings()
                .await
                .map_err(internal)?
                .enabled
            {
                return Err(ErrorCode::ExternalDisabled.into());
            }
            let agent = self
                .store
                .active_external_agent(&context.grant_id)
                .await
                .map_err(internal)?
                .filter(|agent| agent.agent_id == context.agent_id)
                .ok_or(ErrorCode::AccessDenied)?;
            let mut claim = self.inner.claim(context, claim_id).await?;
            let assignment = self
                .store
                .bot_assignment(&claim.assignment_id)
                .await
                .map_err(internal)?
                .filter(|assignment| assignment.profile_id == profile_of(&agent.agent_id))
                .ok_or(ErrorCode::ClaimInvalid)?;
            let project = self
                .store
                .external_project(&assignment.project_id)
                .await
                .map_err(internal)?
                .ok_or(ErrorCode::ProjectNotShared)?;
            claim.writable &= project.allow_write && agent.can_write;
            Ok(claim)
        })
    }
}
