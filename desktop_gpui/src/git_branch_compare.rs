//! Read-only, structured local-branch comparison for the Native Git Graph.
//! Compare immutable committed trees, either merge-base -> target (sidebar)
//! or current tip -> selected tip (central Graph). Never touch the worktree.
use crate::git_inspect::{GitChangeArea, GitOriginalSnapshot};
use git2::{BranchType, Delta, DiffFindOptions, DiffFormat, DiffOptions, Oid, Repository};
use std::path::{Component, Path, PathBuf};

const MAX_FILES: usize = 128;
const MAX_PREVIEW_BYTES: usize = 48 * 1024;
const MAX_ALL_PREVIEW_BYTES: usize = 256 * 1024;
const MAX_RAW_AI_DIFF_BYTES: usize = 4 * 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CompareDirection {
    /// Source: current branch; target: selected branch.
    CurrentToSelected,
    /// Source: selected branch; target: current branch.
    SelectedToCurrent,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ComparisonBasis {
    MergeBase,
    BranchTips,
    CommitParent,
    CommitRange,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ComparedFile {
    pub old_path: Option<PathBuf>,
    pub new_path: Option<PathBuf>,
    pub status: &'static str,
}

impl ComparedFile {
    pub fn display_path(&self) -> String {
        match (&self.old_path, &self.new_path) {
            (Some(old), Some(new)) if old != new => {
                format!("{} → {}", old.display(), new.display())
            }
            (Some(path), _) | (_, Some(path)) => path.display().to_string(),
            (None, None) => "(unknown)".into(),
        }
    }

    /// Working-tree path candidate for a committed comparison entry. Deleted
    /// files (`status == "D"` or missing `new_path`) never map back to disk.
    pub fn working_relative_path(&self) -> Option<&Path> {
        if self.status == "D" {
            return None;
        }
        self.new_path.as_deref()
    }
}

/// Resolve a committed comparison file to an existing regular file strictly
/// inside `workspace_root`, rejecting traversal and external roots.
pub fn resolve_compared_worktree_file(
    workspace_root: &Path,
    comparison_root: &Path,
    relative: &Path,
) -> Option<PathBuf> {
    if relative.as_os_str().is_empty()
        || !relative
            .components()
            .all(|part| matches!(part, std::path::Component::Normal(_)))
    {
        return None;
    }
    let workspace = dunce::canonicalize(workspace_root).ok()?;
    let target = dunce::canonicalize(comparison_root.join(relative)).ok()?;
    if !target.starts_with(&workspace) || !target.is_file() {
        return None;
    }
    Some(target)
}

#[derive(Debug, Clone)]
pub struct BranchFileComparison {
    pub current_branch: String,
    pub selected_branch: String,
    pub direction: CompareDirection,
    pub basis: ComparisonBasis,
    pub merge_base_oid: String,
    pub source_oid: String,
    pub source_branch: String,
    pub target_oid: String,
    pub target_branch: String,
    pub ahead: usize,
    pub behind: usize,
    pub files: Vec<ComparedFile>,
}

impl BranchFileComparison {
    pub fn title(&self) -> String {
        if self.basis == ComparisonBasis::CommitParent {
            return format!(
                "{}: {} ({})",
                self.target_branch, self.selected_branch, self.source_branch
            );
        }
        if self.basis == ComparisonBasis::CommitRange {
            return format!("{} … {} (merge-base..target)",self.current_branch,self.selected_branch);
        }
        format!(
            "{} -> {} ({})",
            self.source_branch,
            self.target_branch,
            match self.basis {
                ComparisonBasis::MergeBase => "merge-base..target",
                ComparisonBasis::BranchTips => "committed tips",
                ComparisonBasis::CommitParent => "first parent",
                ComparisonBasis::CommitRange => "merge-base..target commits",
            }
        )
    }

    pub fn summary(&self) -> String {
        if self.basis == ComparisonBasis::CommitParent {
            return format!(
                "Commit {}\n{}\nSource: {}\nChanged files: {}\nRead only - no branch switch",
                self.target_oid,
                self.selected_branch,
                self.source_branch,
                self.files.len()
            );
        }
        format!(
            "Compare: {}\nMerge base: {}\nSource: {}\nTarget: {}\nTarget: {} ahead / {} behind\nChanged files: {}\nRead only - no branch switch",
            self.title(), self.merge_base_oid, self.source_oid, self.target_oid,
            self.ahead, self.behind, self.files.len()
        )
    }
}

fn valid_branch(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 255
        && !name.starts_with('-')
        && !name.contains(['\n', '\r', '\0', ':', '~', '^', '?', '*', '[', '\\'])
        && !name.contains("..")
        && !name.contains("@{")
        && name.split('/').all(|part| !part.is_empty() && part != ".")
}

fn status(delta: Delta) -> &'static str {
    match delta {
        Delta::Added => "A",
        Delta::Deleted => "D",
        Delta::Modified => "M",
        Delta::Renamed => "R",
        Delta::Copied => "C",
        Delta::Typechange => "T",
        Delta::Untracked => "?",
        Delta::Ignored => "I",
        Delta::Unreadable => "!",
        Delta::Conflicted => "!",
        Delta::Unmodified => " ",
    }
}

fn repo_at(root: &Path) -> Result<Repository, String> {
    let repo = Repository::discover(root).map_err(|error| error.to_string())?;
    let workdir = repo.workdir().ok_or("Not a Git working tree")?;
    let actual = dunce::canonicalize(workdir).map_err(|error| error.to_string())?;
    let requested = dunce::canonicalize(root).map_err(|error| error.to_string())?;
    if actual != requested {
        return Err("Comparison root must be the active Git worktree".into());
    }
    Ok(repo)
}

pub fn compare_branch_files(
    root: &Path,
    selected_branch: &str,
    direction: CompareDirection,
) -> Result<BranchFileComparison, String> {
    compare_branch_files_with_basis(root, selected_branch, direction, ComparisonBasis::MergeBase, || false)
}

/// Compare both complete branch tips. Swapping direction reverses additions,
/// deletions, and patch signs, unlike independent merge-base comparisons.
pub fn compare_branch_trees(
    root: &Path,
    selected_branch: &str,
    direction: CompareDirection,
) -> Result<BranchFileComparison, String> {
    compare_branch_files_with_basis(
        root,
        selected_branch,
        direction,
        ComparisonBasis::BranchTips,
        || false,
    )
}

pub(crate) fn compare_branch_discovery(
    root: &Path,
    selected_branch: &str,
    direction: CompareDirection,
    center: bool,
    cancelled: impl Fn() -> bool,
) -> Result<BranchFileComparison, String> {
    compare_branch_files_with_basis(root, selected_branch, direction,
        if center { ComparisonBasis::BranchTips } else { ComparisonBasis::MergeBase }, cancelled)
}

fn check_discovery_cancelled(cancelled: &impl Fn() -> bool) -> Result<(), String> {
    if cancelled() { Err("Git comparison discovery cancelled".into()) } else { Ok(()) }
}

fn compare_branch_files_with_basis(
    root: &Path,
    selected_branch: &str,
    direction: CompareDirection,
    basis: ComparisonBasis,
    cancelled: impl Fn() -> bool,
) -> Result<BranchFileComparison, String> {
    check_discovery_cancelled(&cancelled)?;
    let (name, kind) = if basis == ComparisonBasis::BranchTips {
        selected_branch
            .strip_prefix("refs/remotes/")
            .map_or((selected_branch, BranchType::Local), |name| {
                (name, BranchType::Remote)
            })
    } else {
        (selected_branch, BranchType::Local)
    };
    if !valid_branch(name) {
        return Err("Invalid branch for Git comparison".into());
    }
    let repo = repo_at(root)?;
    check_discovery_cancelled(&cancelled)?;
    let head = repo.head().map_err(|error| error.to_string())?;
    if !head.is_branch() {
        return Err("Git comparison requires a checked-out branch".into());
    }
    let current_name = head
        .shorthand()
        .map_err(|error| error.to_string())?
        .to_owned();
    let current = head.peel_to_commit().map_err(|error| error.to_string())?;
    let selected = repo
        .find_branch(name, kind)
        .map_err(|_| "Selected branch is unavailable".to_owned())?
        .get()
        .peel_to_commit()
        .map_err(|error| error.to_string())?;
    check_discovery_cancelled(&cancelled)?;
    let common = repo
        .merge_base(current.id(), selected.id())
        .map_err(|_| "Selected branch and current branch have no merge-base".to_owned())?;
    check_discovery_cancelled(&cancelled)?;
    let display_name = name.to_owned();
    let (source, target, source_name, target_name) = match direction {
        CompareDirection::CurrentToSelected => (
            &current,
            &selected,
            current_name.clone(),
            display_name.clone(),
        ),
        CompareDirection::SelectedToCurrent => {
            (&selected, &current, display_name, current_name.clone())
        }
    };
    let (ahead, behind) = repo
        .graph_ahead_behind(target.id(), source.id())
        .map_err(|error| error.to_string())?;
    check_discovery_cancelled(&cancelled)?;
    let base_tree = repo
        .find_commit(common)
        .and_then(|commit| commit.tree())
        .map_err(|error| error.to_string())?;
    let source_tree = if basis == ComparisonBasis::BranchTips {
        source.tree().map_err(|error| error.to_string())?
    } else {
        base_tree
    };
    let target_tree = target.tree().map_err(|error| error.to_string())?;
    check_discovery_cancelled(&cancelled)?;
    let mut diff = repo
        .diff_tree_to_tree(Some(&source_tree), Some(&target_tree), None)
        .map_err(|error| error.to_string())?;
    // Rename detection is bounded; large renames remain visible as add/delete.
    check_discovery_cancelled(&cancelled)?;
    if diff.deltas().len() <= 512 {
        let mut options = DiffFindOptions::new();
        options.renames(true).rename_limit(200);
        diff.find_similar(Some(&mut options))
            .map_err(|error| error.to_string())?;
    }
    check_discovery_cancelled(&cancelled)?;
    if diff.deltas().len() > MAX_FILES {
        return Err("Too many changed files for Native comparison (limit 128)".into());
    }
    let files = diff
        .deltas()
        .map(|item| {
            check_discovery_cancelled(&cancelled)?;
            Ok(ComparedFile {
                old_path: item.old_file().path().map(Path::to_path_buf),
                new_path: item.new_file().path().map(Path::to_path_buf),
                status: status(item.status()),
            })
        })
        .collect::<Result<Vec<_>, String>>()?;
    check_discovery_cancelled(&cancelled)?;
    Ok(BranchFileComparison {
        current_branch: current_name,
        selected_branch: selected_branch.to_owned(),
        direction,
        basis,
        merge_base_oid: common.to_string(),
        source_oid: if basis == ComparisonBasis::MergeBase {
            common.to_string()
        } else {
            source.id().to_string()
        },
        source_branch: if basis == ComparisonBasis::MergeBase {
            "merge-base".to_owned()
        } else {
            source_name
        },
        target_oid: target.id().to_string(),
        target_branch: target_name,
        ahead,
        behind,
        files,
    })
}

/// Compare the selected immutable commit against its first parent, exactly
/// like the existing Git Graph commit preview. Root commits use an empty tree.
/// This is independent of the checked-out branch, index and working files.
pub fn compare_commit_files(root: &Path, sha: &str) -> Result<BranchFileComparison, String> {
    compare_commit_discovery(root, sha, || false)
}

pub(crate) fn compare_commit_discovery(root: &Path, sha: &str, cancelled: impl Fn() -> bool) -> Result<BranchFileComparison, String> {
    compare_commit_inventory(root, sha, false, cancelled).map(|(snapshot, _)| snapshot)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CommitFileLineStats {
    pub additions: usize,
    pub deletions: usize,
}

/// Statistics share the inventory's exact first-parent diff and delta order.
/// None means unavailable (binary, non-blob, failed patch or bounded work),
/// never a fabricated zero. Ordinary comparison discovery remains lazy.
pub fn compare_commit_files_with_stats(root: &Path, sha: &str, cancelled: impl Fn() -> bool) -> Result<(BranchFileComparison, Vec<Option<CommitFileLineStats>>), String> {
    compare_commit_inventory(root, sha, true, cancelled)
}

const MAX_COMMIT_STAT_FILE_BYTES: usize = 4 * 1024 * 1024;
const MAX_COMMIT_STAT_TOTAL_BYTES: usize = 64 * 1024 * 1024;

fn commit_file_line_stats(repo: &Repository, diff: &git2::Diff<'_>, index: usize, remaining: &mut usize) -> Option<CommitFileLineStats> {
    let delta = diff.get_delta(index)?;
    let odb = repo.odb().ok()?;
    let mut bytes = 0usize;
    for file in [delta.old_file(), delta.new_file()] {
        if file.id().is_zero() { continue; }
        if !matches!(file.mode(), git2::FileMode::Blob | git2::FileMode::BlobExecutable | git2::FileMode::BlobGroupWritable | git2::FileMode::Link) {
            return None;
        }
        let (size, kind) = odb.read_header(file.id()).ok()?;
        if kind != git2::ObjectType::Blob || size > MAX_COMMIT_STAT_FILE_BYTES {
            return None;
        }
        bytes = bytes.checked_add(size)?;
    }
    if bytes > *remaining { return None; }
    *remaining -= bytes;
    if delta.old_file().id() == delta.new_file().id() && !delta.old_file().id().is_zero() {
        let blob = repo.find_blob(delta.old_file().id()).ok()?;
        return (!blob.is_binary()).then_some(CommitFileLineStats { additions: 0, deletions: 0 });
    }
    let patch = git2::Patch::from_diff(diff, index).ok()??;
    if patch.delta().flags().contains(git2::DiffFlags::BINARY) { return None; }
    let (_, additions, deletions) = patch.line_stats().ok()?;
    Some(CommitFileLineStats { additions, deletions })
}

fn compare_commit_inventory(root: &Path, sha: &str, include_stats: bool, cancelled: impl Fn() -> bool) -> Result<(BranchFileComparison, Vec<Option<CommitFileLineStats>>), String> {
    check_discovery_cancelled(&cancelled)?;
    const MAX_COMMIT_FILES: usize = 8192;
    if sha.len() != 40 || !sha.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return Err("Invalid full commit ID".into());
    }
    let repo = repo_at(root)?;
    check_discovery_cancelled(&cancelled)?;
    let target = repo
        .find_commit(Oid::from_str(sha).map_err(|error| error.to_string())?)
        .map_err(|error| error.to_string())?;
    let parent = if target.parent_count() == 0 {
        None
    } else {
        Some(target.parent(0).map_err(|error| error.to_string())?)
    };
    let source_tree = parent
        .as_ref()
        .map(|commit| commit.tree())
        .transpose()
        .map_err(|error| error.to_string())?;
    let target_tree = target.tree().map_err(|error| error.to_string())?;
    check_discovery_cancelled(&cancelled)?;
    let mut diff = repo
        .diff_tree_to_tree(source_tree.as_ref(), Some(&target_tree), None)
        .map_err(|error| error.to_string())?;
    check_discovery_cancelled(&cancelled)?;
    if diff.deltas().len() <= 512 {
        let mut options = DiffFindOptions::new();
        options.renames(true).rename_limit(200);
        diff.find_similar(Some(&mut options))
            .map_err(|error| error.to_string())?;
    }
    check_discovery_cancelled(&cancelled)?;
    if diff.deltas().len() > MAX_COMMIT_FILES {
        return Err(format!(
            "Too many changed files for commit comparison (limit {MAX_COMMIT_FILES})"
        ));
    }
    let files = diff
        .deltas()
        .map(|item| {
            check_discovery_cancelled(&cancelled)?;
            Ok(ComparedFile {
                old_path: item.old_file().path().map(Path::to_path_buf),
                new_path: item.new_file().path().map(Path::to_path_buf),
                status: status(item.status()),
            })
        })
        .collect::<Result<Vec<_>, String>>()?;
    check_discovery_cancelled(&cancelled)?;
    let stats = if include_stats {
        let mut remaining = MAX_COMMIT_STAT_TOTAL_BYTES;
        (0..files.len()).map(|index| {
            check_discovery_cancelled(&cancelled)?;
            Ok(commit_file_line_stats(&repo, &diff, index, &mut remaining))
        }).collect::<Result<Vec<_>, String>>()?
    } else { Vec::new() };
    check_discovery_cancelled(&cancelled)?;
    let source_oid = parent
        .as_ref()
        .map(|commit| commit.id().to_string())
        .unwrap_or_default();
    let source_branch = if source_oid.is_empty() {
        "empty tree".to_owned()
    } else {
        format!("parent {}", &source_oid[..8])
    };
    Ok((BranchFileComparison {
        current_branch: String::new(),
        selected_branch: target
            .summary()
            .ok()
            .flatten()
            .unwrap_or("(no subject)")
            .to_owned(),
        direction: CompareDirection::CurrentToSelected,
        basis: ComparisonBasis::CommitParent,
        merge_base_oid: source_oid.clone(),
        source_oid,
        source_branch,
        target_oid: target.id().to_string(),
        target_branch: format!("commit {}", &sha[..8]),
        ahead: 0,
        behind: 0,
        files,
    }, stats))
}

/// Resolve the Graph's source-control scope without escaping the active workspace.
pub fn range_comparison_root(workspace: &Path, scope: Option<&str>) -> Result<PathBuf, String> {
    let workspace = dunce::canonicalize(workspace).map_err(|e| e.to_string())?;
    let requested = match scope {
        Some(scope) => {
            let path = Path::new(scope);
            if !safe_git_path(path) { return Err("Invalid comparison scope".into()); }
            let root = dunce::canonicalize(workspace.join(path)).map_err(|e| e.to_string())?;
            if !root.starts_with(&workspace) { return Err("Comparison scope outside workspace".into()); }
            root
        }
        None => workspace.clone(),
    };
    let repo = Repository::discover(&requested).map_err(|e| e.to_string())?;
    let root = dunce::canonicalize(repo.workdir().ok_or("Not a Git worktree")?).map_err(|e| e.to_string())?;
    // Without a scope the workspace itself may be a subfolder of its checkout.
    if (scope.is_some() && !root.starts_with(&workspace)) || !requested.starts_with(&root) {
        return Err("Comparison repository outside the active workspace".into());
    }
    Ok(root)
}

/// Classic A...B comparison: exact branch refs, merge-base to target tree.
/// Each selected-file read is anchored to captured immutable commit IDs.
pub fn compare_branch_range(root: &Path, base_ref: &str, head_ref: &str) -> Result<BranchFileComparison, String> {
    if base_ref == head_ref { return Err("Select two different branches".into()); }
    let repo = repo_at(root)?;
    let resolve = |reference: &str| -> Result<git2::Commit<'_>, String> {
        let (name, kind) = if let Some(name) = reference.strip_prefix("refs/remotes/") {
            (name, BranchType::Remote)
        } else if let Some(name) = reference.strip_prefix("refs/heads/") {
            (name, BranchType::Local)
        } else { return Err("Expected an exact local or remote branch ref".into()); };
        if !valid_branch(name) { return Err("Invalid comparison branch".into()); }
        let branch = repo.find_branch(name, kind).map_err(|_| format!("Branch unavailable: {reference}"))?;
        if branch.get().kind() == Some(git2::ReferenceType::Symbolic) {
            return Err("Symbolic ref aliases cannot be comparison targets".into());
        }
        branch.get().peel_to_commit().map_err(|e| e.to_string())
    };
    let base = resolve(base_ref)?;
    let head = resolve(head_ref)?;
    compare_range_trees(&repo,&base,&head,base_ref,head_ref,ComparisonBasis::MergeBase,None,&||false)
}

