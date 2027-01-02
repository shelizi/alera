//! Persistent merge batches of the lead. The Host, not the model, decides
//! whether the required evidence is fresh enough for a merge. What reads or
//! changes a repository runs beside the server, because a merge can take
//! minutes.
use super::client_delivery::LocalClientRole;
use super::merge_lane::{MergePlace, RunningMerges};
use super::room_requests::stored;
use super::slow_work::SlowWork;
use super::{ClientKind, ServerActor, ServerCommand};
use crate::management_agent::ManagementSearchLease;
use crate::management_lead_rules as lead_rules;
use crate::management_mcp::ExtraRequest;
use crate::management_work_mcp::WorkRequest;
use crate::terminal_host::host_error::{HostError, HostResult};
use alera_core::runtime::{
    MergeBatch, MergeBatchBranch, MergeCheck, MergeCheckKind, RuntimeStore, Workspace,
    WorkspaceStatus,
};
use chrono::Utc;
use git2::{
    build::CheckoutBuilder, BranchType, MergeOptions, Oid, Repository, RepositoryState,
    StatusOptions, Tree, TreeWalkMode, TreeWalkResult,
};
use serde::Serialize;
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, Ordering};

#[path = "bot_merge_batch_link_safety.rs"]
mod link_safety;
#[path = "bot_merge_runs.rs"]
mod runs;

const MAX_BATCHES: usize = 50;
const MAX_CONFLICTS: usize = 50;
const MAX_PENDING_PATHS: usize = 5;

struct MergeBatchCheckInput {
    batch_id: String,
    branch: String,
    check: MergeCheckKind,
    passed: bool,
    actor: Option<String>,
    commit_id: Option<String>,
    note: Option<String>,
}

#[derive(Clone)]
struct CheckState {
    kind: MergeCheckKind,
    passed: bool,
    commit_id: String,
}

