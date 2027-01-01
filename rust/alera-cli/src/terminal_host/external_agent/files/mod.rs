//! `list_files`, `read_file`, `search_text`, `apply_patch`, `diff`, `commit`.

use std::path::PathBuf;
use std::sync::Arc;

use alera_core::runtime::RuntimeStore;
use serde::de::DeserializeOwned;
use serde_json::{Map, Value};

use super::{
    worktree_lock, CallContext, Claim, ClaimCheck, ErrorCode, ExternalAccess, ExternalError,
    ExternalFuture, ExternalToolHandler,
};

mod browse;
mod changes;
mod gate;
mod patch;
mod path_rules;
mod search;
#[cfg(test)]
mod tests;
mod worktree_view;
mod write_guard;

use gate::Gate;
use path_rules::DenyList;

pub(super) struct FileTools {
    pub(super) claims: Arc<dyn ClaimCheck>,
    /// Holds the patterns the user added to the deny list.
    pub(super) store: RuntimeStore,
    /// Where deleted files are kept, outside every worktree.
    pub(super) runtime_dir: PathBuf,
}

impl ExternalToolHandler for FileTools {
    fn tools(&self) -> &'static [&'static str] {
        &[
            "list_files",
            "read_file",
            "search_text",
            "apply_patch",
            "diff",
            "commit",
        ]
    }

    fn call<'a>(
        &'a self,
        context: &'a CallContext,
        tool: &'a str,
        arguments: &'a Map<String, Value>,
    ) -> ExternalFuture<'a, Value> {
        Box::pin(self.run(context, tool, arguments))
    }
}

impl FileTools {
    async fn denied(&self) -> Result<DenyList, ExternalError> {
        let settings = self
            .store
            .external_settings()
            .await
            .map_err(|_| ErrorCode::Internal)?;
        Ok(DenyList::new(&settings.deny_globs)?)
    }

    async fn run(
        &self,
        context: &CallContext,
        tool: &str,
        arguments: &Map<String, Value>,
    ) -> Result<Value, ExternalError> {
        let claim_id = arguments
            .get("claimId")
            .and_then(Value::as_str)
            .ok_or(ErrorCode::InvalidArguments)?;
        match tool {
            "list_files" => {
                let parsed = parse(arguments)?;
                let claim = self.claims.claim(context, claim_id).await?;
                let denied = self.denied().await?;
                blocking(move || browse::list_files(&claim.worktree, denied, parsed)).await
            }
            "read_file" => {
                let parsed = parse(arguments)?;
                let claim = self.claims.claim(context, claim_id).await?;
                let denied = self.denied().await?;
                blocking(move || browse::read_file(&claim.worktree, denied, parsed)).await
            }
            "search_text" => {
                let parsed = parse(arguments)?;
                let claim = self.claims.claim(context, claim_id).await?;
                let denied = self.denied().await?;
                blocking(move || {
                    search::search_text(&claim.worktree, denied, parsed, Default::default())
                })
                .await
            }
            "diff" => {
                let parsed = parse(arguments)?;
                let claim = self.claims.claim(context, claim_id).await?;
                let denied = self.denied().await?;
                blocking(move || changes::diff(&claim.worktree, &claim.base_commit, denied, parsed))
                    .await
            }
            "apply_patch" => {
                let parsed = patch::parse(arguments)?;
                let runtime_dir = self.runtime_dir.clone();
                self.change(context, claim_id, move |claim, denied, gate| {
                    patch::apply_patch(
                        &claim.worktree,
                        &runtime_dir,
                        &claim.assignment_id,
                        denied,
                        parsed,
                        gate,
                    )
                })
                .await
            }
            "commit" => {
                let parsed = parse(arguments)?;
                self.change(context, claim_id, move |claim, denied, gate| {
                    changes::commit(&claim.worktree, &claim.branch, denied, parsed, gate)
                })
                .await
            }
            _ => Err(ErrorCode::Internal.into()),
        }
    }

    /// Runs a write under the lock of the worktree, with the claim checked
    /// again inside it. The lock goes with the blocking work, so it is held
    /// until the writing ends even when the caller stops waiting.
    async fn change(
        &self,
        context: &CallContext,
        claim_id: &str,
        write: impl FnOnce(Claim, DenyList, &Gate) -> Result<Value, ExternalError> + Send + 'static,
    ) -> Result<Value, ExternalError> {
        if context.access != ExternalAccess::Write {
            return Err(ErrorCode::WriteDisabled.into());
        }
        let first = self.claims.claim(context, claim_id).await?;
        let guard = worktree_lock(&first.worktree).lock_owned().await;
        let claim = self.claims.claim(context, claim_id).await?;
        if claim.worktree != first.worktree {
            return Err(ErrorCode::ClaimInvalid.into());
        }
        if !claim.writable {
            return Err(ErrorCode::WriteDisabled.into());
        }
        let denied = self.denied().await?;
        let gate = self.gate(context, claim_id);
        blocking(move || {
            let _guard = guard;
            write(claim, denied, &gate)
        })
        .await
    }

    /// Asks for the claim once more, from the blocking thread that writes.
    fn gate(&self, context: &CallContext, claim_id: &str) -> Gate {
        let runtime = tokio::runtime::Handle::current();
        let claims = self.claims.clone();
        let context = context.clone();
        let claim_id = claim_id.to_owned();
        Gate::new(move || {
            let mut context = context.clone();
            context.now = chrono::Utc::now();
            let claim = runtime
                .block_on(claims.claim(&context, &claim_id))
                .map_err(|error| error.code)?;
            if !claim.writable {
                return Err(ErrorCode::WriteDisabled);
            }
            Ok(())
        })
    }
}

fn parse<T: DeserializeOwned>(arguments: &Map<String, Value>) -> Result<T, ExternalError> {
    serde_json::from_value(Value::Object(arguments.clone()))
        .map_err(|_| ErrorCode::InvalidArguments.into())
}

/// File and Git work never runs on the server actor.
async fn blocking(
    work: impl FnOnce() -> Result<Value, ExternalError> + Send + 'static,
) -> Result<Value, ExternalError> {
    tokio::task::spawn_blocking(work)
        .await
        .unwrap_or_else(|_| Err(ErrorCode::Internal.into()))
}