/// MCP accepts the same bounded ref syntax as the previous sidebar compare,
/// but returns an immutable file inventory for the actual comparison tab.
pub fn compare_mcp_ref_range(workspace: &Path, base_ref: &str, head_ref: &str, scope: Option<&str>) -> Result<(PathBuf, BranchFileComparison), String> {
    fn valid_ref(name: &str) -> bool {
        !name.is_empty() && name.len() <= 128 && !name.starts_with('-')
            && !name.contains("..") && !name.contains("@{") && !name.ends_with(['.', '/'])
            && name.bytes().all(|c| c.is_ascii_alphanumeric() || b"/._-".contains(&c))
    }
    if !valid_ref(base_ref) || !valid_ref(head_ref) || base_ref == head_ref {
        return Err("Invalid Git comparison refs".into());
    }
    let root = range_comparison_root(workspace, scope)?;
    let scoped_path = match scope {
        Some(scope) => {
            let target = dunce::canonicalize(workspace.join(scope)).map_err(|e| e.to_string())?;
            if !target.is_dir() { return Err("Comparison scope must be a directory".into()); }
            let relative = target.strip_prefix(&root).map_err(|_| "Invalid Git scope")?;
            (!relative.as_os_str().is_empty()).then(|| relative.to_path_buf())
        }
        None => None,
    };
    let repo = repo_at(&root)?;
    let base = repo.revparse_single(base_ref).and_then(|value| value.peel_to_commit())
        .map_err(|_| format!("Git base ref unavailable: {base_ref}"))?;
    let head = repo.revparse_single(head_ref).and_then(|value| value.peel_to_commit())
        .map_err(|_| format!("Git head ref unavailable: {head_ref}"))?;
    let snapshot = compare_range_trees(&repo,&base,&head,base_ref,head_ref,ComparisonBasis::MergeBase,scoped_path.as_deref(),&||false)?;
    Ok((root, snapshot))
}