impl From<&MergeCheck> for CheckState {
    fn from(check: &MergeCheck) -> Self {
        Self {
            kind: check.kind,
            passed: check.passed,
            commit_id: check.commit_id.clone(),
        }
    }
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
#[derive(Debug)]
struct Gate {
    missing: Vec<MergeCheckKind>,
    stale: Vec<MergeCheckKind>,
    failed: Vec<MergeCheckKind>,
    mergeable: bool,
}

fn gate(required: &[MergeCheckKind], checks: &[CheckState], tip: &str) -> Gate {
    let mut gate = Gate {
        missing: vec![],
        stale: vec![],
        failed: vec![],
        mergeable: false,
    };
    for kind in required {
        match checks.iter().find(|check| check.kind == *kind) {
            None => gate.missing.push(*kind),
            Some(check) if check.commit_id != tip => gate.stale.push(*kind),
            Some(check) if !check.passed => gate.failed.push(*kind),
            _ => {}
        }
    }
    gate.mergeable = gate.missing.is_empty() && gate.stale.is_empty() && gate.failed.is_empty();
    gate
}

#[derive(Debug)]
enum MergeRun {
    Refused {
        gate: Gate,
        tip: String,
    },
    Conflict {
        conflicts: Vec<String>,
        truncated: bool,
        tip: String,
    },
    Merged {
        result_commit: String,
        source_tip: String,
        already_merged: bool,
        fast_forward: bool,
    },
}

fn git_problem(error: git2::Error) -> String {
    format!("Git state could not be confirmed: {}", error.message())
}

fn valid_branch(name: &str) -> bool {
    !name.starts_with('-') && git2::Branch::name_is_valid(name).unwrap_or(false)
}

fn open_repository(path: &str) -> Result<Repository, String> {
    Repository::open(path).map_err(|_| "The workspace is not a readable Git worktree.".to_owned())
}

fn branch_tip(repo: &Repository, branch: &str) -> Result<String, String> {
    if !valid_branch(branch) {
        return Err("Invalid Git branch name.".to_owned());
    }
    let found = repo
        .find_branch(branch, BranchType::Local)
        .map_err(|_| format!("Local branch \"{branch}\" was not found."))?;
    let reference = found.get();
    if reference.symbolic_target().map_err(git_problem)?.is_some() {
        return Err(format!(
            "Local branch \"{branch}\" is symbolic and cannot be merged safely."
        ));
    }
    Ok(reference
        .peel_to_commit()
        .map_err(git_problem)?
        .id()
        .to_string())
}

fn validate_source_branch(path: &str, branch: &str) -> Result<String, String> {
    let repo = open_repository(path)?;
    let tip = branch_tip(&repo, branch)?;
    let head = repo.head().map_err(git_problem)?;
    if head.name().map_err(git_problem)? == format!("refs/heads/{branch}").as_str() {
        return Err(
            "Choose the workspace of the integration branch, not the worktree where this branch is checked out."
                .to_owned(),
        );
    }
    Ok(tip)
}

fn source_commit(
    path: &str,
    branch: &str,
    commit: Option<&str>,
) -> Result<(String, String), String> {
    let repo = open_repository(path)?;
    let tip = branch_tip(&repo, branch)?;
    let requested = commit.unwrap_or(&tip).trim().to_ascii_lowercase();
    let chosen_oid = Oid::from_str(&requested).map_err(git_problem)?;
    let chosen = chosen_oid.to_string();
    repo.find_commit(chosen_oid)
        .map_err(|_| "The commit is not in this repository.".to_owned())?;
    let tip_oid = Oid::from_str(&tip).map_err(git_problem)?;
    if chosen_oid != tip_oid
        && !repo
            .graph_descendant_of(tip_oid, chosen_oid)
            .map_err(git_problem)?
    {
        return Err("The commit is not on this branch.".to_owned());
    }
    Ok((tip, chosen))
}

fn clean_checkout(repo: &Repository) -> Result<(), String> {
    if repo.state() != RepositoryState::Clean {
        return Err("Finish or abort the in-progress Git operation before merging.".to_owned());
    }
    let mut index = repo.index().map_err(git_problem)?;
    index.read(true).map_err(git_problem)?;
    if index.has_conflicts()
        || index.iter().any(|entry| {
            !matches!(entry.mode, 0o100644 | 0o100755 | 0o120000 | 0o160000)
                || (entry.flags & 0xb000) != 0
                || (entry.flags_extended & 0x6000) != 0
        })
    {
        return Err(
            "Special or conflicted index entries require manual Git work first.".to_owned(),
        );
    }
    let mut options = StatusOptions::new();
    options
        .include_untracked(true)
        .recurse_untracked_dirs(true)
        // Gitlink contents are outside this checkout's merge surface. A missing
        // or junction-backed submodule must not block an unrelated file merge.
        .exclude_submodules(true)
        .include_ignored(false);
    let statuses = repo.statuses(Some(&mut options)).map_err(git_problem)?;
    let mut pending = statuses
        .iter()
        .filter(|entry| !alera_core::git::status_entry_is_ignored_junction(repo, entry))
        .map(|entry| entry.path().map(str::to_owned).map_err(git_problem))
        .collect::<Result<Vec<_>, _>>()?;
    pending.sort();
    pending.dedup();
    if !pending.is_empty() {
        return Err(pending_checkout_changes_message(&pending));
    }
    Ok(())
}

fn pending_checkout_changes_message(paths: &[String]) -> String {
    let shown = paths
        .iter()
        .take(MAX_PENDING_PATHS)
        .map(|path| format!("{path:?}"))
        .collect::<Vec<_>>()
        .join(", ");
    let omitted = paths.len().saturating_sub(MAX_PENDING_PATHS);
    let more = if omitted == 0 {
        String::new()
    } else {
        format!(", and {omitted} more")
    };
    format!(
        "Commit or remove pending changes in the integration worktree before merging. Paths: {shown}{more}."
    )
}

fn special_tree_entries(tree: &Tree<'_>) -> Result<BTreeMap<String, (i32, Oid)>, String> {
    let mut entries = BTreeMap::new();
    tree.walk(TreeWalkMode::PreOrder, |root, entry| {
        let mode = entry.filemode();
        if matches!(mode, 0o120000 | 0o160000) {
            let path = format!("{}{}", root, String::from_utf8_lossy(entry.name_bytes()));
            entries.insert(path, (mode, entry.id()));
        }
        TreeWalkResult::Ok
    })
    .map_err(git_problem)?;
    Ok(entries)
}

fn ensure_special_entries_unchanged(
    repo: &Repository,
    head: &git2::Commit<'_>,
    merged_tree_id: Oid,
) -> Result<(), String> {
    let before = special_tree_entries(&head.tree().map_err(git_problem)?)?;
    let merged_tree = repo.find_tree(merged_tree_id).map_err(git_problem)?;
    let after = special_tree_entries(&merged_tree)?;
    for (path, entry) in &before {
        if after.get(path) != Some(entry) {
            return Err(format!(
                "The merge would change special Git entry \"{path}\" (submodule or symbolic link); update it manually first."
            ));
        }
    }
    for path in after.keys() {
        if !before.contains_key(path) {
            return Err(format!(
                "The merge would change special Git entry \"{path}\" (submodule or symbolic link); update it manually first."
            ));
        }
    }
    Ok(())
}

fn head_branch(repo: &Repository) -> Result<(String, String), String> {
    let head = repo.head().map_err(git_problem)?;
    let name = head
        .name()
        .map_err(git_problem)?
        .strip_prefix("refs/heads/")
        .ok_or_else(|| {
            "The integration branch must be checked out, not a detached HEAD.".to_owned()
        })?;
    let commit = head.peel_to_commit().map_err(git_problem)?.id().to_string();
    Ok((name.to_owned(), commit))
}

fn conflict_paths(index: &git2::Index) -> Result<(Vec<String>, bool), String> {
    let mut paths = Vec::new();
    let mut truncated = false;
    for conflict in index.conflicts().map_err(git_problem)? {
        let conflict = conflict.map_err(git_problem)?;
        let entry = conflict
            .our
            .or(conflict.their)
            .or(conflict.ancestor)
            .ok_or_else(|| "Git reported an empty conflict.".to_owned())?;
        if paths.len() == MAX_CONFLICTS {
            truncated = true;
            break;
        }
        paths.push(String::from_utf8_lossy(&entry.path).to_string());
    }
    paths.sort();
    paths.dedup();
    Ok((paths, truncated))
}

/// Merge the immutable source commit into the checked-out integration branch.
/// Conflicts are found in memory before any checkout, so a conflict never
/// leaves merge state or conflicted files behind.
fn merge_checked(
    path: &str,
    source: &str,
    integration: &str,
    required: Vec<MergeCheckKind>,
    checks: Vec<CheckState>,
) -> Result<MergeRun, String> {
    if source == integration {
        return Err("Choose a different integration branch.".to_owned());
    }
    if !valid_branch(source) || !valid_branch(integration) {
        return Err("Invalid Git branch name.".to_owned());
    }
    let mut phases = runs::Phases::start();
    let repo = open_repository(path)?;
    let source_ref = format!("refs/heads/{source}");
    let integration_ref = format!("refs/heads/{integration}");
    let mut transaction = repo.transaction().map_err(git_problem)?;
    transaction.lock_ref(&source_ref).map_err(git_problem)?;
    transaction
        .lock_ref(&integration_ref)
        .map_err(git_problem)?;

    clean_checkout(&repo)?;
    phases.mark("cleanCheck");
    let (current, head_id) = head_branch(&repo)?;
    if current != integration {
        return Err(format!(
            "The workspace is on \"{current}\"; check out integration branch \"{integration}\" there first."
        ));
    }
    let source_id = branch_tip(&repo, source)?;
    if branch_tip(&repo, integration)? != head_id {
        return Err("The checked-out integration branch could not be confirmed.".to_owned());
    }
    let gate = gate(&required, &checks, &source_id);
    if !gate.mergeable {
        return Ok(MergeRun::Refused {
            gate,
            tip: source_id,
        });
    }

    let head_oid = Oid::from_str(&head_id).map_err(git_problem)?;
    let source_oid = Oid::from_str(&source_id).map_err(git_problem)?;
    let head = repo.find_commit(head_oid).map_err(git_problem)?;
    let head_tree = head.tree().map_err(git_problem)?;
    let source_commit = repo.find_commit(source_oid).map_err(git_problem)?;
    if source_oid == head_oid
        || repo
            .graph_descendant_of(head_oid, source_oid)
            .map_err(git_problem)?
    {
        return Ok(MergeRun::Merged {
            result_commit: head_id,
            source_tip: source_id,
            already_merged: true,
            fast_forward: false,
        });
    }
    let fast_forward = repo
        .graph_descendant_of(source_oid, head_oid)
        .map_err(git_problem)?;
    let (new_head, tree_id) = if fast_forward {
        let tree_id = source_commit.tree_id();
        ensure_special_entries_unchanged(&repo, &head, tree_id)?;
        phases.mark("specialEntries");
        let files =
            link_safety::ensure_checkout_paths_do_not_traverse_links(&repo, &head_tree, tree_id)?;
        phases.changes(files);
        phases.mark("linkCheck");
        (source_oid, tree_id)
    } else {
        let mut options = MergeOptions::new();
        // Rename guessing is useful for display, but must not silently decide
        // how two independent changes to similar files are combined.
        options.find_renames(false);
        let mut merged = repo
            .merge_commits(&head, &source_commit, Some(&options))
            .map_err(git_problem)?;
        phases.mark("mergeTrees");
        if merged.has_conflicts() {
            let (conflicts, truncated) = conflict_paths(&merged)?;
            return Ok(MergeRun::Conflict {
                conflicts,
                truncated,
                tip: source_id,
            });
        }
        let tree = merged.write_tree_to(&repo).map_err(git_problem)?;
        phases.mark("writeTree");
        ensure_special_entries_unchanged(&repo, &head, tree)?;
        phases.mark("specialEntries");
        let files =
            link_safety::ensure_checkout_paths_do_not_traverse_links(&repo, &head_tree, tree)?;
        phases.changes(files);
        phases.mark("linkCheck");
        let signature = repo
            .signature()
            .map_err(|_| "Configure Git user.name and user.email before merging.".to_owned())?;
        let message = format!("Merge branch '{source}' into {integration}");
        let commit = repo
            .commit(
                None,
                &signature,
                &signature,
                &message,
                &repo.find_tree(tree).map_err(git_problem)?,
                &[&head, &source_commit],
            )
            .map_err(git_problem)?;
        (commit, tree)
    };
    let new_commit = repo.find_commit(new_head).map_err(git_problem)?;
    phases.mark("prepare");
    let mut preflight = CheckoutBuilder::new();
    preflight.safe().dry_run().overwrite_ignored(false);
    repo.checkout_tree(new_commit.as_object(), Some(&mut preflight))
        .map_err(git_problem)?;
    phases.mark("dryRun");
    if head_branch(&repo)? != (integration.to_owned(), head_id.clone()) {
        return Err("The integration workspace changed while the merge was prepared.".to_owned());
    }
    let mut checkout = CheckoutBuilder::new();
    checkout.safe().overwrite_ignored(false);
    if let Err(error) = repo.checkout_tree(new_commit.as_object(), Some(&mut checkout)) {
        restore_head_checkout(&repo, &head);
        return Err(git_problem(error));
    }
    phases.mark("checkout");
    let mut index = repo.index().map_err(|error| {
        restore_head_checkout(&repo, &head);
        git_problem(error)
    })?;
    index.read(true).map_err(|error| {
        restore_head_checkout(&repo, &head);
        git_problem(error)
    })?;
    phases.mark("readIndex");
    let tree_matches =
        !index.has_conflicts() && index.write_tree_to(&repo).is_ok_and(|id| id == tree_id);
    if !tree_matches {
        restore_head_checkout(&repo, &head);
        return Err(
            "The checkout did not match the reviewed merge; no branch was moved.".to_owned(),
        );
    }
    phases.mark("verifyTree");
    let head_before_move = match head_branch(&repo) {
        Ok(head_before_move) => head_before_move,
        Err(error) => {
            restore_head_checkout(&repo, &head);
            return Err(error);
        }
    };
    if head_before_move != (integration.to_owned(), head_id) {
        restore_head_checkout(&repo, &head);
        return Err("The integration workspace changed before the branch could move.".to_owned());
    }
    if let Err(error) = transaction.set_target(
        &integration_ref,
        new_head,
        None,
        "alera: merge checked batch branch",
    ) {
        restore_head_checkout(&repo, &head);
        return Err(git_problem(error));
    }
    if let Err(error) = transaction.commit() {
        restore_head_checkout(&repo, &head);
        return Err(git_problem(error));
    }
    if branch_tip(&repo, integration)? != new_head.to_string() {
        return Err("The integration branch could not be confirmed after the merge.".to_owned());
    }
    Ok(MergeRun::Merged {
        result_commit: new_head.to_string(),
        source_tip: source_id,
        already_merged: false,
        fast_forward,
    })
}

fn restore_head_checkout(repo: &Repository, head: &git2::Commit<'_>) {
    let mut rollback = CheckoutBuilder::new();
    rollback.force().remove_untracked(false);
    let _ = repo.checkout_tree(head.as_object(), Some(&mut rollback));
    if let Ok(tree) = head.tree() {
        if let Ok(mut index) = repo.index() {
            let _ = index.read_tree(&tree);
            let _ = index.write();
        }
    }
}

fn batch_json(batch: &MergeBatch, branches: Option<usize>) -> Value {
    json!({"batchId":&batch.id,"title":&batch.title,"projectId":&batch.project_id,
        "requireHandsOn":batch.require_hands_on,"createdAt":batch.created_at,"updatedAt":batch.updated_at,"branches":branches})
}

fn check_json(check: &MergeCheck) -> Value {
    json!({"check":check.kind,"passed":check.passed,"actor":check.actor,
        "recordedBy":{"botId":check.recorded_by_bot_id,"name":check.recorded_by_name},
        "commitId":check.commit_id,"note":check.note,"createdAt":check.created_at})
}

fn branch_json(
    entry: &MergeBatchBranch,
    checks: &[MergeCheck],
    tip: Result<String, String>,
    details: bool,
) -> Value {
    let states: Vec<_> = checks.iter().map(CheckState::from).collect();
    let mut value = json!({"branch":&entry.branch,"workspaceId":&entry.workspace_id,
        "assignmentId":&entry.assignment_id,
        "requiredChecks":&entry.required_checks,
        "merged":entry.merged_commit_id.as_ref().map(|commit| json!({"commitId":commit,
            "integrationBranch":&entry.integration_branch,"mergedAt":entry.merged_at}))});
    match tip {
        Ok(tip) => {
            let gate = gate(&entry.required_checks, &states, &tip);
            value["tip"] = json!(tip);
            value["mergeable"] = json!(gate.mergeable);
            value["missing"] = json!(gate.missing);
            value["stale"] = json!(gate.stale);
            value["failed"] = json!(gate.failed);
        }
        Err(problem) => {
            value["mergeable"] = json!(false);
            value["repositoryProblem"] = json!(problem);
        }
    }
    if details {
        value["checks"] = json!(checks.iter().map(check_json).collect::<Vec<_>>());
    }
    value
}

async fn with_git<T: Send + 'static>(
    failed: &'static str,
    work: impl FnOnce() -> Result<T, String> + Send + 'static,
) -> HostResult<T> {
    tokio::task::spawn_blocking(work)
        .await
        .map_err(|_| HostError::state(failed))?
        .map_err(HostError::state)
}

