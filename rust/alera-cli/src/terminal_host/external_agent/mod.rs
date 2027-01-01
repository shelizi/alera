//! The tools an external Agent uses through Remote MCP. Everything is off
//! until the user of this computer opens it, and the Host checks every call.

// The parts are filled in one by one. Remove this when dispatch is wired.
#![allow(dead_code)]

use std::collections::HashMap;
use std::future::Future;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::{Arc, LazyLock, Mutex, Weak};

use chrono::{DateTime, Utc};
use serde::Deserialize;
use serde_json::{json, Map, Value};

use super::remote_mcp_policy::ToolAccess;

mod admission;
mod commands;
mod dispatch;
mod files;
mod work;

pub(super) use admission::IncomingCall;
pub(super) use commands::{from_running_command, stop_command};
pub(super) use dispatch::ExternalDispatcher;

/// Shared with the cloud, which lists the same tools.
const TOOLS_JSON: &str =
    include_str!("../../../../../cloud/src/mcp_public/external_mcp_tools.json");

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct ToolSpec {
    pub(super) name: String,
    pub(super) title: String,
    pub(super) description: String,
    pub(super) access: ToolAccess,
    pub(super) input_schema: Value,
    pub(super) annotations: Value,
    pub(super) max_argument_bytes: usize,
}

static TOOLS: LazyLock<Vec<ToolSpec>> =
    LazyLock::new(|| serde_json::from_str(TOOLS_JSON).expect("the tool file is valid"));

pub(super) fn tools() -> &'static [ToolSpec] {
    &TOOLS
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum ExternalAccess {
    Read,
    Write,
}

/// Who calls, decided by the Host from its own records.
#[derive(Clone, Debug)]
pub(super) struct CallContext {
    pub(super) agent_id: String,
    pub(super) grant_id: String,
    /// The strictest of the grant and the Agent.
    pub(super) access: ExternalAccess,
    pub(super) now: DateTime<Utc>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum ErrorCode {
    RuntimeOffline,
    RuntimeBusy,
    RateLimited,
    Timeout,
    HostOutdated,
    CallGrantInvalid,
    ExternalDisabled,
    AccessDenied,
    AgentUnconfirmed,
    WriteDisabled,
    ProjectNotShared,
    InvalidArguments,
    NoSuchWork,
    ClaimInvalid,
    LeaseExpired,
    WaitingForAnswer,
    WorkClosed,
    PathDenied,
    LinkedFile,
    NotFound,
    NotText,
    TooLarge,
    StaleFile,
    IdempotencyConflict,
    InProgress,
    OutcomeUnknown,
    NothingToCommit,
    RepoBusy,
    SigningRequired,
    CommandsDisabled,
    CommandRefused,
    CommandBusy,
    NoSuchCommand,
    WorkLimitReached,
    Internal,
}

impl ErrorCode {
    pub(super) fn as_str(self) -> &'static str {
        self.describe().0
    }

    /// For a stored answer.
    fn parse(name: &str) -> Option<Self> {
        [
            Self::ExternalDisabled,
            Self::CallGrantInvalid,
            Self::WriteDisabled,
            Self::ProjectNotShared,
            Self::InvalidArguments,
            Self::NoSuchWork,
            Self::ClaimInvalid,
            Self::LeaseExpired,
            Self::WaitingForAnswer,
            Self::WorkClosed,
            Self::PathDenied,
            Self::LinkedFile,
            Self::NotFound,
            Self::NotText,
            Self::TooLarge,
            Self::StaleFile,
            Self::AccessDenied,
            Self::NothingToCommit,
            Self::RepoBusy,
            Self::SigningRequired,
            Self::CommandsDisabled,
            Self::CommandRefused,
            Self::CommandBusy,
            Self::NoSuchCommand,
            Self::WorkLimitReached,
            Self::Internal,
        ]
        .into_iter()
        .find(|code| code.as_str() == name)
    }