/// Classic commit range: the first picked immutable commit is the base
/// anchor, the second is the target. Compare merge-base to target, not A..B.
/// Exact full IDs only; no ref resolution, checkout or worktree reads.
pub fn compare_commit_range(root:&Path,base:&str,head:&str)->Result<BranchFileComparison,String>{
    compare_commit_range_discovery(root,base,head,||false)
}

pub(crate) fn compare_commit_range_discovery(root:&Path,base:&str,head:&str,cancelled:impl Fn()->bool)->Result<BranchFileComparison,String>{
    check_discovery_cancelled(&cancelled)?;
    if base==head{return Err("Select two different commits".into());}
    if [base,head].iter().any(|oid|oid.len()!=40 || !oid.bytes().all(|b|b.is_ascii_hexdigit())){return Err("Expected two full commit IDs".into());}
    let repo=repo_at(root)?;
    let base=repo.find_commit(Oid::from_str(base).map_err(|e|e.to_string())?).map_err(|e|e.to_string())?;
    let head=repo.find_commit(Oid::from_str(head).map_err(|e|e.to_string())?).map_err(|e|e.to_string())?;
    if base.id()==head.id(){return Err("Select two different commits".into());}
    let base_label=format!("commit {}",&base.id().to_string()[..8]);
    let head_label=format!("commit {}",&head.id().to_string()[..8]);
    compare_range_trees(&repo,&base,&head,&base_label,&head_label,ComparisonBasis::CommitRange,None,&cancelled)
}

