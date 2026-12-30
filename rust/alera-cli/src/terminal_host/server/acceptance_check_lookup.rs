//! Blocking worker for `alera.check_assignment`: combines local Git checks,
//! verified native transcript test records, and high-risk change scanning into
//! one compact page.
use crate::agent_session_history_scan::{
    discover_exact_native_history, HistoryScanPolicy, ProviderHistoryRoot,
    RegisteredHistoryWorkspace,
};
use alera_core::git::{inspect_acceptance_git, GitErrorKind};
use alera_core::runtime::{
    bound_test_history, read_test_commands_from_transcript, BotAssignment, TestCommandHistory,
    Workspace,
};
use serde_json::{json, Value};

fn unavailable_tests(reason: &str) -> TestCommandHistory {
    TestCommandHistory {
        source: "unavailable",
        verified: false,
        runs: Vec::new(),
        omitted_runs: 0,
        note: reason.to_owned(),
    }
}

fn transcript_tests(
    item: &BotAssignment,
    workspace: &Workspace,
    native_id: Option<&str>,
    roots: &[ProviderHistoryRoot],
) -> TestCommandHistory {
    let provider = match item.agent_type.as_str() {
        "claude" | "codex" => item.agent_type.as_str(),
        _ => {
            return unavailable_tests(
                "Only Claude Code and Codex native session transcripts are inspected for test records.",
            );
        }
    };
    let Some(native) = native_id
        .filter(|id| uuid::Uuid::parse_str(id).is_ok_and(|parsed| parsed.to_string() == *id))
    else {
        return unavailable_tests(
            "No verified native conversation ID is recorded for this assignment.",
        );
    };
    if workspace.instance_id.is_empty() || workspace.project_id.is_empty() {
        return unavailable_tests("Workspace identity is incomplete for transcript verification.");
    }
    let matching: Vec<ProviderHistoryRoot> = roots
        .iter()
        .filter(|root| root.provider == provider)
        .cloned()
        .collect();
    if matching.is_empty() {
        return unavailable_tests("No configured session history root for this Agent provider.");
    }
    let registered = RegisteredHistoryWorkspace {
        runtime_instance_id: workspace.instance_id.clone(),
        project_id: workspace.project_id.clone(),
        workspace_id: workspace.id.clone(),
        path: std::path::PathBuf::from(&workspace.path),
    };
    let proof = discover_exact_native_history(
        &matching,
        std::slice::from_ref(&registered),
        HistoryScanPolicy {
            index_user_text: false,
            max_files: 64,
        },
        native,
    );
    let Some(source) = proof.source_proofs.iter().find(|source| {
        source.provider == provider
            && source.workspace_id == registered.workspace_id
            && source.project_id == registered.project_id
            && source.runtime_instance_id == registered.runtime_instance_id
            && source.native_session_id == native
    }) else {
        return unavailable_tests("Verified native session transcript was not found.");
    };
    match read_test_commands_from_transcript(
        &source.canonical_file,
        provider,
        native,
        Some(item.created_at),
    ) {
        Ok(records) => bound_test_history(records),
        Err(error) => {
            tracing::warn!("could not read transcript test records: {error}");
            unavailable_tests("Transcript file could not be read.")
        }
    }
}

pub(super) fn build_acceptance_check(
    item: &BotAssignment,
    workspace: Option<Workspace>,
    native_id: Option<String>,
    roots: Vec<ProviderHistoryRoot>,
    target_branch: Option<String>,
) -> Value {
    let mut result = json!({
        "kind": "assignmentCheck",
        "assignmentId": item.id,
        "title": item.title,
        "state": item.state,
        "workspaceId": item.workspace_id,
        "workspaceName": item.workspace_name,
        "since": item.created_at,
        "repository": false,
        "deployment": "unknown",
    });
    let Some(workspace) = workspace else {
        result["problem"] = json!("The worktree does not exist any more.");
        result["tests"] = json!(unavailable_tests("Worktree is missing."));
        return result;
    };
    match inspect_acceptance_git(
        &workspace.path,
        item.created_at.timestamp(),
        target_branch.as_deref(),
    ) {
        Ok(git) => {
            result["repository"] = json!(true);
            result["branch"] = json!(git.branch);
            if let Some(target) = &git.target_branch {
                result["targetBranch"] = json!(target);
            }
            result["committed"] = json!(git.committed);
            result["commitCount"] = json!(git.commit_count);
            result["unpushedCount"] = json!(git.unpushed_count);
            result["uncommitted"] = json!(git.uncommitted);
            result["uncommittedFileCount"] = json!(git.uncommitted_file_count);
            result["pushState"] = json!(git.push_state);
            result["commits"] = json!(git.commits);
            if git.omitted_commits > 0 {
                result["omittedCommits"] = json!(git.omitted_commits);
            }
            result["files"] = json!(git.files);
            result["totalFiles"] = json!(git.total_files);
            if git.omitted_files > 0 {
                result["omittedFiles"] = json!(git.omitted_files);
            }
            result["totalAdded"] = json!(git.total_added);
            result["totalRemoved"] = json!(git.total_removed);
            result["targetConflict"] = json!(git.target_conflict);
            result["risks"] = json!(git.risks);
            result["riskSummary"] = json!(git.risk_summary);
            if git.omitted_risks > 0 {
                result["omittedRisks"] = json!(git.omitted_risks);
            }
        }
        Err(error) if error.kind == GitErrorKind::NotARepository => {
            result["problem"] = json!("This folder is not a Git repository.");
        }
        Err(error) => {
            tracing::warn!("acceptance git check failed: {error}");
            result["problem"] = json!("Git could not read this worktree.");
        }
    }
    let tests = transcript_tests(item, &workspace, native_id.as_deref(), &roots);
    result["tests"] = json!(tests);
    result["note"] = json!("Read-only local check. Secret values are never echoed, merge conflicts compare HEAD vs target in memory, and transcript test results are untrusted raw tool output (not re-run by Alera).");
    result
}
