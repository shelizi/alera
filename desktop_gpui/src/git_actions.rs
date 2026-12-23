//! Explicit, worktree-scoped Git writers. The GPUI render path never calls
//! this module; a native click starts a bounded background operation.
//! No command invokes a shell. Only a confirmed Graph reset, or Discard All,
//! resets the working tree. Commands that rewrite history keep the old tip
//! under `refs/alera/`. Merges refuse unresolved conflicts.
use alera_core::git_cli::git_in_dir;

mod changes_discard;
mod graph_operations;
pub use graph_operations::{GraphOperation, GraphResetMode, BRANCH_NOT_MERGED};
mod upstream_pull;
pub use upstream_pull::PULL_CONFLICTS;
mod tracked_discard;
pub use tracked_discard::{GitTrackedDiscardFile, GitTrackedDiscardPlan};
mod scoped_trash;
pub use scoped_trash::ScopedUntrackedTrashPlan;
mod scoped_conflict;
pub use scoped_conflict::{ScopedConflictReview, ScopedConflictResolution};
#[cfg(windows)]
mod windows_recycle;
#[path = "git_actions_commit_draft.rs"]
mod git_actions_commit_draft;
#[path = "git_actions_reviewed_rewrites.rs"]
mod git_actions_reviewed_rewrites;
use git2::{build::CheckoutBuilder, BranchType, Delta, Index, Oid, Repository, StatusOptions};
use crate::git_inspect::MAX_CHANGES;
use std::collections::HashMap;
use std::fs;
use std::path::{Component, Path, PathBuf};

/// Explicit reviewed Graph ref mutations. Tag pushes use the captured
/// object ID (not a mutable source ref), never force or follow other tags.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GitGraphRefMutation {
    DeleteTag,
    PushTag { remote: String },
    DeleteMergedBranch,
    PullBranch,
    /// Fast-forward the reviewed checked-out branch from its configured upstream.
    PullCurrentBranch,
    PushBranch,
    CheckoutRemoteBranch { current_branch: String, current_oid: String },
    PullRemoteBranch { current_branch: String, current_oid: String },
    DeleteRemoteBranch { current_branch: String, current_oid: String },
}

impl GitGraphRefMutation {
    pub fn is_worktree_independent(&self) -> bool {
        !matches!(self, Self::CheckoutRemoteBranch { .. } | Self::PullRemoteBranch { .. } | Self::PullCurrentBranch)
    }
}

pub fn valid_graph_remote_name(name: &str) -> bool {
    !name.is_empty() && name.len() <= 255
        && name.bytes().next().is_some_and(|ch| ch.is_ascii_alphanumeric())
        && name.bytes().all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, b'-' | b'_' | b'.'))
}

/// Exact reviewed operations from the Graph Commit menu.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GitGraphCommitOperation {
    Checkout,
    HardReset,
    Drop,
    Merge,
    SoftReset,
    MixedReset,
    Rebase,
    Apply { kind: GitCommitApplyKind, mainline: u32 },
}

impl GitGraphCommitOperation {
    pub fn label(self) -> &'static str {
        match self {
            Self::Checkout => "Checkout Commit",
            Self::HardReset => "Hard Reset",
            Self::Drop => "Drop Commit",
            Self::Merge => "Merge into Current Branch",
            Self::SoftReset => "Soft Reset",
            Self::MixedReset => "Mixed Reset",
            Self::Rebase => "Rebase Current Branch",
            Self::Apply { kind, .. } => kind.label(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GitGraphCommitPlan {
    pub operation: GitGraphCommitOperation,
    pub head_ref: Option<String>,
    pub head_oid: String,
    pub target_oid: String,
    pub target_subject: String,
    pub reset_guard: Option<GitSoftResetPreview>,
    /// Later linear commits, in replay order (oldest first).
    pub replay: Vec<String>,
    pub replay_subjects: Vec<String>,
    pub commit_apply: Option<GitCommitApplyPreview>,
    pub merge_tree: Option<String>,
    pub fast_forward: bool,
}

/// Reviewed working-tree boundary actions; never a synthetic commit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GitGraphWorkingOperation {
    Stash,
    DiscardUnstaged,
    Commit,
}

impl GitGraphWorkingOperation {
    pub fn label(self) -> &'static str {
        match self {
            Self::Stash => "Stash Tracked Changes",
            Self::DiscardUnstaged => "Discard Unstaged Changes",
            Self::Commit => "Commit Staged Changes",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GitGraphWorkingFile {
    pub path: PathBuf,
    status: u32,
    disk_blob: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GitGraphWorkingPlan {
    pub operation: GitGraphWorkingOperation,
    pub head_ref: String,
    pub head_oid: String,
    pub index_tree: String,
    pub files: Vec<GitGraphWorkingFile>,
}

/// Exact source for a committed archive, including annotated-tag identity.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GitGraphArchiveSource {
    pub commit_oid: String,
    pub reference: Option<(String, String)>,
}

/// Named Graph operations share one exact reviewed source and no-overwrite policy.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GitGraphNamedOperation {
    Rename { owned: bool },
    Branch,
    LightweightTag,
    AnnotatedTag { message: String },
    Worktree,
}

impl GitGraphNamedOperation {
    /// Creating new refs never checks out files, changes existing refs,
    /// or registers a managed Worktree. Other operations remain root-only.
    pub fn allows_scoped_creation(&self) -> bool {
        matches!(self, Self::Branch | Self::LightweightTag | Self::AnnotatedTag { .. })
    }

    pub fn label(&self) -> &'static str {
        match self {
            Self::Rename { .. } => "Rename Branch",
            Self::Branch => "Create Branch",
            Self::LightweightTag => "Create Lightweight Tag",
            Self::AnnotatedTag { .. } => "Create Annotated Tag",
            Self::Worktree => "Create Worktree",
        }
    }
    pub fn valid_name(&self, name: &str) -> bool {
        let tag = matches!(self, Self::LightweightTag | Self::AnnotatedTag { .. });
        valid_branch(name) && !name.starts_with('-') && (tag || name != "HEAD")
            && git2::Reference::is_valid_name(&format!("refs/{}/{name}", if tag {"tags"} else {"heads"}))
    }
}

/// Whole-file choices for explicitly confirmed, text-only merge conflicts.
/// This intentionally does not pretend to perform per-hunk/AI resolution.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GitConflictChoice {
    Ours,
    Theirs,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GitConflictFile {
    pub path: String,
    pub ancestor_preview: Option<String>,
    pub ours_preview: String,
    pub theirs_preview: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GitConflictPlan {
    pub current_branch: String,
    pub source_branch: String,
    pub current_oid: String,
    pub source_oid: String,
    pub conflicts: Vec<GitConflictFile>,
}

const MAX_MERGE_CONFLICT_FILES: usize = 48;
const MAX_MERGE_CONFLICT_TEXT_BYTES: usize = 64 * 1024;

/// Non-destructive Git Graph reference creation. Both kinds point to an
/// existing immutable commit and never move HEAD, index or working files.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GitCommitRefKind {
    LocalBranch,
    LightweightTag,
}

impl GitCommitRefKind {
    pub fn label(self) -> &'static str {
        match self {
            Self::LocalBranch => "local branch",
            Self::LightweightTag => "lightweight tag",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GitCommitApplyKind {
    CherryPick,
    Revert,
}

impl GitCommitApplyKind {
    pub fn label(self) -> &'static str {
        match self {
            Self::CherryPick => "Cherry-pick",
            Self::Revert => "Revert",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GitCommitApplyPreview {
    pub kind: GitCommitApplyKind,
    /// Zero for root/single-parent commits; otherwise the one-based merge parent.
    pub mainline: u32,
    pub source_oid: String,
    pub source_subject: String,
    pub current_branch: String,
    pub current_oid: String,
    pub resulting_tree: String,
    pub changed_paths: Vec<String>,
}

/// Exact amend plan: HEAD, staged index tree and message are revalidated
/// before rewriting the current local HEAD. Never rewrite an upstream tip.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GitAmendPreview {
    pub head_oid: String,
    pub staged_tree_oid: String,
    /// Whether the confirmed amend also changes commit contents, not just its message.
    pub staged_changes: bool,
    pub current_message: String,
    pub replacement_message: String,
}

/// Local, offline draft based only on staged filenames and change kinds.
/// This is not AI-generated and must not inspect unstaged or untracked data.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GitCommitMessageDraft {
    pub text: String,
    pub staged_files: usize,
    pub head_oid: String,
}

/// Rewinds only the selected, checked-out local branch ref. A soft reset
/// leaves the index and working files unchanged. The exact old HEAD and
/// tracked upstream are rechecked immediately before the atomic ref update.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GitSoftResetPreview {
    pub current_branch: String,
    pub current_oid: String,
    pub target_oid: String,
    pub target_subject: String,
    pub removed_commits: usize,
    pub upstream_oid: Option<String>,
}

/// Preview of an unpublished, linear current branch replay onto a different
/// local branch. No repository refs or files change while building a plan.
/// Merge conflicts are not predicted; on failure the replay must abort.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GitRebasePreview {
    pub current_branch: String,
    pub current_oid: String,
    pub onto_branch: String,
    pub onto_oid: String,
    pub merge_base_oid: String,
    pub upstream_oid: Option<String>,
    /// Topologically ordered, oldest-first linear commits to replay.
    pub commits: Vec<(String, String)>,
}

/// An explicitly selected untracked regular file's immutable content check.
/// Revalidate every item before any OS recycle-bin operation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GitUntrackedTrashCandidate {
    pub relative: PathBuf,
    pub size: u64,
    pub blob_oid: String,
}

const MAX_TRASH_FILES: usize = 80;
const MAX_TRASH_BYTES: u64 = 32 * 1024 * 1024;

/// Delegate to the platform trash/recycle bin. Never fall back to permanent
/// deletion if the trash provider is missing or refuses the operation.
fn send_file_to_os_trash(path: &Path) -> Result<(), String> {
    #[cfg(target_os = "windows")]
    { windows_recycle::recycle(path, false) }
    #[cfg(not(target_os = "windows"))]
    { move_to_os_trash(path) }
}

/// The same trash for an Explorer item, which may also be a folder.
pub fn move_to_os_trash(path: &Path) -> Result<(), String> {
    #[cfg(target_os = "windows")]
    { windows_recycle::recycle(path, true) }
    #[cfg(target_os = "macos")]
    {
        let output = std::process::Command::new("osascript")
            .args([
                "-e",
                "on run argv",
                "-e",
                "tell application \"Finder\" to delete (POSIX file (item 1 of argv))",
                "-e",
                "end run",
            ])
            .arg(path)
            .output()
            .map_err(|e| e.to_string())?;
        if !output.status.success() {
            return Err("macOS Finder refused to move file to Trash".into());
        }
        Ok(())
    }
    #[cfg(all(not(target_os = "windows"), not(target_os = "macos")))]
    {
        let output = std::process::Command::new("gio")
            .arg("trash")
            .arg(path)
            .output()
            .map_err(|e| format!("GIO Trash unavailable: {e}"))?;
        if !output.status.success() {
            return Err("Linux Trash provider refused file; nothing permanently deleted".into());
        }
        Ok(())
    }
}

pub struct GitActions {
    repo: Repository,
    root: PathBuf,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScopedRemoteAction {
    Fetch,
    Pull,
    Push,
    Sync,
    Publish,
}

impl GitActions {
    /// Explicitly identify Git metadata to prevent parent discovery if a
    /// nested repository disappears before the system Git process starts.
    fn exact_remote_git(&self, args: &[&str]) -> Result<String, String> {
        let current = Self::open(&self.root)?;
        let metadata = dunce::canonicalize(self.repo.path()).map_err(|_| "Git metadata directory is unavailable")?;
        if dunce::canonicalize(current.repo.path()).ok().as_ref() != Some(&metadata) {
            return Err("Git repository metadata changed".into());
        }
        let metadata = metadata.to_str().ok_or("Git metadata path is not Unicode")?;
        let root = self.root.to_str().ok_or("Git worktree path is not Unicode")?;
        let mut exact = vec!["--git-dir", metadata, "--work-tree", root];
        exact.extend_from_slice(args);
        git_in_dir(&self.root, &exact).map_err(|_| "Git remote command failed".into())
    }

    pub fn run_scoped_remote(&self, action: ScopedRemoteAction, expected_branch: &str, expected_upstream: Option<&str>) -> Result<String, String> {
        let live = crate::git_inspect::GitSnapshot::load_scoped(&crate::git_inspect::GitSourceControlScope::new(&self.root, None)?)?;
        if live.branch != expected_branch || live.upstream.as_ref().map(|state| state.name.as_str()) != expected_upstream {
            return Err("Branch or upstream changed; refresh Source Control".into());
        }
        if action == ScopedRemoteAction::Fetch {
            let config = self.repo.config().map_err(|_| "Cannot read Git configuration")?;
            let configured = config.get_string(&format!("branch.{}.remote", live.branch)).ok();
            let remote = if let Some(remote) = configured {
                if !valid_graph_remote_name(&remote) || self.repo.find_remote(&remote).is_err() {
                    return Err("Configured upstream remote is unavailable or unsupported".into());
                }
                remote
            } else {
                let names = self.repo.remotes().map_err(|_| "Cannot enumerate Git remotes")?;
                let names = names.iter().flatten().flatten().collect::<Vec<_>>();
                if names.contains(&"origin") { "origin".to_owned() }
                else if names.len() == 1 && valid_graph_remote_name(names[0]) { names[0].to_owned() }
                else { return Err("Configure an unambiguous Git remote before Fetch".into()); }
            };
            self.fetch_named_remote(&remote)?;
            return Ok(format!("Fetched {remote}; working tree unchanged"));
        }
        if matches!(action, ScopedRemoteAction::Pull | ScopedRemoteAction::Sync) && self.repo.state() != git2::RepositoryState::Clean {
            return Err("Finish the current Git operation before Pull or Sync".into());
        }
        if action == ScopedRemoteAction::Publish {
            if live.upstream_configured || !live.has_head_commit { return Err("Branch is already tracked or has no commit".into()); }
            return self.publish_current_branch();
        }
        let (branch, remote, upstream) = self.current_tracking()?;
        let tracking = format!("{remote}/{upstream}");
        if branch != expected_branch || expected_upstream != Some(tracking.as_str()) {
            return Err("Configured upstream changed; refresh Source Control".into());
        }
        match action {
            ScopedRemoteAction::Pull => self.pull_ff_only(),
            ScopedRemoteAction::Push => self.push_current_upstream(),
            ScopedRemoteAction::Sync => {
                self.pull_ff_only()?;
                if self.current_tracking().ok() != Some((branch, remote, upstream)) {
                    return Err("Pull succeeded, but upstream changed; Push not attempted".into());
                }
                self.push_current_upstream().map_err(|error| format!("Pull succeeded, but Push failed: {error}"))?;
                Ok("Synced upstream with fast-forward Pull and non-force Push".into())
            }
            _ => unreachable!(),
        }
    }

    fn exact_graph_ref(&self, reference: &str, expected: &str) -> Result<Oid, String> {
        if !(reference.starts_with("refs/heads/") || reference.starts_with("refs/tags/") || reference.starts_with("refs/remotes/"))
            || !git2::Reference::is_valid_name(reference) || expected.len() != 40
        {
            return Err("Invalid exact Git reference or object ID".into());
        }
        let expected = Oid::from_str(expected).map_err(|_| "Invalid reviewed Git object ID")?;
        let actual = self.repo.find_reference(reference).map_err(|_| "Reviewed Git reference no longer exists")?;
        if actual.target() != Some(expected) {
            return Err("Git reference changed since review; refresh Graph and confirm again".into());
        }
        Ok(expected)
    }