fn compare_range_trees(repo:&Repository,base:&git2::Commit<'_>,head:&git2::Commit<'_>,base_ref:&str,head_ref:&str,basis:ComparisonBasis,scope:Option<&Path>,cancelled:&impl Fn()->bool)->Result<BranchFileComparison,String>{
    check_discovery_cancelled(cancelled)?;
    let common = repo.merge_base(base.id(), head.id()).map_err(|_| "Selected revisions have no common Git ancestor".to_owned())?;
    check_discovery_cancelled(cancelled)?;
    let source = repo.find_commit(common).and_then(|commit| commit.tree()).map_err(|e| e.to_string())?;
    let target = head.tree().map_err(|e| e.to_string())?;
    let (ahead, behind) = repo.graph_ahead_behind(head.id(), base.id()).map_err(|e| e.to_string())?;
    check_discovery_cancelled(cancelled)?;
    let mut options = DiffOptions::new();
    if let Some(scope) = scope {
        options.pathspec(scope).disable_pathspec_match(true);
    }
    let mut diff = repo.diff_tree_to_tree(Some(&source), Some(&target), Some(&mut options)).map_err(|e| e.to_string())?;
    check_discovery_cancelled(cancelled)?;
    if diff.deltas().len() <= 512 {
        let mut options = DiffFindOptions::new();
        options.renames(true).rename_limit(200);
        diff.find_similar(Some(&mut options)).map_err(|e| e.to_string())?;
    }
    check_discovery_cancelled(cancelled)?;
    if diff.deltas().len() > 8192 { return Err("Comparison exceeds 8192 changed files; narrow the comparison".into()); }
    let files = diff.deltas().map(|item| {
        check_discovery_cancelled(cancelled)?;
        if let Some(scope) = scope {
            if [item.old_file().path(), item.new_file().path()].into_iter().flatten().any(|path| !path.starts_with(scope)) {
                return Err("Comparison path escaped requested scope".into());
            }
        }
        Ok(ComparedFile {
            old_path: item.old_file().path().map(Path::to_path_buf),
            new_path: item.new_file().path().map(Path::to_path_buf),
            status: status(item.status()),
        })
    }).collect::<Result<Vec<_>,String>>()?;
    check_discovery_cancelled(cancelled)?;
    Ok(BranchFileComparison {
        current_branch: base_ref.to_owned(), selected_branch: head_ref.to_owned(),
        direction: CompareDirection::CurrentToSelected, basis,
        merge_base_oid: common.to_string(), source_oid: common.to_string(),
        source_branch: "merge-base".to_owned(), target_oid: head.id().to_string(),
        target_branch: head_ref.to_owned(), ahead, behind, files,
    })
}

fn safe_git_path(path: &Path) -> bool {
    !path.as_os_str().is_empty()
        && path
            .components()
            .all(|component| matches!(component, Component::Normal(_)))
}

fn bounded_text(bytes: &[u8]) -> Result<String, String> {
    if bytes.len() > MAX_PREVIEW_BYTES {
        return Ok(format!(
            "Git object exceeds {} KiB; preview unavailable",
            MAX_PREVIEW_BYTES / 1024
        ));
    }
    if bytes.contains(&0) {
        return Ok("Binary Git object; text preview unavailable".into());
    }
    let text =
        std::str::from_utf8(bytes).map_err(|_| "Git object is not UTF-8 text".to_string())?;
    Ok(text.to_owned())
}

/// Read the immutable source-side blob, never the working disk file.
pub fn original_compared_file(
    root: &Path,
    comparison: &BranchFileComparison,
    index: usize,
) -> Result<String, String> {
    let selected = comparison
        .files
        .get(index)
        .ok_or("Comparison file index is stale")?;
    let path = selected
        .old_path
        .as_deref()
        .or(selected.new_path.as_deref())
        .ok_or("Comparison has no source path")?;
    if !safe_git_path(path) {
        return Err("Unsafe Git comparison path".into());
    }
    if comparison.basis == ComparisonBasis::CommitParent && comparison.source_oid.is_empty() {
        return Ok(format!(
            "{}\n(New file; no original at comparison source)",
            path.display()
        ));
    }
    let repo = repo_at(root)?;
    let source = repo
        .find_commit(
            Oid::from_str(&comparison.source_oid).map_err(|_| "Invalid comparison source ID")?,
        )
        .and_then(|commit| commit.tree())
        .map_err(|error| error.to_string())?;
    let entry = match source.get_path(path) {
        Ok(entry) => entry,
        Err(error) if error.code() == git2::ErrorCode::NotFound => {
            return Ok(format!(
                "{}\n(New file; no original at comparison source)",
                path.display()
            ))
        }
        Err(error) => return Err(error.to_string()),
    };
    let blob = repo
        .find_blob(entry.id())
        .map_err(|_| "Original is not a regular Git blob".to_owned())?;
    Ok(format!(
        "Original at {}: {}\n\n{}",
        comparison.source_branch,
        path.display(),
        bounded_text(blob.content())?
    ))
}

