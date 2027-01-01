//! What an Agent says about the work it claimed: progress, a question, or how
//! it ended.

use alera_core::runtime::{external_changes, ExternalChanges};
use serde_json::{json, Map, Value};

use super::claiming::shown_messages;
use super::{
    caller, claim_hash, internal, refused, text, timestamp, worktree_lock, CallContext, ClaimCheck,
    ErrorCode, ExternalError, WorkTools,
};

const MAX_DETAILS_BYTES: usize = 4096;
const MAX_SUMMARY_BYTES: usize = 3000;
/// What the stored report of a worker may hold.
const MAX_REPORT_BYTES: usize = 4096;

fn question(arguments: &Map<String, Value>) -> Result<String, ExternalError> {
    let mut question = text(arguments, "question")?.to_owned();
    if let Some(details) = arguments.get("details").and_then(Value::as_str) {
        if details.len() > MAX_DETAILS_BYTES {
            return Err(ErrorCode::TooLarge.into());
        }
        question.push_str("\n\n");
        question.push_str(details);
    }
    let choices = arguments.get("choices").and_then(Value::as_array);
    if let Some(choices) = choices {
        question.push_str("\n\nChoices:");
        for choice in choices.iter().filter_map(Value::as_str) {
            question.push_str("\n- ");
            question.push_str(choice);
        }
    }
    Ok(question)
}

/// The words of the Agent first, then what git shows, cut to what is stored.
pub(super) fn report_text(
    summary: &str,
    checks: Option<&str>,
    changes: &ExternalChanges,
) -> String {
    let mut report = summary.to_owned();
    if let Some(checks) = checks {
        report.push_str("\n\nChecks: ");
        report.push_str(checks);
    }
    if !changes.commits.is_empty() {
        report.push_str("\n\nCommits:");
        for commit in &changes.commits {
            let short: String = commit.id.chars().take(9).collect();
            report.push_str(&format!("\n- {short} {}", commit.subject));
        }
    }
    report.push_str(&format!(
        "\n\nUncommitted files: {}",
        changes.uncommitted_files
    ));
    let mut end = report.len().min(MAX_REPORT_BYTES);
    while !report.is_char_boundary(end) {
        end -= 1;
    }
    report.truncate(end);
    report
}

impl WorkTools {
    pub(super) async fn progress(
        &self,
        context: &CallContext,
        arguments: &Map<String, Value>,
    ) -> Result<Value, ExternalError> {
        let claim_id = text(arguments, "claimId")?;
        let note = text(arguments, "note")?;
        let (held, unread) = self
            .store
            .add_external_progress(caller(context), &claim_hash(claim_id), note, context.now)
            .await
            .map_err(internal)?
            .map_err(refused)?;
        let lease = held.work.lease_expires_at.unwrap_or(context.now);
        Ok(json!({"leaseExpiresAt":timestamp(lease),"messages":shown_messages(&unread)}))
    }

    pub(super) async fn ask(
        &self,
        context: &CallContext,
        arguments: &Map<String, Value>,
    ) -> Result<Value, ExternalError> {
        let claim_id = text(arguments, "claimId")?;
        let question = question(arguments)?;
        let claim = self.claim(context, claim_id).await?;
        let lock = worktree_lock(&claim.worktree);
        let _held = lock.lock().await;
        let item = self
            .store
            .ask_external_question(
                caller(context),
                &claim_hash(claim_id),
                &question,
                context.now,
            )
            .await
            .map_err(internal)?
            .map_err(refused)?;
        Ok(json!({"state":item.state}))
    }

    pub(super) async fn report(
        &self,
        context: &CallContext,
        arguments: &Map<String, Value>,
    ) -> Result<Value, ExternalError> {
        let claim_id = text(arguments, "claimId")?;
        let failed = match text(arguments, "outcome")? {
            "done" => false,
            "failed" => true,
            _ => return Err(ErrorCode::InvalidArguments.into()),
        };
        let summary = text(arguments, "summary")?;
        if summary.len() > MAX_SUMMARY_BYTES {
            return Err(ErrorCode::TooLarge.into());
        }
        let checks = arguments.get("checks").and_then(Value::as_str);
        let claim = self.claim(context, claim_id).await?;
        let lock = worktree_lock(&claim.worktree);
        let _held = lock.lock().await;
        let (worktree, base) = (claim.worktree.clone(), claim.base_commit);
        let changes = tokio::task::spawn_blocking(move || external_changes(&worktree, &base))
            .await
            .map_err(|error| internal(error.into()))?
            .map_err(internal)?;
        let report = report_text(summary, checks, &changes);
        let item = self
            .store
            .report_external_work(
                caller(context),
                &claim_hash(claim_id),
                summary,
                report,
                failed,
                context.now,
            )
            .await
            .map_err(internal)?
            .map_err(refused)?;
        let commits: Vec<_> = changes
            .commits
            .iter()
            .map(|commit| json!({"id":commit.id,"subject":commit.subject}))
            .collect();
        Ok(json!({"state":item.state,"commits":commits,
            "uncommittedFiles":changes.uncommitted_files}))
    }
}