    pub fn apply_graph_ref_mutation(&self, reference: &str, expected: &str, mutation: &GitGraphRefMutation) -> Result<String, String> {
        let object = self.exact_graph_ref(reference, expected)?;
        match mutation {
            GitGraphRefMutation::DeleteTag => {
                let name = reference.strip_prefix("refs/tags/").ok_or("Expected exact tag ref")?;
                // Lock first, then revalidate under the ref lock. Never
                // delete a retagged annotated object even if its commit is unchanged.
                let mut tx = self.repo.transaction().map_err(|e| e.to_string())?;
                tx.lock_ref(reference).map_err(|e| e.to_string())?;
                self.exact_graph_ref(reference, expected)?;
                tx.remove(reference).map_err(|e| e.to_string())?;
                tx.commit().map_err(|e| e.to_string())?;
                Ok(format!("Deleted local tag {name}; remote tags and working files unchanged"))
            }
            GitGraphRefMutation::PushTag { remote } => {
                let name = reference.strip_prefix("refs/tags/").ok_or("Expected exact tag ref")?;
                if !valid_graph_remote_name(remote) { return Err("Invalid remote name".into()); }
                self.repo.find_remote(remote).map_err(|_| "Selected Git remote is unavailable")?;
                let refspec = format!("{object}:{reference}");
                git_in_dir(&self.root, &["push", "--porcelain", "--no-follow-tags", "--no-force", "--no-mirror", "--", remote, &refspec])
                    .map_err(|_| "Tag Push refused; no force attempted. Check remote access or conflicting tag".to_string())?;
                Ok(format!("Pushed exact tag {name} to {remote}; no force or other tags pushed"))
            }
            GitGraphRefMutation::CheckoutRemoteBranch { current_branch, current_oid } => {
                self.checkout_reviewed_remote(reference, object, current_branch, current_oid)
            }
            GitGraphRefMutation::PullRemoteBranch { current_branch, current_oid } => {
                self.pull_reviewed_remote(reference, object, current_branch, current_oid)
            }
            GitGraphRefMutation::DeleteRemoteBranch { current_branch, current_oid } => {
                self.delete_reviewed_remote(reference, object, current_branch, current_oid)
            }
            GitGraphRefMutation::DeleteMergedBranch => {
                let name = reference.strip_prefix("refs/heads/").ok_or("Expected exact local branch ref")?;
                self.delete_merged_inactive_branch_checked(name, Some(expected))
            }
            GitGraphRefMutation::PullCurrentBranch => {
                let name = reference.strip_prefix("refs/heads/").ok_or("Expected exact local branch ref")?;
                self.pull_reviewed_current_branch(name, object)
            }
            GitGraphRefMutation::PullBranch | GitGraphRefMutation::PushBranch => {
                let name = reference.strip_prefix("refs/heads/").ok_or("Expected exact local branch ref")?;
                if matches!(mutation, GitGraphRefMutation::PullBranch) {
                    self.pull_branch_without_switch_checked(name, Some(object))
                } else {
                    self.push_branch_without_switch_checked(name, Some(object))
                }
            }
        }
    }

    /// Resolve only a conventional, exact configured tracking ref. A custom
    /// refspec must never turn "Delete origin/topic" into a different remote ref.
    fn reviewed_remote_branch(&self, reference: &str) -> Result<(String, String), String> {
        let name = reference.strip_prefix("refs/remotes/").ok_or("Expected exact remote-tracking branch")?;
        let (remote, branch) = name.split_once('/').ok_or("Remote branch name has no remote")?;
        if !valid_graph_remote_name(remote) || !valid_branch(branch) || branch.starts_with('-')
            || branch == "HEAD" || !git2::Reference::is_valid_name(&format!("refs/heads/{branch}")) {
            return Err("Unsafe remote-tracking ref".into());
        }
        self.repo.find_remote(remote).map_err(|_| "Configured remote unavailable")?;
        let key = format!("remote.{remote}.fetch");
        let mappings = git_in_dir(&self.root, &["config", "--get-all", &key])
            .map_err(|_| "Cannot verify remote fetch mapping")?;
        let wildcard = format!("refs/heads/*:refs/remotes/{remote}/*");
        let exact = format!("refs/heads/{branch}:{reference}");
        // Fail closed on negative, overlapping, or custom fetch mappings.
        let mut mappings = mappings.lines();
        let mapping = mappings.next().ok_or("Remote has no fetch mapping")?;
        let mapping = mapping.trim().strip_prefix('+').unwrap_or(mapping.trim());
        if mappings.next().is_some() || (mapping != wildcard && mapping != exact) {
            return Err("Remote uses custom or multiple fetch mappings; use an external Git client".into());
        }
        Ok((remote.to_owned(), branch.to_owned()))
    }

    fn reviewed_graph_head(&self, current_branch: &str, current_oid: &str, clean: bool) -> Result<Oid, String> {
        if !valid_branch(current_branch) || current_oid.len() != 40 || self.repo.state() != git2::RepositoryState::Clean {
            return Err("Resolve the active Git operation and review the current branch again".into());
        }
        let head = self.repo.head().map_err(|_| "An active local HEAD is required")?;
        let expected_ref = format!("refs/heads/{current_branch}");
        let expected_oid = Oid::from_str(current_oid).map_err(|_| "Invalid reviewed HEAD")?;
        if !head.is_branch() || head.name().ok() != Some(expected_ref.as_str()) || head.target() != Some(expected_oid) {
            return Err("Current HEAD changed since review; refresh Graph".into());
        }
        if clean { self.require_clean_worktree()?; }
        Ok(expected_oid)
    }

    fn checkout_reviewed_remote(&self, reference: &str, object: Oid, current_branch: &str, current_oid: &str) -> Result<String, String> {
        let (remote, branch) = self.reviewed_remote_branch(reference)?;
        self.reviewed_graph_head(current_branch, current_oid, true)?;
        self.repo.find_commit(object).map_err(|_| "Reviewed remote tip is not a commit")?;
        if self.repo.find_branch(&branch, BranchType::Local).is_ok() {
            return Err("Local branch already exists; switch to it explicitly instead of overwriting it".into());
        }
        // Git checks all linked worktrees and refuses creation if the name
        // appears concurrently. Use the exact reviewed commit, not a moving ref.
        self.exact_graph_ref(reference, &object.to_string())?;
        git_in_dir(&self.root, &["checkout", "--no-overwrite-ignore", "--no-track", "-b", &branch, &object.to_string()])
            .map_err(|_| "Remote checkout refused; inspect Git status before retrying".to_owned())?;
        let upstream = format!("--set-upstream-to={reference}");
        if git_in_dir(&self.root, &["branch", &upstream, "--", &branch]).is_err() {
            return Err(format!("Checked out new local branch {branch} at the reviewed commit, but setting upstream failed; configure tracking manually"));
        }
        Ok(format!("Checked out {branch} at reviewed {remote}/{branch}; upstream configured"))
    }

    /// Current-branch Pull explicitly requests fresh upstream commits.
    /// Recheck the reviewed local identity, tracking mapping and clean
    /// working tree before merging the exact fetched commit.
    fn pull_reviewed_current_branch(&self, branch: &str, object: Oid) -> Result<String, String> {
        let expected = object.to_string();
        let head = self.reviewed_graph_head(branch, &expected, true)?;
        let tracking = self.current_tracking()?;
        let (_, remote, upstream) = &tracking;
        let reference = format!("refs/remotes/{remote}/{upstream}");
        if self.reviewed_remote_branch(&reference)? != (remote.clone(), upstream.clone()) {
            return Err("Upstream mapping changed; refresh and review again".into());
        }
        let refspec = format!("refs/heads/{upstream}:{reference}");
        git_in_dir(&self.root, &["fetch", "--no-tags", "--no-recurse-submodules", "--no-write-fetch-head", "--", remote, &refspec])
            .map_err(|_| "Fetch refused; current local branch has not been changed".to_owned())?;
        let target = self.repo.find_reference(&reference)
            .and_then(|reference| reference.peel_to_commit())
            .map_err(|_| "Fetched upstream commit unavailable; local branch unchanged")?.id();
        self.reviewed_graph_head(branch, &expected, true)?;
        if self.current_tracking()? != tracking
            || self.reviewed_remote_branch(&reference)? != (remote.clone(), upstream.clone()) {
            return Err("Current upstream changed during fetch; refresh and review again".into());
        }
        self.exact_graph_ref(&reference, &target.to_string())?;
        if head == target || self.repo.graph_descendant_of(head, target).map_err(|e| e.to_string())? {
            return Ok(format!("{branch} is already up to date with {remote}/{upstream}"));
        }
        if !self.repo.graph_descendant_of(target, head).map_err(|e| e.to_string())? {
            return Err("Upstream has diverged from current HEAD; merge or rebase explicitly".into());
        }
        git_in_dir(&self.root, &["merge", "--ff-only", "--no-edit", "--no-overwrite-ignore", "--", &target.to_string()])
            .map_err(|_| "Fast-forward refused; inspect Git status before retrying".to_owned())?;
        Ok(format!("Pulled {remote}/{upstream} into {branch} (fast-forward only)"))
    }

    fn pull_reviewed_remote(&self, reference: &str, object: Oid, current_branch: &str, current_oid: &str) -> Result<String, String> {
        let (remote, branch) = self.reviewed_remote_branch(reference)?;
        let head = self.reviewed_graph_head(current_branch, current_oid, true)?;
        self.repo.find_commit(object).map_err(|_| "Reviewed remote tip is not a commit")?;
        if head != object && !self.repo.graph_descendant_of(object, head).map_err(|e| e.to_string())? {
            return Err("Selected remote branch cannot fast-forward the reviewed HEAD; merge or rebase explicitly".into());
        }
        let refspec = format!("refs/heads/{branch}:{reference}");
        // Fetch without a force refspec. A moving remote is never merged
        // automatically, even if its new tip is also a fast-forward.
        git_in_dir(&self.root, &["fetch", "--no-tags", "--no-recurse-submodules", "--no-write-fetch-head", "--", &remote, &refspec])
            .map_err(|_| "Fetch refused; current local branch has not been changed".to_owned())?;
        self.exact_graph_ref(reference, &object.to_string())?;
        self.reviewed_graph_head(current_branch, current_oid, true)?;
        if head != object {
            git_in_dir(&self.root, &["merge", "--ff-only", "--no-edit", "--no-overwrite-ignore", "--", &object.to_string()])
                .map_err(|_| "Fast-forward refused; inspect Git status before retrying".to_owned())?;
        }
        Ok(format!("Pulled reviewed {remote}/{branch} into {current_branch} (fast-forward only)"))
    }

    fn delete_reviewed_remote(&self, reference: &str, object: Oid, current_branch: &str, current_oid: &str) -> Result<String, String> {
        let (remote, branch) = self.reviewed_remote_branch(reference)?;
        if matches!(branch.as_str(), "main" | "master" | "develop" | "development" | "trunk") {
            return Err("Protected remote branch cannot be deleted".into());
        }
        let head = self.reviewed_graph_head(current_branch, current_oid, false)?;
        if head != object && !self.repo.graph_descendant_of(head, object).map_err(|e| e.to_string())? {
            return Err("Remote branch has commits not merged into current HEAD; refusing deletion".into());
        }
        // Default-branch check must address the same unique endpoint as push.
        // URLs are not returned to the UI (they may contain credentials).
        let fetch_urls = git_in_dir(&self.root, &["remote", "get-url", "--all", &remote]).map_err(|_| "Cannot verify fetch destination")?;
        let push_urls = git_in_dir(&self.root, &["remote", "get-url", "--push", "--all", &remote]).map_err(|_| "Cannot verify push destination")?;
        if fetch_urls.lines().count() != 1 || fetch_urls.trim() != push_urls.trim() {
            return Err("Remote deletion requires one identical fetch/push endpoint".into());
        }
        let default = git_in_dir(&self.root, &["ls-remote", "--symref", "--", &remote, "HEAD"])
            .map_err(|_| "Cannot verify remote default branch; refusing deletion")?;
        let default_ref = default.lines().find_map(|line| line.strip_prefix("ref: ").and_then(|line| line.strip_suffix("\tHEAD")))
            .filter(|name| name.starts_with("refs/heads/"))
            .ok_or("Cannot verify remote default branch; refusing deletion")?;
        let target = format!("refs/heads/{branch}");
        if default_ref == target {
            return Err("Cannot delete the remote default branch".into());
        }
        let worktrees = crate::worktree_manager::WorktreeManager::discover(&self.root).map_err(|e| e.to_string())?.list().map_err(|e| e.to_string())?;
        for entry in worktrees {
            if let Some(local) = entry.branch {
                if self.repo.find_branch(&local, BranchType::Local).ok()
                    .and_then(|branch| branch.upstream().ok())
                    .is_some_and(|upstream| upstream.get().name().ok() == Some(reference)) {
                    return Err("A live worktree tracks this remote branch; refusing deletion".into());
                }
            }
        }
        self.reviewed_graph_head(current_branch, current_oid, false)?;
        self.exact_graph_ref(reference, &object.to_string())?;
        // This is an exact compare-and-delete lease, not a force update.
        // The server must still hold the full reviewed OID or reject deletion.
        let lease = format!("--force-with-lease={target}:{object}");
        let refspec = format!(":{target}");
        git_in_dir(&self.root, &["push", "--porcelain", "--no-follow-tags", "--no-mirror", &lease, "--", &remote, &refspec])
            .map_err(|_| "Remote deletion refused (remote tip changed or server denied deletion); refresh and review again".to_owned())?;
        // Git normally removes the corresponding tracking ref on successful
        // push. Do not remove a newer tracking ref installed by another fetch.
        if self.repo.find_reference(reference).ok().and_then(|r| r.target()) == Some(object) {
            let _ = git_in_dir(&self.root, &["update-ref", "-d", reference, &object.to_string()]);
        }
        Ok(format!("Deleted merged remote branch {remote}/{branch} at the reviewed tip; local branches unchanged"))
    }

    fn graph_commit_oid(&self, oid: &str) -> Result<Oid, String> {
        if oid.len() != 40 || !oid.bytes().all(|ch| ch.is_ascii_hexdigit()) {
            return Err("An exact full commit hash is required".into());
        }
        let oid = Oid::from_str(oid).map_err(|e| e.to_string())?;
        self.repo.find_commit(oid).map_err(|_| "Reviewed commit is no longer available")?;
        Ok(oid)
    }

    /// Additional guard for destructive Graph history rewrites: no known
    /// remote-tracking ref may contain a commit removed by this operation.
    fn guard_graph_rewrite_remotes(&self, reset: &GitSoftResetPreview) -> Result<(), String> {
        if reset.current_branch == "trunk" {
            return Err("History rewrite is disabled on protected branches".into());
        }
        let current = self.graph_commit_oid(&reset.current_oid)?;
        let base = self.graph_commit_oid(&reset.target_oid)?;
        let mut walk = self.repo.revwalk().map_err(|e| e.to_string())?;
        walk.push(current).map_err(|e| e.to_string())?;
        walk.hide(base).map_err(|e| e.to_string())?;
        let removed = walk.collect::<Result<Vec<_>, _>>().map_err(|e| e.to_string())?;
        if removed.len() != reset.removed_commits || removed.len() > 512 {
            return Err("Reviewed rewrite range changed or exceeds its limit".into());
        }
        for reference in self.repo.references_glob("refs/remotes/*").map_err(|e| e.to_string())? {
            let reference = reference.map_err(|e| e.to_string())?;
            let Some(tip) = reference.target() else { continue; };
            let tip = self.repo.find_commit(tip).map_err(|_| "Cannot verify remote-tracking history")?.id();
            for removed in &removed {
                if tip == *removed || self.repo.graph_descendant_of(tip, *removed).map_err(|e| e.to_string())? {
                    return Err("A known remote-tracking branch contains rewritten commits; refusing history rewrite".into());
                }
            }
        }
        Ok(())
    }

