//! Which work there is for an Agent, and claiming it.

use alera_core::runtime::{BotAssignmentState, ExternalMessage, ExternalWork};
use serde_json::{json, Map, Value};

use super::{
    caller, claim_hash, internal, new_claim_id, refused, timestamp, worktree_lock, CallContext,
    ErrorCode, ExternalAccess, ExternalError, WorkTools,
};

const MAX_LISTED: usize = 20;
const RENEW_EVERY_SECONDS: u32 = 600;
const RULES: &str = "Work only on this one piece of work, and only through these tools. Do not push and do not merge. Change files with apply_patch and commit them with commit. Send work_progress while you work: your claimId lasts 30 minutes and every successful call with it renews it; call work_claim again if it expires. Ask with work_ask only when you cannot go on without an answer. Finish with work_report, saying what you did, what you checked and what is left.";
const READ_ONLY_RULES: &str = "Work only on this one piece of work, and only through these tools. This connection is read only: do not change or commit files, apply_patch and commit are refused. Read, check and report only. Do not push and do not merge. Send work_progress while you work: your claimId lasts 30 minutes and every successful call with it renews it; call work_claim again if it expires. Ask with work_ask only when you cannot go on without an answer. Finish with work_report, saying what you found, what you checked and what is left.";

const COMMAND_RULES: &str = " You may also run commands in the worktree of this work with run_command, and read their output with read_command. They run on the computer of the user as the user: change nothing outside the worktree, and do not push, publish or deploy.";

/// The speaker as the Agent is told.
fn shown(message: &ExternalMessage) -> Value {
    json!({"from":message.author,"kind":message.kind,"text":message.text,
        "at":timestamp(message.created_at),
        "new":!message.read && message.author != "agent"})
}

pub(super) fn shown_messages(messages: &[ExternalMessage]) -> Vec<Value> {
    messages.iter().map(shown).collect()
}

/// What the Agent has not read and should look at.
fn pending(messages: &[ExternalMessage]) -> Option<&'static str> {
    let unread = |kind: &str| {
        messages
            .iter()
            .any(|message| !message.read && message.kind == kind)
    };
    if unread("answer") {
        Some("answer")
    } else if unread("feedback") {
        Some("feedback")
    } else {
        None
    }
}

impl WorkTools {
    pub(super) async fn list(&self, context: &CallContext) -> Result<Value, ExternalError> {
        use BotAssignmentState as State;
        let all = self
            .store
            .external_work_of_agent(&context.agent_id)
            .await
            .map_err(internal)?;
        let mut listed = Vec::new();
        for work in all {
            let Some(item) = self
                .store
                .bot_assignment(&work.assignment_id)
                .await
                .map_err(internal)?
            else {
                continue;
            };
            if !matches!(
                item.state,
                State::Preparing | State::Running | State::NeedsInput | State::Reported
            ) {
                continue;
            }
            let shared = self.store.external_project(&item.project_id).await;
            if shared.map_err(internal)?.is_none() {
                continue;
            }
            let project = self.store.find_project(&item.project_id).await;
            let messages = self.store.external_messages(&item.id).await;
            let mut entry = json!({"work":work.number,"title":item.title,"state":item.state,
                "projectName":project.map_err(internal)?.map(|project| project.name),
                "createdAt":timestamp(item.created_at),
                "claimedByYou":holds(context, &work)});
            if let Some(until) = work.lease_expires_at.filter(|_| holds(context, &work)) {
                entry["leaseExpiresAt"] = json!(timestamp(until));
            }
            if let Some(kind) = pending(&messages.map_err(internal)?) {
                entry["pending"] = json!(kind);
            }
            listed.push(entry);
            if listed.len() == MAX_LISTED {
                break;
            }
        }
        Ok(json!({"serverTime":timestamp(context.now),"work":listed}))
    }

    pub(super) async fn claim_work(
        &self,
        context: &CallContext,
        arguments: &Map<String, Value>,
    ) -> Result<Value, ExternalError> {
        let number = arguments
            .get("work")
            .and_then(Value::as_i64)
            .ok_or(ErrorCode::InvalidArguments)?;
        // A claim ends the one before it, so no write may be in the middle.
        let lock = self
            .worktree_of_number(context, number)
            .await?
            .map(|worktree| worktree_lock(&worktree));
        let _held = match &lock {
            Some(lock) => Some(lock.lock().await),
            None => None,
        };
        let claim_id = new_claim_id();
        let claimed = self
            .store
            .claim_external_work(caller(context), number, &claim_hash(&claim_id), context.now)
            .await
            .map_err(internal)?
            .map_err(refused)?;
        let item = &claimed.assignment;
        let requirements = self
            .store
            .bot_requirements(&item.id)
            .await
            .map_err(internal)?;
        let requirements: Vec<_> = requirements
            .iter()
            .map(|requirement| json!({"id":requirement.id,"text":requirement.text}))
            .collect();
        let lease = claimed.work.lease_expires_at.unwrap_or(context.now);
        let project = self.store.external_project(&item.project_id).await;
        let writable = context.access == ExternalAccess::Write
            && project
                .map_err(internal)?
                .is_some_and(|project| project.allow_write);
        let commands = writable
            && self
                .store
                .external_command_allowed(
                    &item.id,
                    &context.agent_id,
                    &context.grant_id,
                    context.now,
                )
                .await
                .map_err(internal)?;
        let mut rules = (if writable { RULES } else { READ_ONLY_RULES }).to_owned();
        if commands {
            rules.push_str(COMMAND_RULES);
        }
        Ok(json!({"claimId":claim_id,"leaseExpiresAt":timestamp(lease),
            "renewEverySeconds":RENEW_EVERY_SECONDS,"work":claimed.work.number,
            "title":item.title,"task":item.task,"requirements":requirements,
            "messages":shown_messages(&claimed.messages),"branch":claimed.work.branch,
            "writable":writable,"commands":commands,"rules":rules}))
    }

    /// None when the work is not this Agent's or has no worktree; the claim
    /// then says why.
    async fn worktree_of_number(
        &self,
        context: &CallContext,
        number: i64,
    ) -> Result<Option<std::path::PathBuf>, ExternalError> {
        let work = self.store.external_work_numbered(number).await;
        let Some(work) = work
            .map_err(internal)?
            .filter(|work| work.agent_id == context.agent_id)
        else {
            return Ok(None);
        };
        let item = self.store.bot_assignment(&work.assignment_id).await;
        match item.map_err(internal)? {
            Some(item) => Ok(self.worktree_of(&item).await.ok()),
            None => Ok(None),
        }
    }
}

fn holds(context: &CallContext, work: &ExternalWork) -> bool {
    work.claimed
        && work.claim_grant_id.as_deref() == Some(&context.grant_id)
        && work
            .lease_expires_at
            .is_some_and(|until| until > context.now)
}