/// Open the exact source-side committed blob as an immutable Native Git
/// Original tab. Unlike a textual comparison preview, this preserves a
/// selectable tab and never reads or saves the current worktree file.
pub fn open_compared_original_snapshot(
    root: &Path,
    comparison: &BranchFileComparison,
    index: usize,
) -> Result<GitOriginalSnapshot, String> {
    let item = comparison
        .files
        .get(index)
        .ok_or("Comparison file selection is stale")?;
    let path = item
        .old_path
        .as_deref()
        .or(item.new_path.as_deref())
        .ok_or("Comparison has no original path")?;
    if !safe_git_path(path) {
        return Err("Unsafe comparison original path".into());
    }
    if comparison.basis == ComparisonBasis::CommitParent && comparison.source_oid.is_empty() {
        return Err("Root commit has no source original to open".into());
    }
    if comparison.source_oid.len() != 40
        || !comparison
            .source_oid
            .bytes()
            .all(|byte| byte.is_ascii_hexdigit())
    {
        return Err("Invalid comparison source commit ID".into());
    }
    let repo = repo_at(root)?;
    let source = repo
        .find_commit(Oid::from_str(&comparison.source_oid).map_err(|e| e.to_string())?)
        .and_then(|commit| commit.tree())
        .map_err(|error| error.to_string())?;
    let entry = source
        .get_path(path)
        .map_err(|_| "New file has no comparison source original to open".to_owned())?;
    let blob = repo
        .find_blob(entry.id())
        .map_err(|_| "Comparison source original is not a regular Git blob".to_owned())?;
    if blob.content().len() > 32 * 1024 {
        return Err("Comparison source original exceeds read-only tab size limit".into());
    }
    if blob.is_binary() || blob.content().contains(&0) {
        return Err("Binary comparison source original cannot open as text".into());
    }
    let content = std::str::from_utf8(blob.content())
        .map_err(|_| "Comparison source original is not UTF-8 text".to_owned())?
        .to_owned();
    Ok(GitOriginalSnapshot {
        relative: path.to_path_buf(),
        area: GitChangeArea::Staged,
        blob_oid: entry.id().to_string(),
        content,
        revision_label: Some(format!(
            "{} {}",
            match comparison.basis {
                ComparisonBasis::MergeBase | ComparisonBasis::CommitRange => "MERGE BASE",
                ComparisonBasis::BranchTips => "SOURCE",
                ComparisonBasis::CommitParent => "PARENT",
            },
            &comparison.source_oid[..8]
        )),
    })
}
fn matches_delta(selected: &ComparedFile, delta: &git2::DiffDelta<'_>) -> bool {
    selected.old_path.as_deref() == delta.old_file().path()
        && selected.new_path.as_deref() == delta.new_file().path()
        && selected.status == status(delta.status())
}

/// Restrict the second tree diff to the already captured exact file paths.
/// Rename detection was done while listing the comparison: don't accidentally
/// turn its intentionally separate additions/deletions into local renames.
/// For a captured rename, reconstitute that exact pair and verify its status.
/// File/directory collisions or ambiguous pairs retain the full-tree fallback.
fn scoped_file_diff<'repo>(
    repo: &'repo Repository,
    source: Option<&git2::Tree<'_>>,
    target: &git2::Tree<'_>,
    selected: &ComparedFile,
) -> Result<Option<git2::Diff<'repo>>, String> {
    let Some(first) = selected.old_path.as_deref().or(selected.new_path.as_deref()) else {
        return Ok(None);
    };
    let mut options = DiffOptions::new();
    options.context_lines(3).disable_pathspec_match(true).pathspec(first);
    if let Some(second) = selected.new_path.as_deref().filter(|path| *path != first) {
        options.pathspec(second);
    }
    let mut diff = repo
        .diff_tree_to_tree(source, Some(target), Some(&mut options))
        .map_err(|error| error.to_string())?;
    if selected.status == "R" && diff.deltas().len() <= 512 {
        let mut find = DiffFindOptions::new();
        find.renames(true).rename_limit(200);
        diff.find_similar(Some(&mut find))
            .map_err(|error| error.to_string())?;
    }
    if diff.deltas().len() == 1
        && diff.get_delta(0).is_some_and(|delta| matches_delta(selected, &delta))
    {
        Ok(Some(diff))
    } else {
        Ok(None)
    }
}

/// Show the patch for a selected file using the captured immutable Git trees.
/// The result is bounded and never operates on the current index/workdir.
pub fn diff_compared_file(
    root: &Path,
    comparison: &BranchFileComparison,
    index: usize,
) -> Result<String, String> {
    diff_compared_file_impl(root, comparison, index, true)
}

/// A queued preview checks cancellation before opening Git and between
/// synchronous stages, as well as during patch output. No partial result is
/// returned to the caller after cancellation.
pub fn diff_compared_file_cancellable(
    root: &Path,
    comparison: &BranchFileComparison,
    index: usize,
    cancel: &std::sync::atomic::AtomicBool,
) -> Result<String, String> {
    diff_compared_file_checked(root, comparison, index, true, || {
        cancel.load(std::sync::atomic::Ordering::Acquire)
    })
}

fn diff_compared_file_impl(
    root: &Path,
    comparison: &BranchFileComparison,
    index: usize,
    scoped: bool,
) -> Result<String, String> {
    diff_compared_file_checked(root, comparison, index, scoped, || false)
}