    pub(super) fn retryable(self) -> bool {
        matches!(
            self,
            Self::RuntimeOffline
                | Self::RuntimeBusy
                | Self::RateLimited
                | Self::Timeout
                | Self::AgentUnconfirmed
                | Self::InProgress
                | Self::CommandBusy
        )
    }

    /// Fixed sentences, so nothing of this computer leaves in an error.
    pub(super) fn message(self) -> &'static str {
        self.describe().1
    }

    fn describe(self) -> (&'static str, &'static str) {
        match self {
            Self::RuntimeOffline => ("runtime_offline", "The computer is offline."),
            Self::RuntimeBusy => ("runtime_busy", "The computer is busy. Try again."),
            Self::RateLimited => ("rate_limited", "Too many calls. Try again later."),
            Self::Timeout => (
                "timeout",
                "The call timed out. Send a change again with the same requestId.",
            ),
            Self::HostOutdated => ("host_outdated", "The computer needs a newer Alera."),
            Self::CallGrantInvalid => ("call_grant_invalid", "The call could not be verified."),
            Self::ExternalDisabled => ("external_disabled", "External Agents are turned off."),
            Self::AccessDenied => ("access_denied", "Access is not allowed."),
            Self::AgentUnconfirmed => (
                "agent_unconfirmed",
                "This connection is waiting to be confirmed on the computer.",
            ),
            Self::WriteDisabled => ("write_disabled", "Changes are not allowed."),
            Self::ProjectNotShared => ("project_not_shared", "This project is not shared."),
            Self::InvalidArguments => ("invalid_arguments", "The arguments are not valid."),
            Self::NoSuchWork => ("no_such_work", "There is no such work for you."),
            Self::ClaimInvalid => ("claim_invalid", "The claimId is no longer valid."),
            Self::LeaseExpired => ("lease_expired", "The lease expired. Claim the work again."),
            Self::WaitingForAnswer => ("waiting_for_answer", "The question is not answered yet."),
            Self::WorkClosed => ("work_closed", "This work is closed."),
            Self::PathDenied => ("path_denied", "This path is not allowed."),
            Self::LinkedFile => (
                "linked_file",
                "This file has more than one name (a hard link), so it is not available.",
            ),
            Self::NotFound => ("not_found", "The file was not found."),
            Self::NotText => ("not_text", "The file is not UTF-8 text."),
            Self::TooLarge => ("too_large", "The content is too large."),
            Self::StaleFile => ("stale_file", "The file changed. Read it again."),
            Self::IdempotencyConflict => (
                "idempotency_conflict",
                "This requestId was used with other arguments.",
            ),
            Self::InProgress => ("in_progress", "This request is still running."),
            Self::OutcomeUnknown => (
                "outcome_unknown",
                "The outcome is unknown. Check with diff or work_list.",
            ),
            Self::NothingToCommit => ("nothing_to_commit", "There is nothing to commit."),
            Self::RepoBusy => ("repo_busy", "The repository is not ready for a commit."),
            Self::SigningRequired => ("signing_required", "This repository requires signing."),
            Self::CommandsDisabled => (
                "commands_disabled",
                "Running commands is not allowed for this work.",
            ),
            Self::CommandRefused => (
                "command_refused",
                "This command is not run here. Pushing, publishing, deploying, remote access, driving Alera and deleting outside the worktree are left to the user.",
            ),
            Self::CommandBusy => (
                "command_busy",
                "Too many commands are running, or cargo already runs. Wait or stop one.",
            ),
            Self::NoSuchCommand => ("no_such_command", "There is no such command of this work."),
            Self::WorkLimitReached => (
                "work_limit_reached",
                "This work has asked or reported as often as it may. Leave it to the user.",
            ),
            Self::Internal => ("internal", "The call failed."),
        }
    }
}

#[derive(Clone, Debug)]
pub(super) struct ExternalError {
    pub(super) code: ErrorCode,
    /// Paths already written when a change failed half way.
    pub(super) applied: Vec<String>,
}

