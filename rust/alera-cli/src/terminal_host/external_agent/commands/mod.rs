//! `run_command`, `read_command` and `stop_command`. A command runs as the
//! user of this computer. Nothing here confines what it reads or writes: the
//! user allows it for one Agent and one project, and the Host ends it when the
//! work, the lease or that permission ends.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use alera_core::runtime::{ExternalCommandRecord, RuntimeStore};
use chrono::{SecondsFormat, Utc};
use serde_json::{json, Map, Value};

use super::{
    CallContext, Claim, ClaimCheck, ErrorCode, ExternalAccess, ExternalError, ExternalFuture,
    ExternalToolHandler,
};

mod containment;
mod environment;
mod masking;
mod output;
mod refusals;
mod running;
#[cfg(test)]
mod tests;

pub(in crate::terminal_host) use containment::from_running_command;
pub(in crate::terminal_host) use running::stop as stop_command;

const MAX_COMMAND_CHARS: usize = 4000;
const DEFAULT_TIMEOUT: Duration = Duration::from_secs(10 * 60);
const LONGEST_TIMEOUT: u64 = 60 * 60;
/// Below the time the cloud waits for one call.
const LONGEST_WAIT: u64 = 15;
const LISTED: i64 = 20;
const LISTED_COMMAND_CHARS: usize = 300;

pub(super) struct CommandTools {
    pub(super) claims: Arc<dyn ClaimCheck>,
    pub(super) store: RuntimeStore,
}

impl ExternalToolHandler for CommandTools {
    fn tools(&self) -> &'static [&'static str] {
        &["run_command", "read_command", "stop_command"]
    }

    fn call<'a>(
        &'a self,
        context: &'a CallContext,
        tool: &'a str,
        arguments: &'a Map<String, Value>,
    ) -> ExternalFuture<'a, Value> {
        Box::pin(async move {
            let claim_id = text(arguments, "claimId")?;
            let claim = self.claims.claim(context, claim_id).await?;
            self.allowed(context, &claim).await?;
            match tool {
                "run_command" => self.run(context, claim, arguments).await,
                "read_command" => self.read(claim, arguments).await,
                "stop_command" => self.stop(claim, arguments).await,
                _ => Err(ErrorCode::Internal.into()),
            }
        })
    }
}

impl CommandTools {
    async fn allowed(&self, context: &CallContext, claim: &Claim) -> Result<(), ExternalError> {
        let allowed = context.access == ExternalAccess::Write
            && claim.writable
            && self
                .store
                .external_command_allowed(
                    &claim.assignment_id,
                    &context.agent_id,
                    &context.grant_id,
                    context.now,
                )
                .await
                .map_err(internal)?;
        match allowed {
            true => Ok(()),
            false => Err(ErrorCode::CommandsDisabled.into()),
        }
    }

    async fn run(
        &self,
        context: &CallContext,
        claim: Claim,
        arguments: &Map<String, Value>,
    ) -> Result<Value, ExternalError> {
        let command = text(arguments, "command")?;
        if command.trim().is_empty()
            || command.chars().count() > MAX_COMMAND_CHARS
            || command.chars().any(|c| c.is_control() && c != '\t')
        {
            return Err(ErrorCode::InvalidArguments.into());
        }
        if refusals::refused(command) {
            return Err(ErrorCode::CommandRefused.into());
        }
        let cwd = arguments.get("cwd").and_then(Value::as_str).unwrap_or("");
        let folder = folder_of(&claim.worktree, cwd)?;
        let timeout = arguments
            .get("timeoutSeconds")
            .and_then(Value::as_u64)
            .map_or(DEFAULT_TIMEOUT, |seconds| {
                Duration::from_secs(seconds.clamp(1, LONGEST_TIMEOUT))
            });
        let entry = ExternalCommandRecord {
            command_id: format!("cmd_{}", uuid::Uuid::new_v4().simple()),
            assignment_id: claim.assignment_id,
            agent_id: context.agent_id.clone(),
            command: masking::mask_line(command),
            cwd: if cwd.is_empty() {
                ".".into()
            } else {
                cwd.into()
            },
            started_at: Utc::now(),
            finished_at: None,
            exit_code: None,
            state: "running".into(),
        };
        let started = running::start(running::Launch {
            store: self.store.clone(),
            grant_id: context.grant_id.clone(),
            command: command.to_owned(),
            folder,
            timeout,
            cargo: refusals::runs_cargo(command),
            entry,
        })
        .await?;
        Ok(json!({"commandId":started.command_id,"state":"running","cwd":started.cwd}))
    }