    pub fn preview_graph_commit_operation(&self, target: &str, operation: GitGraphCommitOperation) -> Result<GitGraphCommitPlan, String> {
        if self.repo.state() != git2::RepositoryState::Clean {
            return Err("Finish the active Git operation first".into());
        }
        self.require_clean_worktree().map_err(|_| "Commit operation requires a clean index and worktree, including untracked files".to_owned())?;
        let target_oid = self.graph_commit_oid(target)?;
        let commit = self.repo.find_commit(target_oid).map_err(|e| e.to_string())?;
        let head = self.repo.head().map_err(|_| "HEAD must name an existing commit")?;
        let current = head.peel_to_commit().map_err(|e| e.to_string())?.id();
        let head_ref = if head.is_branch() { Some(head.name().map_err(|e| e.to_string())?.to_owned()) } else { None };
        let subject = commit.summary().ok().flatten().unwrap_or("(no subject)").chars().take(150).collect();
        let mut plan = GitGraphCommitPlan {
            operation, head_ref, head_oid: current.to_string(), target_oid: target_oid.to_string(),
            target_subject: subject, reset_guard: None, replay: Vec::new(), replay_subjects: Vec::new(), commit_apply: None, merge_tree: None, fast_forward: false,
        };
        match operation {
            GitGraphCommitOperation::Checkout => {
                if current == target_oid && plan.head_ref.is_none() { return Err("Already detached at this commit".into()); }
                self.guard_graph_checkout_paths(current, target_oid)?;
            }
            GitGraphCommitOperation::HardReset | GitGraphCommitOperation::SoftReset | GitGraphCommitOperation::MixedReset => {
                let reset = self.preview_soft_reset(&target_oid.to_string())?;
                self.guard_graph_rewrite_remotes(&reset)?;
                if operation == GitGraphCommitOperation::HardReset { self.guard_graph_checkout_paths(current,target_oid)?; }
                plan.reset_guard = Some(reset);
            }
            GitGraphCommitOperation::Apply { kind, mainline } => {
                let apply = self.preview_commit_apply_with_mainline(&target_oid.to_string(),kind,mainline)?;
                let ours = self.repo.find_commit(current).and_then(|c|c.tree()).map_err(|e|e.to_string())?;
                let proposed = self.repo.find_tree(Oid::from_str(&apply.resulting_tree).map_err(|e|e.to_string())?).map_err(|e|e.to_string())?;
                self.guard_graph_checkout_trees(&ours,&proposed)?;
                self.repo.signature().map_err(|_| "Configure Git user.name and user.email before applying commits")?;
                plan.commit_apply = Some(apply);
            }
            GitGraphCommitOperation::Merge => {
                if plan.head_ref.is_none() { return Err("Merge requires a checked-out local branch".into()); }
                if current == target_oid || self.repo.graph_descendant_of(current,target_oid).map_err(|e|e.to_string())? {
                    return Err("Current branch already contains the selected commit".into());
                }
                let ours = self.repo.find_commit(current).map_err(|e|e.to_string())?.tree().map_err(|e|e.to_string())?;
                let theirs = commit.tree().map_err(|e|e.to_string())?;
                plan.fast_forward = self.repo.graph_descendant_of(target_oid,current).map_err(|e|e.to_string())?;
                let tree = if plan.fast_forward {
                    theirs
                } else {
                    // Compute a virtual merge base including criss-cross
                    // ancestry using libgit2's merge_commits implementation.
                    self.repo.merge_base(current,target_oid).map_err(|_| "No common ancestor for merge")?;
                    let ours_commit = self.repo.find_commit(current).map_err(|e|e.to_string())?;
                    let mut index = self.repo.merge_commits(&ours_commit,&commit,None).map_err(|e|e.to_string())?;
                    if index.has_conflicts() { return Err("Merge conflicts; no refs, index or worktree files changed. Use explicit conflict resolution in Source Control.".into()); }
                    self.repo.signature().map_err(|_| "Configure Git user.name and user.email before merge")?;
                    self.repo.find_tree(index.write_tree_to(&self.repo).map_err(|e|e.to_string())?).map_err(|e|e.to_string())?
                };
                self.guard_graph_checkout_trees(&ours,&tree)?;
                plan.merge_tree = Some(tree.id().to_string());
            }
            GitGraphCommitOperation::Drop | GitGraphCommitOperation::Rebase => {
                let rebase = operation == GitGraphCommitOperation::Rebase;
                let (base, stop) = if rebase {
                    let base = self.repo.merge_base(current,target_oid).map_err(|_| "Rebase requires a common ancestor")?;
                    if base == target_oid { return Err("Current branch already contains the target; Rebase is unnecessary".into()); }
                    if base == current { return Err("Target already contains HEAD; use fast-forward Merge instead".into()); }
                    (base,base)
                } else {
                    if commit.parent_count() != 1 {
                        return Err("Drop requires a non-root, non-merge commit on a linear branch".into());
                    }
                    (commit.parent_id(0).map_err(|e|e.to_string())?,target_oid)
                };
                let reset = self.preview_soft_reset(&base.to_string())?;
                self.guard_graph_rewrite_remotes(&reset)?;
                // Follow exact first-parent chain; a merge or unreachable
                // selected commit must never be silently linearized.
                let mut cursor = current;
                while cursor != stop {
                    let next = self.repo.find_commit(cursor).map_err(|e| e.to_string())?;
                    if next.parent_count() != 1 || plan.replay.len() >= 64 {
                        return Err("History replay only supports at most 64 linear commits".into());
                    }
                    // Do not silently strip commit signatures or encoding.
                    let header = next.raw_header_bytes();
                    if header.split(|byte| *byte == b'\n').any(|line| line.starts_with(b"gpgsig ") || line.starts_with(b"gpgsig-sha256 ") || line.starts_with(b"encoding ")) {
                        return Err("Signed or explicitly encoded commits require an external Git client".into());
                    }
                    next.message().map_err(|_| "Cannot safely replay a non-Unicode commit message")?;
                    plan.replay.push(cursor.to_string());
                    plan.replay_subjects.push(next.summary().ok().flatten().unwrap_or("(no subject)").chars().take(110).collect());
                    cursor = next.parent_id(0).map_err(|e| e.to_string())?;
                }
                plan.replay.reverse();
                plan.replay_subjects.reverse();
                if !plan.replay.is_empty() { self.repo.signature().map_err(|_| "Configure Git user.name and user.email before history replay")?; }
                plan.reset_guard = Some(reset);
            }
        }
        Ok(plan)
    }

    /// Guard ignored filesystem objects that ordinary Git status omits.
    /// Refuse changed submodules and path-type collisions rather than
    /// allowing checkout/reset to overwrite an ignored directory or file.
    fn guard_graph_checkout_paths(&self, current: Oid, target: Oid) -> Result<(), String> {
        let old = self.repo.find_commit(current).and_then(|c| c.tree()).map_err(|e| e.to_string())?;
        let new = self.repo.find_commit(target).and_then(|c| c.tree()).map_err(|e| e.to_string())?;
        self.guard_graph_checkout_trees(&old,&new)
    }

    fn guard_graph_checkout_trees(&self, old: &git2::Tree<'_>, new: &git2::Tree<'_>) -> Result<(), String> {
        let diff = self.repo.diff_tree_to_tree(Some(old), Some(new), None).map_err(|e| e.to_string())?;
        for delta in diff.deltas() {
            if delta.old_file().mode() == git2::FileMode::Commit || delta.new_file().mode() == git2::FileMode::Commit {
                return Err("Changed submodules require an external Git client".into());
            }
            if delta.status() == Delta::Deleted { continue; }
            let Some(path) = delta.new_file().path() else { return Err("Cannot validate checkout path".into()); };
            if !path.components().all(|part| matches!(part, Component::Normal(_))) {
                return Err("Unsafe checkout path".into());
            }
            let disk = self.root.join(path);
            match fs::symlink_metadata(&disk) {
                Ok(meta) if old.get_path(path).is_err() || meta.is_dir() => return Err(format!("Checkout would replace an existing untracked/ignored path: {}", path.display())),
                Ok(_) => {}
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                Err(error) => return Err(format!("Cannot verify checkout path: {error}")),
            }
            for parent in path.ancestors().skip(1).filter(|path| !path.as_os_str().is_empty()) {
                match fs::symlink_metadata(self.root.join(parent)) {
                    Ok(meta) if !meta.is_dir() || meta.file_type().is_symlink() => return Err("Checkout path has a file or symlink parent".into()),
                    Ok(_) => {}
                    Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                    Err(error) => return Err(format!("Cannot verify checkout parent: {error}")),
                }
            }
        }
        Ok(())
    }

    fn graph_recovery_ref(&self, operation: &str, previous: Oid) -> Result<String, String> {
        let backup = format!("refs/alera/native-{operation}-backup/{previous}");
        match self.repo.find_reference(&backup) {
            Ok(reference) if reference.target() == Some(previous) => {}
            Ok(_) => return Err("Recovery ref already points to a different object".into()),
            Err(error) if error.code() == git2::ErrorCode::NotFound => {
                self.repo.reference(&backup, previous, false, "Alera reviewed Graph operation").map_err(|e| format!("Cannot create recovery ref: {e}"))?;
            }
            Err(error) => return Err(format!("Cannot verify recovery ref: {error}")),
        }
        Ok(backup)
    }

    pub fn apply_graph_commit_operation(&self, plan: &GitGraphCommitPlan) -> Result<String, String> {
        self.apply_graph_commit_review(plan, &GitGraphArchiveSource { commit_oid: plan.target_oid.clone(), reference: None })
    }