fn diff_compared_file_checked(
    root: &Path,
    comparison: &BranchFileComparison,
    index: usize,
    scoped: bool,
    cancelled: impl Fn() -> bool,
) -> Result<String, String> {
    let check = || if cancelled() {
        Err("Committed preview cancelled".to_owned())
    } else {
        Ok(())
    };
    check()?;
    let selected = comparison
        .files
        .get(index)
        .ok_or("Comparison file index is stale")?;
    for path in [selected.old_path.as_deref(), selected.new_path.as_deref()]
        .into_iter()
        .flatten()
    {
        if !safe_git_path(path) {
            return Err("Unsafe Git comparison path".into());
        }
    }
    let repo = repo_at(root)?;
    let source =
        if comparison.basis == ComparisonBasis::CommitParent && comparison.source_oid.is_empty() {
            None
        } else {
            Some(
                repo.find_commit(
                    Oid::from_str(&comparison.source_oid)
                        .map_err(|_| "Invalid comparison source ID")?,
                )
                .and_then(|commit| commit.tree())
                .map_err(|error| error.to_string())?,
            )
        };
    let target = repo
        .find_commit(
            Oid::from_str(&comparison.target_oid).map_err(|_| "Invalid comparison target ID")?,
        )
        .and_then(|commit| commit.tree())
        .map_err(|error| error.to_string())?;
    check()?;
    let narrow = if scoped {
        scoped_file_diff(&repo, source.as_ref(), &target, selected)?
    } else {
        None
    };
    check()?;
    let diff = if let Some(diff) = narrow {
        diff
    } else {
        // Preserve the exact original semantics if the literal path filter
        // couldn't reproduce the captured delta (e.g. file/directory changes).
        let mut options = DiffOptions::new();
        options.context_lines(3);
        let mut diff = repo
            .diff_tree_to_tree(source.as_ref(), Some(&target), Some(&mut options))
            .map_err(|error| error.to_string())?;
        check()?;
        if diff.deltas().len() <= 512 {
            let mut find = DiffFindOptions::new();
            find.renames(true).rename_limit(200);
            diff.find_similar(Some(&mut find))
                .map_err(|error| error.to_string())?;
        }
        diff
    };
    check()?;
    if !diff.deltas().any(|delta| matches_delta(selected, &delta)) {
        return Err("Comparison file changed; refresh before preview".into());
    }
    let mut result = format!(
        "{}\n{} [{}]\n\n",
        comparison.title(),
        selected.display_path(),
        selected.status
    );
    let mut truncated = false;
    let printed = diff.print(DiffFormat::Patch, |delta, _, line| {
        if cancelled() {
            return false;
        }
        if !matches_delta(selected, &delta) {
            return true;
        }
        if result.len() >= MAX_PREVIEW_BYTES {
            truncated = true;
            return true;
        }
        if matches!(line.origin(), '+' | '-' | ' ') {
            result.push(line.origin());
        }
        let content = String::from_utf8_lossy(line.content());
        let room = MAX_PREVIEW_BYTES.saturating_sub(result.len());
        let mut boundary = room.min(content.len());
        while !content.is_char_boundary(boundary) {
            boundary -= 1;
        }
        result.push_str(&content[..boundary]);
        truncated |= boundary < content.len();
        true
    });
    check()?;
    printed.map_err(|error| error.to_string())?;
    if truncated {
        result.push_str("\n... preview truncated");
    }
    Ok(result)
}

fn comparison_trees<'repo>(
    repo: &'repo Repository,
    comparison: &BranchFileComparison,
) -> Result<(Option<git2::Tree<'repo>>, git2::Tree<'repo>), String> {
    let source =
        if comparison.basis == ComparisonBasis::CommitParent && comparison.source_oid.is_empty() {
            None
        } else {
            Some(
                repo.find_commit(
                    Oid::from_str(&comparison.source_oid)
                        .map_err(|_| "Invalid comparison source ID")?,
                )
                .and_then(|commit| commit.tree())
                .map_err(|error| error.to_string())?,
            )
        };
    let target = repo
        .find_commit(
            Oid::from_str(&comparison.target_oid).map_err(|_| "Invalid comparison target ID")?,
        )
        .and_then(|commit| commit.tree())
        .map_err(|error| error.to_string())?;
    Ok((source, target))
}

fn full_comparison_diff<'repo>(
    repo: &'repo Repository,
    source: Option<&git2::Tree<'_>>,
    target: &git2::Tree<'_>,
    check: &impl Fn() -> Result<(), String>,
) -> Result<git2::Diff<'repo>, String> {
    let mut options = DiffOptions::new();
    options.context_lines(3);
    let mut diff = repo
        .diff_tree_to_tree(source, Some(target), Some(&mut options))
        .map_err(|error| error.to_string())?;
    check()?;
    if diff.deltas().len() <= 512 {
        let mut find = DiffFindOptions::new();
        find.renames(true).rename_limit(200);
        diff.find_similar(Some(&mut find))
            .map_err(|error| error.to_string())?;
    }
    Ok(diff)
}

// Recomputing a full immutable patch must never expand the file inventory
// confirmed during comparison discovery. Scoped MCP comparisons can contain
// only one subdirectory of the same repository.
type InventoryKey<'a> = (Option<&'a Path>, Option<&'a Path>, &'static str);

fn delta_inventory_key<'a>(delta: &git2::DiffDelta<'a>) -> InventoryKey<'a> {
    (delta.old_file().path(), delta.new_file().path(), status(delta.status()))
}

fn checked_comparison_inventory<'a>(
    comparison: &'a BranchFileComparison,
    diff: &git2::Diff<'_>,
    check: &impl Fn() -> Result<(), String>,
) -> Result<std::collections::HashSet<InventoryKey<'a>>, String> {
    let mut inventory = std::collections::HashSet::with_capacity(comparison.files.len());
    for file in &comparison.files {
        check()?;
        let old = file.old_path.as_deref();
        let new = file.new_path.as_deref();
        if [old, new].into_iter().flatten().any(|path| !safe_git_path(path))
            || !inventory.insert((old, new, file.status))
        {
            return Err("Invalid Git comparison file inventory".into());
        }
    }
    let mut matched = std::collections::HashSet::with_capacity(inventory.len());
    for delta in diff.deltas() {
        check()?;
        let key = delta_inventory_key(&delta);
        if inventory.contains(&key) && !matched.insert(key) {
            return Err("Duplicate Git comparison delta".into());
        }
    }
    if matched.len() != inventory.len() {
        // Scope can change how libgit2 pairs renames. If the reconstructed
        // patch cannot match the approved delta, fail rather than widen.
        return Err("Comparison file inventory changed; refresh or select individual files".into());
    }
    Ok(inventory)
}