    async fn read(
        &self,
        claim: Claim,
        arguments: &Map<String, Value>,
    ) -> Result<Value, ExternalError> {
        let Some(id) = arguments.get("commandId").and_then(Value::as_str) else {
            let listed = self
                .store
                .external_commands(&claim.assignment_id, LISTED)
                .await
                .map_err(internal)?;
            let listed: Vec<_> = listed.iter().map(shown).collect();
            return Ok(json!({ "commands": listed }));
        };
        let entry = self.of_work(&claim, id).await?;
        let offset = arguments.get("offset").and_then(Value::as_u64).unwrap_or(0);
        let wait = arguments
            .get("waitSeconds")
            .and_then(Value::as_u64)
            .unwrap_or(0)
            .min(LONGEST_WAIT);
        let piece = running::read(id, offset, Duration::from_secs(wait)).await;
        // It may have ended while this waited.
        let entry = self.of_work(&claim, id).await.unwrap_or(entry);
        let mut answer = shown(&entry);
        match piece {
            Some(piece) => {
                answer["output"] = json!(piece.text);
                answer["nextOffset"] = json!(piece.next);
                answer["more"] = json!(piece.more);
                answer["skipped"] = json!(piece.skipped);
            }
            None => answer["outputGone"] = json!(true),
        }
        Ok(answer)
    }

    async fn stop(
        &self,
        claim: Claim,
        arguments: &Map<String, Value>,
    ) -> Result<Value, ExternalError> {
        let id = text(arguments, "commandId")?;
        self.of_work(&claim, id).await?;
        running::stop(id).await;
        Ok(shown(&self.of_work(&claim, id).await?))
    }

    /// A command of other work is told apart from none at all in no way.
    async fn of_work(
        &self,
        claim: &Claim,
        id: &str,
    ) -> Result<ExternalCommandRecord, ExternalError> {
        self.store
            .external_command(id)
            .await
            .map_err(internal)?
            .filter(|entry| entry.assignment_id == claim.assignment_id)
            .ok_or_else(|| ErrorCode::NoSuchCommand.into())
    }
}

fn shown(entry: &ExternalCommandRecord) -> Value {
    let time = |at: chrono::DateTime<Utc>| at.to_rfc3339_opts(SecondsFormat::Secs, true);
    let command: String = entry.command.chars().take(LISTED_COMMAND_CHARS).collect();
    json!({"commandId":entry.command_id,"command":command,"cwd":entry.cwd,"state":entry.state,
        "exitCode":entry.exit_code,"startedAt":time(entry.started_at),
        "finishedAt":entry.finished_at.map(time)})
}

/// A folder of the worktree. Links that lead out of it are resolved and refused.
fn folder_of(worktree: &Path, cwd: &str) -> Result<PathBuf, ExternalError> {
    let plain = cwd.is_empty()
        || cwd == "."
        || cwd.len() <= 1024
            && !cwd.contains(['\\', ':'])
            && cwd
                .split('/')
                .all(|part| !part.is_empty() && part != ".." && part != ".");
    if !plain {
        return Err(ErrorCode::PathDenied.into());
    }
    let folder = dunce::canonicalize(worktree.join(cwd)).map_err(|_| ErrorCode::NotFound)?;
    let root = dunce::canonicalize(worktree).map_err(|_| ErrorCode::WorkClosed)?;
    if !folder.starts_with(&root) || !folder.is_dir() {
        return Err(ErrorCode::PathDenied.into());
    }
    Ok(folder)
}

fn text<'a>(arguments: &'a Map<String, Value>, name: &str) -> Result<&'a str, ExternalError> {
    arguments
        .get(name)
        .and_then(Value::as_str)
        .ok_or_else(|| ErrorCode::InvalidArguments.into())
}

fn internal(error: anyhow::Error) -> ExternalError {
    tracing::warn!("a command tool failed: {error}");
    ErrorCode::Internal.into()
}