    pub fn apply_graph_commit_review(&self, plan: &GitGraphCommitPlan, source: &GitGraphArchiveSource) -> Result<String,String> {
        if plan.target_oid != source.commit_oid { return Err("Reviewed commit does not match its source".into()); }
        self.validate_graph_source(source)?;
        let fresh = self.preview_graph_commit_operation(&plan.target_oid, plan.operation)?;
        if &fresh != plan { return Err("Commit operation preview is stale; review again".into()); }
        let previous = self.graph_commit_oid(&plan.head_oid)?;
        let selected = self.graph_commit_oid(&plan.target_oid)?;
        if plan.operation == GitGraphCommitOperation::Checkout {
            let backup = self.graph_recovery_ref("checkout", previous)?;
            git_in_dir(&self.root, &["checkout", "--detach", "--no-overwrite-ignore", &plan.target_oid])
                .map_err(|e| format!("Checkout refused: {e}; original HEAD retained at {backup}"))?;
            let index_tree = self.repo.index().and_then(|mut index| { index.read(true)?; index.write_tree() }).map_err(|e| e.to_string())?;
            let expected_tree = self.repo.find_commit(selected).map_err(|e| e.to_string())?.tree_id();
            if !self.repo.head_detached().map_err(|e| e.to_string())? || self.repo.head().map_err(|e| e.to_string())?.target() != Some(selected) || index_tree != expected_tree {
                return Err(format!("Unexpected checkout state; inspect Git status. Backup: {backup}"));
            }
            return Ok(format!("Checked out {} (detached HEAD); original tip retained at {backup}", &plan.target_oid[..8]));
        }
        if plan.operation == GitGraphCommitOperation::Merge {
            return self.apply_graph_merge(plan,source,previous,selected);
        }
        if let Some(apply) = &plan.commit_apply {
            self.validate_graph_source(source)?;
            self.graph_recovery_ref("commit-apply",previous)?;
            return self.apply_commit_preview(apply);
        }
        let reset = plan.reset_guard.as_ref().ok_or("Missing reviewed reset guard")?;
        if matches!(plan.operation,GitGraphCommitOperation::SoftReset | GitGraphCommitOperation::MixedReset) {
            self.validate_graph_source(source)?;
            let backup = self.graph_recovery_ref(if plan.operation == GitGraphCommitOperation::SoftReset {"soft-reset"} else {"mixed-reset"},previous)?;
            let result = if plan.operation == GitGraphCommitOperation::SoftReset { self.apply_soft_reset(reset) } else { self.apply_mixed_reset(reset) };
            return result.map(|message|format!("{message}; recovery: {backup}"));
        }
        let final_oid = if plan.operation == GitGraphCommitOperation::HardReset {
            selected
        } else {
            // Replay into an in-memory index and unreferenced Git objects.
            // A conflict never touches HEAD, the real index or working files.
            let base = if plan.operation == GitGraphCommitOperation::Rebase { selected } else { self.graph_commit_oid(&reset.target_oid)? };
            let mut onto = self.repo.find_commit(base).map_err(|e| e.to_string())?;
            if !plan.replay.is_empty() {
                let committer = self.repo.signature().map_err(|e| e.to_string())?;
                for oid in &plan.replay {
                    let original = self.repo.find_commit(self.graph_commit_oid(oid)?).map_err(|e| e.to_string())?;
                    let mut index = self.repo.cherrypick_commit(&original, &onto, 0, None).map_err(|e| format!("{} replay refused: {e}",plan.operation.label()))?;
                    if index.has_conflicts() { return Err(format!("{} conflicts while replaying {}; no refs or files changed", plan.operation.label(), &oid[..8])); }
                    let tree = self.repo.find_tree(index.write_tree_to(&self.repo).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
                    let author = original.author();
                    let message = original.message().map_err(|e| e.to_string())?;
                    let id = self.repo.commit(None, &author, &committer, message, &tree, &[&onto]).map_err(|e| e.to_string())?;
                    onto = self.repo.find_commit(id).map_err(|e| e.to_string())?;
                }
            }
            onto.id()
        };
        self.guard_graph_checkout_paths(previous, final_oid)?;
        if self.preview_graph_commit_operation(&plan.target_oid, plan.operation)? != *plan {
            return Err("HEAD or rewrite range changed while preparing; no branch moved".into());
        }
        self.validate_graph_source(source)?;
        let backup = self.graph_recovery_ref(match plan.operation { GitGraphCommitOperation::HardReset => "hard-reset", GitGraphCommitOperation::Rebase => "rebase", _ => "drop" }, previous)?;
        // --keep yields the same tracked tree/index/HEAD as hard reset on
        // the required clean worktree, but refuses concurrent dirty paths.
        // Never run reset --hard or recursively reset submodules.
        git_in_dir(&self.root, &["reset", "--keep", "--no-recurse-submodules", &final_oid.to_string()])
            .map_err(|e| format!("{} refused: {e}. Inspect Git status; original tip {backup}", plan.operation.label()))?;
        let head = self.repo.head().map_err(|e| format!("Cannot verify rewritten HEAD: {e}; backup {backup}"))?;
        // The system Git process updates the on-disk index. Refresh libgit2's cached handle before verification.
        let index_tree = self.repo.index().and_then(|mut index| { index.read(true)?; index.write_tree() }).map_err(|e| e.to_string())?;
        let expected_tree = self.repo.find_commit(final_oid).map_err(|e| e.to_string())?.tree_id();
        if head.name().ok() != plan.head_ref.as_deref() || head.target() != Some(final_oid) || index_tree != expected_tree {
            return Err(format!("Unexpected rewrite state; inspect Git status. Backup: {backup}"));
        }
        Ok(format!("{} completed on {} at {}; {} later commits replayed. Recovery: {backup}", plan.operation.label(), reset.current_branch, &final_oid.to_string()[..8], plan.replay.len()))
    }

    fn apply_graph_merge(&self, plan: &GitGraphCommitPlan, source: &GitGraphArchiveSource, previous: Oid, selected: Oid) -> Result<String,String> {
        let branch = plan.head_ref.as_deref().and_then(|name|name.strip_prefix("refs/heads/")).ok_or("Expected local branch")?;
        let tree = self.repo.find_tree(Oid::from_str(plan.merge_tree.as_deref().ok_or("Missing reviewed merge tree")?).map_err(|e|e.to_string())?).map_err(|e|e.to_string())?;
        let final_oid = if plan.fast_forward { selected } else {
            let ours = self.repo.find_commit(previous).map_err(|e|e.to_string())?;
            let theirs = self.repo.find_commit(selected).map_err(|e|e.to_string())?;
            let signature = self.repo.signature().map_err(|e|e.to_string())?;
            self.repo.commit(None,&signature,&signature,&format!("Merge commit {} into {branch}", &plan.target_oid[..8]),&tree,&[&ours,&theirs]).map_err(|e|e.to_string())?
        };
        if self.preview_graph_commit_operation(&plan.target_oid,plan.operation)? != *plan {
            return Err("Merge review changed; no refs or files modified".into());
        }
        self.guard_graph_checkout_paths(previous,final_oid)?;
        self.validate_graph_source(source)?;
        let backup = self.graph_recovery_ref("merge",previous)?;
        // The exact result is a descendant of HEAD. A reviewed two-parent
        // merge is calculated without touching the real index beforehand.
        git_in_dir(&self.root,&["merge","--ff-only","--no-edit","--no-overwrite-ignore","--",&final_oid.to_string()])
            .map_err(|e|format!("Merge refused: {e}; original tip retained at {backup}"))?;
        let head = self.repo.head().map_err(|e|e.to_string())?;
        let index_tree = self.repo.index().and_then(|mut index| {index.read(true)?;index.write_tree()}).map_err(|e|e.to_string())?;
        if head.name().ok() != plan.head_ref.as_deref() || head.target() != Some(final_oid) || index_tree != tree.id() {
            return Err(format!("Unexpected merge result; original tip retained at {backup}"));
        }
        Ok(format!("Merged {} into {branch} ({}) at {}; recovery: {backup}",&plan.target_oid[..8],if plan.fast_forward {"fast-forward"} else {"two-parent merge"},&final_oid.to_string()[..8]))
    }

    /// Resolve a captured exact ref (including the raw annotated tag object)
    /// and its immutable commit, never a user-typed revision expression.
    /// Resolve only a literal local ref, never a user-typed revspec.
    pub fn graph_local_branch_source(&self, name: &str) -> Result<GitGraphArchiveSource,String> {
        let reference = format!("refs/heads/{name}");
        if !valid_branch(name) || name.starts_with('-') || name == "HEAD" || !git2::Reference::is_valid_name(&reference) {
            return Err("Select an exact local branch".into());
        }
        let found = self.repo.find_reference(&reference).map_err(|_|"Selected local branch is missing")?;
        let oid = found.target().ok_or("Symbolic branch aliases are not supported")?;
        let source = GitGraphArchiveSource {commit_oid:oid.to_string(),reference:Some((reference,oid.to_string()))};
        self.validate_graph_source(&source)?;
        Ok(source)
    }

    pub fn validate_graph_source(&self, source: &GitGraphArchiveSource) -> Result<Oid,String> {
        let oid = self.graph_commit_oid(&source.commit_oid)?;
        if let Some((reference, expected)) = &source.reference {
            self.exact_graph_ref(reference, expected)?;
            let actual = self.repo.find_reference(reference).and_then(|r| r.peel_to_commit()).map_err(|e| e.to_string())?;
            if actual.id() != oid { return Err("Git reference changed since review".into()); }
        }
        Ok(oid)
    }

    pub fn apply_graph_named_operation(&self, source: &GitGraphArchiveSource, operation: &GitGraphNamedOperation, name: &str) -> Result<String,String> {
        let oid = self.validate_graph_source(source)?;
        if !operation.valid_name(name) { return Err("Invalid Git reference name".into()); }
        match operation {
            GitGraphNamedOperation::Rename { owned } => {
                let (reference,expected) = source.reference.as_ref().ok_or("Rename requires a reviewed local branch")?;
                let old = reference.strip_prefix("refs/heads/").ok_or("Rename requires an exact local branch")?;
                self.exact_graph_ref(reference,expected)?;
                if *owned { self.rename_owned_branch(old,name) } else { self.rename_inactive_branch(old,name) }
            }
            GitGraphNamedOperation::Branch => self.create_ref_at_commit(GitCommitRefKind::LocalBranch,&oid.to_string(),name),
            GitGraphNamedOperation::LightweightTag => self.create_ref_at_commit(GitCommitRefKind::LightweightTag,&oid.to_string(),name),
            GitGraphNamedOperation::AnnotatedTag { message } => {
                if message.trim().is_empty() || message.len() > 4096 || message.contains('\0') { return Err("Enter a nonempty annotation (at most 4096 bytes)".into()); }
                let commit = self.repo.find_commit(oid).map_err(|e|e.to_string())?;
                let signature = self.repo.signature().map_err(|_| "Configure Git user.name and user.email before creating an annotated tag")?;
                self.repo.tag(name,commit.as_object(),&signature,message,false).map_err(|e|format!("Cannot create annotated tag: {e}"))?;
                Ok(format!("Created annotated tag {name} at {} without checkout",&oid.to_string()[..8]))
            }
            GitGraphNamedOperation::Worktree => {
                let manager = crate::worktree_manager::WorktreeManager::discover(&self.root).map_err(|e|e.to_string())?;
                let created = manager.create_at_commit(name,&oid.to_string()).map_err(|e|e.to_string())?;
                Ok(format!("Created Worktree {} at {}; select it in Projects",created.display(),&oid.to_string()[..8]))
            }
        }
    }

    /// Snapshot the exact HEAD/index and selected tracked file bytes, with
    /// no worktree or ref writes. Git objects created by write_tree are safe.
    pub fn preview_graph_working(&self, operation: GitGraphWorkingOperation) -> Result<GitGraphWorkingPlan,String> {
        use git2::Status;
        use std::io::Read;
        if self.repo.state()!=git2::RepositoryState::Clean {return Err("Finish the current Git operation first".into());}
        let head=self.repo.head().map_err(|_|"Working-tree actions require an existing local HEAD")?;
        if !head.is_branch() {return Err("Check out a local branch before using Graph working-tree actions".into());}
        let current=head.peel_to_commit().map_err(|e|e.to_string())?;
        let head_ref=head.name().map_err(|e|e.to_string())?.to_owned();
        let mut index=self.repo.index().map_err(|e|e.to_string())?;
        index.read(true).map_err(|e|e.to_string())?;
        if index.has_conflicts() {return Err("Resolve index conflicts first".into());}
        let index_oid=index.write_tree().map_err(|e|e.to_string())?;
        let base=current.tree().map_err(|e|e.to_string())?;
        let mut files=Vec::new();
        if operation==GitGraphWorkingOperation::Commit {
            let staged=self.repo.find_tree(index_oid).map_err(|e|e.to_string())?;
            let diff=self.repo.diff_tree_to_tree(Some(&base),Some(&staged),None).map_err(|e|e.to_string())?;
            for delta in diff.deltas() {
                let path=delta.new_file().path().or_else(||delta.old_file().path()).ok_or("Cannot review staged path")?;
                if path.to_str().is_none() || !path.components().all(|part|matches!(part,Component::Normal(_))) {return Err("Unsupported staged path".into());}
                files.push(GitGraphWorkingFile{path:path.to_owned(),status:0,disk_blob:None});
                if files.len()>120 {return Err("Graph review limited to 120 staged files; use Source Control".into());}
            }
        } else {
            let mut options=StatusOptions::new();
            options.include_untracked(false).include_ignored(false);
            let statuses=self.repo.statuses(Some(&mut options)).map_err(|e|e.to_string())?;
            let mut total=0u64;
            for entry in statuses.iter() {
                let status=entry.status();
                if status.is_empty() || status==Status::WT_NEW || status==Status::IGNORED {continue;}
                if operation==GitGraphWorkingOperation::DiscardUnstaged && !status.intersects(Status::WT_MODIFIED|Status::WT_DELETED|Status::WT_RENAMED|Status::WT_TYPECHANGE) {continue;}
                if status.intersects(Status::CONFLICTED|Status::WT_NEW|Status::WT_RENAMED|Status::WT_TYPECHANGE|Status::INDEX_RENAMED|Status::INDEX_TYPECHANGE) {
                    return Err("Unsupported tracked change; inspect the individual file in Source Control".into());
                }
                let path=PathBuf::from(entry.path().map_err(|_|"Non-Unicode Git path")?);
                let path=self.relative(&path,true)?;
                let mode=index.get_path(&path,0).map(|item|item.mode).or_else(||base.get_path(&path).ok().map(|item|item.filemode() as u32));
                if !matches!(mode,Some(0o100644|0o100755)) {return Err("Only regular tracked files can be stashed or discarded here".into());}
                if operation==GitGraphWorkingOperation::DiscardUnstaged && index.get_path(&path,0).is_none() {return Err("Discard requires a regular file in the index".into());}
                let full=self.root.join(&path);
                let disk_blob=match fs::symlink_metadata(&full) {
                    Ok(meta) if meta.file_type().is_file()=>{
                        let remaining=MAX_TRASH_BYTES.saturating_sub(total);
                        if meta.len()>remaining {return Err("Graph working-tree review limited to 32 MiB; use Source Control".into());}
                        let mut bytes=Vec::new();
                        fs::File::open(&full).map_err(|e|e.to_string())?.take(remaining+1).read_to_end(&mut bytes).map_err(|e|e.to_string())?;
                        if bytes.len() as u64!=meta.len() || bytes.len() as u64>remaining {return Err("File changed while preparing review".into());}
                        total+=bytes.len() as u64;
                        Some(Oid::hash_object(git2::ObjectType::Blob,&bytes).map_err(|e|e.to_string())?.to_string())
                    }
                    Ok(_)=>return Err("Non-regular tracked file cannot be reviewed".into()),
                    Err(e) if e.kind()==std::io::ErrorKind::NotFound=>None,
                    Err(e)=>return Err(e.to_string()),
                };
                files.push(GitGraphWorkingFile{path,status:status.bits() as u32,disk_blob});
                if files.len()>120 {return Err("Graph working-tree review limited to 120 files; use Source Control".into());}
            }
        }
        files.sort_by(|a,b|a.path.cmp(&b.path));
        if files.is_empty(){return Err(match operation{GitGraphWorkingOperation::Commit=>"No staged changes; stage files in Source Control first",GitGraphWorkingOperation::Stash=>"No tracked changes to stash",GitGraphWorkingOperation::DiscardUnstaged=>"No tracked unstaged changes to discard"}.into());}
        if operation!=GitGraphWorkingOperation::DiscardUnstaged {self.repo.signature().map_err(|_|"Configure Git user.name and user.email first")?;}
        Ok(GitGraphWorkingPlan{operation,head_ref,head_oid:current.id().to_string(),index_tree:index_oid.to_string(),files})
    }

    pub fn apply_graph_working(&mut self, plan: &GitGraphWorkingPlan, message: &str) -> Result<String,String> {
        if self.preview_graph_working(plan.operation)?!=*plan {return Err("Working-tree review is stale; inspect and confirm again".into());}
        match plan.operation {
            GitGraphWorkingOperation::Stash=>self.stash_tracked_changes(),
            GitGraphWorkingOperation::DiscardUnstaged=>{
                let paths=plan.files.iter().map(|file|file.path.clone()).collect::<Vec<_>>();
                self.discard_unstaged_tracked(&paths).map(|count|format!("Restored {count} reviewed unstaged tracked file(s); index and untracked files kept"))
            }
            GitGraphWorkingOperation::Commit=>{
                let message=message.trim();
                if message.is_empty() || message.len()>4096 || message.contains('\0'){return Err("Enter a nonempty commit message (up to 4096 bytes)".into());}
                let previous=self.graph_commit_oid(&plan.head_oid)?;
                let parent=self.repo.find_commit(previous).map_err(|e|e.to_string())?;
                let tree=self.repo.find_tree(Oid::from_str(&plan.index_tree).map_err(|e|e.to_string())?).map_err(|e|e.to_string())?;
                let signature=self.repo.signature().map_err(|e|e.to_string())?;
                let oid=self.repo.commit(None,&signature,&signature,message,&tree,&[&parent]).map_err(|e|e.to_string())?;
                if self.preview_graph_working(plan.operation)?!=*plan {return Err("Staged review changed; no ref moved".into());}
                git_in_dir(&self.root,&["update-ref","-m","Alera reviewed Graph commit",&plan.head_ref,&oid.to_string(),&plan.head_oid]).map_err(|_|"Reviewed branch changed or ref is locked; no commit ref moved".to_owned())?;
                Ok(format!("Committed {} reviewed staged files as {}",plan.files.len(),&oid.to_string()[..8]))
            }
        }
    }

    pub fn create_graph_archive(&self, source: &GitGraphArchiveSource, output: &Path) -> Result<String, String> {
        let oid = self.validate_graph_source(source)?;
        let format = match output.extension().and_then(|ext| ext.to_str()).map(str::to_ascii_lowercase).as_deref() {
            Some("zip") => alera_core::git::GitArchiveFormat::Zip,
            Some("tar") => alera_core::git::GitArchiveFormat::Tar,
            _ => return Err("Choose a .zip or .tar archive filename".into()),
        };
        let directory = dunce::canonicalize(output.parent().ok_or("Choose an archive destination")?).map_err(|e| e.to_string())?;
        let filename = output.file_name().ok_or("Choose an archive filename")?;
        let destination = directory.join(filename);
        // Do not let a Save dialog write into any Git administrative
        // directory, even when using a separate worktree's common gitdir.
        if directory.ancestors().any(|p| p.file_name().is_some_and(|n| n.to_string_lossy().eq_ignore_ascii_case(".git")))
            || Repository::open_bare(&directory).is_ok()
            || directory.starts_with(self.repo.path())
            || directory.starts_with(self.repo.commondir()) {
            return Err("Archive cannot be saved inside Git metadata".into());
        }
        match fs::symlink_metadata(&destination) {
            Ok(_) => return Err("Destination already exists; choose another filename".into()),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(format!("Cannot validate archive destination: {error}")),
        }
        // Build in a unique sibling directory. Publish using a same-volume
        // hard link, which fails atomically if another file appeared.
        let staging = directory.join(format!(".alera-archive-{}", uuid::Uuid::new_v4()));
        fs::create_dir(&staging).map_err(|e| format!("Cannot create archive staging directory: {e}"))?;
        let temporary = staging.join("archive.tmp");
        let result = (|| {
            let root = self.root.to_str().ok_or("Archive requires a Unicode repository path")?;
            let temp = temporary.to_str().ok_or("Archive requires a Unicode destination")?;
            alera_core::git::create_archive(root, &oid.to_string(), temp, format).map_err(|e| format!("Archive failed: {e}"))?;
            let file = fs::OpenOptions::new().read(true).write(true).open(&temporary).map_err(|e| e.to_string())?;
            if file.metadata().map_err(|e| e.to_string())?.len() == 0 { return Err("Git produced an empty archive".into()); }
            file.sync_all().map_err(|e| e.to_string())?;
            drop(file);
            fs::hard_link(&temporary, &destination).map_err(|e| format!("Cannot publish archive without overwriting: {e}"))?;
            Ok(format!("Created archive {} from commit {}", destination.display(), &source.commit_oid[..8]))
        })();
        let _ = fs::remove_file(&temporary);
        let _ = fs::remove_dir(&staging);
        result
    }

    fn conflicting_merge_index(&self, source: &str) -> Result<(String, Oid, Oid, Index), String> {
        if !valid_branch(source) {
            return Err("Enter a valid local source branch".into());
        }
        self.require_clean_worktree()?;
        let head = self.repo.head().map_err(|error| error.to_string())?;
        if !head.is_branch() {
            return Err("Conflict resolution requires a checked-out local branch".into());
        }
        let current_name = head
            .shorthand()
            .map_err(|error| error.to_string())?
            .to_owned();
        let ours = head.peel_to_commit().map_err(|error| error.to_string())?;
        let theirs = self
            .repo
            .find_branch(source, BranchType::Local)
            .map_err(|error| error.to_string())?
            .get()
            .peel_to_commit()
            .map_err(|error| error.to_string())?;
        if ours.id() == theirs.id()
            || self
                .repo
                .graph_descendant_of(ours.id(), theirs.id())
                .map_err(|error| error.to_string())?
            || self
                .repo
                .graph_descendant_of(theirs.id(), ours.id())
                .map_err(|error| error.to_string())?
        {
            return Err("Branches are not diverged; use the regular Merge action".into());
        }
        let ancestor_id = self
            .repo
            .merge_base(ours.id(), theirs.id())
            .map_err(|_| "Merge refused: branches have no common ancestor".to_string())?;
        let ancestor = self
            .repo
            .find_commit(ancestor_id)
            .and_then(|commit| commit.tree())
            .map_err(|error| error.to_string())?;
        let ours_tree = ours.tree().map_err(|error| error.to_string())?;
        let theirs_tree = theirs.tree().map_err(|error| error.to_string())?;
        let index = self
            .repo
            .merge_trees(&ancestor, &ours_tree, &theirs_tree, None)
            .map_err(|error| error.to_string())?;
        if !index.has_conflicts() {
            return Err("Merge has no unresolved conflicts; use regular Merge".into());
        }
        Ok((current_name, ours.id(), theirs.id(), index))
    }

    fn conflict_stage_text(&self, stage: &git2::IndexEntry) -> Result<String, String> {
        if !matches!(stage.mode, 0o100644 | 0o100755) {
            return Err(
                "Symlink, submodule and non-regular merge conflicts require a dedicated merge tool"
                    .into(),
            );
        }
        let blob = self
            .repo
            .find_blob(stage.id)
            .map_err(|error| error.to_string())?;
        let bytes = blob.content();
        if bytes.len() > MAX_MERGE_CONFLICT_TEXT_BYTES || bytes.contains(&0) {
            return Err("Binary or large merge conflicts require a dedicated merge tool".into());
        }
        std::str::from_utf8(bytes)
            .map(ToString::to_string)
            .map_err(|_| "Non-UTF-8 merge conflicts require a dedicated merge tool".into())
    }

    /// No checkout, index writes, refs or file mutations. A per-file plan
    /// includes *complete* UTF-8 sides (bounded to 64 KiB per stage) so a
    /// user can compare them before selecting whole-file Ours or Theirs.
    pub fn preview_merge_conflicts(&self, source: &str) -> Result<GitConflictPlan, String> {
        let (current_branch, current_oid, source_oid, index) =
            self.conflicting_merge_index(source)?;
        let mut conflicts = Vec::new();
        for item in index.conflicts().map_err(|error| error.to_string())? {
            if conflicts.len() >= MAX_MERGE_CONFLICT_FILES {
                return Err("Too many merge conflict files for Native preview".into());
            }
            let item = item.map_err(|error| error.to_string())?;
            let (Some(ours), Some(theirs)) = (item.our, item.their) else {
                return Err(
                    "Delete/modify or add/delete conflicts require a dedicated merge tool".into(),
                );
            };
            if ours.path != theirs.path
                || item
                    .ancestor
                    .as_ref()
                    .is_some_and(|entry| entry.path != ours.path)
            {
                return Err("Rename/path merge conflicts require a dedicated merge tool".into());
            }
            let path = String::from_utf8(ours.path.clone())
                .map_err(|_| "Non-UTF-8 Git conflict paths are not supported".to_string())?;
            self.relative(Path::new(&path), true)?;
            let ancestor_preview = item
                .ancestor
                .as_ref()
                .map(|stage| self.conflict_stage_text(stage))
                .transpose()?;
            conflicts.push(GitConflictFile {
                path,
                ancestor_preview,
                ours_preview: self.conflict_stage_text(&ours)?,
                theirs_preview: self.conflict_stage_text(&theirs)?,
            });
        }
        conflicts.sort_by(|a, b| a.path.cmp(&b.path));
        if conflicts.is_empty() {
            return Err("No supported conflicts found".into());
        }
        Ok(GitConflictPlan {
            current_branch,
            source_branch: source.to_string(),
            current_oid: current_oid.to_string(),
            source_oid: source_oid.to_string(),
            conflicts,
        })
    }

    /// Apply only an exact, still-current preview. Every conflicting path
    /// must have one explicit choice, and all nonconflicting merge changes
    /// remain generated by Git's own three-way merge. This never produces
    /// conflict markers or mutates the user's files before checkout preflight.
    pub fn merge_with_conflict_choices(
        &self,
        preview: &GitConflictPlan,
        choices: &[(String, GitConflictChoice)],
    ) -> Result<String, String> {
        let fresh = self.preview_merge_conflicts(&preview.source_branch)?;
        if &fresh != preview {
            return Err(
                "Merge preview is stale; refresh the conflict list before continuing".into(),
            );
        }
        if choices.len() != preview.conflicts.len() {
            return Err("Choose exactly one side for every conflicting file".into());
        }
        let mut selection = HashMap::new();
        for (path, choice) in choices {
            if !preview.conflicts.iter().any(|file| file.path == *path)
                || selection.insert(path.as_str(), *choice).is_some()
            {
                return Err("Conflict choices contain unknown or duplicate file paths".into());
            }
        }
        let (branch, current_oid, source_oid, mut index) =
            self.conflicting_merge_index(&preview.source_branch)?;
        if branch != preview.current_branch
            || current_oid.to_string() != preview.current_oid
            || source_oid.to_string() != preview.source_oid
        {
            return Err("Merge refs changed after preview; refresh before continuing".into());
        }
        let mut entries = Vec::new();
        for item in index.conflicts().map_err(|error| error.to_string())? {
            let item = item.map_err(|error| error.to_string())?;
            let (Some(ours), Some(theirs)) = (item.our, item.their) else {
                return Err("Conflict type changed after preview".into());
            };
            let path = String::from_utf8(ours.path.clone())
                .map_err(|_| "Invalid Git conflict file name".to_string())?;
            let side = *selection
                .get(path.as_str())
                .ok_or("Missing Git conflict resolution choice")?;
            let mut chosen = match side {
                GitConflictChoice::Ours => ours,
                GitConflictChoice::Theirs => theirs,
            };
            // Git stages live in bits 12-13 of IndexEntry.flags; a resolved
            // stage-zero entry must not retain those conflict stage bits.
            chosen.flags &= !0x3000;
            entries.push((path, chosen));
        }
        for (path, entry) in entries {
            index
                .conflict_remove(Path::new(&path))
                .map_err(|error| error.to_string())?;
            index.add(&entry).map_err(|error| error.to_string())?;
        }
        if index.has_conflicts() {
            return Err("Refusing to commit: Git index still contains unresolved conflicts".into());
        }
        let tree_oid = index
            .write_tree_to(&self.repo)
            .map_err(|error| error.to_string())?;
        let merged_tree = self
            .repo
            .find_tree(tree_oid)
            .map_err(|error| error.to_string())?;
        let signature = self
            .repo
            .signature()
            .map_err(|_| "Configure Git user.name/user.email before merging".to_string())?;
        let ours = self
            .repo
            .find_commit(current_oid)
            .map_err(|error| error.to_string())?;
        let theirs = self
            .repo
            .find_commit(source_oid)
            .map_err(|error| error.to_string())?;
        let mut preflight = CheckoutBuilder::new();
        preflight.safe().dry_run();
        self.repo
            .checkout_tree(merged_tree.as_object(), Some(&mut preflight))
            .map_err(|error| format!("Merge checkout preflight refused: {error}"))?;
        self.require_clean_worktree()?;
        if self
            .repo
            .head()
            .map_err(|error| error.to_string())?
            .peel_to_commit()
            .map_err(|error| error.to_string())?
            .id()
            != current_oid
        {
            return Err("Local branch advanced during merge; no files were written".into());
        }
        let mut checkout = CheckoutBuilder::new();
        checkout.safe().recreate_missing(false);
        self.repo
            .checkout_tree(merged_tree.as_object(), Some(&mut checkout))
            .map_err(|error| format!("Merge checkout refused; branch ref unchanged: {error}"))?;
        let mut worktree_index = self.repo.index().map_err(|error| error.to_string())?;
        worktree_index
            .read_tree(&merged_tree)
            .map_err(|error| error.to_string())?;
        worktree_index.write().map_err(|error| error.to_string())?;
        let message = format!(
            "Merge branch '{}' into {} (explicit conflict choices)",
            preview.source_branch, branch
        );
        let merge_oid = self
            .repo
            .commit(
                Some("HEAD"),
                &signature,
                &signature,
                &message,
                &merged_tree,
                &[&ours, &theirs],
            )
            .map_err(|error| {
                format!("Merge commit failed; resolved changes remain staged: {error}")
            })?;
        Ok(format!(
            "Merged {} into {} with {} chosen file side(s) ({})",
            preview.source_branch,
            branch,
            choices.len(),
            &merge_oid.to_string()[..8],
        ))
    }

    /// Only local changes already tracked by Git are stashed. New, untracked
    /// files remain in place; hiding them without explicit consent is unsafe.
    /// This never drops an older stash entry.
    pub fn stash_tracked_changes(&mut self) -> Result<String, String> {
        if self
            .repo
            .index()
            .map_err(|error| error.to_string())?
            .has_conflicts()
        {
            return Err("Resolve index conflicts before creating a stash".into());
        }
        let mut options = StatusOptions::new();
        options.include_untracked(false);
        let changed = self
            .repo
            .statuses(Some(&mut options))
            .map_err(|error| error.to_string())?
            .iter()
            .any(|entry| {
                let status = entry.status();
                !status.is_empty()
                    && status != git2::Status::WT_NEW
                    && status != git2::Status::IGNORED
            });
        if !changed {
            return Err("No tracked changes to stash; untracked files are left untouched".into());
        }
        let signature = self.repo.signature().map_err(|_| {
            "Configure Git user.name/user.email before creating a stash".to_string()
        })?;
        let oid = self
            .repo
            .stash_save(&signature, "Alera Native tracked changes", None)
            .map_err(|error| error.to_string())?;
        Ok(format!(
            "Saved tracked changes to stash {} (untracked files kept)",
            &oid.to_string()[..8]
        ))
    }

    /// Apply without consuming the stash. If conflicts arise libgit2 may
    /// leave conflict markers/index stages; the user's stash stays recoverable.
    pub fn apply_latest_stash(&mut self) -> Result<String, String> {
        self.require_clean_worktree()?;
        self.repo
            .stash_apply(0, None)
            .map_err(|error| format!("Could not apply latest stash; stash retained: {error}"))?;
        Ok("Applied latest stash; original stash retained until explicitly dropped".into())
    }

    /// Classic Stash Pop consumes the latest stash only after a successful apply.
    /// On refusal libgit2 leaves the stash entry available for recovery.
    pub fn pop_latest_stash(&mut self) -> Result<String, String> {
        self.require_clean_worktree()?;
        self.repo.stash_pop(0, None)
            .map_err(|error| format!("Stash Pop failed; check the retained stash: {error}"))?;
        Ok("Restored and popped latest stash".into())
    }

    /// Resolve only the current local branch's exact configured upstream.
    /// Arbitrary refspec, upstream-branch inference or force flags supplied
    /// through the UI are never accepted.
    fn current_tracking(&self) -> Result<(String, String, String), String> {
        let head = self.repo.head().map_err(|error| error.to_string())?;
        if !head.is_branch() {
            return Err("Pull/Push requires a checked-out local branch".into());
        }
        let current = head
            .shorthand()
            .map_err(|_| "Current Git branch name unavailable")?;
        self.tracking_for_branch(current)
    }

    /// Only an exact local branch with an established remote-tracking ref is
    /// eligible for push/pull without checkout. No arbitrary remote/refspec.
    fn tracking_for_branch(&self, current: &str) -> Result<(String, String, String), String> {
        if !valid_branch(current) {
            return Err("Git branch name is unsafe".into());
        }
        let branch = self
            .repo
            .find_branch(current, BranchType::Local)
            .map_err(|error| error.to_string())?;
        let upstream = branch.upstream().map_err(|_| {
            "Current branch has no configured upstream; publish/configure it in Git first"
                .to_string()
        })?;
        let config = self.repo.config().map_err(|error| error.to_string())?;
        let remote = config
            .get_string(&format!("branch.{current}.remote"))
            .map_err(|_| "Current branch has no configured remote".to_string())?;
        let target = config
            .get_string(&format!("branch.{current}.merge"))
            .map_err(|_| "Current branch has no configured upstream ref".to_string())?;
        let remote_branch = target
            .strip_prefix("refs/heads/")
            .ok_or("Upstream is not a remote branch")?;
        if remote.is_empty()
            || !remote
                .bytes()
                .next()
                .is_some_and(|ch| ch.is_ascii_alphanumeric())
            || !remote
                .bytes()
                .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, b'-' | b'_' | b'.'))
            || !valid_branch(remote_branch)
        {
            return Err("Remote or upstream branch name is unsafe".into());
        }
        let expected = format!("refs/remotes/{remote}/{remote_branch}");
        if upstream.get().name().map_err(|error| error.to_string())? != expected {
            return Err("Custom upstream ref mapping is unsupported for Native Pull/Push".into());
        }
        self.repo
            .find_remote(&remote)
            .map_err(|_| "Configured Git remote unavailable".to_string())?;
        Ok((current.to_owned(), remote, remote_branch.to_owned()))
    }