/// Show a bounded multi-file patch across all changed files in the pinned
/// immutable comparison, never touching the working tree or index.
pub fn diff_all_compared_files_cancellable(
    root: &Path,
    comparison: &BranchFileComparison,
    cancel: &std::sync::atomic::AtomicBool,
) -> Result<String, String> {
    let cancelled = || cancel.load(std::sync::atomic::Ordering::Acquire);
    let check = || {
        if cancelled() {
            Err("Committed preview cancelled".to_owned())
        } else {
            Ok(())
        }
    };
    check()?;
    if comparison.files.is_empty() {
        return Ok(String::new());
    }
    let repo = repo_at(root)?;
    let (source, target) = comparison_trees(&repo, comparison)?;
    check()?;
    let diff = full_comparison_diff(&repo, source.as_ref(), &target, &check)?;
    check()?;
    let inventory = checked_comparison_inventory(comparison, &diff, &check)?;
    let mut result = format!(
        "{}\nAll changes ({})\n\n",
        comparison.title(),
        comparison.files.len()
    );
    let mut truncated = false;
    let printed = diff.print(DiffFormat::Patch, |delta, _, line| {
        if cancelled() {
            return false;
        }
        if !inventory.contains(&delta_inventory_key(&delta)) {
            return true;
        }
        if result.len() >= MAX_ALL_PREVIEW_BYTES {
            truncated = true;
            return true;
        }
        if matches!(line.origin(), '+' | '-' | ' ') {
            result.push(line.origin());
        }
        let content = String::from_utf8_lossy(line.content());
        let room = MAX_ALL_PREVIEW_BYTES.saturating_sub(result.len());
        let mut boundary = room.min(content.len());
        while !content.is_char_boundary(boundary) {
            boundary -= 1;
        }
        result.push_str(&content[..boundary]);
        truncated |= boundary < content.len();
        true
    });
    check()?;
    printed.map_err(|error| error.to_string())?;
    if truncated {
        result.push_str("\n... preview truncated");
    }
    Ok(result)
}

/// Build the exact raw unified diff (no UI header prefix, up to 4 MiB) for AI
/// Reading Diff or AI Code Review on either one selected file or all files.
pub fn raw_compared_diff_cancellable(
    root: &Path,
    comparison: &BranchFileComparison,
    index: Option<usize>,
    cancel: &std::sync::atomic::AtomicBool,
) -> Result<Vec<u8>, String> {
    let cancelled = || cancel.load(std::sync::atomic::Ordering::Acquire);
    let check = || {
        if cancelled() {
            Err("Committed preview cancelled".to_owned())
        } else {
            Ok(())
        }
    };
    check()?;
    let selected = match index {
        Some(idx) => {
            let item = comparison
                .files
                .get(idx)
                .ok_or("Comparison file index is stale")?;
            for path in [item.old_path.as_deref(), item.new_path.as_deref()]
                .into_iter()
                .flatten()
            {
                if !safe_git_path(path) {
                    return Err("Unsafe Git comparison path".into());
                }
            }
            Some(item)
        }
        None => None,
    };
    let repo = repo_at(root)?;
    let (source, target) = comparison_trees(&repo, comparison)?;
    check()?;
    let diff = if let Some(selected) = selected {
        if let Some(narrow) = scoped_file_diff(&repo, source.as_ref(), &target, selected)? {
            narrow
        } else {
            full_comparison_diff(&repo, source.as_ref(), &target, &check)?
        }
    } else {
        full_comparison_diff(&repo, source.as_ref(), &target, &check)?
    };
    check()?;
    let inventory = if let Some(selected) = selected {
        if !diff.deltas().any(|delta| matches_delta(selected, &delta)) {
            return Err("Comparison file changed; refresh before preview".into());
        }
        None
    } else {
        Some(checked_comparison_inventory(comparison, &diff, &check)?)
    };
    let mut out = Vec::new();
    let mut exceeded = false;
    let printed = diff.print(DiffFormat::Patch, |delta, _, line| {
        if cancelled() {
            return false;
        }
        if let Some(selected) = selected {
            if !matches_delta(selected, &delta) {
                return true;
            }
        }
        if inventory
            .as_ref()
            .is_some_and(|inventory| !inventory.contains(&delta_inventory_key(&delta)))
        {
            return true;
        }
        let extra = usize::from(matches!(line.origin(), '+' | '-' | ' ')) + line.content().len();
        if out.len().saturating_add(extra) > MAX_RAW_AI_DIFF_BYTES {
            exceeded = true;
            return false;
        }
        if matches!(line.origin(), '+' | '-' | ' ') {
            out.push(line.origin() as u8);
        }
        out.extend_from_slice(line.content());
        true
    });
    check()?;
    if exceeded {
        return Err("Committed diff exceeds 4 MiB; select individual files.".into());
    }
    printed.map_err(|error| error.to_string())?;
    Ok(out)
}

const MAX_FULL_FILE_BYTES: usize = 256 * 1024;
const MAX_PAGED_FULL_FILE_BYTES: usize = 4 * 1024 * 1024;

/// Load the exact committed text on one side of the selected delta. Missing
/// sides are represented only by an explicit add/delete or root comparison.
fn committed_comparison_text(
    repo: &Repository,
    oid: &str,
    path: Option<&Path>,
    max_bytes: usize,
) -> Result<String, String> {
    let path = path.ok_or("Comparison has no committed file path")?;
    if !safe_git_path(path) {
        return Err("Unsafe Git comparison path".into());
    }
    let tree = repo
        .find_commit(Oid::from_str(oid).map_err(|error| error.to_string())?)
        .and_then(|commit| commit.tree())
        .map_err(|error| error.to_string())?;
    let entry = tree.get_path(path).map_err(|error| error.to_string())?;
    if !matches!(entry.filemode(), 0o100644 | 0o100755) {
        return Err("Full-file preview requires regular committed text files".into());
    }
    let limit_error = || format!("Committed file exceeds {} KiB full-file preview limit", max_bytes / 1024);
    // Check object metadata before inflating an arbitrarily large blob.
    let (size, kind) = repo.odb().and_then(|odb| odb.read_header(entry.id()))
        .map_err(|error| error.to_string())?;
    if kind != git2::ObjectType::Blob {
        return Err("Full-file preview requires regular committed text files".into());
    }
    if size > max_bytes {
        return Err(limit_error());
    }
    let blob = repo.find_blob(entry.id()).map_err(|error| error.to_string())?;
    if blob.content().len() > max_bytes {
        return Err(limit_error());
    }
    if blob.is_binary() || blob.content().contains(&0) {
        return Err("Committed file is binary; use Differences only".into());
    }
    std::str::from_utf8(blob.content())
        .map(str::to_owned)
        .map_err(|_| "Committed file is not UTF-8; use Differences only".into())
}

/// Read both immutable blob versions, then verify the existing patch against
/// them. Never use HEAD, the index or a working file as a replacement source.
pub fn full_compared_file(
    root: &Path,
    comparison: &BranchFileComparison,
    index: usize,
    patch: &str,
) -> Result<crate::git_file_split_diff::GitSplitDiffView, String> {
    let (old, new) = committed_comparison_texts(root, comparison, index, patch, MAX_FULL_FILE_BYTES, &|| Ok(()))?;
    crate::git_file_split_diff::expand_git_patch_to_full_file(patch, &old, &new)
}

