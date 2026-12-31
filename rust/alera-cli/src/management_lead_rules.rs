//! Rules that Alera tells when they are needed, with the answer or the message
//! they belong to. The instructions of a Bot keep one line for each. They are
//! read again with every answer, so they also survive a summary of the chat.
use alera_core::management_acp::ManagementProvider;
use serde_json::Value;

/// Up to here the lead reads the change itself.
const FEW_FILES: u64 = 10;
const FEW_LINES: u64 = 400;

/// How the lead checks a lot of code without blocking the group chat, for the
/// answer of `alera.check_assignment`. Bots that do work of the lead wait for
/// their subagents instead, because the end of that turn is their report.
pub(crate) fn long_check(provider: Option<ManagementProvider>) -> String {
    let (start, end) = match provider {
        Some(ManagementProvider::Claude) => (
            "Let a subagent that has this conversation read it in the background, with the Agent tool and subagent_type \"fork\", and end your turn, so that you can answer the user at once.",
            " A turn begins by itself then. You can use the Alera tools in it, and your last answer is shown in the group chat, unless the work came from a talk in your own chat. Any other tool that needs an approval is refused there, so leave that to your next turn.",
        ),
        Some(ManagementProvider::Codex) => (
            "Let a subagent that has this conversation read it in the background, with spawn_agent and fork_turns \"all\" (fork_context true in older versions), and end your turn, so that you can answer the user at once.",
            " No turn begins by itself then, and you read the result only with the next message. So set a short one-time reminder with alera.set_schedule before you end your turn. Set it again when the subagent is not done by then, and delete it when another message already brought you the result.",
        ),
        _ => (
            "When your program can start a subagent that has this conversation, let it read in the background and end your turn, so that you can answer the user at once. Without one, check yourself in short steps.",
            "",
        ),
    };
    format!("This may mean reading a lot of code. {start} Paste the original words of the requirements into its task, because it must not use the Alera tools. It only reads and returns its conclusion with evidence; accepting, writing to workers and asking the user stay with you. Decide when it returns, and do not start it again when Alera reminds you of the report meanwhile.{end} A check the user asked for with the button stays in its own turn. For a review that needs an independent view, use an Agent that has not seen this conversation, never a fork. When little has to be read after all, do it directly, because a fork reads the whole conversation again at every step.")
}

/// For the lead, with a todo that could start now.
pub(crate) const OPEN_TODO: &str = "Alera does not dispatch this todo. While an idle Agent can start it, Alera reminds you now and every 10 minutes, until you dispatch, finish or delete it or set it to wait: set waitForAssignmentId when it waits for a worker, and status inProgress when it waits for the user.";

/// The next step of a merge batch, one for the answer of each tool.
pub(crate) const BATCH_CREATED: &str =
    "Add each branch and the checks it needs with alera.add_merge_batch_branch.";
pub(crate) const BATCH_BRANCH_ADDED: &str = "Record who verified, reviewed or tested which commit with alera.record_merge_check, one call for each required check. A new commit makes earlier checks outdated.";
pub(crate) const BATCH_CHECK_RECORDED: &str =
    "Look at alera.get_merge_batch before merging. It names the checks that are still missing.";
pub(crate) const BATCH_MERGE: &str = "Merge a mergeable branch with alera.merge_batch_branch, never with git merge or another Git tool. Missing, failed or outdated checks are refused.";
pub(crate) const BATCH_REFUSED: &str = "Nothing was changed. Have the named checks done for the current commit and record them with alera.record_merge_check. Never merge it with Git instead.";
pub(crate) const BATCH_CONFLICT: &str = "Never merge it with Git instead.";
pub(crate) const BATCH_MERGING: &str = "The merge is still running and goes on in the background. This is not a failure, although the worktree may look half done. Do not restore files, do not delete lock files, do not run Git there and do not send the merge again. Alera wakes you once when it has ended; alera.get_merge_batch shows it until then.";

/// How to use weekly quotas, with every answer about them. Whoever may read
/// them may also start an Agent, so this is not only for the lead.
pub(crate) const WEEKLY_QUOTAS: &str = "What is left of a weekly quota at its reset is lost, so try to have it used up by then. When an Agent is behind its plan, give it more suitable work that is waiting, in parallel where the parts do not depend on each other. When it is ahead, or its five-hour period is about to run out, give new work to another Agent first. An Agent the user named comes before this. The figures are estimates. Never make up work to use a quota, and never suggest paying for more.";

/// For the lead, with the list of the Bots.
pub(crate) const OTHER_BOTS: &str = "alera.assign_bot gives one of them work. Do so when the user names a Bot or when the purpose or the memory of one fits, and start an Agent otherwise. A Bot reports like an Agent: check the report, then accept it. It cannot hand the work on, so give it only what it can do itself. Begin the text with the exact words of the user, unchanged and marked as theirs, as for an Agent.";

/// Whether a check found much to read. What Git could not measure counts too.
pub(crate) fn reads_a_lot(check: &Value) -> bool {
    let number = |name: &str| check[name].as_u64();
    let (Some(files), Some(added), Some(removed)) = (
        number("totalFiles"),
        number("totalAdded"),
        number("totalRemoved"),
    ) else {
        return true;
    };
    files > FEW_FILES || added + removed > FEW_LINES
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_long_check_is_told_for_the_program_that_runs() {
        let told = long_check;
        let claude = told(Some(ManagementProvider::Claude));
        assert!(claude.contains("subagent_type \"fork\"") && !claude.contains("fork_turns"));
        assert!(claude.contains("is shown in the group chat, unless the work came from a talk"));
        assert!(claude.contains("needs an approval is refused there"));
        let codex = told(Some(ManagementProvider::Codex));
        assert!(codex.contains("fork_turns \"all\"") && !codex.contains("subagent_type"));
        assert!(codex.contains("one-time reminder with alera.set_schedule"));
        assert!(codex.contains("Set it again when the subagent is not done"));
        let other = told(Some(ManagementProvider::Grok));
        assert!(other.contains("check yourself in short steps"));
        for text in [claude, codex, other, told(None)] {
            for rule in [
                "original words of the requirements",
                "must not use the Alera tools",
                "accepting, writing to workers and asking the user stay with you",
                "do not start it again when Alera reminds you",
                "with the button stays in its own turn",
                "never a fork",
            ] {
                assert!(text.contains(rule), "{rule}: {text}");
            }
        }
    }

    #[test]
    fn only_a_change_that_is_known_to_be_small_is_read_directly() {
        let size = |files: u64, added: u64, removed: u64| json!({"totalFiles":files,"totalAdded":added,"totalRemoved":removed});
        assert!(!reads_a_lot(&size(10, 300, 100)));
        assert!(reads_a_lot(&size(11, 1, 0)));
        assert!(reads_a_lot(&size(1, 300, 101)));
        assert!(reads_a_lot(&json!({"repository":false})));
    }
}