fn denied() -> HostError {
    HostError::unauthorized("A live management MCP capability is required.")
}

/// The lead that asked, with all that the work needs without the server.
struct MergeLead {
    store: RuntimeStore,
    bot: String,
    name: String,
    running: RunningMerges,
    /// When the request came in, which the receipt is counted from.
    received: tokio::time::Instant,
}

impl ServerActor {
    async fn merge_lead(
        &self,
        generation: &str,
        received: tokio::time::Instant,
    ) -> HostResult<MergeLead> {
        let bot = self.calling_bot(generation).await?;
        let mut lead = MergeLead {
            received,
            store: self.runtime_store.clone(),
            bot,
            name: "Lead".into(),
            running: self.rooms.merges.running.clone(),
        };
        lead.still_leads().await?;
        let bots = lead.store.management_bots().await.map_err(stored)?;
        if let Some(bot) = bots.bot(&lead.bot) {
            lead.name = bot.name.clone();
        }
        Ok(lead)
    }

    /// Answers later, so a slow repository never holds up a Terminal.
    pub(super) async fn start_merge_tool(
        &mut self,
        client_id: u64,
        request_id: i64,
        payload: &Value,
    ) -> HostResult<()> {
        let received = tokio::time::Instant::now();
        self.require_auth(client_id)?;
        if !self.clients.get(&client_id).is_some_and(|client| {
            client.kind == ClientKind::Local && client.local_role == LocalClientRole::Cli
        }) {
            return Err(denied());
        }
        let generation = payload["generation"].as_str().ok_or_else(denied)?;
        let token = payload["capability"].as_str().ok_or_else(denied)?;
        let name = payload["tool"].as_str().ok_or_else(denied)?;
        let lease = self
            .management_agent
            .search_lease(generation, token)
            .ok_or_else(denied)?;
        let ExtraRequest::Work(request) =
            ExtraRequest::parse(name, &payload["arguments"]).map_err(HostError::format)?
        else {
            return Err(denied());
        };
        let lead = self.merge_lead(generation, received).await?;
        if let WorkRequest::GetMergeBatch { batch_id, details } = request {
            return self.deferred_request_scheduler().schedule_typed(
                client_id,
                request_id,
                "managementMcp.mergeBatch",
                async move { lead.get_merge_batch(batch_id, details).await },
                move |client_id, request_id, result| ServerCommand::ManagementLookupFinished {
                    client_id,
                    request_id,
                    lease,
                    result,
                },
            );
        }
        if matches!(request, WorkRequest::MergeBatchBranch { .. }) {
            return self
                .start_branch_merge(client_id, request_id, generation, lead, request, lease)
                .await;
        }
        let place = self.rooms.merges.take_place().await?;
        let inbox = self.inbox.clone();
        tokio::spawn(async move {
            let promised = AtomicBool::new(false);
            let result = lead.in_turn(request, place, &lease, &promised).await;
            let _ = inbox.send(ServerCommand::ManagementLookupFinished {
                client_id,
                request_id,
                lease,
                result,
            });
        });
        Ok(())
    }