/// Keep the legacy bounded whole-file API intact. Graph may opt into paging
/// using a larger (but still bounded) blob/line budget and the same verifier.
pub fn full_compared_file_preview(
    root: &Path,
    comparison: &BranchFileComparison,
    index: usize,
    patch: &str,
    page: Option<usize>,
    check: impl Fn() -> Result<(), String>,
) -> Result<crate::git_file_split_diff::FullFilePreview, String> {
    use crate::git_file_split_diff::{expand_git_patch_to_full_file_window, MAX_FULL_FILE_LINES};
    let (old, new) = committed_comparison_texts(root, comparison, index, patch, MAX_PAGED_FULL_FILE_BYTES, &check)?;
    let needs_page = old.len() > MAX_FULL_FILE_BYTES || new.len() > MAX_FULL_FILE_BYTES
        || old.lines().take(MAX_FULL_FILE_LINES + 1).count() > MAX_FULL_FILE_LINES
        || new.lines().take(MAX_FULL_FILE_LINES + 1).count() > MAX_FULL_FILE_LINES;
    if let Some(page) = page {
        return expand_git_patch_to_full_file_window(patch, &old, &new, Some(page), check);
    }
    if !needs_page {
        match expand_git_patch_to_full_file_window(patch, &old, &new, None, &check) {
            // Both sides can fit independently while the aligned row count
            // exceeds the whole-file viewport limit.
            Err(error) if error == "Full-file comparison exceeds 8,192 rows; use Differences only" => {}
            result => return result,
        }
    }
    expand_git_patch_to_full_file_window(patch, &old, &new, Some(0), check)
}

/// Build a compact verified index only when the larger-file path needs it.
/// The returned Arc belongs to the exact immutable comparison/file preview.
pub fn full_compared_file_indexed_preview(
    root: &Path,
    comparison: &BranchFileComparison,
    index: usize,
    patch: &str,
    page: Option<usize>,
    check: impl Fn() -> Result<(), String>,
) -> Result<(crate::git_file_split_diff::FullFilePreview, Option<std::sync::Arc<crate::git_file_split_diff::PagedFullFileIndex>>), String> {
    use crate::git_file_split_diff::{build_paged_full_file_index, expand_git_patch_to_full_file_window, MAX_FULL_FILE_LINES};
    let (old, new) = committed_comparison_texts(root, comparison, index, patch, MAX_PAGED_FULL_FILE_BYTES, &check)?;
    let needs_page = old.len() > MAX_FULL_FILE_BYTES || new.len() > MAX_FULL_FILE_BYTES
        || old.lines().take(MAX_FULL_FILE_LINES + 1).count() > MAX_FULL_FILE_LINES
        || new.lines().take(MAX_FULL_FILE_LINES + 1).count() > MAX_FULL_FILE_LINES;
    if page.is_none() && !needs_page {
        match expand_git_patch_to_full_file_window(patch, &old, &new, None, &check) {
            Err(error) if error == "Full-file comparison exceeds 8,192 rows; use Differences only" => {}
            result => return result.map(|preview| (preview, None)),
        }
    }
    let index = std::sync::Arc::new(build_paged_full_file_index(patch, &old, new, &check)?);
    let preview = index.page(page.unwrap_or(0), &check)?;
    Ok((preview, Some(index)))
}

fn committed_comparison_texts(
    root: &Path,
    comparison: &BranchFileComparison,
    index: usize,
    patch: &str,
    max_bytes: usize,
    check: &impl Fn() -> Result<(), String>,
) -> Result<(String, String), String> {
    check()?;
    let selected = comparison.files.get(index).ok_or("Comparison file index is stale")?;
    if patch.ends_with("\n... preview truncated") {
        return Err("Git patch was truncated; full-file preview is unavailable".into());
    }
    let repo = repo_at(root)?;
    let old = if selected.status == "A" {
        String::new()
    } else {
        committed_comparison_text(&repo, &comparison.source_oid, selected.old_path.as_deref(), max_bytes)?
    };
    check()?;
    let new = if selected.status == "D" {
        String::new()
    } else {
        committed_comparison_text(&repo, &comparison.target_oid, selected.new_path.as_deref(), max_bytes)?
    };
    check()?;
    Ok((old, new))
}

/// Immutable row projections shared by Graph's production viewport and
/// native interaction tests. Each layout uses the same selected-file patch.
#[derive(Clone, Debug, Default)]
pub struct CommittedFileProjection {
    pub structured: Option<std::sync::Arc<Vec<crate::git_file_split_diff::GitUnifiedPatchRow>>>,
    pub split_rows: Option<std::sync::Arc<Vec<crate::git_file_split_diff::GitSplitDiffRow>>>,
    pub full_rows: Option<std::sync::Arc<Vec<crate::git_file_split_diff::GitSplitDiffRow>>>,
    pub full_unified_rows: Option<std::sync::Arc<Vec<crate::git_file_split_diff::GitDiffCell>>>,
    pub full_error: Option<String>,
    /// The committed blobs have not been requested yet. This is not an error.
    pub full_deferred: bool,
}

impl CommittedFileProjection {
    pub fn new(
        patch: &str,
        full: Result<crate::git_file_split_diff::GitSplitDiffView, String>,
    ) -> Self {
        Self::differences(patch).with_full(full)
    }

    /// Build only the changed rows and hunk metadata. Full-file work is
    /// intentionally deferred until the user requests it.
    pub fn differences(patch: &str) -> Self {
        use crate::git_file_split_diff::{align_git_file_patch, project_unified_patch};
        use std::sync::Arc;
        let aligned = align_git_file_patch(patch);
        let truncated = patch.ends_with("\n... preview truncated");
        Self {
            structured: project_unified_patch(patch, &aligned.rows).map(Arc::new),
            // Preserve the raw truncation warning rather than presenting a
            // partial last line as an apparently complete two-column patch.
            split_rows: (!truncated).then(|| Arc::new(aligned.rows)),
            full_deferred: !truncated,
            full_error: truncated.then(|| "Git patch was truncated; full-file preview is unavailable".into()),
            ..Self::default()
        }
    }

    /// Multi-file projection across all changed files. Full-file blob expansion
    /// is single-file only and intentionally stays unavailable here.
    pub fn differences_all(patch: &str) -> Self {
        let mut projection = Self::differences(patch);
        projection.full_deferred = false;
        projection.full_error = None;
        projection
    }

    /// Upgrade the existing immutable changed-row projection. Arc clones
    /// retain the exact same split/unified allocations.
    pub fn with_full(mut self, full: Result<crate::git_file_split_diff::GitSplitDiffView, String>) -> Self {
        use crate::git_file_split_diff::flatten_full_file_rows;
        use std::sync::Arc;
        self.full_deferred = false;
        self.full_rows = None;
        self.full_unified_rows = None;
        self.full_error = None;
        match full {
            Ok(full) => {
                self.full_unified_rows = Some(Arc::new(flatten_full_file_rows(&full)));
                self.full_rows = Some(Arc::new(full.rows));
            }
            Err(error) => self.full_error = Some(error),
        }
        self
    }

    pub fn displayed_modes(&self, want_full: bool, want_split: bool) -> (bool, bool) {
        let full = want_full && self.full_rows.is_some();
        let split = want_split && (full || self.split_rows.is_some());
        (full, split)
    }
}

#[cfg(test)]
#[path = "git_branch_compare_tests.rs"]
mod tests;