    /// Fetch and advance a local *non-checked-out* branch with an atomic
    /// compare-and-swap ref update. This does not change HEAD or any worktree.
    /// Fail closed if any linked worktree checks out the requested branch.
    pub fn pull_branch_without_switch(&self, selected: &str) -> Result<String, String> {
        self.pull_branch_without_switch_checked(selected, None)
    }

    fn pull_branch_without_switch_checked(&self, selected: &str, expected: Option<Oid>) -> Result<String, String> {
        let (branch, remote, upstream) = self.tracking_for_branch(selected)?;
        let manager = crate::worktree_manager::WorktreeManager::discover(&self.root)
            .map_err(|error| format!("Cannot inspect worktree owners: {error}"))?;
        if manager
            .list()
            .map_err(|error| error.to_string())?
            .iter()
            .any(|entry| entry.branch.as_deref() == Some(branch.as_str()))
        {
            return Err(
                "Branch is checked out in a worktree. Open that worktree to pull instead".into(),
            );
        }
        let old = self
            .repo
            .find_branch(&branch, BranchType::Local)
            .and_then(|branch| branch.get().peel_to_commit())
            .map_err(|error| error.to_string())?
            .id();
        if expected.is_some_and(|expected| old != expected) { return Err("Selected branch changed since review".into()); }
        let remote_ref = format!("refs/heads/{upstream}");
        git_in_dir(
            &self.root,
            &["fetch", "--no-tags", "--", &remote, &remote_ref],
        )
        .map_err(|_| "Fetch of selected branch failed; no local branch moved".to_string())?;
        let updated = self
            .repo
            .find_reference(&format!("refs/remotes/{remote}/{upstream}"))
            .and_then(|reference| reference.peel_to_commit())
            .map_err(|_| {
                "Updated remote tracking ref unavailable; local branch unchanged".to_string()
            })?
            .id();
        if old == updated {
            return Ok(format!(
                "{branch} already up-to-date with {remote}/{upstream}"
            ));
        }
        if !self
            .repo
            .graph_descendant_of(updated, old)
            .map_err(|error| error.to_string())?
        {
            return Err("Selected branch has diverged from upstream; fast-forward refused".into());
        }
        // git update-ref <name> <new> <old> is an atomic CAS. It fails if the
        // local branch moved concurrently; it never checks out worktree files.
        if manager.list().map_err(|e| e.to_string())?.iter().any(|entry| entry.branch.as_deref() == Some(branch.as_str())) {
            return Err("Branch acquired a worktree owner during fetch; no local branch moved".into());
        }
        if self.tracking_for_branch(&branch)? != (branch.clone(), remote.clone(), upstream.clone()) {
            return Err("Branch upstream changed during fetch; no local branch moved".into());
        }
        let local_ref = format!("refs/heads/{branch}");
        let new_id = updated.to_string();
        let expected_old = old.to_string();
        git_in_dir(
            &self.root,
            &["update-ref", &local_ref, &new_id, &expected_old],
        )
        .map_err(|_| "Selected branch advanced concurrently; update-ref refused".to_string())?;
        Ok(format!(
            "Fast-forwarded {branch} from {remote}/{upstream} without switching"
        ))
    }

    /// Push a specifically chosen local branch to its exact configured
    /// upstream without switching HEAD, force flags, or remote inference.
    pub fn push_branch_without_switch(&self, selected: &str) -> Result<String, String> {
        self.push_branch_without_switch_checked(selected, None)
    }

    fn push_branch_without_switch_checked(&self, selected: &str, expected: Option<Oid>) -> Result<String, String> {
        let (branch, remote, upstream) = self.tracking_for_branch(selected)?;
        let local = self
            .repo
            .find_branch(&branch, BranchType::Local)
            .and_then(|branch| branch.get().peel_to_commit())
            .map_err(|error| error.to_string())?
            .id();
        let tracking = self
            .repo
            .find_reference(&format!("refs/remotes/{remote}/{upstream}"))
            .and_then(|reference| reference.peel_to_commit())
            .map_err(|_| "Upstream tracking ref unavailable; Fetch before Push".to_string())?
            .id();
        if local != tracking
            && !self
                .repo
                .graph_descendant_of(local, tracking)
                .map_err(|error| error.to_string())?
        {
            return Err("Push refused: selected branch diverged from fetched upstream".into());
        }
        if expected.is_some_and(|expected| local != expected) { return Err("Selected branch changed since review".into()); }
        let refspec = format!("{local}:refs/heads/{upstream}");
        git_in_dir(
            &self.root,
            &["push", "--porcelain", "--no-follow-tags", "--no-force", "--no-mirror", "--", &remote, &refspec],
        )
        .map_err(|_| "Selected-branch Push failed; no force attempted".to_string())?;
        Ok(format!(
            "Pushed {branch} to {remote}/{upstream} without switching"
        ))
    }

    /// Safe default: git CLI uses the user's existing credential helper
    /// (libgit2 was built without HTTPS/SSH), only --ff-only is allowed, and
    /// worktree/index/untracked files must be clean first.
    pub fn pull_ff_only(&self) -> Result<String, String> {
        let (current, remote, upstream) = self.current_tracking()?;
        self.require_clean_worktree()?;
        let refspec = format!("refs/heads/{upstream}");
        self.exact_remote_git(
            &["pull", "--ff-only", "--no-rebase", "--", &remote, &refspec],
        )
        .map_err(|_| "Fast-forward Pull failed; check upstream access and branch divergence. Inspect Git status before retrying".to_string())?;
        Ok(format!(
            "Pulled {remote}/{upstream} into {current} (fast-forward only)"
        ))
    }