    pub(super) async fn create_merge_batch(
        &self,
        generation: &str,
        title: String,
        project_id: Option<String>,
        require_hands_on: bool,
    ) -> HostResult<Value> {
        let bot = self
            .merge_lead(generation, tokio::time::Instant::now())
            .await?
            .bot;
        if let Some(project) = &project_id {
            if self
                .runtime_store
                .find_project(project)
                .await
                .map_err(stored)?
                .is_none()
            {
                return Err(HostError::state("Registered project not found."));
            }
        }
        let batch = self
            .runtime_store
            .create_merge_batch(
                &bot,
                &title,
                project_id.as_deref(),
                require_hands_on,
                Utc::now(),
            )
            .await
            .map_err(stored)?;
        Ok(
            json!({"kind":"mergeBatchCreated","batch":batch_json(&batch,Some(0)),
            "next":lead_rules::BATCH_CREATED}),
        )
    }

    pub(super) async fn list_merge_batches(&self, generation: &str) -> HostResult<Value> {
        self.merge_lead(generation, tokio::time::Instant::now())
            .await?;
        let batches = self
            .runtime_store
            .merge_batches(MAX_BATCHES)
            .await
            .map_err(stored)?;
        let mut items = Vec::new();
        for batch in &batches {
            let branches = self
                .runtime_store
                .merge_batch_branches(&batch.id)
                .await
                .map_err(stored)?
                .len();
            items.push(batch_json(batch, Some(branches)));
        }
        Ok(json!({"kind":"mergeBatches","items":items}))
    }
}

