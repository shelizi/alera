//! The published tool error codes. The sentences are fixed here, so nothing a
//! computer writes in an error reaches the caller.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct ToolError {
    pub(crate) code: &'static str,
    pub(crate) message: &'static str,
    pub(crate) retryable: bool,
}

macro_rules! errors {
    ($($name:ident = $code:literal, $retryable:literal, $message:literal;)*) => {
        $(pub(crate) const $name: ToolError = ToolError {
            code: $code,
            message: $message,
            retryable: $retryable,
        };)*
        const ALL: &[ToolError] = &[$($name),*];
    };
}

errors! {
    RUNTIME_OFFLINE = "runtime_offline", true, "The computer is offline.";
    RUNTIME_BUSY = "runtime_busy", true, "The computer is busy. Try again.";
    RATE_LIMITED = "rate_limited", true, "Too many calls. Try again later.";
    TIMEOUT = "timeout", true, "The call timed out. Send a change again with the same requestId.";
    HOST_OUTDATED = "host_outdated", false, "The computer needs a newer Alera.";
    CALL_GRANT_INVALID = "call_grant_invalid", false, "The call could not be verified.";
    EXTERNAL_DISABLED = "external_disabled", false, "External Agents are turned off.";
    ACCESS_DENIED = "access_denied", false, "Access is not allowed.";
    AGENT_UNCONFIRMED = "agent_unconfirmed", true, "This connection is waiting to be confirmed on the computer.";
    WRITE_DISABLED = "write_disabled", false, "Changes are not allowed.";
    PROJECT_NOT_SHARED = "project_not_shared", false, "This project is not shared.";
    INVALID_ARGUMENTS = "invalid_arguments", false, "The arguments are not valid.";
    NO_SUCH_WORK = "no_such_work", false, "There is no such work for you.";
    CLAIM_INVALID = "claim_invalid", false, "The claimId is no longer valid.";
    LEASE_EXPIRED = "lease_expired", false, "The lease expired. Claim the work again.";
    WAITING_FOR_ANSWER = "waiting_for_answer", false, "The question is not answered yet.";
    WORK_CLOSED = "work_closed", false, "This work is closed.";
    PATH_DENIED = "path_denied", false, "This path is not allowed.";
    LINKED_FILE = "linked_file", false, "This file has more than one name (a hard link), so it is not available.";
    NOT_FOUND = "not_found", false, "The file was not found.";
    NOT_TEXT = "not_text", false, "The file is not UTF-8 text.";
    TOO_LARGE = "too_large", false, "The content is too large.";
    STALE_FILE = "stale_file", false, "The file changed. Read it again.";
    IDEMPOTENCY_CONFLICT = "idempotency_conflict", false, "This requestId was used with other arguments.";
    IN_PROGRESS = "in_progress", true, "This request is still running.";
    OUTCOME_UNKNOWN = "outcome_unknown", false, "The outcome is unknown. Check with diff or work_list.";
    NOTHING_TO_COMMIT = "nothing_to_commit", false, "There is nothing to commit.";
    REPO_BUSY = "repo_busy", false, "The repository is not ready for a commit.";
    SIGNING_REQUIRED = "signing_required", false, "This repository requires signing.";
    COMMANDS_DISABLED = "commands_disabled", false, "Running commands is not allowed for this work.";
    COMMAND_REFUSED = "command_refused", false, "This command is not run here. Pushing, publishing, deploying, remote access, driving Alera and deleting outside the worktree are left to the user.";
    COMMAND_BUSY = "command_busy", true, "Too many commands are running, or cargo already runs. Wait or stop one.";
    NO_SUCH_COMMAND = "no_such_command", false, "There is no such command of this work.";
    WORK_LIMIT_REACHED = "work_limit_reached", false, "This work has asked or reported as often as it may. Leave it to the user.";
    INTERNAL = "internal", false, "The call failed.";
}

impl ToolError {
    pub(crate) fn from_code(code: &str) -> Option<Self> {
        ALL.iter().find(|error| error.code == code).copied()
    }
}