    /// Publish the current, previously untracked local branch using an
    /// explicit origin (or the only configured remote), never a guessed target.
    /// Reject existing remote heads; a normal non-force push handles races.
    /// Staged and working files remain untouched, but the branch gains tracking.
    pub fn publish_current_branch(&self) -> Result<String, String> {
        let head = self.repo.head()
            .map_err(|_| "Cannot publish an unborn or detached HEAD".to_string())?;
        if !head.is_branch() {
            return Err("Cannot publish detached HEAD; check out a local branch first".into());
        }
        let branch = head.shorthand().ok()
            .filter(|name| valid_branch(name))
            .ok_or("Current branch name cannot be published safely")?
            .to_owned();
        // If remote tracking is configured but unavailable locally, refuse
        // instead of treating this as a brand-new branch.
        let config = self.repo.config().map_err(|error| error.to_string())?;
        for key in [format!("branch.{branch}.remote"), format!("branch.{branch}.merge")] {
            if config.get_string(&key).is_ok() {
                return Err("This branch already has upstream settings; Fetch or fix its tracking configuration before publishing".into());
            }
        }
        let remotes = self.repo.remotes().map_err(|error| error.to_string())?;
        let names = remotes.iter().flatten().flatten().collect::<Vec<_>>();
        let remote = if names.contains(&"origin") {
            "origin"
        } else if names.len() == 1 {
            names[0]
        } else if names.is_empty() {
            return Err("No Git remote configured; add origin before publishing".into());
        } else {
            return Err("Several Git remotes configured; set origin explicitly before publishing".into());
        };
        let target = format!("refs/heads/{branch}");
        // Do not update an existing remote branch under a Publish action.
        // Ask the remote rather than trusting potentially stale local refs.
        let existing = self.exact_remote_git(
            &["-c", "credential.interactive=never", "ls-remote", "--heads", "--", remote, &target],
        ).map_err(|_| "Cannot verify remote branch availability; check remote access and retry".to_string())?;
        if !existing.trim().is_empty() {
            return Err("Remote branch already exists; Publish refused to update it. Set upstream separately".into());
        }
        let refspec = format!("{target}:{target}");
        self.exact_remote_git(&["push", "--porcelain", "--set-upstream", "--", remote, &refspec])
            .map_err(|_| "Publish failed; no force push attempted. Check remote permissions and branch status".to_string())?;
        Ok(format!("Published {branch} to {remote}/{branch} without force; upstream configured"))
    }

    /// Never force-push and never publish to an arbitrary user-supplied
    /// destination. Reject known divergence locally; the server additionally
    /// rejects any race where remote history changed after our last Fetch.
    pub fn push_current_upstream(&self) -> Result<String, String> {
        let (current, remote, upstream) = self.current_tracking()?;
        let head = self
            .repo
            .head()
            .and_then(|head| head.peel_to_commit())
            .map_err(|error| error.to_string())?;
        let tracking = self
            .repo
            .find_reference(&format!("refs/remotes/{remote}/{upstream}"))
            .and_then(|reference| reference.peel_to_commit())
            .map_err(|_| "Upstream tracking ref unavailable; Fetch before Push".to_string())?;
        if head.id() != tracking.id()
            && !self
                .repo
                .graph_descendant_of(head.id(), tracking.id())
                .map_err(|error| error.to_string())?
        {
            return Err(
                "Push refused: local branch diverged from its last fetched upstream".into(),
            );
        }
        let refspec = format!("refs/heads/{current}:refs/heads/{upstream}");
        self.exact_remote_git(
            &["push", "--porcelain", "--", &remote, &refspec],
        )
        .map_err(|_| "Normal Push failed; no force attempted. Check upstream status, server permissions and Git credential helper".to_string())?;
        Ok(format!(
            "Pushed {current} to {remote}/{upstream} without force"
        ))
    }

    fn require_clean_worktree(&self) -> Result<(), String> {
        let mut options = StatusOptions::new();
        options.include_untracked(true).recurse_untracked_dirs(true);
        if !self
            .repo
            .statuses(Some(&mut options))
            .map_err(|e| e.to_string())?
            .is_empty()
        {
            return Err(
                "Merge refused: working tree/index must be clean (including untracked files)"
                    .into(),
            );
        }
        if self
            .repo
            .index()
            .map_err(|e| e.to_string())?
            .has_conflicts()
        {
            return Err("Merge refused: index contains unresolved conflicts".into());
        }
        Ok(())
    }

    /// Open only the exact repository root captured by history review.
    /// Discovery from an arbitrary directory could silently fall back to a
    /// parent repo if the nested .git disappears. Never do that for writes.
    pub fn open_reviewed_graph_repository(workspace: &Path, relative: Option<&str>) -> Result<Self, String> {
        let root = dunce::canonicalize(workspace).map_err(|error| error.to_string())?;
        if root != workspace || !root.is_dir() {
            return Err("Reviewed workspace root changed".into());
        }
        let scope = crate::git_inspect::GitSourceControlScope::new(&root, relative.map(Path::new))?;
        Self::open_scoped(&scope)
    }

    /// Use the same validated repository boundary for status and mutation.
    pub fn open_scoped(scope: &crate::git_inspect::GitSourceControlScope) -> Result<Self, String> {
        let repo = scope.open_repository()?;
        Ok(Self { repo, root: scope.repository_root().to_path_buf() })
    }

    pub fn open(workspace: &Path) -> Result<Self, String> {
        let root = dunce::canonicalize(workspace).map_err(|error| error.to_string())?;
        if root != workspace || !root.is_dir() {
            return Err("Git action requires an existing canonical workspace root".into());
        }
        let repo = Repository::discover(&root).map_err(|error| error.to_string())?;
        if repo.is_bare() {
            return Err("Bare repositories cannot be edited through GPUI".into());
        }
        let workdir = repo
            .workdir()
            .ok_or_else(|| "Repository has no working directory".to_string())
            .and_then(|p| dunce::canonicalize(p).map_err(|error| error.to_string()))?;
        if workdir != root {
            return Err(
                "Git operation refused: selected workspace is not the repository worktree root"
                    .into(),
            );
        }
        Ok(Self { repo, root })
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    fn relative(&self, path: &Path, allow_deleted: bool) -> Result<PathBuf, String> {
        if path.as_os_str().is_empty() || path.is_absolute() {
            return Err("Git path must be a nonempty relative file path".into());
        }
        let mut candidate = self.root.clone();
        for component in path.components() {
            let Component::Normal(name) = component else {
                return Err("Git path traversal refused".into());
            };
            let name_str = name.to_string_lossy();
            if name_str == ".git" || name_str == ".worktrees" {
                return Err("Git internal metadata is protected".into());
            }
            candidate.push(name);
            match fs::symlink_metadata(&candidate) {
                Ok(meta) if meta.file_type().is_symlink() => {
                    return Err("Git path symlink/reparse point refused".into())
                }
                Ok(_) => {}
                Err(error) if error.kind() == std::io::ErrorKind::NotFound && allow_deleted => {}
                Err(error) => return Err(error.to_string()),
            }
        }
        if candidate.exists() {
            let canonical = dunce::canonicalize(&candidate).map_err(|e| e.to_string())?;
            if !canonical.starts_with(&self.root) || canonical != candidate {
                return Err("Git path escapes active workspace".into());
            }
            if !canonical.is_file() {
                return Err("Stage/unstage requires a regular file".into());
            }
        } else if !allow_deleted {
            return Err("File no longer exists".into());
        }
        Ok(path.to_path_buf())
    }

    fn validate_untracked_trash_paths(
        &self,
        paths: &[PathBuf],
    ) -> Result<Vec<GitUntrackedTrashCandidate>, String> {
        if paths.is_empty() || paths.len() > MAX_TRASH_FILES {
            return Err("Select between 1 and 80 untracked files for Trash".into());
        }
        let mut index = self.repo.index().map_err(|e| e.to_string())?;
        index.read(true).map_err(|e| e.to_string())?;
        let mut unique = std::collections::BTreeSet::new();
        for path in paths {
            unique.insert(self.relative(path, false)?);
        }
        let mut selected = Vec::new();
        let mut total = 0u64;
        for path in unique {
            if index.get_path(&path, 0).is_some() {
                return Err(format!(
                    "{} is staged/tracked; only untracked files can move to Trash",
                    path.display()
                ));
            }
            let status = self.repo.status_file(&path).map_err(|e| e.to_string())?;
            if status != git2::Status::WT_NEW {
                return Err(format!(
                    "{} is not an unchanged untracked selection; refresh status",
                    path.display()
                ));
            }
            let full = self.root.join(&path);
            let metadata = fs::symlink_metadata(&full).map_err(|e| e.to_string())?;
            if !metadata.file_type().is_file() {
                return Err(format!(
                    "{} is not a regular file (symlinks and folders are refused)",
                    path.display()
                ));
            }
            total = total
                .checked_add(metadata.len())
                .ok_or("Trash selection exceeds size limit")?;
            if total > MAX_TRASH_BYTES {
                return Err("Trash preview limited to 32 MiB total; use the OS file manager for larger files".into());
            }
            // Bound the actual read, not just the preliminary metadata:
            // the file could grow between stat and opening it.
            use std::io::Read;
            let mut bytes = Vec::new();
            fs::File::open(&full).map_err(|e| e.to_string())?
                .take(metadata.len() + 1).read_to_end(&mut bytes).map_err(|e| e.to_string())?;
            if bytes.len() as u64 != metadata.len() {
                return Err("Untracked file changed during Trash preview".into());
            }
            let digest =
                Oid::hash_object(git2::ObjectType::Blob, &bytes).map_err(|e| e.to_string())?;
            selected.push(GitUntrackedTrashCandidate {
                relative: path,
                size: metadata.len(),
                blob_oid: digest.to_string(),
            });
        }
        Ok(selected)
    }

    /// Preflight only: never creates files, Git objects or recycle-bin entries.
    pub fn preview_untracked_trash(
        &self,
        paths: &[PathBuf],
    ) -> Result<Vec<GitUntrackedTrashCandidate>, String> {
        self.validate_untracked_trash_paths(paths)
    }

    /// The full content fingerprints must be unchanged since confirmation.
    /// Moves files into the system Trash/Recycle Bin, never deletes permanently.
    /// If one OS move fails, earlier moves may already be in Trash.
    pub fn apply_untracked_trash(
        &self,
        plan: &[GitUntrackedTrashCandidate],
    ) -> Result<usize, String> {
        let paths: Vec<PathBuf> = plan.iter().map(|item| item.relative.clone()).collect();
        let fresh = self.validate_untracked_trash_paths(&paths)?;
        if fresh != plan {
            return Err(
                "Untracked files changed since Trash preview; inspect and confirm again".into(),
            );
        }
        for (index, entry) in fresh.iter().enumerate() {
            // Recheck immediately before each OS call, including symlink
            // and status changes after the batch preflight.
            if self.validate_untracked_trash_paths(&[entry.relative.clone()])?
                != vec![entry.clone()]
            {
                return Err(format!("Trash selection changed after {index} file(s) moved; remaining files untouched"));
            }
            send_file_to_os_trash(&self.root.join(&entry.relative))
                .map_err(|e| format!("Trash refused after {index} successful move(s): {e}"))?;
        }
        Ok(fresh.len())
    }

    /// Explicitly confirmed discard of tracked, unstaged working-tree edits.
    /// Restore from the current index, NEVER from HEAD: staged content must
    /// remain staged. Untracked files are not removed by this API.
    ///
    /// Validate all paths before invoking one Git restore command so an
    /// invalid/renamed/unsafe target cannot cause a partial batch restore.
    pub fn discard_unstaged_tracked(&self, paths: &[PathBuf]) -> Result<usize, String> {
        use git2::Status;
        if paths.is_empty() || paths.len() > MAX_CHANGES {
            return Err("Select at least one tracked changed file to restore".into());
        }
        let mut selected = std::collections::BTreeSet::new();
        for path in paths {
            selected.insert(self.relative(path, true)?);
        }
        let index = self.repo.index().map_err(|error| error.to_string())?;
        if index.has_conflicts() {
            return Err("Resolve merge conflicts before discarding tracked edits".into());
        }
        let mut names = Vec::new();
        for path in &selected {
            let entry = index.get_path(path, 0).ok_or_else(|| {
                format!(
                    "{} is not tracked in the index; untracked files must be handled separately",
                    path.display()
                )
            })?;
            if !matches!(entry.mode, 0o100644 | 0o100755) {
                return Err(format!("{} is not a regular tracked file", path.display()));
            }
            let status = self
                .repo
                .status_file(path)
                .map_err(|error| error.to_string())?;
            if !status.intersects(Status::WT_MODIFIED | Status::WT_DELETED)
                || status.intersects(
                    Status::WT_NEW
                        | Status::WT_RENAMED
                        | Status::WT_TYPECHANGE
                        | Status::CONFLICTED,
                )
            {
                return Err(format!(
                    "{} no longer has safe unstaged tracked edits; refresh Git status",
                    path.display()
                ));
            }
            let name = path
                .to_str()
                .ok_or("Non-Unicode Git path is unsupported for native discard")?;
            if name.len() > 1024 {
                return Err("Git discard file path exceeds safety limit".into());
            }
            names.push(name.to_owned());
        }
        // Explicit commands only, exact relative paths after '--', no shell,
        // no --hard, no index/ref modifications.
        // Pin the repository and worktree explicitly; never fall back to a
        // parent repository if nested metadata disappears before Git starts.
        let current = Self::open(&self.root)?;
        let metadata = dunce::canonicalize(self.repo.path()).map_err(|e| e.to_string())?;
        if dunce::canonicalize(current.repo.path()).ok().as_ref() != Some(&metadata) {
            return Err("Git repository metadata changed".into());
        }
        for batch in changes_discard::restore_batches(&names) {
            let mut argv = vec!["--git-dir", metadata.to_str().ok_or("Non-Unicode Git metadata path")?,
                "--work-tree", self.root.to_str().ok_or("Non-Unicode Git worktree path")?,
                "--literal-pathspecs", "restore", "--worktree", "--"];
            argv.extend(batch.iter().map(String::as_str));
            git_in_dir(&self.root, &argv).map_err(|error| {
                format!("Git worktree restore failed; inspect Git status before retrying: {error}")
            })?;
        }
        Ok(selected.len())
    }

    /// Validate the entire selection before modifying the index. A failure
    /// must not leave a partially staged batch.
    pub fn stage_files(&self, paths: &[PathBuf]) -> Result<usize, String> {
        if paths.is_empty() || paths.len() > MAX_CHANGES {
            return Err("Select at least one file to stage".into());
        }
        let mut selected = std::collections::BTreeSet::new();
        for path in paths {
            selected.insert(self.relative(path, true)?);
        }
        let mut index = self.repo.index().map_err(|error| error.to_string())?;
        for path in &selected {
            let file = self.root.join(path);
            if file.exists() {
                index.add_path(path).map_err(|error| error.to_string())?;
            } else if index.get_path(path, 0).is_some() {
                index.remove_path(path).map_err(|error| error.to_string())?;
            } else {
                return Err(format!("Cannot stage missing file {}", path.display()));
            }
        }
        index.write().map_err(|error| error.to_string())?;
        Ok(selected.len())
    }

    /// Git resets selected index paths only; working files are preserved.
    pub fn unstage_files(&self, paths: &[PathBuf]) -> Result<usize, String> {
        if paths.is_empty() || paths.len() > MAX_CHANGES {
            return Err("Select at least one file to unstage".into());
        }
        let mut selected = std::collections::BTreeSet::new();
        for path in paths {
            selected.insert(self.relative(path, true)?);
        }
        use git2::Status;
        let index = self.repo.index().map_err(|error| error.to_string())?;
        if index.has_conflicts() {
            return Err("Resolve index conflicts before unstaging files".into());
        }
        drop(index);
        // A staged deletion has no stage-0 index entry. Validate the INDEX
        // status of every path before updating any index entries.
        let staged_status = Status::INDEX_NEW
            | Status::INDEX_MODIFIED
            | Status::INDEX_DELETED
            | Status::INDEX_RENAMED
            | Status::INDEX_TYPECHANGE;
        for path in &selected {
            let status = self
                .repo
                .status_file(path)
                .map_err(|error| error.to_string())?;
            if status.contains(Status::CONFLICTED) || !status.intersects(staged_status) {
                return Err("Selected file is not staged; refresh the Git changes list".into());
            }
        }
        match self.repo.head() {
            Ok(head) => {
                let commit = head.peel_to_commit().map_err(|error| error.to_string())?;
                self.repo
                    .reset_default(Some(commit.as_object()), &selected)
                    .map_err(|error| error.to_string())?;
            }
            Err(error) if error.code() == git2::ErrorCode::UnbornBranch => {
                let mut index = self.repo.index().map_err(|error| error.to_string())?;
                for path in &selected {
                    index.remove_path(path).map_err(|error| error.to_string())?;
                }
                index.write().map_err(|error| error.to_string())?;
            }
            Err(error) => return Err(error.to_string()),
        }
        Ok(selected.len())
    }

    pub fn stage_file(&self, path: &Path) -> Result<(), String> {
        let path = self.relative(path, true)?;
        let mut index = self.repo.index().map_err(|error| error.to_string())?;
        let existing = self.root.join(&path);
        if existing.exists() {
            index.add_path(&path).map_err(|error| error.to_string())?;
        } else if index.get_path(&path, 0).is_some() {
            index
                .remove_path(&path)
                .map_err(|error| error.to_string())?;
        } else {
            return Err("Cannot stage an untracked missing file".into());
        }
        index.write().map_err(|error| error.to_string())
    }

    pub fn unstage_file(&self, path: &Path) -> Result<(), String> {
        let path = self.relative(path, true)?;
        match self.repo.head() {
            Ok(head) => {
                let commit = head.peel_to_commit().map_err(|error| error.to_string())?;
                self.repo
                    .reset_default(Some(commit.as_object()), [&path])
                    .map_err(|error| error.to_string())
            }
            Err(error) if error.code() == git2::ErrorCode::UnbornBranch => {
                let mut index = self.repo.index().map_err(|error| error.to_string())?;
                if index.get_path(&path, 0).is_none() {
                    return Err("File is not staged".into());
                }
                index
                    .remove_path(&path)
                    .map_err(|error| error.to_string())?;
                index.write().map_err(|error| error.to_string())
            }
            Err(error) => Err(error.to_string()),
        }
    }

    pub fn commit(&self, message: &str) -> Result<String, String> {
        // This writer constructs a normal single-parent commit, not a merge
        // or sequencer continuation. Never discard Git's operation metadata.
        if self.repo.state() != git2::RepositoryState::Clean {
            return Err("A Git operation is in progress; use its explicit continue/abort command".into());
        }
        let message = message.trim();
        if message.is_empty() || message.len() > 4096 || message.contains('\0') {
            return Err("Commit message must be nonempty, NUL-free and bounded".into());
        }
        // A fresh repository has a symbolic local branch HEAD without any
        // commit yet. Permit its first real staged commit, but not detached
        // HEAD or an empty initial tree.
        let parent = match self.repo.head() {
            Ok(head) => {
                if !head.is_branch() {
                    return Err("Committing from detached HEAD is disabled".into());
                }
                Some(head.peel_to_commit().map_err(|error| error.to_string())?)
            }
            Err(error) if error.code() == git2::ErrorCode::UnbornBranch => {
                let head = self
                    .repo
                    .find_reference("HEAD")
                    .map_err(|e| e.to_string())?;
                if !head
                    .symbolic_target()
                    .map_err(|e| e.to_string())?
                    .is_some_and(|target| target.starts_with("refs/heads/"))
                {
                    return Err("Initial commit requires a symbolic local branch HEAD".into());
                }
                None
            }
            Err(error) => return Err(error.to_string()),
        };
        let mut index = self.repo.index().map_err(|error| error.to_string())?;
        if index.has_conflicts() {
            return Err("Resolve Git index conflicts before committing".into());
        }
        let tree_oid = index.write_tree().map_err(|error| error.to_string())?;
        if (parent.is_none() && index.len() == 0)
            || parent
                .as_ref()
                .is_some_and(|parent| tree_oid == parent.tree_id())
        {
            return Err("No staged changes to commit".into());
        }
        let tree = self
            .repo
            .find_tree(tree_oid)
            .map_err(|error| error.to_string())?;
        let author = self
            .repo
            .signature()
            .map_err(|_| "Configure Git user.name/user.email before committing".to_string())?;
        let parents = parent.iter().collect::<Vec<_>>();
        let oid = self
            .repo
            .commit(Some("HEAD"), &author, &author, message, &tree, &parents)
            .map_err(|error| error.to_string())?;
        Ok(oid.to_string())
    }

    pub fn head_message(&self) -> Result<String, String> {
        let commit = self.repo.head().and_then(|head| head.peel_to_commit()).map_err(|error| error.to_string())?;
        Ok(commit.message().unwrap_or_default().to_owned())
    }

    pub fn preview_amend_commit(&self, replacement: &str) -> Result<GitAmendPreview, String> {
        let replacement = replacement.trim();
        if replacement.is_empty() || replacement.len() > 4096 || replacement.contains('\0') {
            return Err("Amend message must be nonempty, NUL-free and at most 4096 bytes".into());
        }
        let head = self.repo.head().map_err(|e| e.to_string())?;
        if !head.is_branch() {
            return Err("Cannot amend detached HEAD".into());
        }
        let branch_name = head
            .shorthand()
            .map_err(|_| "Cannot identify current branch")?;
        let commit = head.peel_to_commit().map_err(|e| e.to_string())?;
        if commit.parent_count() > 1 {
            return Err("Merge commits cannot be amended from Native Source Control".into());
        }
        // Refuse rewriting the commit reachable from the configured upstream.
        let local_branch = self
            .repo
            .find_branch(branch_name, BranchType::Local)
            .map_err(|e| e.to_string())?;
        if let Ok(upstream) = local_branch.upstream() {
            if let Some(remote_tip) = upstream.get().target() {
                if remote_tip == commit.id()
                    || self
                        .repo
                        .graph_descendant_of(remote_tip, commit.id())
                        .unwrap_or(false)
                {
                    return Err(
                        "HEAD is already on the tracked upstream; refusing history rewrite".into(),
                    );
                }
            }
        }
        let mut index = self.repo.index().map_err(|e| e.to_string())?;
        if index.has_conflicts() {
            return Err("Cannot amend with index conflicts".into());
        }
        let tree = index.write_tree().map_err(|e| e.to_string())?;
        let current_message = commit
            .message()
            .map_err(|_| "Current commit message is not UTF-8")?
            .to_owned();
        if tree == commit.tree_id() && replacement == current_message.trim() {
            return Err("No staged changes or message differences to amend".into());
        }
        Ok(GitAmendPreview {
            head_oid: commit.id().to_string(),
            staged_tree_oid: tree.to_string(),
            staged_changes: tree != commit.tree_id(),
            current_message,
            replacement_message: replacement.to_owned(),
        })
    }

    pub fn apply_amend_preview(&self, preview: &GitAmendPreview) -> Result<String, String> {
        let fresh = self.preview_amend_commit(&preview.replacement_message)?;
        if &fresh != preview {
            return Err("Amend preview is stale: HEAD, index or message changed".into());
        }
        let head = self
            .repo
            .find_commit(Oid::from_str(&preview.head_oid).map_err(|e| e.to_string())?)
            .map_err(|e| e.to_string())?;
        let tree = self
            .repo
            .find_tree(Oid::from_str(&preview.staged_tree_oid).map_err(|e| e.to_string())?)
            .map_err(|e| e.to_string())?;
        let committer = self
            .repo
            .signature()
            .map_err(|_| "Configure Git committer identity before amend".to_string())?;
        let id = head
            .amend(
                Some("HEAD"),
                None,
                Some(&committer),
                None,
                Some(&preview.replacement_message),
                Some(&tree),
            )
            .map_err(|e| format!("Amend refused: {e}"))?;
        Ok(format!(
            "Amended local HEAD {} to {}; upstream unchanged",
            &preview.head_oid[..8],
            &id.to_string()[..8]
        ))
    }

    /// Preview against HEAD in memory, with an explicit parent choice for
    /// two-parent merges. Never change the real index, HEAD or worktree.
    pub fn preview_commit_apply(
        &self,
        sha: &str,
        kind: GitCommitApplyKind,
    ) -> Result<GitCommitApplyPreview, String> {
        self.preview_commit_apply_with_mainline(sha, kind, 0)
    }

    pub fn preview_commit_apply_with_mainline(
        &self,
        sha: &str,
        kind: GitCommitApplyKind,
        mainline: u32,
    ) -> Result<GitCommitApplyPreview, String> {
        if self.repo.state() != git2::RepositoryState::Clean { return Err("Finish the current Git operation before applying a commit".into()); }
        self.require_clean_worktree()?;
        if sha.len() != 40 || !sha.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err("Select an exact 40-character commit SHA".into());
        }
        let target = self
            .repo
            .find_commit(Oid::from_str(sha).map_err(|e| e.to_string())?)
            .map_err(|_| "Selected Git commit does not exist".to_string())?;
        // libgit2 calculates root operations against an empty parent tree,
        // and merge operations against the selected exact one-based parent.
        // Keep every existing clean-worktree, conflict and stale-plan guard.
        match target.parent_count() {
            0 | 1 if mainline == 0 => {}
            0 | 1 => return Err("Root and single-parent commits must use the ordinary operation".into()),
            count if mainline > 0 && (mainline as usize) <= count => {}
            count => return Err(format!("Select explicit merge parent 1 through {count} (mainline)")),
        }
        let head = self.repo.head().map_err(|e| e.to_string())?;
        if !head.is_branch() {
            return Err("Checkout a local branch before applying a commit".into());
        }
        let branch = head.shorthand().map_err(|e| e.to_string())?.to_owned();
        let current = head.peel_to_commit().map_err(|e| e.to_string())?;
        if kind == GitCommitApplyKind::CherryPick && target.id() == current.id() {
            return Err("Cannot cherry-pick the active HEAD".into());
        }
        let mut index = match kind {
            GitCommitApplyKind::CherryPick => self
                .repo
                .cherrypick_commit(&target, &current, mainline, None),
            GitCommitApplyKind::Revert => {
                self.repo.revert_commit(&target, &current, mainline, None)
            }
        }
        .map_err(|e| format!("Cannot calculate {}: {e}", kind.label()))?;
        if index.has_conflicts() {
            return Err(format!(
                "{} would create conflicts; no worktree or HEAD changes applied",
                kind.label()
            ));
        }
        let tree_oid = index.write_tree_to(&self.repo).map_err(|e| e.to_string())?;
        let head_tree = current.tree().map_err(|e| e.to_string())?;
        if head_tree.id() == tree_oid {
            return Err(format!(
                "{} has no changes against current HEAD",
                kind.label()
            ));
        }
        let proposed = self.repo.find_tree(tree_oid).map_err(|e| e.to_string())?;
        self.guard_graph_checkout_trees(&head_tree,&proposed)?;
        let diff = self
            .repo
            .diff_tree_to_tree(Some(&head_tree), Some(&proposed), None)
            .map_err(|e| e.to_string())?;
        if diff.deltas().len() > 80 {
            return Err("Commit changes more than 80 files".into());
        }
        let mut paths = Vec::new();
        for delta in diff.deltas() {
            let path = delta
                .new_file()
                .path()
                .or_else(|| delta.old_file().path())
                .ok_or("Git delta has no file path")?;
            if path.is_absolute()
                || path
                    .components()
                    .any(|c| !matches!(c, Component::Normal(_)))
            {
                return Err("Commit contains an unsafe path".into());
            }
            paths.push(path.to_string_lossy().into_owned());
        }
        if paths.is_empty() {
            return Err("Commit produces no changed files".into());
        }
        Ok(GitCommitApplyPreview {
            kind,
            mainline,
            source_oid: sha.to_owned(),
            source_subject: target
                .summary()
                .ok()
                .flatten()
                .unwrap_or("(untitled)")
                .to_owned(),
            current_branch: branch,
            current_oid: current.id().to_string(),
            resulting_tree: tree_oid.to_string(),
            changed_paths: paths,
        })
    }