impl MergeLead {
    async fn still_leads(&self) -> HostResult<()> {
        let state = self.store.room_state().await.map_err(stored)?;
        if state.lead_bot_id.as_deref() != Some(self.bot.as_str()) {
            return Err(HostError::state(
                "Only the lead of the group chat can use this tool.",
            ));
        }
        Ok(())
    }

    /// Everything the decision rests on is read when its turn has come. A
    /// commit made while a merge waited leaves its checks stale.
    async fn in_turn(
        &self,
        mut request: WorkRequest,
        place: MergePlace,
        lease: &ManagementSearchLease,
        promised: &AtomicBool,
    ) -> HostResult<Value> {
        if let WorkRequest::RecordMergeCheck {
            batch_id,
            branch,
            commit_id,
            ..
        } = &mut request
        {
            // What was checked is the commit of now, not one that arrives
            // while this waits.
            if commit_id.is_none() {
                *commit_id = self.present_tip(batch_id, branch).await;
            }
        }
        let turn = place.turn().await?;
        let _slow = SlowWork::watch_background("managementMcp.merge", turn.waited_ms);
        // A merge the lead was told will go on outlives the turn that asked.
        if !promised.load(Ordering::SeqCst) && !lease.is_current() {
            return Err(denied());
        }
        self.still_leads().await?;
        match request {
            WorkRequest::AddMergeBatchBranch {
                batch_id,
                branch,
                workspace_id,
                assignment_id,
                required_checks,
            } => {
                self.add_merge_batch_branch(
                    batch_id,
                    branch,
                    workspace_id,
                    assignment_id,
                    required_checks,
                )
                .await
            }
            WorkRequest::RecordMergeCheck {
                batch_id,
                branch,
                check,
                passed,
                actor,
                commit_id,
                note,
            } => {
                self.record_merge_batch_check(MergeBatchCheckInput {
                    batch_id,
                    branch,
                    check,
                    passed,
                    actor,
                    commit_id,
                    note,
                })
                .await
            }
            WorkRequest::MergeBatchBranch {
                batch_id,
                branch,
                integration_branch,
            } => {
                self.merge_batch_branch(batch_id, branch, integration_branch)
                    .await
            }
            _ => Err(denied()),
        }
    }

