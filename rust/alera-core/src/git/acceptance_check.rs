//! One-page local Git inspection for `alera.check_assignment`.
//! Reads only local refs and performs merge conflict checks in memory without
//! modifying the working tree, index, or HEAD.
use super::acceptance_risk_scan::{scan_acceptance_risks, AcceptanceRisk, ScannedFile};
use super::{open_repo, recent_work, GitError, GitRecentWork};
use git2::{Diff, DiffOptions, ErrorCode, Oid, Patch, Repository, Sort};
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet};

pub const MAX_CHECK_FILES: usize = 40;
pub const MAX_CHECK_COMMITS: usize = 10;
pub const MAX_CHECK_CONFLICTS: usize = 20;
const MAX_PATCH_BYTES_PER_FILE: usize = 64 * 1024;
const MAX_WALK: usize = 500;

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AcceptanceFileChange {
    pub path: String,
    pub change: &'static str,
    pub source: &'static str,
    pub added: usize,
    pub removed: usize,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AcceptanceCommit {
    pub id: String,
    pub subject: String,
    pub pushed: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AcceptanceConflict {
    pub status: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub target_branch: Option<String>,
    pub conflict_count: usize,
    pub conflicting_files: Vec<String>,
    #[serde(skip_serializing_if = "is_zero")]
    pub omitted_conflicts: usize,
    pub working_tree_not_merged: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AcceptanceGitCheck {
    pub branch: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub target_branch: Option<String>,
    pub committed: bool,
    pub commit_count: usize,
    pub unpushed_count: usize,
    pub uncommitted: bool,
    pub uncommitted_file_count: usize,
    pub push_state: &'static str,
    pub commits: Vec<AcceptanceCommit>,
    #[serde(skip_serializing_if = "is_zero")]
    pub omitted_commits: usize,
    pub files: Vec<AcceptanceFileChange>,
    pub total_files: usize,
    #[serde(skip_serializing_if = "is_zero")]
    pub omitted_files: usize,
    pub total_added: usize,
    pub total_removed: usize,
    pub target_conflict: AcceptanceConflict,
    pub risks: Vec<AcceptanceRisk>,
    pub risk_summary: BTreeMap<&'static str, usize>,
    #[serde(skip_serializing_if = "is_zero")]
    pub omitted_risks: usize,
}

fn is_zero(value: &usize) -> bool {
    *value == 0
}

fn push_state(work: &GitRecentWork) -> &'static str {
    match (work.commit_count, work.unpushed_count) {
        (0, _) => "noCommits",
        _ if !work.has_remote => "noRemote",
        (_, 0) => "pushed",
        (all, open) if all == open => "notPushed",
        _ => "partlyPushed",
    }
}

fn delta_change(status: git2::Delta) -> &'static str {
    use git2::Delta;
    match status {
        Delta::Added | Delta::Untracked => "added",
        Delta::Deleted => "deleted",
        Delta::Renamed => "renamed",
        Delta::Conflicted => "conflicted",
        _ => "modified",
    }
}

fn resolve_target_branch(repo: &Repository, requested: Option<&str>) -> Option<(String, Oid)> {
    let try_ref = |name: &str| -> Option<(String, Oid)> {
        let reference = repo.find_reference(name).ok()?;
        let commit = reference.peel_to_commit().ok()?;
        let label = name
            .strip_prefix("refs/heads/")
            .or_else(|| name.strip_prefix("refs/remotes/"))
            .unwrap_or(name)
            .to_owned();
        Some((label, commit.id()))
    };
    if let Some(raw) = requested.map(str::trim).filter(|s| !s.is_empty()) {
        for candidate in [
            format!("refs/heads/{raw}"),
            format!("refs/remotes/{raw}"),
            raw.to_owned(),
        ] {
            if let Some(found) = try_ref(&candidate) {
                return Some(found);
            }
        }
        let obj = repo.revparse_single(raw).ok()?;
        let commit = obj.peel_to_commit().ok()?;
        return Some((raw.to_owned(), commit.id()));
    }
    if let Ok(head) = repo.head() {
        if let Ok(branch_name) = head.shorthand() {
            if let Ok(branch) = repo.find_branch(branch_name, git2::BranchType::Local) {
                if let Ok(upstream) = branch.upstream() {
                    if let Ok(commit) = upstream.get().peel_to_commit() {
                        let name = upstream.name().ok().flatten().unwrap_or("upstream");
                        return Some((name.to_owned(), commit.id()));
                    }
                }
            }
        }
    }
    if let Ok(origin_head) = repo.find_reference("refs/remotes/origin/HEAD") {
        if let Ok(resolved) = origin_head.resolve() {
            if let Ok(commit) = resolved.peel_to_commit() {
                let name = resolved
                    .name()
                    .ok()
                    .and_then(|s| s.strip_prefix("refs/remotes/"))
                    .unwrap_or("origin/HEAD");
                return Some((name.to_owned(), commit.id()));
            }
        }
    }
    for candidate in [
        "refs/heads/main",
        "refs/remotes/origin/main",
        "refs/heads/master",
        "refs/remotes/origin/master",
    ] {
        if let Some(found) = try_ref(candidate) {
            return Some(found);
        }
    }
    None
}

fn check_conflict(
    repo: &Repository,
    target: Option<&(String, Oid)>,
    has_uncommitted: bool,
) -> AcceptanceConflict {
    let note_uncommitted = has_uncommitted.then(|| {
        "Uncommitted changes exist and are not included in the HEAD vs target merge check."
            .to_owned()
    });
    let Some((target_name, target_oid)) = target else {
        return AcceptanceConflict {
            status: "noTarget",
            target_branch: None,
            conflict_count: 0,
            conflicting_files: Vec::new(),
            omitted_conflicts: 0,
            working_tree_not_merged: has_uncommitted,
            note: Some("No target branch could be resolved locally.".to_owned()),
        };
    };
    let head_commit = match repo.head().and_then(|h| h.peel_to_commit()) {
        Ok(commit) => commit,
        Err(error) if matches!(error.code(), ErrorCode::UnbornBranch | ErrorCode::NotFound) => {
            return AcceptanceConflict {
                status: "noTarget",
                target_branch: Some(target_name.clone()),
                conflict_count: 0,
                conflicting_files: Vec::new(),
                omitted_conflicts: 0,
                working_tree_not_merged: has_uncommitted,
                note: Some("Repository has no HEAD commit yet.".to_owned()),
            };
        }
        Err(error) => {
            return AcceptanceConflict {
                status: "error",
                target_branch: Some(target_name.clone()),
                conflict_count: 0,
                conflicting_files: Vec::new(),
                omitted_conflicts: 0,
                working_tree_not_merged: has_uncommitted,
                note: Some(format!("Could not read HEAD: {}", error.message())),
            };
        }
    };
    if head_commit.id() == *target_oid {
        return AcceptanceConflict {
            status: "sameCommit",
            target_branch: Some(target_name.clone()),
            conflict_count: 0,
            conflicting_files: Vec::new(),
            omitted_conflicts: 0,
            working_tree_not_merged: has_uncommitted,
            note: note_uncommitted,
        };
    }
    let target_commit = match repo.find_commit(*target_oid) {
        Ok(commit) => commit,
        Err(error) => {
            return AcceptanceConflict {
                status: "error",
                target_branch: Some(target_name.clone()),
                conflict_count: 0,
                conflicting_files: Vec::new(),
                omitted_conflicts: 0,
                working_tree_not_merged: has_uncommitted,
                note: Some(format!("Could not load target commit: {}", error.message())),
            };
        }
    };
    // Target commit is already an ancestor of HEAD: HEAD contains target.
    if repo
        .graph_descendant_of(head_commit.id(), *target_oid)
        .unwrap_or(false)
    {
        return AcceptanceConflict {
            status: "upToDate",
            target_branch: Some(target_name.clone()),
            conflict_count: 0,
            conflicting_files: Vec::new(),
            omitted_conflicts: 0,
            working_tree_not_merged: has_uncommitted,
            note: note_uncommitted,
        };
    }
    match repo.merge_commits(&target_commit, &head_commit, None) {
        Ok(index) => {
            if !index.has_conflicts() {
                return AcceptanceConflict {
                    status: "clean",
                    target_branch: Some(target_name.clone()),
                    conflict_count: 0,
                    conflicting_files: Vec::new(),
                    omitted_conflicts: 0,
                    working_tree_not_merged: has_uncommitted,
                    note: note_uncommitted,
                };
            }
            let mut paths = BTreeSet::new();
            if let Ok(conflicts) = index.conflicts() {
                for entry in conflicts.flatten() {
                    let raw = entry
                        .our
                        .as_ref()
                        .or(entry.their.as_ref())
                        .or(entry.ancestor.as_ref())
                        .map(|e| String::from_utf8_lossy(&e.path).replace('\\', "/"));
                    if let Some(path) = raw {
                        paths.insert(path);
                    }
                }
            }
            let conflict_count = paths.len();
            let conflicting_files: Vec<String> =
                paths.into_iter().take(MAX_CHECK_CONFLICTS).collect();
            let omitted_conflicts = conflict_count.saturating_sub(conflicting_files.len());
            AcceptanceConflict {
                status: "conflict",
                target_branch: Some(target_name.clone()),
                conflict_count,
                conflicting_files,
                omitted_conflicts,
                working_tree_not_merged: has_uncommitted,
                note: note_uncommitted,
            }
        }
        Err(error) => AcceptanceConflict {
            status: "error",
            target_branch: Some(target_name.clone()),
            conflict_count: 0,
            conflicting_files: Vec::new(),
            omitted_conflicts: 0,
            working_tree_not_merged: has_uncommitted,
            note: Some(format!("In-memory merge check failed: {}", error.message())),
        },
    }
}

struct CollectedDiff {
    change: &'static str,
    source: &'static str,
    added: usize,
    removed: usize,
    patch: String,
}

fn absorb_diff(
    diff: &Diff<'_>,
    source: &'static str,
    files: &mut BTreeMap<String, CollectedDiff>,
) -> Result<(), git2::Error> {
    for (idx, delta) in diff.deltas().enumerate() {
        let raw_path = delta.new_file().path().or_else(|| delta.old_file().path());
        let Some(raw_path) = raw_path else {
            continue;
        };
        let path = raw_path.to_string_lossy().replace('\\', "/");
        let change = delta_change(delta.status());
        let (mut added, mut removed, mut patch_text) = (0usize, 0usize, String::new());
        if let Some(mut patch) = Patch::from_diff(diff, idx)? {
            let (_, a, r) = patch.line_stats()?;
            added = a;
            removed = r;
            if patch.num_hunks() > 0 {
                if let Ok(buf) = patch.to_buf() {
                    let s = String::from_utf8_lossy(&buf);
                    if s.len() <= MAX_PATCH_BYTES_PER_FILE {
                        patch_text = s.into_owned();
                    } else {
                        let mut end = MAX_PATCH_BYTES_PER_FILE;
                        while end > 0 && !s.is_char_boundary(end) {
                            end -= 1;
                        }
                        patch_text = s[..end].to_owned();
                    }
                }
            }
        }
        files
            .entry(path)
            .and_modify(|entry| {
                entry.added += added;
                entry.removed += removed;
                if entry.source != source {
                    entry.source = "both";
                }
                if entry.change == "modified" {
                    entry.change = change;
                }
                if !patch_text.is_empty() && entry.patch.len() < MAX_PATCH_BYTES_PER_FILE {
                    entry.patch.push('\n');
                    entry.patch.push_str(&patch_text);
                }
            })
            .or_insert(CollectedDiff {
                change,
                source,
                added,
                removed,
                patch: patch_text,
            });
    }
    Ok(())
}

fn collect_changes(
    repo: &Repository,
    since_epoch_secs: i64,
) -> Result<BTreeMap<String, CollectedDiff>, git2::Error> {
    let mut files = BTreeMap::new();
    let head_commit = match repo.head().and_then(|h| h.peel_to_commit()) {
        Ok(commit) => Some(commit),
        Err(error) if matches!(error.code(), ErrorCode::UnbornBranch | ErrorCode::NotFound) => None,
        Err(error) => return Err(error),
    };
    let head_tree = head_commit.as_ref().map(|c| c.tree()).transpose()?;

    if let Some(head) = &head_commit {
        let mut walk = repo.revwalk()?;
        walk.push(head.id())?;
        walk.set_sorting(Sort::TIME)?;
        let mut oldest_since = None;
        for id in walk.take(MAX_WALK) {
            let id = id?;
            let commit = repo.find_commit(id)?;
            if commit.time().seconds() < since_epoch_secs {
                break;
            }
            oldest_since = Some(commit);
        }
        if let Some(oldest) = oldest_since {
            let base_tree = oldest.parent(0).ok().map(|p| p.tree()).transpose()?;
            let committed_diff =
                repo.diff_tree_to_tree(base_tree.as_ref(), head_tree.as_ref(), None)?;
            absorb_diff(&committed_diff, "committed", &mut files)?;
        }
    }

    let mut options = DiffOptions::new();
    options
        .include_untracked(true)
        .recurse_untracked_dirs(true)
        .show_untracked_content(true)
        .ignore_submodules(true);
    let uncommitted_diff =
        repo.diff_tree_to_workdir_with_index(head_tree.as_ref(), Some(&mut options))?;
    absorb_diff(&uncommitted_diff, "uncommitted", &mut files)?;
    Ok(files)
}

pub fn inspect_acceptance_git(
    path: &str,
    since_epoch_secs: i64,
    target_branch: Option<&str>,
) -> Result<AcceptanceGitCheck, GitError> {
    let repo = open_repo(path)?;
    let work = recent_work(path, since_epoch_secs)?;
    let target = resolve_target_branch(&repo, target_branch);
    let collected = collect_changes(&repo, since_epoch_secs).map_err(GitError::from_git2)?;
    let target_conflict = check_conflict(&repo, target.as_ref(), work.uncommitted_file_count > 0);

    let scanned_inputs: Vec<ScannedFile<'_>> = collected
        .iter()
        .map(|(file_path, entry)| ScannedFile {
            path: file_path.as_str(),
            change: entry.change,
            patch_text: entry.patch.as_str(),
        })
        .collect();
    let risk_scan = scan_acceptance_risks(&scanned_inputs);

    let total_files = collected.len();
    let mut total_added = 0usize;
    let mut total_removed = 0usize;
    for entry in collected.values() {
        total_added += entry.added;
        total_removed += entry.removed;
    }
    let files: Vec<AcceptanceFileChange> = collected
        .into_iter()
        .take(MAX_CHECK_FILES)
        .map(|(path, entry)| AcceptanceFileChange {
            path,
            change: entry.change,
            source: entry.source,
            added: entry.added,
            removed: entry.removed,
        })
        .collect();
    let omitted_files = total_files.saturating_sub(files.len());

    let commits: Vec<AcceptanceCommit> = work
        .commits
        .iter()
        .take(MAX_CHECK_COMMITS)
        .map(|commit| AcceptanceCommit {
            id: commit.id.clone(),
            subject: commit.subject.chars().take(100).collect(),
            pushed: commit.pushed,
        })
        .collect();
    let omitted_commits = work.commit_count.saturating_sub(commits.len());

    Ok(AcceptanceGitCheck {
        branch: work.branch.clone(),
        target_branch: target.map(|(name, _)| name),
        committed: work.commit_count > 0,
        commit_count: work.commit_count,
        unpushed_count: work.unpushed_count,
        uncommitted: work.uncommitted_file_count > 0,
        uncommitted_file_count: work.uncommitted_file_count,
        push_state: push_state(&work),
        commits,
        omitted_commits,
        files,
        total_files,
        omitted_files,
        total_added,
        total_removed,
        target_conflict,
        risks: risk_scan.risks,
        risk_summary: risk_scan.summary,
        omitted_risks: risk_scan.omitted,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use git2::{Signature, Time};

    fn commit_file(repo: &Repository, file: &str, content: &str, msg: &str, at: i64) -> Oid {
        let root = repo.workdir().unwrap();
        let target = root.join(file);
        if let Some(parent) = target.parent() {
            std::fs::create_dir_all(parent).unwrap();
        }
        std::fs::write(target, content).unwrap();
        let mut index = repo.index().unwrap();
        index.add_path(std::path::Path::new(file)).unwrap();
        index.write().unwrap();
        let tree = repo.find_tree(index.write_tree().unwrap()).unwrap();
        let who = Signature::new("Worker", "worker@example.com", &Time::new(at, 0)).unwrap();
        let parent = repo.head().ok().map(|head| head.peel_to_commit().unwrap());
        let parents: Vec<_> = parent.iter().collect();
        repo.commit(Some("HEAD"), &who, &who, msg, &tree, &parents)
            .unwrap()
    }

    #[test]
    fn reports_line_stats_push_state_conflicts_and_risks_without_mutating_repo() {
        let dir = tempfile::tempdir().unwrap();
        let repo = Repository::init(dir.path()).unwrap();
        let path = dir.path().to_str().unwrap();
        let base = commit_file(&repo, "app.rs", "line1\nline2\nline3\n", "base", 100);
        repo.branch("main", &repo.find_commit(base).unwrap(), true)
            .unwrap();
        repo.set_head("refs/heads/main").unwrap();
        // Diverging commit on target branch.
        commit_file(
            &repo,
            "app.rs",
            "line1\nmain-change\nline3\n",
            "main edit",
            150,
        );
        // Feature branch from base.
        repo.branch("feat", &repo.find_commit(base).unwrap(), true)
            .unwrap();
        repo.set_head("refs/heads/feat").unwrap();
        repo.checkout_head(Some(git2::build::CheckoutBuilder::new().force()))
            .unwrap();
        commit_file(
            &repo,
            "app.rs",
            "line1\nfeat-change\nline3\nextra\n",
            "feat edit",
            200,
        );
        std::fs::write(dir.path().join(".env.local"), "TOKEN=abc\n").unwrap();

        let check = inspect_acceptance_git(path, 180, Some("main")).unwrap();
        assert!(check.committed);
        assert_eq!(check.commit_count, 1);
        assert_eq!(check.push_state, "noRemote");
        assert!(check.uncommitted);
        assert_eq!(check.target_conflict.status, "conflict");
        assert_eq!(check.target_conflict.conflicting_files, ["app.rs"]);
        assert!(check.target_conflict.working_tree_not_merged);
        assert_eq!(check.total_files, 2);
        assert!(check.total_added >= 2);
        assert_eq!(check.risk_summary["secret"], 1);
        assert_eq!(repo.head().unwrap().shorthand().ok(), Some("feat"));
    }

    #[test]
    fn reports_up_to_date_when_target_is_ancestor_of_head() {
        let dir = tempfile::tempdir().unwrap();
        let repo = Repository::init(dir.path()).unwrap();
        let path = dir.path().to_str().unwrap();
        let base = commit_file(&repo, "app.rs", "v1\n", "base", 100);
        repo.branch("main", &repo.find_commit(base).unwrap(), true)
            .unwrap();
        repo.branch("feat", &repo.find_commit(base).unwrap(), true)
            .unwrap();
        repo.set_head("refs/heads/feat").unwrap();
        repo.checkout_head(Some(git2::build::CheckoutBuilder::new().force()))
            .unwrap();
        commit_file(&repo, "app.rs", "v2\n", "feat commit", 200);

        let check = inspect_acceptance_git(path, 150, Some("main")).unwrap();
        assert_eq!(check.target_conflict.status, "upToDate");
        assert_eq!(check.target_conflict.conflict_count, 0);
    }
}