    /// Recompute the full preview before any checkout; only conflict-free
    /// exact matches are applied. A late commit error leaves changes staged
    /// rather than force resetting or deleting user content.
    pub fn apply_commit_preview(&self, preview: &GitCommitApplyPreview) -> Result<String, String> {
        let fresh = self.preview_commit_apply_with_mainline(
            &preview.source_oid,
            preview.kind,
            preview.mainline,
        )?;
        if &fresh != preview {
            return Err("Git Graph preview is stale; inspect the commit again".into());
        }
        let current = self
            .repo
            .find_commit(Oid::from_str(&preview.current_oid).map_err(|e| e.to_string())?)
            .map_err(|e| e.to_string())?;
        let source = self
            .repo
            .find_commit(Oid::from_str(&preview.source_oid).map_err(|e| e.to_string())?)
            .map_err(|e| e.to_string())?;
        let new_tree = self
            .repo
            .find_tree(Oid::from_str(&preview.resulting_tree).map_err(|e| e.to_string())?)
            .map_err(|e| e.to_string())?;
        let identity = self
            .repo
            .signature()
            .map_err(|_| "Set Git user.name and user.email before applying commits".to_string())?;
        let mut dry_run = CheckoutBuilder::new();
        dry_run.safe().dry_run();
        self.repo
            .checkout_tree(new_tree.as_object(), Some(&mut dry_run))
            .map_err(|e| format!("Checkout preflight refused: {e}"))?;
        self.require_clean_worktree()?;
        let head = self.repo.head().map_err(|e| e.to_string())?;
        if !head.is_branch()
            || head.shorthand().ok() != Some(preview.current_branch.as_str())
            || head.target() != Some(current.id())
        {
            return Err("HEAD moved since preview; no files modified".into());
        }
        let mut checkout = CheckoutBuilder::new();
        checkout.safe().recreate_missing(false);
        self.repo
            .checkout_tree(new_tree.as_object(), Some(&mut checkout))
            .map_err(|e| format!("Checkout refused; branch ref unchanged: {e}"))?;
        let mut index = self.repo.index().map_err(|e| e.to_string())?;
        index.read_tree(&new_tree).map_err(|e| e.to_string())?;
        index.write().map_err(|e| e.to_string())?;
        let message = match preview.kind {
            GitCommitApplyKind::CherryPick => format!(
                "{}\n\n(cherry picked from commit {})",
                source.message().unwrap_or("Cherry-picked commit"),
                source.id()
            ),
            GitCommitApplyKind::Revert => format!(
                "Revert \"{}\"\n\nThis reverts commit {}.",
                preview.source_subject,
                source.id()
            ),
        };
        let author = if preview.kind == GitCommitApplyKind::CherryPick { source.author() } else { identity.clone() };
        let id = self
            .repo
            .commit(
                Some("HEAD"),
                &author,
                &identity,
                &message,
                &new_tree,
                &[&current],
            )
            .map_err(|e| format!("Commit creation failed; changes remain staged: {e}"))?;
        Ok(format!(
            "{} succeeded on {} as {} ({} file(s))",
            preview.kind.label(),
            preview.current_branch,
            &id.to_string()[..8],
            preview.changed_paths.len()
        ))
    }

    /// Create a branch or lightweight tag at the exact selected Git Graph
    /// commit. No shell invocation, checkout, Git index update or force flag.
    /// All names are validated as complete Git refs before libgit2 writes.
    pub fn create_ref_at_commit(
        &self,
        kind: GitCommitRefKind,
        commit_sha: &str,
        name: &str,
    ) -> Result<String, String> {
        if commit_sha.len() != 40 || !commit_sha.bytes().all(|byte| byte.is_ascii_hexdigit()) {
            return Err("Use a full 40-character hexadecimal commit ID".into());
        }
        if !valid_branch(name) || name.starts_with('-') || name.ends_with(".lock") {
            return Err("Invalid new branch/tag name".into());
        }
        let ref_name = match kind {
            GitCommitRefKind::LocalBranch => format!("refs/heads/{name}"),
            GitCommitRefKind::LightweightTag => format!("refs/tags/{name}"),
        };
        if !git2::Reference::is_valid_name(&ref_name) {
            return Err("Name violates Git reference rules".into());
        }
        if self.repo.find_reference(&ref_name).is_ok() {
            return Err(format!(
                "{} already exists; overwrite is not permitted",
                kind.label()
            ));
        }
        let oid = Oid::from_str(commit_sha).map_err(|_| "Invalid Git commit ID".to_owned())?;
        let commit = self
            .repo
            .find_commit(oid)
            .map_err(|_| "Selected commit no longer exists; refresh Git Graph".to_owned())?;
        match kind {
            GitCommitRefKind::LocalBranch => {
                self.repo
                    .branch(name, &commit, false)
                    .map_err(|error| format!("Cannot create Git branch: {error}"))?;
            }
            GitCommitRefKind::LightweightTag => {
                self.repo
                    .tag_lightweight(name, commit.as_object(), false)
                    .map_err(|error| format!("Cannot create lightweight tag: {error}"))?;
            }
        }
        Ok(format!(
            "Created {} '{name}' at {} without checkout",
            kind.label(),
            &commit_sha[..8]
        ))
    }

