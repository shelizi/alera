//! `work_list`, `work_claim`, `work_progress`, `work_ask`, `work_report`, and
//! what a claim gives access to.

use std::path::{Path, PathBuf};

use alera_core::runtime::{BotAssignment, ExternalCaller, ExternalRefusal, RuntimeStore};
use chrono::{DateTime, SecondsFormat, Utc};
use rand::{rand_core::UnwrapErr, rngs::SysRng, Rng};
use serde_json::{Map, Value};
use sha2::{Digest, Sha256};

use super::{
    worktree_lock, CallContext, Claim, ClaimCheck, ErrorCode, ExternalAccess, ExternalError,
    ExternalFuture, ExternalToolHandler,
};
use crate::terminal_host::diagnostics::redaction::register_secret;

mod claiming;
mod updates;

#[cfg(test)]
mod tests;

pub(super) struct WorkTools {
    pub(super) store: RuntimeStore,
}

impl ExternalToolHandler for WorkTools {
    fn tools(&self) -> &'static [&'static str] {
        &[
            "work_list",
            "work_claim",
            "work_progress",
            "work_ask",
            "work_report",
        ]
    }

    fn call<'a>(
        &'a self,
        context: &'a CallContext,
        tool: &'a str,
        arguments: &'a Map<String, Value>,
    ) -> ExternalFuture<'a, Value> {
        Box::pin(async move {
            match tool {
                "work_list" => self.list(context).await,
                "work_claim" => self.claim_work(context, arguments).await,
                "work_progress" => self.progress(context, arguments).await,
                "work_ask" => self.ask(context, arguments).await,
                "work_report" => self.report(context, arguments).await,
                _ => Err(ErrorCode::Internal.into()),
            }
        })
    }
}

impl ClaimCheck for WorkTools {
    // It takes no lock: a write calls this while it holds the one of the worktree.
    fn claim<'a>(
        &'a self,
        context: &'a CallContext,
        claim_id: &'a str,
    ) -> ExternalFuture<'a, Claim> {
        Box::pin(async move {
            let used = self
                .store
                .use_external_claim(caller(context), &claim_hash(claim_id), context.now)
                .await
                .map_err(internal)?
                .map_err(refused)?;
            Ok(Claim {
                worktree: self.worktree_of(&used.assignment).await?,
                assignment_id: used.assignment.id,
                base_commit: used.work.base_commit,
                branch: used.work.branch,
                writable: used.allow_write,
            })
        })
    }
}

impl WorkTools {
    /// Always written the same way, because it is the key of its lock.
    async fn worktree_of(&self, item: &BotAssignment) -> Result<PathBuf, ExternalError> {
        let workspace = self
            .store
            .find_workspace(&item.workspace_id)
            .await
            .map_err(internal)?
            .filter(|workspace| workspace.instance_id == item.workspace_instance_id)
            .ok_or(ErrorCode::WorkClosed)?;
        dunce::canonicalize(Path::new(&workspace.path)).map_err(|_| ErrorCode::WorkClosed.into())
    }
}

fn caller(context: &CallContext) -> ExternalCaller<'_> {
    ExternalCaller {
        agent_id: &context.agent_id,
        grant_id: &context.grant_id,
    }
}

/// Only this is stored.
fn claim_hash(claim_id: &str) -> String {
    hex::encode(Sha256::digest(claim_id.as_bytes()))
}

fn new_claim_id() -> String {
    use base64::Engine;
    let mut bytes = [0u8; 32];
    UnwrapErr(SysRng).fill_bytes(&mut bytes);
    let encoded = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(bytes);
    let claim_id = format!("clm_{encoded}");
    register_secret(&claim_id);
    claim_id
}

fn refused(refusal: ExternalRefusal) -> ExternalError {
    match refusal {
        ExternalRefusal::NoSuchWork => ErrorCode::NoSuchWork,
        ExternalRefusal::ClaimInvalid => ErrorCode::ClaimInvalid,
        ExternalRefusal::LeaseExpired => ErrorCode::LeaseExpired,
        ExternalRefusal::WaitingForAnswer => ErrorCode::WaitingForAnswer,
        ExternalRefusal::WorkClosed => ErrorCode::WorkClosed,
        ExternalRefusal::ProjectNotShared => ErrorCode::ProjectNotShared,
        ExternalRefusal::LimitReached => ErrorCode::WorkLimitReached,
    }
    .into()
}

fn internal(error: anyhow::Error) -> ExternalError {
    tracing::warn!("a work tool failed: {error}");
    ErrorCode::Internal.into()
}

fn text<'a>(arguments: &'a Map<String, Value>, name: &str) -> Result<&'a str, ExternalError> {
    arguments
        .get(name)
        .and_then(Value::as_str)
        .ok_or_else(|| ErrorCode::InvalidArguments.into())
}

fn timestamp(at: DateTime<Utc>) -> String {
    at.to_rfc3339_opts(SecondsFormat::Secs, true)
}