    /// `None` when it is not known; the request itself then says why.
    async fn present_tip(&self, batch_id: &str, branch: &str) -> Option<String> {
        let entry = self.store.merge_batch_branch(batch_id, branch).await;
        let entry = entry.ok().flatten()?;
        let path = self.merge_workspace(&entry.workspace_id).await.ok()?.path;
        let branch = branch.to_owned();
        with_git("The commit check failed.", move || {
            branch_tip(&open_repository(&path)?, &branch)
        })
        .await
        .ok()
    }

    async fn merge_workspace(&self, workspace_id: &str) -> HostResult<Workspace> {
        self.store
            .find_workspace(workspace_id)
            .await
            .map_err(stored)?
            .filter(|workspace| {
                workspace.status == WorkspaceStatus::Active && workspace.archived_at.is_none()
            })
            .ok_or_else(|| HostError::state("Registered active workspace not found."))
    }

    async fn add_merge_batch_branch(
        &self,
        batch_id: String,
        branch: String,
        workspace_id: String,
        assignment_id: Option<String>,
        checks: Vec<MergeCheckKind>,
    ) -> HostResult<Value> {
        if self
            .store
            .merge_batch(&batch_id)
            .await
            .map_err(stored)?
            .is_none()
        {
            return Err(HostError::state("Merge batch not found."));
        }
        if let Some(assignment) = &assignment_id {
            if self
                .store
                .bot_assignment(assignment)
                .await
                .map_err(stored)?
                .is_none()
            {
                return Err(HostError::state("Assignment not found."));
            }
        }
        let workspace = self.merge_workspace(&workspace_id).await?;
        let path = workspace.path.clone();
        let branch_name = branch.clone();
        let tip = with_git("The branch check failed.", move || {
            validate_source_branch(&path, &branch_name)
        })
        .await?;
        let entry = self
            .store
            .upsert_merge_branch(
                &batch_id,
                &branch,
                &workspace_id,
                assignment_id.as_deref(),
                &checks,
                Utc::now(),
            )
            .await
            .map_err(stored)?;
        Ok(json!({"kind":"mergeBatchBranchAdded","batchId":batch_id,
            "branch":entry.branch,"workspaceId":entry.workspace_id,"assignmentId":entry.assignment_id,
            "requiredChecks":entry.required_checks,"tip":tip,
            "next":lead_rules::BATCH_BRANCH_ADDED}))
    }