    /// Rename only a local branch that is not checked out by any linked
    /// worktree. Never force overwrite another ref or rename the active HEAD.
    /// The confirmation UI supplies both exact names, revalidated here.
    pub fn rename_inactive_branch(
        &self,
        source: &str,
        destination: &str,
    ) -> Result<String, String> {
        if !valid_branch(source) || !valid_branch(destination) || source == destination {
            return Err("Provide distinct valid local Git branch names".into());
        }
        let manager = crate::worktree_manager::WorktreeManager::discover(&self.root)
            .map_err(|error| format!("Cannot inspect worktrees: {error}"))?;
        let entries = manager.list().map_err(|error| error.to_string())?;
        if entries
            .iter()
            .any(|entry| entry.branch.as_deref() == Some(source))
        {
            return Err(
                "Source branch is checked out in a worktree; open it to manage its name".into(),
            );
        }
        if self
            .repo
            .find_branch(destination, BranchType::Local)
            .is_ok()
        {
            return Err("Destination branch already exists; no overwrite permitted".into());
        }
        let mut old = self
            .repo
            .find_branch(source, BranchType::Local)
            .map_err(|error| error.to_string())?;
        old.rename(destination, false)
            .map_err(|error| format!("Git branch rename failed; inspect branch refs: {error}"))?;
        Ok(format!("Renamed local branch {source} to {destination}; upstream and remote branches unchanged"))
    }

    /// Rename only the checked-out branch owned by this exact worktree.
    /// Git CLI updates the proper linked-worktree HEAD, reflog and branch
    /// configuration together; never edit common refs or another worktree's
    /// HEAD directly. No force overwrite, no checkout and no file changes.
    pub fn rename_owned_branch(&self, source: &str, destination: &str) -> Result<String, String> {
        if !valid_branch(source) || !valid_branch(destination) || source == destination {
            return Err("Provide distinct valid local branch names".into());
        }
        let head = self.repo.head().map_err(|e| e.to_string())?;
        if !head.is_branch() || head.shorthand().map_err(|e| e.to_string())? != source {
            return Err("Branch is not checked out in the current worktree".into());
        }
        let original = head.peel_to_commit().map_err(|e| e.to_string())?.id();
        let manager = crate::worktree_manager::WorktreeManager::discover(&self.root)
            .map_err(|e| e.to_string())?;
        let entries = manager.list().map_err(|e| e.to_string())?;
        let owners = entries
            .iter()
            .filter(|entry| entry.branch.as_deref() == Some(source))
            .collect::<Vec<_>>();
        if owners.len() != 1
            || owners[0].path != self.root
            || owners[0].locked
            || owners[0].prunable
            || owners[0].detached
        {
            return Err("Only the owning, live worktree may rename its checked-out branch".into());
        }
        if self
            .repo
            .find_branch(destination, BranchType::Local)
            .is_ok()
            || entries
                .iter()
                .any(|entry| entry.branch.as_deref() == Some(destination))
        {
            return Err("Destination branch already exists or is checked out".into());
        }
        // A managed Git command (never a shell) knows how to update HEAD for
        // linked worktrees; libgit2 ref-only rename would risk stale HEAD.
        git_in_dir(&self.root, &["branch", "-m", "--", source, destination])
            .map_err(|e| format!("Checked-out branch rename refused: {e}"))?;
        let moved = self.repo.head().map_err(|e| e.to_string())?;
        if !moved.is_branch()
            || moved.shorthand().map_err(|e| e.to_string())? != destination
            || moved.peel_to_commit().map_err(|e| e.to_string())?.id() != original
        {
            return Err("Branch moved but HEAD validation failed; refresh worktrees before further Git operations".into());
        }
        Ok(format!("Renamed checked-out branch {source} to {destination} in its owning worktree; no checkout or worktree file changes"))
    }

    /// Delete a disposable local branch only after proving it is merged into
    /// the active HEAD, not checked out in any worktree, and not protected.
    /// Never delete remote refs, unreachable commits, or the current branch.
    pub fn delete_merged_inactive_branch(&self, name: &str) -> Result<String, String> {
        self.delete_merged_inactive_branch_checked(name, None)
    }

    fn delete_merged_inactive_branch_checked(&self, name: &str, expected: Option<&str>) -> Result<String, String> {
        if !valid_branch(name) || matches!(name, "main" | "master" | "develop" | "development") {
            return Err("Refusing unsafe or protected branch deletion".into());
        }
        let head = self.repo.head().map_err(|e| e.to_string())?;
        if !head.is_branch() || head.shorthand().map_err(|e| e.to_string())? == name {
            return Err("Cannot delete the current branch or detached HEAD".into());
        }
        let current = head.peel_to_commit().map_err(|e| e.to_string())?.id();
        let manager = crate::worktree_manager::WorktreeManager::discover(&self.root)
            .map_err(|e| e.to_string())?;
        let entries = manager.list().map_err(|e| e.to_string())?;
        if entries
            .iter()
            .any(|entry| entry.branch.as_deref() == Some(name))
        {
            return Err("Branch is checked out in another worktree; cannot delete".into());
        }
        let mut branch = self
            .repo
            .find_branch(name, BranchType::Local)
            .map_err(|e| e.to_string())?;
        let tip = branch
            .get()
            .peel_to_commit()
            .map_err(|e| e.to_string())?
            .id();
        if tip != current
            && !self
                .repo
                .graph_descendant_of(current, tip)
                .map_err(|e| e.to_string())?
        {
            return Err("Branch has unmerged commits; refusing history loss".into());
        }
        if let Some(expected) = expected {
            let reference = format!("refs/heads/{name}");
            let mut tx = self.repo.transaction().map_err(|e| e.to_string())?;
            tx.lock_ref(&reference).map_err(|e| e.to_string())?;
            self.exact_graph_ref(&reference, expected)?;
            if tip.to_string() != expected {
                return Err("Branch tip changed after review".into());
            }
            if manager.list().map_err(|e| e.to_string())?.iter()
                .any(|entry| entry.branch.as_deref() == Some(name)) {
                return Err("Branch has a worktree owner; refusing deletion".into());
            }
            let current_head = self.repo.head().and_then(|head| head.peel_to_commit()).map_err(|e| e.to_string())?.id();
            if current_head != current { return Err("HEAD changed after review".into()); }
            tx.remove(&reference).map_err(|e| e.to_string())?;
            tx.commit().map_err(|e| e.to_string())?;
        } else {
            branch.delete().map_err(|e| format!("Git branch delete refused: {e}"))?;
        }
        Ok(format!(
            "Deleted merged inactive local branch {name}; worktrees and remote branches unchanged"
        ))
    }

    pub fn switch_branch(&self, branch: &str) -> Result<(), String> {
        self.switch_branch_impl(branch, None)
    }

    pub fn switch_reviewed_branch(&self, branch: &str, expected_oid: &str) -> Result<(), String> {
        self.switch_branch_impl(branch, Some(expected_oid))
    }

    fn switch_branch_impl(&self, branch: &str, expected_oid: Option<&str>) -> Result<(), String> {
        if expected_oid.is_some() && self.repo.state() != git2::RepositoryState::Clean {
            return Err("Finish the current Git operation before switching branches".into());
        }
        if !valid_branch(branch) {
            return Err("Invalid local branch name".into());
        }
        // This guard must run in the Git worker, not only in the GPUI
        // selection handler: worktrees can change after a menu is displayed.
        let checkout = crate::worktree_manager::WorktreeManager::discover(&self.root)
            .map_err(|error| format!("Cannot inspect Git worktrees: {error}"))?;
        let worktrees = checkout
            .list()
            .map_err(|error| format!("Cannot inspect Git worktrees: {error}"))?;
        if worktrees
            .iter()
            .any(|entry| entry.branch.as_deref() == Some(branch) && entry.path != self.root)
        {
            return Err(format!(
                "Branch {branch} is already checked out in another worktree; open its workspace instead"
            ));
        }
        let mut options = StatusOptions::new();
        options.include_untracked(true).recurse_untracked_dirs(true);
        if !self
            .repo
            .statuses(Some(&mut options))
            .map_err(|e| e.to_string())?
            .is_empty()
        {
            return Err(
                "Save, commit, or stash working tree/index changes before switching branch".into(),
            );
        }
        let target = self
            .repo
            .find_branch(branch, BranchType::Local)
            .map_err(|error| error.to_string())?;
        let target = target
            .get()
            .peel_to_commit()
            .map_err(|error| error.to_string())?;
        if let Some(expected) = expected_oid {
            let reviewed = self.exact_graph_ref(&format!("refs/heads/{branch}"), expected)?;
            if target.id() != reviewed {
                return Err("Branch tip changed after selection; refresh Source Control".into());
            }
        }
        let mut checkout = CheckoutBuilder::new();
        checkout.safe().recreate_missing(false);
        self.repo
            .checkout_tree(target.as_object(), Some(&mut checkout))
            .map_err(|error| error.to_string())?;
        self.repo
            .set_head(&format!("refs/heads/{branch}"))
            .map_err(|error| error.to_string())
    }

    /// Move the *currently checked-out local branch* forward to another
    /// local branch. This is a real merge for fast-forward histories; it
    /// never creates a conflict index, overwrites dirty files, rebases,
    /// makes a force update, or changes the currently selected branch name.
    /// Divergent histories require a separate explicit conflict workflow.
    pub fn merge_fast_forward(&self, source: &str) -> Result<String, String> {
        if !valid_branch(source) {
            return Err("Enter a valid local source branch".into());
        }
        let mut options = StatusOptions::new();
        options.include_untracked(true).recurse_untracked_dirs(true);
        if !self
            .repo
            .statuses(Some(&mut options))
            .map_err(|e| e.to_string())?
            .is_empty()
        {
            return Err(
                "Merge refused: working tree/index must be clean (including untracked files)"
                    .into(),
            );
        }
        let head = self.repo.head().map_err(|e| e.to_string())?;
        if !head.is_branch() {
            return Err("Merge requires a checked-out local branch".into());
        }
        let name = head
            .shorthand()
            .map_err(|_| "Current local branch is unnamed")?
            .to_string();
        let current = head.peel_to_commit().map_err(|e| e.to_string())?;
        let target = self
            .repo
            .find_branch(source, BranchType::Local)
            .map_err(|e| e.to_string())?
            .get()
            .peel_to_commit()
            .map_err(|e| e.to_string())?;
        if target.id() == current.id() {
            return Ok(format!("{name} is already up to date with {source}"));
        }
        if !self
            .repo
            .graph_descendant_of(target.id(), current.id())
            .map_err(|e| e.to_string())?
        {
            return Err(format!("{source} has diverged from {name}; automatic fast-forward is unavailable. Use the existing conflict merge workflow."));
        }
        let mut checkout = CheckoutBuilder::new();
        checkout.safe().recreate_missing(false);
        self.repo
            .checkout_tree(target.as_object(), Some(&mut checkout))
            .map_err(|e| format!("Merge checkout refused: {e}"))?;
        // HEAD remains symbolic and attached to the same local branch.
        self.repo
            .find_reference(&format!("refs/heads/{name}"))
            .map_err(|e| e.to_string())?
            .set_target(target.id(), "Alera GPUI explicit fast-forward merge")
            .map_err(|e| format!("Could not advance branch ref after checkout: {e}"))?;
        Ok(format!(
            "Fast-forwarded {name} to {source} ({})",
            &target.id().to_string()[..8]
        ))
    }

    /// Merge a source local branch without opening a conflict index. Divergent
    /// histories are three-way merged in memory and committed only if the
    /// entire tree resolves automatically; dirty worktrees are not touched.
    pub fn merge_without_conflicts(&self, source: &str) -> Result<String, String> {
        if !valid_branch(source) {
            return Err("Enter a valid local source branch".into());
        }
        self.require_clean_worktree()?;
        let head = self.repo.head().map_err(|e| e.to_string())?;
        if !head.is_branch() {
            return Err("Merge requires a checked-out local branch".into());
        }
        let current_name = head.shorthand().map_err(|e| e.to_string())?.to_owned();
        let ours = head.peel_to_commit().map_err(|e| e.to_string())?;
        let theirs = self
            .repo
            .find_branch(source, BranchType::Local)
            .map_err(|e| e.to_string())?
            .get()
            .peel_to_commit()
            .map_err(|e| e.to_string())?;
        if ours.id() == theirs.id()
            || self
                .repo
                .graph_descendant_of(ours.id(), theirs.id())
                .map_err(|e| e.to_string())?
        {
            return Ok(format!("{current_name} already contains {source}"));
        }
        if self
            .repo
            .graph_descendant_of(theirs.id(), ours.id())
            .map_err(|e| e.to_string())?
        {
            drop(head);
            return self.merge_fast_forward(source);
        }
        let ancestor_id = self
            .repo
            .merge_base(ours.id(), theirs.id())
            .map_err(|_| "Merge refused: branches have no common ancestor".to_owned())?;
        let ancestor = self
            .repo
            .find_commit(ancestor_id)
            .map_err(|e| e.to_string())?
            .tree()
            .map_err(|e| e.to_string())?;
        let ours_tree = ours.tree().map_err(|e| e.to_string())?;
        let theirs_tree = theirs.tree().map_err(|e| e.to_string())?;
        let mut proposed = self
            .repo
            .merge_trees(&ancestor, &ours_tree, &theirs_tree, None)
            .map_err(|e| format!("Cannot calculate merge: {e}"))?;
        if proposed.has_conflicts() {
            return Err(format!("Merge refused: {source} conflicts with {current_name}. No files or refs were modified."));
        }
        let merged_tree_id = proposed
            .write_tree_to(&self.repo)
            .map_err(|e| e.to_string())?;
        let merged_tree = self
            .repo
            .find_tree(merged_tree_id)
            .map_err(|e| e.to_string())?;
        // Obtain author information before ever modifying the worktree.
        let identity = self.repo.signature().map_err(|_| {
            "Configure Git user.name/user.email before creating a merge commit".to_owned()
        })?;
        let mut preflight = CheckoutBuilder::new();
        preflight.safe().dry_run();
        self.repo
            .checkout_tree(merged_tree.as_object(), Some(&mut preflight))
            .map_err(|e| format!("Merge checkout preflight refused: {e}"))?;
        self.require_clean_worktree()?;
        let mut checkout = CheckoutBuilder::new();
        checkout.safe().recreate_missing(false);
        self.repo
            .checkout_tree(merged_tree.as_object(), Some(&mut checkout))
            .map_err(|e| format!("Merge checkout refused; branch ref unchanged: {e}"))?;
        let mut index = self.repo.index().map_err(|e| e.to_string())?;
        index.read_tree(&merged_tree).map_err(|e| e.to_string())?;
        index.write().map_err(|e| e.to_string())?;
        let message = format!("Merge branch '{source}' into {current_name}");
        let commit_id = self
            .repo
            .commit(
                Some("HEAD"),
                &identity,
                &identity,
                &message,
                &merged_tree,
                &[&ours, &theirs],
            )
            .map_err(|e| format!("Could not commit merge; merged changes remain staged: {e}"))?;
        Ok(format!(
            "Merged {source} into {current_name} ({})",
            &commit_id.to_string()[..8]
        ))
    }

    /// Fetch through the system Git credential helper (libgit2 in this
    /// workspace has HTTPS/SSH disabled). Auto Fetch is noninteractive; users
    /// must authenticate through their normal Git tooling if required.
    pub fn fetch_current_remote(&self) -> Result<(), String> {
        let remote_name = self
            .repo
            .find_remote("origin")
            .map(|_| "origin".to_string())
            .or_else(|_| {
                self.repo
                    .remotes()
                    .map_err(|e| e.to_string())
                    .and_then(|names| {
                        names
                            .iter()
                            .find_map(|name| name.ok().flatten())
                            .map(ToString::to_string)
                            .ok_or("No configured Git remote".to_string())
                    })
            })?;
        self.fetch_named_remote(&remote_name)
    }

    fn fetch_named_remote(&self, remote_name: &str) -> Result<(), String> {
        // -- separates even a remote whose configured name resembles an
        // option. Do not pass Git stderr to the UI: URLs may embed secrets.
        self.exact_remote_git(
            &[
                "-c",
                "credential.interactive=never",
                "fetch",
                "--",
                remote_name,
            ],
        )
        .map(|_| ())
        .map_err(|_| {
            "Git Fetch failed; check configured remote and noninteractive credentials".into()
        })
    }
}

fn valid_branch(branch: &str) -> bool {
    !branch.is_empty()
        && branch.len() <= 255
        && !branch.contains(['\0', '\n', '\r', ' ', '~', '^', ':', '?', '*', '[', '\\'])
        && !branch.contains("..")
        && !branch.contains("@{")
        && !branch.ends_with('.')
        && !branch.starts_with('/')
        && !branch.ends_with('/')
}

#[cfg(test)]
#[path = "git_actions_tests.rs"]
mod tests;