impl ExternalError {
    /// The `structuredContent` of a tool result with `isError`.
    pub(super) fn to_json(&self) -> Value {
        let mut error = json!({
            "code": self.code.as_str(),
            "message": self.code.message(),
            "retryable": self.code.retryable(),
        });
        if !self.applied.is_empty() {
            error["applied"] = json!(self.applied);
        }
        json!({ "error": error })
    }
}

impl From<ErrorCode> for ExternalError {
    fn from(code: ErrorCode) -> Self {
        Self {
            code,
            applied: Vec::new(),
        }
    }
}

pub(super) type ExternalFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, ExternalError>> + Send + 'a>>;

/// One group of tools. The arguments already passed the schema of the tool.
pub(super) trait ExternalToolHandler: Send + Sync {
    /// The names of [`tools`] this handler answers.
    fn tools(&self) -> &'static [&'static str];

    fn call<'a>(
        &'a self,
        context: &'a CallContext,
        tool: &'a str,
        arguments: &'a Map<String, Value>,
    ) -> ExternalFuture<'a, Value>;
}

/// What a valid claim gives access to.
#[derive(Clone, Debug)]
pub(super) struct Claim {
    pub(super) assignment_id: String,
    pub(super) worktree: PathBuf,
    pub(super) base_commit: String,
    pub(super) branch: String,
    /// The project of the work allows changes.
    pub(super) writable: bool,
}

pub(super) trait ClaimCheck: Send + Sync {
    /// Refuses a claim of another Agent or of a grant that was replaced. A
    /// claim that passes renews its lease here, whatever the call does next.
    fn claim<'a>(
        &'a self,
        context: &'a CallContext,
        claim_id: &'a str,
    ) -> ExternalFuture<'a, Claim>;
}

static WORKTREE_LOCKS: LazyLock<Mutex<HashMap<PathBuf, Weak<tokio::sync::Mutex<()>>>>> =
    LazyLock::new(Default::default);

/// One writer per worktree. A change checks the claim again while it holds
/// this, and revoking, stopping and expiring take it before they change state.
pub(super) fn worktree_lock(worktree: &Path) -> Arc<tokio::sync::Mutex<()>> {
    let mut locks = WORKTREE_LOCKS
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    locks.retain(|_, lock| lock.strong_count() > 0);
    if let Some(lock) = locks.get(worktree).and_then(Weak::upgrade) {
        return lock;
    }
    let lock = Arc::new(tokio::sync::Mutex::new(()));
    locks.insert(worktree.to_path_buf(), Arc::downgrade(&lock));
    lock
}

const DRAIN_WAIT: std::time::Duration = std::time::Duration::from_secs(60);

/// Waits until every change that had begun is done, for a limited time. What
/// was refused before this call stays refused, because each change checks
/// again under its lock.
pub(super) async fn drain_worktree_locks() {
    let locks: Vec<_> = {
        let locks = WORKTREE_LOCKS
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        locks.values().filter_map(Weak::upgrade).collect()
    };
    let done = async {
        for lock in locks {
            drop(lock.lock().await);
        }
    };
    if tokio::time::timeout(DRAIN_WAIT, done).await.is_err() {
        tracing::warn!("a change of an external agent still runs after the wait for it");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_tool_file_matches_its_hints() {
        assert_eq!(tools().len(), 14);
        // Reading access may also take and answer work, which changes state.
        let writing = [
            "apply_patch",
            "commit",
            "run_command",
            "read_command",
            "stop_command",
        ];
        let changing = [
            "work_claim",
            "work_progress",
            "work_ask",
            "work_report",
            "apply_patch",
            "commit",
            "run_command",
            "stop_command",
        ];
        for tool in tools() {
            let name = tool.name.as_str();
            let needs_write = tool.access == ToolAccess::Execute;
            assert_eq!(needs_write, writing.contains(&name), "{name}");
            let read_only = !changing.contains(&name);
            assert_eq!(tool.annotations["readOnlyHint"], read_only, "{name}");
            assert_eq!(tool.input_schema["additionalProperties"], false);
            assert!(tool.max_argument_bytes <= 192 * 1024, "{}", tool.name);
        }
    }
}