    async fn record_merge_batch_check(&self, input: MergeBatchCheckInput) -> HostResult<Value> {
        let MergeBatchCheckInput {
            batch_id,
            branch,
            check,
            passed,
            actor,
            commit_id,
            note,
        } = input;
        let (bot, lead_name) = (&self.bot, &self.name);
        let entry = self
            .store
            .merge_batch_branch(&batch_id, &branch)
            .await
            .map_err(stored)?
            .ok_or_else(|| HostError::state("Merge branch not found."))?;
        let workspace = self.merge_workspace(&entry.workspace_id).await?;
        let path = workspace.path.clone();
        let branch_name = branch.clone();
        let explicit = commit_id.clone();
        let (tip, commit) = with_git("The commit check failed.", move || {
            source_commit(&path, &branch_name, explicit.as_deref())
        })
        .await?;
        let actor = actor.unwrap_or_else(|| lead_name.clone());
        let recorded = self
            .store
            .record_merge_check(alera_core::runtime::NewMergeCheck {
                batch_id: &batch_id,
                branch_name: &branch,
                kind: check,
                passed,
                actor: &actor,
                recorded_by_bot_id: bot,
                recorded_by_name: lead_name,
                commit: &commit,
                note: note.as_deref(),
                now: Utc::now(),
            })
            .await
            .map_err(stored)?;
        Ok(
            json!({"kind":"mergeCheckRecorded","batchId":batch_id,"branch":branch,
            "check":check,"passed":passed,"actor":recorded.actor,"commitId":commit,
            "currentTip":tip,"stale":tip != commit,
            "recordedBy":{"botId":bot,"name":recorded.recorded_by_name},
            "next":lead_rules::BATCH_CHECK_RECORDED}),
        )
    }

    async fn get_merge_batch(&self, batch_id: String, details: bool) -> HostResult<Value> {
        let batch = self
            .store
            .merge_batch(&batch_id)
            .await
            .map_err(stored)?
            .ok_or_else(|| HostError::state("Merge batch not found."))?;
        let branches = self
            .store
            .merge_batch_branches(&batch_id)
            .await
            .map_err(stored)?;
        let latest = self
            .store
            .latest_merge_checks(&batch_id)
            .await
            .map_err(stored)?;
        let mut items = Vec::new();
        let mut mergeable = 0;
        let mut next = lead_rules::BATCH_MERGE;
        for entry in &branches {
            let tip = match self.merge_workspace(&entry.workspace_id).await {
                Ok(workspace) => {
                    let path = workspace.path.clone();
                    let branch = entry.branch.clone();
                    tokio::task::spawn_blocking(move || {
                        let repo = open_repository(&path)?;
                        branch_tip(&repo, &branch)
                    })
                    .await
                    .map_err(|_| "The branch check failed.".to_owned())
                    .and_then(|tip| tip)
                }
                Err(_) => Err("Registered active workspace not found.".to_owned()),
            };
            let checks: Vec<_> = latest
                .iter()
                .filter(|check| check.branch == entry.branch)
                .cloned()
                .collect();
            let mut item = branch_json(entry, &checks, tip, details);
            if let Some(run) = self.running.of(&batch_id, &entry.branch) {
                item["merging"] = json!({"startedAt":run.started_at,
                    "integrationBranch":run.integration_branch});
                next = lead_rules::BATCH_MERGING;
            }
            if item["mergeable"] == true {
                mergeable += 1;
            }
            items.push(item);
        }
        Ok(
            json!({"kind":"mergeBatch","batchId":&batch.id,"title":&batch.title,
            "projectId":&batch.project_id,"requireHandsOn":batch.require_hands_on,"total":branches.len(),"mergeable":mergeable,
            "branches":items,"next":next}),
        )
    }

    async fn merge_batch_branch(
        &self,
        batch_id: String,
        branch: String,
        integration_branch: String,
    ) -> HostResult<Value> {
        let entry = self
            .store
            .merge_batch_branch(&batch_id, &branch)
            .await
            .map_err(stored)?
            .ok_or_else(|| HostError::state("Merge branch not found."))?;
        let workspace = self.merge_workspace(&entry.workspace_id).await?;
        let latest: Vec<_> = self
            .store
            .latest_merge_checks(&batch_id)
            .await
            .map_err(stored)?
            .iter()
            .filter(|check| check.branch == branch)
            .map(CheckState::from)
            .collect();
        let path = workspace.path.clone();
        let source = branch.clone();
        let integration = integration_branch.clone();
        let required = entry.required_checks.clone();
        let run = with_git("The merge failed.", move || {
            merge_checked(&path, &source, &integration, required, latest)
        })
        .await?;
        match run {
            MergeRun::Refused { gate, tip } => Ok(json!({"kind":"mergeBatchBranchResult",
                "merged":false,"reason":"checksNotPassed","batchId":batch_id,"branch":branch,
                "integrationBranch":integration_branch,"tip":tip,"missing":gate.missing,
                "stale":gate.stale,"failed":gate.failed,"next":lead_rules::BATCH_REFUSED})),
            MergeRun::Conflict {
                conflicts,
                truncated,
                tip,
            } => Ok(json!({"kind":"mergeBatchBranchResult",
                "merged":false,"reason":"conflict","batchId":batch_id,"branch":branch,
                "integrationBranch":integration_branch,"tip":tip,"conflicts":conflicts,
                "truncated":truncated,"restored":true,
                "message":"The merge stopped before changing the worktree or branch; resolve the conflict outside this batch and run the required checks again.","next":lead_rules::BATCH_CONFLICT})),
            MergeRun::Merged {
                result_commit,
                source_tip,
                already_merged,
                fast_forward,
            } => {
                let audit = self
                    .store
                    .record_merge_result(
                        &batch_id,
                        &branch,
                        &integration_branch,
                        &result_commit,
                        Utc::now(),
                    )
                    .await
                    .unwrap_or_else(|error| {
                        tracing::warn!("the result of a merge was not stored: {error}");
                        false
                    });
                Ok(
                    json!({"kind":"mergeBatchBranchResult","merged":true,"batchId":batch_id,
                    "branch":branch,"integrationBranch":integration_branch,
                    "sourceTip":source_tip,"resultCommitId":result_commit,
                    "alreadyMerged":already_merged,"fastForward":fast_forward,
                    "auditRecorded":audit}),
                )
            }
        }
    }
}

#[cfg(test)]
#[path = "bot_merge_batches_special_tests.rs"]
mod special_entry_tests;

#[cfg(test)]
#[path = "bot_merge_batches_tests.rs"]
mod bot_merge_batches_tests;
