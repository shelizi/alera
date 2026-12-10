//! Explicit, worktree-scoped Git writers. The GPUI render path never calls
//! this module; a native click starts a bounded background operation.
//! No command invokes reset --hard or a shell. Guarded history
//! operations preserve a preflighted backup and refuse published rewrites.
//! A soft reset uses atomic compare-and-swap to preserve the index/worktree.
//! Merges use explicit local git2 operations and refuse unresolved conflicts.
use alera_core::git_cli::git_in_dir;

mod tracked_discard;
pub use tracked_discard::{GitTrackedDiscardFile, GitTrackedDiscardPlan};
use git2::{build::CheckoutBuilder, BranchType, Delta, Index, Oid, Repository, StatusOptions};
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
    {
        use std::ffi::c_void;
        use std::os::windows::ffi::OsStrExt;
        #[repr(C)]
        struct FileOperation {
            hwnd: isize,
            function: u32,
            from: *const u16,
            to: *const u16,
            flags: u16,
            aborted: i32,
            name_mappings: *mut c_void,
            progress_title: *const u16,
        }
        #[link(name = "shell32")]
        unsafe extern "system" {
            fn SHFileOperationW(operation: *mut FileOperation) -> i32;
        }
        let names: Vec<u16> = path.as_os_str().encode_wide().chain([0, 0]).collect();
        let mut operation = FileOperation {
            hwnd: 0,
            function: 3, // FO_DELETE, with FOF_ALLOWUNDO -> recycle bin
            from: names.as_ptr(),
            to: std::ptr::null(),
            flags: 0x0040 | 0x0010 | 0x0400, // ALLOWUNDO, NOCONFIRMATION, NOERRORUI
            aborted: 0,
            name_mappings: std::ptr::null_mut(),
            progress_title: std::ptr::null(),
        };
        let result = unsafe { SHFileOperationW(&mut operation) };
        if result != 0 || operation.aborted != 0 {
            return Err(format!(
                "Windows Recycle Bin refused operation (code {result}, aborted {})",
                operation.aborted
            ));
        }
        Ok(())
    }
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

    pub fn draft_commit_message(&self) -> Result<GitCommitMessageDraft, String> {
        if self.repo.state() != git2::RepositoryState::Clean {
            return Err("Resolve the in-progress Git operation before drafting a commit".into());
        }
        let head = self.repo.head().map_err(|error| error.to_string())?;
        if !head.is_branch() {
            return Err("Commit drafts require an active local branch".into());
        }
        let commit = head.peel_to_commit().map_err(|error| error.to_string())?;
        let tree = commit.tree().map_err(|error| error.to_string())?;
        let index = self.repo.index().map_err(|error| error.to_string())?;
        if index.has_conflicts() {
            return Err("Resolve staged conflicts before drafting a commit".into());
        }
        let diff = self
            .repo
            .diff_tree_to_index(Some(&tree), Some(&index), None)
            .map_err(|error| error.to_string())?;
        let mut changes = Vec::new();
        for change in diff.deltas() {
            if changes.len() == 256 {
                return Err("Offline commit draft supports at most 256 staged files".into());
            }
            let path = if change.status() == Delta::Deleted {
                change.old_file().path()
            } else {
                change.new_file().path()
            }
            .ok_or("Staged change has no usable path")?;
            let display = path
                .to_string_lossy()
                .chars()
                .map(|ch| if ch.is_control() { ' ' } else { ch })
                .take(80)
                .collect::<String>();
            changes.push((change.status(), display.trim().to_string()));
        }
        if changes.is_empty() {
            return Err("Stage at least one file before drafting a commit message".into());
        }
        let text = if changes.len() == 1 {
            let (status, path) = &changes[0];
            let action = match status {
                Delta::Added => "Add",
                Delta::Deleted => "Remove",
                Delta::Renamed => "Rename",
                _ => "Update",
            };
            format!("{action} {path}")
        } else {
            let verb = if changes.iter().all(|(status, _)| *status == Delta::Added) {
                "Add"
            } else if changes.iter().all(|(status, _)| *status == Delta::Deleted) {
                "Remove"
            } else {
                "Update"
            };
            format!("{verb} {} staged files", changes.len())
        };
        Ok(GitCommitMessageDraft {
            text,
            staged_files: changes.len(),
            head_oid: commit.id().to_string(),
        })
    }

    pub fn preview_rebase_onto_branch(&self, target: &str) -> Result<GitRebasePreview, String> {
        if !valid_branch(target) {
            return Err("Rebase target must be an exact local branch name".into());
        }
        if self.repo.state() != git2::RepositoryState::Clean {
            return Err("Finish or abort the in-progress Git operation before Rebase".into());
        }
        self.require_clean_worktree().map_err(|_| {
            "Rebase requires a clean index and worktree, including untracked files".to_string()
        })?;
        let head = self.repo.head().map_err(|error| error.to_string())?;
        if !head.is_branch() {
            return Err("Rebase requires a checked-out local branch".into());
        }
        let current_branch = head
            .shorthand()
            .map_err(|_| "Cannot identify the current local branch")?
            .to_owned();
        if !valid_branch(&current_branch)
            || matches!(
                current_branch.as_str(),
                "main" | "master" | "develop" | "development"
            )
        {
            return Err("Rebase is disabled for protected or invalid current branches".into());
        }
        if target == current_branch {
            return Err("Select a different local branch to Rebase onto".into());
        }
        let current_oid = head
            .peel_to_commit()
            .map_err(|error| error.to_string())?
            .id();
        let onto_oid = self
            .repo
            .find_branch(target, BranchType::Local)
            .map_err(|_| "Selected local Rebase target is missing".to_string())?
            .get()
            .peel_to_commit()
            .map_err(|error| error.to_string())?
            .id();
        let base = self
            .repo
            .merge_base(current_oid, onto_oid)
            .map_err(|_| "Rebase requires a common ancestor".to_string())?;
        if base == onto_oid {
            return Err(
                "Current branch already contains the selected branch; Rebase is unnecessary".into(),
            );
        }
        if base == current_oid {
            return Err(
                "Selected branch already contains current HEAD; use Fast-forward, not Rebase"
                    .into(),
            );
        }
        let local = self
            .repo
            .find_branch(&current_branch, BranchType::Local)
            .map_err(|error| error.to_string())?;
        let upstream = match local.upstream() {
            Ok(branch) => Some(
                branch
                    .get()
                    .peel_to_commit()
                    .map_err(|_| "Configured upstream is not a commit".to_string())?
                    .id(),
            ),
            Err(error) if error.code() == git2::ErrorCode::NotFound => None,
            Err(error) => return Err(format!("Cannot validate the configured upstream: {error}")),
        };
        if let Some(published) = upstream {
            let current_contains = published == current_oid
                || self
                    .repo
                    .graph_descendant_of(current_oid, published)
                    .map_err(|error| error.to_string())?;
            let base_contains = published == base
                || self
                    .repo
                    .graph_descendant_of(base, published)
                    .map_err(|error| error.to_string())?;
            if !current_contains || !base_contains {
                return Err(
                    "Rebase would replay commits already published upstream; refusing rewrite"
                        .into(),
                );
            }
        }
        let mut walk = self.repo.revwalk().map_err(|error| error.to_string())?;
        walk.set_sorting(git2::Sort::TOPOLOGICAL | git2::Sort::REVERSE)
            .map_err(|error| error.to_string())?;
        walk.push(current_oid).map_err(|error| error.to_string())?;
        walk.hide(base).map_err(|error| error.to_string())?;
        let mut commits = Vec::new();
        for oid in walk {
            let oid = oid.map_err(|error| error.to_string())?;
            let commit = self
                .repo
                .find_commit(oid)
                .map_err(|error| error.to_string())?;
            if commit.parent_count() != 1 {
                return Err(
                    "Rebase of merge commits or roots requires an external Git tool".into(),
                );
            }
            if commits.len() >= 64 {
                return Err("Native Rebase is limited to at most 64 local linear commits".into());
            }
            commits.push((
                oid.to_string(),
                commit
                    .summary()
                    .ok()
                    .flatten()
                    .unwrap_or("(no subject)")
                    .chars()
                    .take(110)
                    .collect(),
            ));
        }
        if commits.is_empty() {
            return Err("There are no local commits to Rebase".into());
        }
        self.repo
            .signature()
            .map_err(|_| "Configure Git user.name and user.email before Rebase".to_string())?;
        Ok(GitRebasePreview {
            current_branch,
            current_oid: current_oid.to_string(),
            onto_branch: target.to_owned(),
            onto_oid: onto_oid.to_string(),
            merge_base_oid: base.to_string(),
            upstream_oid: upstream.map(|oid| oid.to_string()),
            commits,
        })
    }

    /// Before any replay, retain a reachable original HEAD in a namespaced
    /// recovery ref. Revalidate both branch tips and upstream immediately
    /// before execution. The existing Rust Core rebase aborts on conflict.
    pub fn apply_rebase_preview(&self, plan: &GitRebasePreview) -> Result<String, String> {
        let fresh = self.preview_rebase_onto_branch(&plan.onto_branch)?;
        if &fresh != plan {
            return Err(
                "Rebase preview is stale: HEAD, target, upstream or worktree changed".into(),
            );
        }
        let backup = format!("refs/alera/native-rebase-backup/{}", plan.current_oid);
        let previous = Oid::from_str(&plan.current_oid).map_err(|error| error.to_string())?;
        match self.repo.find_reference(&backup) {
            Ok(existing) if existing.target() == Some(previous) => {}
            Ok(_) => return Err("Rebase backup name already exists with a different commit".into()),
            Err(error) if error.code() == git2::ErrorCode::NotFound => {
                self.repo
                    .reference(&backup, previous, false, "alera native rebase safety")
                    .map_err(|error| format!("Cannot create Rebase recovery reference: {error}"))?;
            }
            Err(error) => return Err(format!("Cannot validate Rebase backup: {error}")),
        }
        let workspace = self
            .root
            .to_str()
            .ok_or("Rebase requires a Unicode workspace path")?;
        // Pin the reviewed commit ID, not a branch name that can move
        // between preflight and libgit2's rebase initialization.
        alera_core::git::rebase_onto(workspace, &plan.onto_oid).map_err(|error| {
            format!("Rebase stopped: {error}. Original HEAD is saved at {backup}")
        })?;
        let current = self.repo.head().map_err(|error| {
            format!("Rebase finished but HEAD cannot be verified: {error}; backup {backup}")
        })?;
        if current.shorthand().ok() != Some(plan.current_branch.as_str())
            || self.repo.state() != git2::RepositoryState::Clean
        {
            return Err(format!("Rebase finished in an unexpected state; review before further changes. Backup: {backup}"));
        }
        Ok(format!(
            "Rebased {} onto {} ({} local commit(s)); original tip kept in {}",
            plan.current_branch,
            plan.onto_branch,
            plan.commits.len(),
            backup
        ))
    }

    pub fn preview_soft_reset(&self, sha: &str) -> Result<GitSoftResetPreview, String> {
        if sha.len() != 40 || !sha.bytes().all(|byte| byte.is_ascii_hexdigit()) {
            return Err("Soft reset requires a full 40-character commit hash".into());
        }
        if self.repo.state() != git2::RepositoryState::Clean {
            return Err("Finish or abort the current Git operation before resetting".into());
        }
        self.require_clean_worktree().map_err(|_| {
            "Soft reset requires a clean worktree and index, including untracked files".to_string()
        })?;
        let head = self.repo.head().map_err(|error| error.to_string())?;
        if !head.is_branch() {
            return Err("Soft reset requires a checked-out local branch".into());
        }
        let branch = head
            .shorthand()
            .map_err(|_| "Cannot identify current local branch")?
            .to_owned();
        if !valid_branch(&branch)
            || matches!(
                branch.as_str(),
                "main" | "master" | "develop" | "development"
            )
        {
            return Err("Soft reset is disabled on protected or invalid branches".into());
        }
        let current = head
            .peel_to_commit()
            .map_err(|error| error.to_string())?
            .id();
        let target = Oid::from_str(sha).map_err(|error| error.to_string())?;
        let target_commit = self
            .repo
            .find_commit(target)
            .map_err(|_| "Selected reset commit is not available".to_string())?;
        if target == current
            || !self
                .repo
                .graph_descendant_of(current, target)
                .map_err(|error| error.to_string())?
        {
            return Err("Soft reset only permits an older ancestor of the current HEAD".into());
        }
        let (removed_commits, behind) = self
            .repo
            .graph_ahead_behind(current, target)
            .map_err(|error| error.to_string())?;
        if behind != 0 || removed_commits == 0 || removed_commits > 512 {
            return Err(
                "Soft reset refuses non-ancestor targets or more than 512 rewritten commits".into(),
            );
        }
        let local = self
            .repo
            .find_branch(&branch, BranchType::Local)
            .map_err(|error| error.to_string())?;
        let upstream = match local.upstream() {
            Ok(upstream) => Some(
                upstream
                    .get()
                    .peel_to_commit()
                    .map_err(|_| "Configured upstream is not a valid commit".to_string())?
                    .id(),
            ),
            Err(error) if error.code() == git2::ErrorCode::NotFound => None,
            Err(error) => return Err(format!("Cannot verify configured upstream: {error}")),
        };
        if let Some(remote) = upstream {
            let current_contains_remote = remote == current
                || self
                    .repo
                    .graph_descendant_of(current, remote)
                    .map_err(|error| error.to_string())?;
            let target_contains_remote = remote == target
                || self
                    .repo
                    .graph_descendant_of(target, remote)
                    .map_err(|error| error.to_string())?;
            if !current_contains_remote || !target_contains_remote {
                return Err(
                    "Soft reset would rewrite published or divergent upstream history".into(),
                );
            }
        }
        Ok(GitSoftResetPreview {
            current_branch: branch,
            current_oid: current.to_string(),
            target_oid: target.to_string(),
            target_subject: target_commit
                .summary()
                .ok()
                .flatten()
                .unwrap_or("(no subject)")
                .chars()
                .take(110)
                .collect(),
            removed_commits,
            upstream_oid: upstream.map(|id| id.to_string()),
        })
    }

    pub fn apply_soft_reset(&self, plan: &GitSoftResetPreview) -> Result<String, String> {
        let fresh = self.preview_soft_reset(&plan.target_oid)?;
        if &fresh != plan {
            return Err("Soft reset preview is stale; refresh and review again".into());
        }
        let branch_ref = format!("refs/heads/{}", plan.current_branch);
        let reflog_message = format!(
            "alera native soft reset: {} to {}",
            &plan.current_oid[..8],
            &plan.target_oid[..8],
        );
        git_in_dir(
            &self.root,
            &[
                "update-ref",
                "-m",
                &reflog_message,
                &branch_ref,
                &plan.target_oid,
                &plan.current_oid,
            ],
        )
        .map_err(|_| {
            "Atomic soft reset refused: branch advanced or Git ref is locked".to_string()
        })?;
        Ok(format!(
            "Soft reset {} from {} to {}; index and worktree untouched (reflog available)",
            plan.current_branch,
            &plan.current_oid[..8],
            &plan.target_oid[..8]
        ))
    }

    /// Reset HEAD and the index to a reviewed unpublished ancestor while
    /// leaving all working files untouched. A recovery ref is retained in
    /// case Git fails after beginning its own mixed-reset transaction.
    pub fn apply_mixed_reset(&self, plan: &GitSoftResetPreview) -> Result<String, String> {
        let fresh = self.preview_soft_reset(&plan.target_oid)?;
        if &fresh != plan {
            return Err("Mixed Reset preview is stale; refresh and review again".into());
        }
        let previous = Oid::from_str(&plan.current_oid).map_err(|error| error.to_string())?;
        let target = self
            .repo
            .find_commit(Oid::from_str(&plan.target_oid).map_err(|error| error.to_string())?)
            .map_err(|error| error.to_string())?;
        let backup = format!("refs/alera/native-mixed-reset-backup/{}", plan.current_oid);
        match self.repo.find_reference(&backup) {
            Ok(existing) if existing.target() == Some(previous) => {}
            Ok(_) => return Err("Mixed Reset backup already points to a different commit".into()),
            Err(error) if error.code() == git2::ErrorCode::NotFound => {
                self.repo
                    .reference(&backup, previous, false, "alera native mixed reset safety")
                    .map_err(|error| format!("Cannot create Mixed Reset recovery ref: {error}"))?;
            }
            Err(error) => return Err(format!("Cannot validate Mixed Reset recovery ref: {error}")),
        }
        self.repo
            .reset(target.as_object(), git2::ResetType::Mixed, None)
            .map_err(|error| {
                format!(
                    "Mixed Reset failed: {error}. Review Git state; original HEAD is at {backup}"
                )
            })?;
        let head = self.repo.head().map_err(|error| {
            format!("Cannot verify HEAD after Mixed Reset: {error}; backup {backup}")
        })?;
        let tree = self
            .repo
            .index()
            .and_then(|mut index| index.write_tree())
            .map_err(|error| {
                format!("Cannot verify Index after Mixed Reset: {error}; backup {backup}")
            })?;
        if head.shorthand().ok() != Some(plan.current_branch.as_str())
            || head.target() != Some(target.id())
            || tree != target.tree_id()
        {
            return Err(format!(
                "Mixed Reset ended in an unexpected state. Review before further changes; backup {backup}"
            ));
        }
        Ok(format!(
            "Mixed Reset {} from {} to {}; Index updated and working files preserved. Backup: {}",
            plan.current_branch,
            &plan.current_oid[..8],
            &plan.target_oid[..8],
            backup
        ))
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
        let index = self.repo.index().map_err(|e| e.to_string())?;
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
            let bytes = fs::read(&full).map_err(|e| e.to_string())?;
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
        if paths.is_empty() || paths.len() > 120 {
            return Err("Select between 1 and 120 tracked changed files to restore".into());
        }
        let mut selected = std::collections::BTreeSet::new();
        for path in paths {
            selected.insert(self.relative(path, true)?);
        }
        let index = self.repo.index().map_err(|error| error.to_string())?;
        if index.has_conflicts() {
            return Err("Resolve merge conflicts before discarding tracked edits".into());
        }
        let mut arguments = vec![
            "--literal-pathspecs".to_owned(),
            "restore".to_owned(),
            "--worktree".to_owned(),
            "--".to_owned(),
        ];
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
            arguments.push(name.to_owned());
        }
        // One explicit command, exact relative paths after '--', no shell,
        // no --hard, no index/ref modifications.
        // Pin the repository and worktree explicitly; never fall back to a
        // parent repository if nested metadata disappears before Git starts.
        let current = Self::open(&self.root)?;
        let metadata = dunce::canonicalize(self.repo.path()).map_err(|e| e.to_string())?;
        if dunce::canonicalize(current.repo.path()).ok().as_ref() != Some(&metadata) {
            return Err("Git repository metadata changed".into());
        }
        let mut argv = vec!["--git-dir", metadata.to_str().ok_or("Non-Unicode Git metadata path")?,
            "--work-tree", self.root.to_str().ok_or("Non-Unicode Git worktree path")?];
        argv.extend(arguments.iter().map(String::as_str));
        git_in_dir(&self.root, &argv).map_err(|error| {
            format!("Git worktree restore failed; inspect Git status before retrying: {error}")
        })?;
        Ok(selected.len())
    }

    /// Validate the entire selection before modifying the index. A failure
    /// must not leave a partially staged batch.
    pub fn stage_files(&self, paths: &[PathBuf]) -> Result<usize, String> {
        if paths.is_empty() || paths.len() > 120 {
            return Err("Select between 1 and 120 files to stage".into());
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
        if paths.is_empty() || paths.len() > 120 {
            return Err("Select between 1 and 120 files to unstage".into());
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
mod tests {
    use super::*;
    use git2::Signature;

    fn repo_fixture() -> (tempfile::TempDir, GitActions) {
        let dir = tempfile::tempdir().unwrap();
        let repo = Repository::init(dir.path()).unwrap();
        // Keep disposable Windows test checkouts byte-for-byte LF; the
        // developer's global Git autocrlf must not contaminate fixtures.
        repo.config()
            .unwrap()
            .set_bool("core.autocrlf", false)
            .unwrap();
        fs::write(dir.path().join("a.txt"), "before").unwrap();
        let mut index = repo.index().unwrap();
        index.add_path(Path::new("a.txt")).unwrap();
        let tree = repo.find_tree(index.write_tree().unwrap()).unwrap();
        let sig = Signature::now("Fixture", "fixture@example.invalid").unwrap();
        repo.commit(Some("HEAD"), &sig, &sig, "initial", &tree, &[])
            .unwrap();
        index.write().unwrap();
        drop(tree);
        drop(repo);
        let root = dunce::canonicalize(dir.path()).unwrap();
        let actions = GitActions::open(&root).unwrap();
        (dir, actions)
    }

    fn soft_reset_fixture() -> (tempfile::TempDir, GitActions, Oid, Oid) {
        let (dir, actions) = repo_fixture();
        let root = actions.root.clone();
        drop(actions);
        let repo = Repository::open(&root).unwrap();
        let first = repo.head().unwrap().peel_to_commit().unwrap();
        repo.branch("feature/reset", &first, false).unwrap();
        repo.set_head("refs/heads/feature/reset").unwrap();
        fs::write(root.join("a.txt"), "after").unwrap();
        let mut index = repo.index().unwrap();
        index.add_path(Path::new("a.txt")).unwrap();
        index.write().unwrap();
        let tree = repo.find_tree(index.write_tree().unwrap()).unwrap();
        let sig = Signature::now("Fixture", "fixture@example.invalid").unwrap();
        let second = repo
            .commit(Some("HEAD"), &sig, &sig, "second", &tree, &[&first])
            .unwrap();
        let first_oid = first.id();
        drop(tree);
        drop(first);
        drop(repo);
        (dir, GitActions::open(&root).unwrap(), first_oid, second)
    }


    #[test]
    fn graph_named_ref_dialog_operations_validate_source_and_preserve_dirty_checkout() {
        let (_dir,actions,first,second)=soft_reset_fixture();
        let repo=&actions.repo;
        repo.config().unwrap().set_str("user.name","Fixture").unwrap();
        repo.config().unwrap().set_str("user.email","fixture@example.invalid").unwrap();
        let source=GitGraphArchiveSource{commit_oid:first.to_string(),reference:None};
        fs::write(actions.root.join("a.txt"),"dirty editor content").unwrap();
        let original_index=fs::read(repo.path().join("index")).unwrap();
        let branch=GitGraphNamedOperation::Branch;
        assert!(!branch.valid_name("bad branch"));
        assert!(!branch.valid_name("HEAD"));
        actions.apply_graph_named_operation(&source,&branch,"graph/source").unwrap();
        assert!(actions.apply_graph_named_operation(&source,&branch,"graph/source").is_err());
        let annotation="Release notes\nSecond line".to_owned();
        let tag=GitGraphNamedOperation::AnnotatedTag{message:annotation.clone()};
        assert!(actions.apply_graph_named_operation(&source,&GitGraphNamedOperation::AnnotatedTag{message:" ".into()},"empty-tag").is_err());
        actions.apply_graph_named_operation(&source,&tag,"graph-release").unwrap();
        let raw=repo.find_reference("refs/tags/graph-release").unwrap().target().unwrap();
        assert_ne!(raw,first);
        let annotated=repo.find_tag(raw).unwrap();
        assert_eq!(annotated.target_id(),first);
        assert_eq!(annotated.message().unwrap().unwrap().trim_end(),annotation);
        assert!(actions.apply_graph_named_operation(&source,&tag,"graph-release").is_err());
        let reference="refs/heads/graph/source";
        let reviewed=GitGraphArchiveSource{commit_oid:first.to_string(),reference:Some((reference.into(),first.to_string()))};
        repo.reference(reference,second,true,"moved after review").unwrap();
        assert!(actions.apply_graph_named_operation(&reviewed,&GitGraphNamedOperation::Rename{owned:false},"graph/renamed").is_err());
        repo.reference(reference,first,true,"restore fixture").unwrap();
        actions.apply_graph_named_operation(&reviewed,&GitGraphNamedOperation::Rename{owned:false},"graph/renamed").unwrap();
        assert!(repo.find_reference(reference).is_err());
        assert_eq!(repo.find_reference("refs/heads/graph/renamed").unwrap().target(),Some(first));
        assert_eq!(repo.head().unwrap().target(),Some(second));
        assert_eq!(fs::read(repo.path().join("index")).unwrap(),original_index);
        assert_eq!(fs::read_to_string(actions.root.join("a.txt")).unwrap(),"dirty editor content");
    }

    #[test]
    fn reviewed_graph_repository_refuses_parent_fallback_and_creates_refs_only_in_nested_repo() {
        let (_dir, actions, first, second) = soft_reset_fixture();
        let nested = actions.root.join("nested").join("repo");
        fs::create_dir_all(&nested).unwrap();
        // A normal folder in the parent repository is not a nested repo.
        assert!(GitActions::open_reviewed_graph_repository(&actions.root, Some("nested/repo")).is_err());
        assert!(GitActions::open_reviewed_graph_repository(&actions.root, Some("../outside")).is_err());
        assert!(GitActions::open_reviewed_graph_repository(&actions.root, Some("")).is_err());
        let repo = Repository::init(&nested).unwrap();
        repo.config().unwrap().set_str("user.name", "Nested Fixture").unwrap();
        repo.config().unwrap().set_str("user.email", "fixture@example.invalid").unwrap();
        let blob = repo.blob(b"nested only\n").unwrap();
        let mut builder = repo.treebuilder(None).unwrap();
        builder.insert("nested.txt", blob, 0o100644).unwrap();
        let tree = repo.find_tree(builder.write().unwrap()).unwrap();
        let sig = repo.signature().unwrap();
        let oid = repo.commit(Some("HEAD"), &sig, &sig, "nested commit", &tree, &[]).unwrap();
        let mut index = repo.index().unwrap();
        index.read_tree(&tree).unwrap();
        index.write().unwrap();
        let index_before = fs::read(repo.path().join("index")).unwrap();
        fs::write(nested.join("nested.txt"), b"dirty nested\n").unwrap();
        let parent_before = fs::read(actions.repo.path().join("index")).unwrap();
        // Same ref name in the parent is independent, not a collision.
        let branch = GitGraphNamedOperation::Branch;
        actions.apply_graph_named_operation(&GitGraphArchiveSource{commit_oid:first.to_string(),reference:None}, &branch, "same-name").unwrap();
        let scoped = GitActions::open_reviewed_graph_repository(&actions.root, Some("nested/repo")).unwrap();
        let source = GitGraphArchiveSource{commit_oid:oid.to_string(),reference:None};
        scoped.apply_graph_named_operation(&source, &branch, "same-name").unwrap();
        scoped.apply_graph_named_operation(&source, &GitGraphNamedOperation::LightweightTag, "nested-light").unwrap();
        scoped.apply_graph_named_operation(&source, &GitGraphNamedOperation::AnnotatedTag{message:"nested annotation".into()}, "nested-annotated").unwrap();
        assert!(scoped.apply_graph_named_operation(&source, &branch, "same-name").is_err());
        assert_eq!(repo.refname_to_id("refs/heads/same-name").unwrap(),oid);
        assert_eq!(repo.refname_to_id("refs/tags/nested-light").unwrap(),oid);
        assert_eq!(repo.find_reference("refs/tags/nested-annotated").unwrap().peel_to_commit().unwrap().id(),oid);
        assert_eq!(actions.repo.refname_to_id("refs/heads/same-name").unwrap(),first);
        assert!(actions.repo.find_reference("refs/tags/nested-light").is_err());
        assert!(actions.repo.find_reference("refs/tags/nested-annotated").is_err());
        assert_eq!(actions.repo.head().unwrap().target(),Some(second));
        assert_eq!(repo.head().unwrap().target(),Some(oid));
        assert_eq!(fs::read(repo.path().join("index")).unwrap(),index_before);
        assert_eq!(fs::read(actions.repo.path().join("index")).unwrap(),parent_before);
        assert_eq!(fs::read(nested.join("nested.txt")).unwrap(),b"dirty nested\n");
        assert!(!GitGraphNamedOperation::Worktree.allows_scoped_creation());
        assert!(!GitGraphNamedOperation::Rename{owned:false}.allows_scoped_creation());
    }

    #[test]
    fn graph_named_worktree_uses_reviewed_tag_and_keeps_dirty_primary() {
        let (_dir,actions,first,second)=soft_reset_fixture();
        let repo=&actions.repo;
        let tag=repo.tag("worktree-source",repo.find_commit(first).unwrap().as_object(),&Signature::now("Fixture","fixture@example.invalid").unwrap(),"reviewed",false).unwrap();
        let source=GitGraphArchiveSource{commit_oid:first.to_string(),reference:Some(("refs/tags/worktree-source".into(),tag.to_string()))};
        fs::write(actions.root.join("a.txt"),"dirty primary").unwrap();
        let index=fs::read(repo.path().join("index")).unwrap();
        actions.apply_graph_named_operation(&source,&GitGraphNamedOperation::Worktree,"graph/worktree").unwrap();
        let manager=crate::worktree_manager::WorktreeManager::discover(actions.root()).unwrap();
        let entry=manager.list().unwrap().into_iter().find(|entry|entry.branch.as_deref()==Some("graph/worktree")).unwrap();
        let created=Repository::open(&entry.path).unwrap();
        assert_eq!(created.head().unwrap().target(),Some(first));
        assert_eq!(fs::read_to_string(entry.path.join("a.txt")).unwrap(),"before");
        assert_eq!(repo.head().unwrap().target(),Some(second));
        assert_eq!(fs::read(repo.path().join("index")).unwrap(),index);
        assert_eq!(fs::read_to_string(actions.root.join("a.txt")).unwrap(),"dirty primary");
        assert!(actions.apply_graph_named_operation(&source,&GitGraphNamedOperation::Worktree,"graph/worktree").is_err());
    }


    #[test]
    fn graph_working_discard_rechecks_exact_bytes_and_preserves_staging() {
        let (_dir,mut actions,_first,head)=soft_reset_fixture();
        fs::write(actions.root.join("a.txt"),"staged content").unwrap();
        actions.stage_file(Path::new("a.txt")).unwrap();
        fs::write(actions.root.join("a.txt"),"reviewed work edit").unwrap();
        fs::write(actions.root.join("untracked.txt"),"keep").unwrap();
        let plan=actions.preview_graph_working(GitGraphWorkingOperation::DiscardUnstaged).unwrap();
        assert_eq!(plan.files.len(),1);
        let index=fs::read(actions.repo.path().join("index")).unwrap();
        fs::write(actions.root.join("a.txt"),"changed after review").unwrap();
        assert!(actions.apply_graph_working(&plan,"").is_err());
        assert_eq!(fs::read_to_string(actions.root.join("a.txt")).unwrap(),"changed after review");
        fs::write(actions.root.join("a.txt"),"reviewed work edit").unwrap();
        actions.apply_graph_working(&plan,"").unwrap();
        assert_eq!(fs::read_to_string(actions.root.join("a.txt")).unwrap(),"staged content");
        assert_eq!(fs::read_to_string(actions.root.join("untracked.txt")).unwrap(),"keep");
        assert_eq!(actions.repo.head().unwrap().target(),Some(head));
        let mut idx=actions.repo.index().unwrap();idx.read(true).unwrap();
        assert_eq!(idx.write_tree().unwrap().to_string(),plan.index_tree);
        assert!(!index.is_empty());
    }

    #[test]
    fn graph_working_commit_is_exact_staged_tree_and_preserves_unstaged_bytes() {
        let (_dir,mut actions,_first,head)=soft_reset_fixture();
        actions.repo.config().unwrap().set_str("user.name","Fixture").unwrap();
        actions.repo.config().unwrap().set_str("user.email","fixture@example.invalid").unwrap();
        fs::write(actions.root.join("a.txt"),"staged original").unwrap();
        actions.stage_file(Path::new("a.txt")).unwrap();
        let plan=actions.preview_graph_working(GitGraphWorkingOperation::Commit).unwrap();
        fs::write(actions.root.join("a.txt"),"other staged bytes").unwrap();
        actions.stage_file(Path::new("a.txt")).unwrap();
        assert!(actions.apply_graph_working(&plan,"reviewed commit").is_err());
        assert_eq!(actions.repo.head().unwrap().target(),Some(head));
        fs::write(actions.root.join("a.txt"),"staged original").unwrap();
        actions.stage_file(Path::new("a.txt")).unwrap();
        fs::write(actions.root.join("a.txt"),"unstaged after review").unwrap();
        fs::write(actions.root.join("untracked.txt"),"keep").unwrap();
        actions.apply_graph_working(&plan,"reviewed commit").unwrap();
        let commit=actions.repo.head().unwrap().peel_to_commit().unwrap();
        assert_eq!(commit.parent_id(0).unwrap(),head);
        assert_eq!(commit.tree_id().to_string(),plan.index_tree);
        let blob=commit.tree().unwrap().get_path(Path::new("a.txt")).unwrap().id();
        assert_eq!(actions.repo.find_blob(blob).unwrap().content(),b"staged original");
        assert_eq!(fs::read_to_string(actions.root.join("a.txt")).unwrap(),"unstaged after review");
        assert_eq!(fs::read_to_string(actions.root.join("untracked.txt")).unwrap(),"keep");
    }

    #[test]
    fn graph_working_stash_refuses_stale_plan_and_saves_tracked_only() {
        let (_dir,mut actions,_first,head)=soft_reset_fixture();
        actions.repo.config().unwrap().set_str("user.name","Fixture").unwrap();
        actions.repo.config().unwrap().set_str("user.email","fixture@example.invalid").unwrap();
        fs::write(actions.root.join("a.txt"),"staged content").unwrap();
        actions.stage_file(Path::new("a.txt")).unwrap();
        fs::write(actions.root.join("a.txt"),"unstaged content").unwrap();
        fs::write(actions.root.join("untracked.txt"),"keep").unwrap();
        let plan=actions.preview_graph_working(GitGraphWorkingOperation::Stash).unwrap();
        fs::write(actions.root.join("a.txt"),"new edit").unwrap();
        assert!(actions.apply_graph_working(&plan,"").is_err());
        assert!(actions.repo.find_reference("refs/stash").is_err());
        fs::write(actions.root.join("a.txt"),"unstaged content").unwrap();
        actions.apply_graph_working(&plan,"").unwrap();
        assert_eq!(actions.repo.head().unwrap().target(),Some(head));
        assert_eq!(fs::read_to_string(actions.root.join("a.txt")).unwrap(),"after");
        assert_eq!(fs::read_to_string(actions.root.join("untracked.txt")).unwrap(),"keep");
        let stash=actions.repo.find_reference("refs/stash").unwrap().peel_to_commit().unwrap();
        let blob=stash.tree().unwrap().get_path(Path::new("a.txt")).unwrap().id();
        assert_eq!(actions.repo.find_blob(blob).unwrap().content(),b"unstaged content");
        let staged=stash.parent(1).unwrap().tree().unwrap().get_path(Path::new("a.txt")).unwrap().id();
        assert_eq!(actions.repo.find_blob(staged).unwrap().content(),b"staged content");
    }

    #[test]
    fn source_control_merge_reviews_literal_local_ref_without_graph_snapshot() {
        let (_dir,actions,_first,head)=soft_reset_fixture();
        let repo=&actions.repo;
        let incoming=graph_remote_commit(&actions,head,"reviewed source");
        repo.reference("refs/heads/topic",incoming,false,"fixture").unwrap();
        repo.reference("refs/tags/topic",head,false,"tag with same name").unwrap();
        repo.reference("refs/remotes/origin/topic",head,false,"remote with same short name").unwrap();
        repo.reference_symbolic("refs/heads/alias","refs/heads/topic",false,"symbolic branch").unwrap();
        let source=actions.graph_local_branch_source("topic").unwrap();
        assert_eq!(source.commit_oid,incoming.to_string());
        assert_eq!(source.reference,Some(("refs/heads/topic".into(),incoming.to_string())));
        for invalid in ["HEAD","topic~1","topic^","refs/tags/topic","origin/topic","alias","--force","missing"] {
            assert!(actions.graph_local_branch_source(invalid).is_err(),"{invalid}");
        }
        let plan=actions.preview_graph_commit_operation(&source.commit_oid,GitGraphCommitOperation::Merge).unwrap();
        repo.reference("refs/heads/topic",head,true,"branch moved after preview").unwrap();
        assert!(actions.apply_graph_commit_review(&plan,&source).is_err());
        assert_eq!(repo.head().unwrap().target(),Some(head));
        repo.reference("refs/heads/topic",incoming,true,"restore reviewed source").unwrap();
        actions.apply_graph_commit_review(&plan,&source).unwrap();
        assert_eq!(repo.head().unwrap().target(),Some(incoming));
        assert_eq!(repo.find_reference("refs/tags/topic").unwrap().target(),Some(head));
    }
    #[test]
    fn graph_merge_fast_forward_rejects_moved_source_and_dirty_worktree() {
        let (_dir,actions,_first,head)=soft_reset_fixture();
        let repo=&actions.repo;
        let next=graph_remote_commit(&actions,head,"incoming reviewed change");
        let reference="refs/heads/graph/merge-source";
        repo.reference(reference,next,false,"fixture").unwrap();
        let source=GitGraphArchiveSource{commit_oid:next.to_string(),reference:Some((reference.into(),next.to_string()))};
        let index=fs::read(repo.path().join("index")).unwrap();
        let plan=actions.preview_graph_commit_operation(&next.to_string(),GitGraphCommitOperation::Merge).unwrap();
        assert!(plan.fast_forward);
        assert_eq!(repo.head().unwrap().target(),Some(head));
        assert_eq!(fs::read(repo.path().join("index")).unwrap(),index);
        repo.reference(reference,head,true,"source moved").unwrap();
        assert!(actions.apply_graph_commit_review(&plan,&source).is_err());
        repo.reference(reference,next,true,"restore source").unwrap();
        fs::write(actions.root.join("a.txt"),"dirty worktree").unwrap();
        assert!(actions.apply_graph_commit_review(&plan,&source).is_err());
        fs::write(actions.root.join("a.txt"),"after").unwrap();
        actions.apply_graph_commit_review(&plan,&source).unwrap();
        assert_eq!(repo.head().unwrap().target(),Some(next));
        assert_eq!(repo.head().unwrap().name().ok(),Some("refs/heads/feature/reset"));
        assert_eq!(fs::read_to_string(actions.root.join("a.txt")).unwrap(),"incoming reviewed change");
        assert_eq!(repo.find_reference(&format!("refs/alera/native-merge-backup/{head}")).unwrap().target(),Some(head));
    }

    #[test]
    fn graph_merge_divergent_commit_has_exact_two_parents_and_refuses_conflicts() {
        let (_dir,actions,first,head)=soft_reset_fixture();
        let repo=&actions.repo;
        repo.config().unwrap().set_str("user.name","Fixture").unwrap();
        repo.config().unwrap().set_str("user.email","fixture@example.invalid").unwrap();
        let conflicting=graph_remote_commit(&actions,first,"conflicting edit");
        let index=fs::read(repo.path().join("index")).unwrap();
        assert!(actions.preview_graph_commit_operation(&conflicting.to_string(),GitGraphCommitOperation::Merge).unwrap_err().contains("conflicts"));
        assert_eq!(repo.head().unwrap().target(),Some(head));
        assert_eq!(fs::read(repo.path().join("index")).unwrap(),index);
        assert_eq!(fs::read_to_string(actions.root.join("a.txt")).unwrap(),"after");
        let base=repo.find_commit(first).unwrap();
        let tree=base.tree().unwrap();
        let mut builder=repo.treebuilder(Some(&tree)).unwrap();
        builder.insert("other.txt",repo.blob(b"independent contribution").unwrap(),0o100644).unwrap();
        let tree=repo.find_tree(builder.write().unwrap()).unwrap();
        let identity=repo.signature().unwrap();
        let source=repo.commit(None,&identity,&identity,"other branch",&tree,&[&base]).unwrap();
        let plan=actions.preview_graph_commit_operation(&source.to_string(),GitGraphCommitOperation::Merge).unwrap();
        assert!(!plan.fast_forward);
        assert_eq!(repo.head().unwrap().target(),Some(head));
        assert_eq!(fs::read(repo.path().join("index")).unwrap(),index);
        actions.apply_graph_commit_operation(&plan).unwrap();
        let merged=repo.head().unwrap().peel_to_commit().unwrap();
        assert_eq!(merged.parent_count(),2);
        assert_eq!(merged.parent_id(0).unwrap(),head);
        assert_eq!(merged.parent_id(1).unwrap(),source);
        assert_eq!(merged.tree_id().to_string(),plan.merge_tree.unwrap());
        assert_eq!(fs::read_to_string(actions.root.join("a.txt")).unwrap(),"after");
        assert_eq!(fs::read_to_string(actions.root.join("other.txt")).unwrap(),"independent contribution");
    }

    #[test]
    fn scoped_reviewed_checkout_never_falls_back_to_parent_even_with_same_commit_objects() {
        let (_dir,parent,first,second)=soft_reset_fixture();
        let nested=parent.root.join("review-scope");
        let clone=Repository::clone(parent.root.to_str().unwrap(),&nested).unwrap();
        assert_eq!(clone.head().unwrap().target(),Some(second));
        drop(clone);
        let parent_index=fs::read(parent.repo.path().join("index")).unwrap();
        let scoped=GitActions::open_reviewed_graph_repository(&parent.root,Some("review-scope")).unwrap();
        let source=GitGraphArchiveSource{commit_oid:first.to_string(),reference:None};
        let plan=scoped.preview_graph_commit_operation(&source.commit_oid,GitGraphCommitOperation::Checkout).unwrap();
        let nested_index=fs::read(scoped.repo.path().join("index")).unwrap();
        fs::write(nested.join("a.txt"),"later dirty edit").unwrap();
        assert!(scoped.apply_graph_commit_review(&plan,&source).is_err());
        assert_eq!(fs::read(scoped.repo.path().join("index")).unwrap(),nested_index);
        assert_eq!(fs::read_to_string(nested.join("a.txt")).unwrap(),"later dirty edit");
        fs::write(nested.join("a.txt"),"after").unwrap();
        drop(scoped);
        // Both repositories contain the same commit OIDs. Discovery from
        // the selected folder alone is insufficient to authorize writes.
        let retired=nested.join("retired-git");
        fs::rename(nested.join(".git"),&retired).unwrap();
        assert!(GitActions::open_reviewed_graph_repository(&parent.root,Some("review-scope")).is_err());
        assert_eq!(parent.repo.head().unwrap().target(),Some(second));
        assert_eq!(fs::read(parent.repo.path().join("index")).unwrap(),parent_index);
        fs::rename(&retired,nested.join(".git")).unwrap();
        let scoped=GitActions::open_reviewed_graph_repository(&parent.root,Some("review-scope")).unwrap();
        scoped.apply_graph_commit_review(&plan,&source).unwrap();
        assert_eq!(scoped.repo.head().unwrap().target(),Some(first));
        assert!(scoped.repo.head_detached().unwrap());
        assert_eq!(scoped.repo.refname_to_id(&format!("refs/alera/native-checkout-backup/{second}")).unwrap(),second);
        assert_eq!(fs::read_to_string(nested.join("a.txt")).unwrap(),"before");
        assert_eq!(parent.repo.head().unwrap().target(),Some(second));
        assert_eq!(fs::read(parent.repo.path().join("index")).unwrap(),parent_index);
        assert_eq!(fs::read_to_string(parent.root.join("a.txt")).unwrap(),"after");
        assert!(parent.repo.find_reference(&format!("refs/alera/native-checkout-backup/{second}")).is_err());
    }

    #[test]
    fn graph_commit_checkout_detaches_exact_reviewed_commit_and_keeps_branch() {
        let (_dir, actions, first, second) = soft_reset_fixture();
        let plan = actions.preview_graph_commit_operation(&first.to_string(), GitGraphCommitOperation::Checkout).unwrap();
        assert_eq!(plan.head_ref.as_deref(), Some("refs/heads/feature/reset"));
        assert_eq!(plan.head_oid, second.to_string());
        fs::write(actions.root.join("a.txt"), "unsaved disk changes").unwrap();
        let index = fs::read(actions.repo.path().join("index")).unwrap();
        assert!(actions.apply_graph_commit_operation(&plan).is_err());
        assert_eq!(fs::read(actions.repo.path().join("index")).unwrap(), index);
        assert_eq!(fs::read_to_string(actions.root.join("a.txt")).unwrap(), "unsaved disk changes");
        fs::write(actions.root.join("a.txt"), "after").unwrap();
        actions.apply_graph_commit_operation(&plan).unwrap();
        assert!(actions.repo.head_detached().unwrap());
        assert_eq!(actions.repo.head().unwrap().target(), Some(first));
        assert_eq!(actions.repo.find_reference("refs/heads/feature/reset").unwrap().target(), Some(second));
        assert_eq!(actions.repo.find_reference(&format!("refs/alera/native-checkout-backup/{second}")).unwrap().target(), Some(second));
        assert_eq!(fs::read_to_string(actions.root.join("a.txt")).unwrap(), "before");
        assert_eq!(actions.repo.index().unwrap().write_tree().unwrap(), actions.repo.find_commit(first).unwrap().tree_id());
        assert!(actions.apply_graph_commit_operation(&plan).is_err());
    }

    #[test]
    fn graph_hard_reset_rechecks_remote_refs_ignored_files_and_recovery() {
        let (_dir, actions, first, second) = soft_reset_fixture();
        let plan = actions.preview_graph_commit_operation(&first.to_string(), GitGraphCommitOperation::HardReset).unwrap();
        let remote = "refs/remotes/origin/another-published-branch";
        actions.repo.reference(remote, second, false, "published fixture").unwrap();
        assert!(actions.apply_graph_commit_operation(&plan).is_err());
        assert_eq!(actions.repo.head().unwrap().target(), Some(second));
        assert!(actions.repo.find_reference(&format!("refs/alera/native-hard-reset-backup/{second}")).is_err());
        actions.repo.find_reference(remote).unwrap().delete().unwrap();
        fs::write(actions.root.join("extra-untracked.txt"), "keep").unwrap();
        assert!(actions.apply_graph_commit_operation(&plan).is_err());
        fs::remove_file(actions.root.join("extra-untracked.txt")).unwrap();
        actions.apply_graph_commit_operation(&plan).unwrap();
        assert_eq!(actions.repo.head().unwrap().name().ok(), Some("refs/heads/feature/reset"));
        assert_eq!(actions.repo.head().unwrap().target(), Some(first));
        assert_eq!(actions.repo.index().unwrap().write_tree().unwrap(), actions.repo.find_commit(first).unwrap().tree_id());
        assert_eq!(fs::read_to_string(actions.root.join("a.txt")).unwrap(), "before");
        assert_eq!(actions.repo.find_reference(&format!("refs/alera/native-hard-reset-backup/{second}")).unwrap().target(), Some(second));

        // A committed file removed later and recreated as an ignored file
        // must not be overwritten by checkout/reset back to its old commit.
        let (_dir, actions, _first, _second) = soft_reset_fixture();
        let with_file = fixture_commit(&actions, "ignored.txt", "tracked original", "add");
        fs::remove_file(actions.root.join("ignored.txt")).unwrap();
        git_in_dir(actions.root(), &["add", "-u", "--", "ignored.txt"]).unwrap();
        fs::write(actions.root.join(".gitignore"), "ignored.txt\n").unwrap();
        fixture_commit(&actions, ".gitignore", "ignored.txt\n", "remove and ignore");
        fs::write(actions.root.join("ignored.txt"), "user ignored data").unwrap();
        for kind in [GitGraphCommitOperation::Checkout, GitGraphCommitOperation::HardReset] {
            assert!(actions.preview_graph_commit_operation(&with_file.to_string(),kind).is_err());
        }
        assert_eq!(fs::read_to_string(actions.root.join("ignored.txt")).unwrap(), "user ignored data");
    }

    #[test]
    fn graph_drop_replays_later_linear_commits_and_keeps_original_tip() {
        let (_dir, actions, first, second) = soft_reset_fixture();
        actions.repo.config().unwrap().set_str("user.name","Fixture").unwrap();
        actions.repo.config().unwrap().set_str("user.email","fixture@example.invalid").unwrap();
        let third = fixture_commit(&actions, "later.txt", "later independent change", "third");
        let fourth = fixture_commit(&actions, "fourth.txt", "keep fourth", "fourth");
        let before = fs::read(actions.repo.path().join("index")).unwrap();
        let plan = actions.preview_graph_commit_operation(&second.to_string(),GitGraphCommitOperation::Drop).unwrap();
        assert_eq!(plan.replay,vec![third.to_string(),fourth.to_string()]);
        assert_eq!(actions.repo.head().unwrap().target(),Some(fourth));
        assert_eq!(fs::read(actions.repo.path().join("index")).unwrap(),before);
        assert!(actions.repo.find_reference(&format!("refs/alera/native-drop-backup/{fourth}")).is_err());
        actions.apply_graph_commit_operation(&plan).unwrap();
        let head = actions.repo.head().unwrap().peel_to_commit().unwrap();
        assert_ne!(head.id(), fourth);
        assert_eq!(head.message().unwrap(),"fourth");
        let parent = head.parent(0).unwrap();
        assert_eq!(parent.message().unwrap(),"third");
        assert_eq!(parent.parent_id(0).unwrap(), first);
        assert_eq!(fs::read_to_string(actions.root.join("a.txt")).unwrap(),"before");
        assert_eq!(fs::read_to_string(actions.root.join("later.txt")).unwrap(),"later independent change");
        assert_eq!(fs::read_to_string(actions.root.join("fourth.txt")).unwrap(),"keep fourth");
        assert_eq!(actions.repo.find_reference(&format!("refs/alera/native-drop-backup/{fourth}")).unwrap().target(),Some(fourth));
        assert_eq!(actions.repo.index().unwrap().write_tree().unwrap(),head.tree_id());
    }

    #[test]
    fn graph_drop_conflict_never_moves_refs_index_or_files() {
        let (_dir, actions, _first, second) = soft_reset_fixture();
        actions.repo.config().unwrap().set_str("user.name","Fixture").unwrap();
        actions.repo.config().unwrap().set_str("user.email","fixture@example.invalid").unwrap();
        let third = fixture_commit(&actions,"a.txt","depends on second","dependent");
        let before = fs::read(actions.repo.path().join("index")).unwrap();
        let plan = actions.preview_graph_commit_operation(&second.to_string(),GitGraphCommitOperation::Drop).unwrap();
        let error = actions.apply_graph_commit_operation(&plan).unwrap_err();
        assert!(error.contains("conflict"),"{error}");
        assert_eq!(actions.repo.head().unwrap().target(),Some(third));
        assert_eq!(fs::read(actions.repo.path().join("index")).unwrap(),before);
        assert_eq!(fs::read_to_string(actions.root.join("a.txt")).unwrap(),"depends on second");
        assert_eq!(actions.repo.state(),git2::RepositoryState::Clean);
        assert!(actions.repo.find_reference(&format!("refs/alera/native-drop-backup/{third}")).is_err());
    }

    #[test]
    fn graph_archive_exports_exact_committed_bytes_without_overwriting() {
        let (_dir,actions,first,second) = soft_reset_fixture();
        let output = tempfile::tempdir().unwrap();
        let repo = &actions.repo;
        let index = fs::read(repo.path().join("index")).unwrap();
        fs::write(actions.root.join("a.txt"),"live worktree edit, not archive content").unwrap();
        fs::write(actions.root.join("untracked.txt"),"not committed").unwrap();
        let tag = repo.tag("archive/v1",repo.find_commit(first).unwrap().as_object(),&Signature::now("Fixture","fixture@example.invalid").unwrap(),"annotated",false).unwrap();
        let source = GitGraphArchiveSource {
            commit_oid:first.to_string(),
            reference:Some(("refs/tags/archive/v1".into(),tag.to_string())),
        };
        let tar = output.path().join("snapshot.tar");
        actions.create_graph_archive(&source,&tar).unwrap();
        let bytes = fs::read(&tar).unwrap();
        assert!(bytes.windows(b"before".len()).any(|window| window==b"before"));
        assert!(!bytes.windows(b"live worktree edit".len()).any(|window| window==b"live worktree edit"));
        assert!(!bytes.windows(b"untracked.txt".len()).any(|window| window==b"untracked.txt"));
        assert!(actions.create_graph_archive(&source,&tar).is_err());
        assert_eq!(fs::read(&tar).unwrap(),bytes);
        let zip = output.path().join("snapshot.zip");
        actions.create_graph_archive(&GitGraphArchiveSource{commit_oid:second.to_string(),reference:None},&zip).unwrap();
        assert!(fs::read(&zip).unwrap().starts_with(b"PK"));
        repo.tag("archive/v1",repo.find_commit(first).unwrap().as_object(),&Signature::now("Fixture","fixture@example.invalid").unwrap(),"retagged",true).unwrap();
        assert!(actions.create_graph_archive(&source,&output.path().join("stale.zip")).is_err());
        assert!(actions.create_graph_archive(&source,&repo.path().join("forbidden.zip")).is_err());
        let mut names = fs::read_dir(output.path()).unwrap().map(|entry|entry.unwrap().file_name()).collect::<Vec<_>>();
        names.sort();
        assert_eq!(names.len(),2,"staging files must be removed");
        assert_eq!(repo.head().unwrap().target(),Some(second));
        assert_eq!(fs::read(repo.path().join("index")).unwrap(),index);
        assert_eq!(fs::read_to_string(actions.root.join("a.txt")).unwrap(),"live worktree edit, not archive content");
    }

    #[test]
    fn soft_reset_preserves_index_and_worktree_and_records_reflog() {
        let (_dir, actions, first, second) = soft_reset_fixture();
        let before = fs::read(actions.root.join("a.txt")).unwrap();
        let index_tree = actions.repo.index().unwrap().write_tree().unwrap();
        let plan = actions.preview_soft_reset(&first.to_string()).unwrap();
        assert_eq!(plan.current_oid, second.to_string());
        assert_eq!(plan.removed_commits, 1);
        assert_eq!(plan.upstream_oid, None);
        let message = actions.apply_soft_reset(&plan).unwrap();
        assert!(message.contains("index and worktree untouched"));
        assert_eq!(actions.repo.head().unwrap().target(), Some(first));
        assert_eq!(fs::read(actions.root.join("a.txt")).unwrap(), before);
        assert_eq!(
            actions.repo.index().unwrap().write_tree().unwrap(),
            index_tree
        );
        assert_eq!(
            actions
                .repo
                .reflog("refs/heads/feature/reset")
                .unwrap()
                .get(0)
                .unwrap()
                .id_new(),
            first
        );
        assert!(actions.preview_soft_reset(&first.to_string()).is_err());
    }

    #[test]
    fn soft_reset_rejects_stale_head_dirty_files_and_nonancestor_targets() {
        let (_dir, actions, first, _second) = soft_reset_fixture();
        assert!(actions.preview_soft_reset("HEAD~1").is_err());
        let plan = actions.preview_soft_reset(&first.to_string()).unwrap();
        fs::write(actions.root.join("untracked.tmp"), "new").unwrap();
        assert!(actions.preview_soft_reset(&first.to_string()).is_err());
        assert!(actions.apply_soft_reset(&plan).is_err());
        fs::remove_file(actions.root.join("untracked.tmp")).unwrap();
        let head = actions.repo.head().unwrap().peel_to_commit().unwrap();
        let tree = head.tree().unwrap();
        let sig = Signature::now("Fixture", "fixture@example.invalid").unwrap();
        actions
            .repo
            .commit(Some("HEAD"), &sig, &sig, "third", &tree, &[&head])
            .unwrap();
        assert!(actions.apply_soft_reset(&plan).is_err());
        assert!(actions.repo.head().unwrap().target().is_some());
    }

    #[test]
    fn soft_reset_blocks_upstream_published_commits_and_protected_branches() {
        let (_dir, actions, first, second) = soft_reset_fixture();
        actions
            .repo
            .remote("origin", "https://example.invalid/repo.git")
            .unwrap();
        actions
            .repo
            .reference("refs/remotes/origin/feature/reset", second, true, "fixture")
            .unwrap();
        actions
            .repo
            .config()
            .unwrap()
            .set_str("branch.feature/reset.remote", "origin")
            .unwrap();
        actions
            .repo
            .config()
            .unwrap()
            .set_str("branch.feature/reset.merge", "refs/heads/feature/reset")
            .unwrap();
        assert!(actions.preview_soft_reset(&first.to_string()).is_err());
        actions
            .repo
            .branch("main", &actions.repo.find_commit(second).unwrap(), false)
            .unwrap();
        actions.repo.set_head("refs/heads/main").unwrap();
        assert!(actions.preview_soft_reset(&first.to_string()).is_err());
    }

    #[test]
    fn mixed_reset_moves_head_and_index_but_preserves_working_file_bytes() {
        let (_dir, actions, first, second) = soft_reset_fixture();
        let before = fs::read(actions.root.join("a.txt")).unwrap();
        let plan = actions.preview_soft_reset(&first.to_string()).unwrap();
        let result = actions.apply_mixed_reset(&plan).unwrap();
        assert!(result.contains("working files preserved"));
        assert_eq!(actions.repo.head().unwrap().target(), Some(first));
        assert_eq!(
            actions.repo.index().unwrap().write_tree().unwrap(),
            actions.repo.find_commit(first).unwrap().tree_id()
        );
        assert_eq!(fs::read(actions.root.join("a.txt")).unwrap(), before);
        assert!(actions
            .repo
            .status_file(Path::new("a.txt"))
            .unwrap()
            .contains(git2::Status::WT_MODIFIED));
        assert_eq!(
            actions
                .repo
                .find_reference(&format!("refs/alera/native-mixed-reset-backup/{second}"))
                .unwrap()
                .target(),
            Some(second)
        );
        assert_eq!(actions.repo.state(), git2::RepositoryState::Clean);
    }

    #[test]
    fn mixed_reset_revalidates_dirty_and_published_state_without_backup() {
        let (_dir, actions, first, second) = soft_reset_fixture();
        let plan = actions.preview_soft_reset(&first.to_string()).unwrap();
        fs::write(actions.root.join("extra.tmp"), "untracked").unwrap();
        assert!(actions.apply_mixed_reset(&plan).is_err());
        fs::remove_file(actions.root.join("extra.tmp")).unwrap();
        actions
            .repo
            .remote("origin", "https://example.invalid/repo.git")
            .unwrap();
        actions
            .repo
            .reference("refs/remotes/origin/feature/reset", second, true, "fixture")
            .unwrap();
        actions
            .repo
            .config()
            .unwrap()
            .set_str("branch.feature/reset.remote", "origin")
            .unwrap();
        actions
            .repo
            .config()
            .unwrap()
            .set_str("branch.feature/reset.merge", "refs/heads/feature/reset")
            .unwrap();
        assert!(actions.apply_mixed_reset(&plan).is_err());
        assert_eq!(actions.repo.head().unwrap().target(), Some(second));
        assert!(actions
            .repo
            .find_reference(&format!("refs/alera/native-mixed-reset-backup/{second}"))
            .is_err());
    }

    fn rebase_fixture(conflicting: bool) -> (tempfile::TempDir, GitActions, Oid, Oid) {
        let (dir, actions) = repo_fixture();
        let root = actions.root.clone();
        drop(actions);
        let repo = Repository::open(&root).unwrap();
        repo.config()
            .unwrap()
            .set_str("user.name", "Fixture")
            .unwrap();
        repo.config()
            .unwrap()
            .set_str("user.email", "fixture@example.invalid")
            .unwrap();
        let base = repo.head().unwrap().peel_to_commit().unwrap();
        let tree = base.tree().unwrap();
        let mut builder = repo.treebuilder(Some(&tree)).unwrap();
        let target_file = if conflicting { "a.txt" } else { "target.txt" };
        let blob = repo.blob(b"target content").unwrap();
        builder.insert(target_file, blob, 0o100644).unwrap();
        let target_tree = repo.find_tree(builder.write().unwrap()).unwrap();
        let sig = Signature::now("Fixture", "fixture@example.invalid").unwrap();
        let target_oid = repo
            .commit(
                Some("refs/heads/target"),
                &sig,
                &sig,
                "target change",
                &target_tree,
                &[&base],
            )
            .unwrap();
        repo.branch("feature/rebase", &base, false).unwrap();
        repo.set_head("refs/heads/feature/rebase").unwrap();
        let mut previous = base.id();
        for n in 0..2 {
            let name = if conflicting && n == 0 {
                "a.txt".to_owned()
            } else {
                format!("feature{n}.txt")
            };
            fs::write(root.join(&name), format!("feature content {n}")).unwrap();
            let mut index = repo.index().unwrap();
            index.add_path(Path::new(&name)).unwrap();
            index.write().unwrap();
            let tree = repo.find_tree(index.write_tree().unwrap()).unwrap();
            let parent = repo.find_commit(previous).unwrap();
            previous = repo
                .commit(
                    Some("HEAD"),
                    &sig,
                    &sig,
                    &format!("feature change {n}"),
                    &tree,
                    &[&parent],
                )
                .unwrap();
        }
        drop(target_tree);
        drop(builder);
        drop(tree);
        drop(base);
        drop(repo);
        (dir, GitActions::open(&root).unwrap(), previous, target_oid)
    }


    #[test]
    fn graph_exact_rebase_replays_reviewed_linear_commits_and_rejects_moved_ref() {
        let (_dir,actions,old_head,target)=rebase_fixture(false);
        let repo=&actions.repo;
        let old=repo.find_commit(old_head).unwrap();
        let parent=old.parent(0).unwrap();
        let source=GitGraphArchiveSource{commit_oid:target.to_string(),reference:Some(("refs/heads/target".into(),target.to_string()))};
        let plan=actions.preview_graph_commit_operation(&target.to_string(),GitGraphCommitOperation::Rebase).unwrap();
        assert_eq!(plan.replay,vec![parent.id().to_string(),old_head.to_string()]);
        assert_eq!(plan.replay_subjects,vec!["feature change 0","feature change 1"]);
        let index=fs::read(repo.path().join("index")).unwrap();
        repo.reference("refs/heads/target",old_head,true,"moved after review").unwrap();
        assert!(actions.apply_graph_commit_review(&plan,&source).is_err());
        repo.reference("refs/heads/target",target,true,"restore reviewed tip").unwrap();
        repo.reference("refs/remotes/other/published",old_head,true,"published fixture").unwrap();
        assert!(actions.apply_graph_commit_review(&plan,&source).is_err());
        repo.find_reference("refs/remotes/other/published").unwrap().delete().unwrap();
        assert_eq!(repo.head().unwrap().target(),Some(old_head));
        assert_eq!(fs::read(repo.path().join("index")).unwrap(),index);
        actions.apply_graph_commit_review(&plan,&source).unwrap();
        let head=repo.head().unwrap().peel_to_commit().unwrap();
        assert_eq!(head.parent(0).unwrap().parent_id(0).unwrap(),target);
        assert_eq!(head.message().unwrap(),"feature change 1");
        assert_eq!(head.parent(0).unwrap().message().unwrap(),"feature change 0");
        assert_eq!(head.author().name().unwrap(),old.author().name().unwrap());
        assert_eq!(repo.find_reference("refs/heads/target").unwrap().target(),Some(target));
        assert_eq!(repo.find_reference(&format!("refs/alera/native-rebase-backup/{old_head}")).unwrap().target(),Some(old_head));
        assert_eq!(fs::read_to_string(actions.root.join("target.txt")).unwrap(),"target content");
        for n in 0..2 {assert_eq!(fs::read_to_string(actions.root.join(format!("feature{n}.txt"))).unwrap(),format!("feature content {n}"));}
        assert!(actions.require_clean_worktree().is_ok());
    }

    #[test]
    fn graph_exact_rebase_conflict_never_changes_head_index_or_worktree() {
        let (_dir,actions,old_head,target)=rebase_fixture(true);
        let repo=&actions.repo;
        let original=fs::read(actions.root.join("a.txt")).unwrap();
        let index=fs::read(repo.path().join("index")).unwrap();
        let plan=actions.preview_graph_commit_operation(&target.to_string(),GitGraphCommitOperation::Rebase).unwrap();
        let error=actions.apply_graph_commit_operation(&plan).unwrap_err();
        assert!(error.contains("conflict"),"{error}");
        assert_eq!(repo.head().unwrap().target(),Some(old_head));
        assert_eq!(repo.find_reference("refs/heads/target").unwrap().target(),Some(target));
        assert_eq!(fs::read(repo.path().join("index")).unwrap(),index);
        assert_eq!(fs::read(actions.root.join("a.txt")).unwrap(),original);
        assert_eq!(repo.state(),git2::RepositoryState::Clean);
        assert!(repo.find_reference(&format!("refs/alera/native-rebase-backup/{old_head}")).is_err());
    }

    #[test]
    fn graph_reset_review_keeps_soft_and_mixed_index_semantics_and_guards_other_remotes() {
        for (operation,backup_name) in [(GitGraphCommitOperation::SoftReset,"soft-reset"),(GitGraphCommitOperation::MixedReset,"mixed-reset")] {
            let (_dir,actions,first,second)=soft_reset_fixture();
            let repo=&actions.repo;
            let index=fs::read(repo.path().join("index")).unwrap();
            let plan=actions.preview_graph_commit_operation(&first.to_string(),operation).unwrap();
            assert_eq!(plan.reset_guard.as_ref().unwrap().removed_commits,1);
            repo.reference("refs/remotes/another/published",second,false,"fixture").unwrap();
            assert!(actions.apply_graph_commit_operation(&plan).is_err());
            repo.find_reference("refs/remotes/another/published").unwrap().delete().unwrap();
            assert_eq!(repo.head().unwrap().target(),Some(second));
            assert_eq!(fs::read(repo.path().join("index")).unwrap(),index);
            actions.apply_graph_commit_operation(&plan).unwrap();
            assert_eq!(repo.head().unwrap().target(),Some(first));
            assert_eq!(fs::read_to_string(actions.root.join("a.txt")).unwrap(),"after");
            let mut updated=repo.index().unwrap();updated.read(true).unwrap();
            if operation==GitGraphCommitOperation::SoftReset {
                assert_eq!(fs::read(repo.path().join("index")).unwrap(),index);
                assert_eq!(updated.write_tree().unwrap(),repo.find_commit(second).unwrap().tree_id());
            } else {
                assert_eq!(updated.write_tree().unwrap(),repo.find_commit(first).unwrap().tree_id());
            }
            assert_eq!(repo.find_reference(&format!("refs/alera/native-{backup_name}-backup/{second}")).unwrap().target(),Some(second));
        }
    }

    #[test]
    fn graph_commit_apply_review_preserves_cherry_pick_author_and_revert_history() {
        let (_dir,actions,first,head)=soft_reset_fixture();
        let repo=&actions.repo;
        repo.config().unwrap().set_str("user.name","Current Committer").unwrap();
        repo.config().unwrap().set_str("user.email","committer@example.invalid").unwrap();
        let base=repo.find_commit(first).unwrap();
        let tree=base.tree().unwrap();
        let mut builder=repo.treebuilder(Some(&tree)).unwrap();
        builder.insert("incoming.txt",repo.blob(b"reviewed file").unwrap(),0o100644).unwrap();
        let tree=repo.find_tree(builder.write().unwrap()).unwrap();
        let original_author=Signature::now("Original Author","original@example.invalid").unwrap();
        let source=repo.commit(None,&original_author,&original_author,"incoming contribution",&tree,&[&base]).unwrap();
        let plan=actions.preview_graph_commit_operation(&source.to_string(),GitGraphCommitOperation::Apply{kind:GitCommitApplyKind::CherryPick,mainline:0}).unwrap();
        assert_eq!(plan.commit_apply.as_ref().unwrap().changed_paths,vec!["incoming.txt"]);
        let index=fs::read(repo.path().join("index")).unwrap();
        fs::write(actions.root.join("a.txt"),"unsaved disk change").unwrap();
        assert!(actions.apply_graph_commit_operation(&plan).is_err());
        assert_eq!(repo.head().unwrap().target(),Some(head));
        assert_eq!(fs::read(repo.path().join("index")).unwrap(),index);
        fs::write(actions.root.join("a.txt"),"after").unwrap();
        actions.apply_graph_commit_operation(&plan).unwrap();
        let picked=repo.head().unwrap().peel_to_commit().unwrap();
        assert_eq!(picked.parent_id(0).unwrap(),head);
        assert_eq!(picked.author().name().unwrap(),"Original Author");
        assert_eq!(picked.committer().name().unwrap(),"Current Committer");
        assert_eq!(fs::read_to_string(actions.root.join("incoming.txt")).unwrap(),"reviewed file");
        let revert=actions.preview_graph_commit_operation(&picked.id().to_string(),GitGraphCommitOperation::Apply{kind:GitCommitApplyKind::Revert,mainline:0}).unwrap();
        actions.apply_graph_commit_operation(&revert).unwrap();
        let reverted=repo.head().unwrap().peel_to_commit().unwrap();
        assert_eq!(reverted.parent_id(0).unwrap(),picked.id());
        assert_eq!(reverted.tree_id(),repo.find_commit(head).unwrap().tree_id());
        assert!(!actions.root.join("incoming.txt").exists());
        assert_eq!(repo.find_reference(&format!("refs/alera/native-commit-apply-backup/{head}")).unwrap().target(),Some(head));
    }

    #[test]
    fn rebase_preview_and_apply_replay_local_linear_commits_with_backup() {
        let (_dir, actions, old_head, target) = rebase_fixture(false);
        let plan = actions.preview_rebase_onto_branch("target").unwrap();
        assert_eq!(plan.current_oid, old_head.to_string());
        assert_eq!(plan.onto_oid, target.to_string());
        assert_eq!(plan.commits.len(), 2);
        assert_eq!(plan.commits[0].1, "feature change 0");
        assert_eq!(actions.repo.head().unwrap().target(), Some(old_head));
        let status = actions.apply_rebase_preview(&plan).unwrap();
        assert!(status.contains("original tip kept"));
        let updated = actions.repo.head().unwrap().peel_to_commit().unwrap();
        assert_ne!(updated.id(), old_head);
        assert!(actions
            .repo
            .graph_descendant_of(updated.id(), target)
            .unwrap());
        let tree = updated.tree().unwrap();
        for name in ["target.txt", "feature0.txt", "feature1.txt"] {
            assert!(tree.get_name(name).is_some(), "missing {name}");
        }
        let backup = format!("refs/alera/native-rebase-backup/{old_head}");
        assert_eq!(
            actions.repo.find_reference(&backup).unwrap().target(),
            Some(old_head)
        );
        assert_eq!(actions.repo.state(), git2::RepositoryState::Clean);
        assert!(actions.require_clean_worktree().is_ok());
    }

    #[test]
    fn rebase_conflict_aborts_and_keeps_original_branch_and_backup() {
        let (_dir, actions, old_head, _target) = rebase_fixture(true);
        let original_file = fs::read(actions.root.join("a.txt")).unwrap();
        let plan = actions.preview_rebase_onto_branch("target").unwrap();
        assert!(actions.apply_rebase_preview(&plan).is_err());
        assert_eq!(actions.repo.head().unwrap().target(), Some(old_head));
        assert_eq!(fs::read(actions.root.join("a.txt")).unwrap(), original_file);
        assert_eq!(actions.repo.state(), git2::RepositoryState::Clean);
        assert!(actions.require_clean_worktree().is_ok());
        let backup = format!("refs/alera/native-rebase-backup/{old_head}");
        assert_eq!(
            actions.repo.find_reference(&backup).unwrap().target(),
            Some(old_head)
        );
    }

    #[test]
    fn rebase_rejects_changed_target_before_creating_backup() {
        let (_dir, actions, old_head, target) = rebase_fixture(false);
        let plan = actions.preview_rebase_onto_branch("target").unwrap();
        let target_commit = actions.repo.find_commit(target).unwrap();
        let tree = target_commit.tree().unwrap();
        let sig = Signature::now("Fixture", "fixture@example.invalid").unwrap();
        actions
            .repo
            .commit(
                Some("refs/heads/target"),
                &sig,
                &sig,
                "target moved",
                &tree,
                &[&target_commit],
            )
            .unwrap();
        assert!(actions.apply_rebase_preview(&plan).is_err());
        assert_eq!(actions.repo.head().unwrap().target(), Some(old_head));
        assert!(actions
            .repo
            .find_reference(&format!("refs/alera/native-rebase-backup/{old_head}"))
            .is_err());
        assert!(actions.require_clean_worktree().is_ok());
    }

    #[test]
    fn rebase_accepts_published_common_base_but_rejects_protected_current_branch() {
        let (_dir, actions, old_head, target) = rebase_fixture(false);
        let base = actions.repo.merge_base(old_head, target).unwrap();
        actions
            .repo
            .remote("origin", "https://example.invalid/repo.git")
            .unwrap();
        actions
            .repo
            .reference("refs/remotes/origin/feature/rebase", base, true, "fixture")
            .unwrap();
        actions
            .repo
            .config()
            .unwrap()
            .set_str("branch.feature/rebase.remote", "origin")
            .unwrap();
        actions
            .repo
            .config()
            .unwrap()
            .set_str("branch.feature/rebase.merge", "refs/heads/feature/rebase")
            .unwrap();
        let plan = actions.preview_rebase_onto_branch("target").unwrap();
        assert_eq!(plan.upstream_oid, Some(base.to_string()));
        actions
            .repo
            .reference("refs/heads/main", old_head, true, "fixture")
            .unwrap();
        actions.repo.set_head("refs/heads/main").unwrap();
        assert!(actions.preview_rebase_onto_branch("target").is_err());
        assert!(actions.apply_rebase_preview(&plan).is_err());
        assert!(actions
            .repo
            .find_reference(&format!("refs/alera/native-rebase-backup/{old_head}"))
            .is_err());
    }

    #[test]
    fn rebase_rejects_dirty_stale_and_published_replay() {
        let (_dir, actions, old_head, _target) = rebase_fixture(false);
        let plan = actions.preview_rebase_onto_branch("target").unwrap();
        assert!(actions
            .preview_rebase_onto_branch("feature/rebase")
            .is_err());
        assert!(actions
            .preview_rebase_onto_branch("refs/remotes/origin/main")
            .is_err());
        fs::write(actions.root.join("untracked.txt"), "must stay").unwrap();
        assert!(actions.preview_rebase_onto_branch("target").is_err());
        assert!(actions.apply_rebase_preview(&plan).is_err());
        fs::remove_file(actions.root.join("untracked.txt")).unwrap();
        actions
            .repo
            .remote("origin", "https://example.invalid/repo.git")
            .unwrap();
        actions
            .repo
            .reference(
                "refs/remotes/origin/feature/rebase",
                old_head,
                true,
                "fixture",
            )
            .unwrap();
        actions
            .repo
            .config()
            .unwrap()
            .set_str("branch.feature/rebase.remote", "origin")
            .unwrap();
        actions
            .repo
            .config()
            .unwrap()
            .set_str("branch.feature/rebase.merge", "refs/heads/feature/rebase")
            .unwrap();
        assert!(actions.preview_rebase_onto_branch("target").is_err());
        assert!(actions.apply_rebase_preview(&plan).is_err());
        assert_eq!(actions.repo.head().unwrap().target(), Some(old_head));
        assert!(actions
            .repo
            .find_reference(&format!("refs/alera/native-rebase-backup/{old_head}"))
            .is_err());
    }

    #[test]
    fn g01_batch_stage_unstage_includes_staged_deletion_and_preserves_worktree() {
        let (_dir, actions) = repo_fixture();
        let root = actions.root().to_path_buf();
        // Commit a second tracked file, so its deletion is a normal Git
        // staged deletion: the path is *absent* from the current index.
        fs::write(root.join("removed.txt"), "remove from disk").unwrap();
        actions.stage_file(Path::new("removed.txt")).unwrap();
        actions.commit("track second file").unwrap();
        let before_head = actions.repo.head().unwrap().target();
        fs::remove_file(root.join("removed.txt")).unwrap();
        fs::write(root.join("a.txt"), "first saved version").unwrap();
        fs::write(root.join("new.txt"), "untracked contents").unwrap();
        let selection = [
            PathBuf::from("a.txt"),
            PathBuf::from("new.txt"),
            PathBuf::from("removed.txt"),
        ];
        assert_eq!(actions.stage_files(&selection).unwrap(), 3);
        assert!(actions
            .repo
            .index()
            .unwrap()
            .get_path(Path::new("removed.txt"), 0)
            .is_none());
        // A later working-tree edit must remain untouched by Unstage.
        fs::write(root.join("a.txt"), "later disk edit").unwrap();
        let staged = crate::git_inspect::GitSnapshot::load(&root)
            .unwrap()
            .visible_rows("");
        assert!(staged
            .iter()
            .any(|row| row.area == crate::git_inspect::GitChangeArea::Staged
                && row.relative == Path::new("removed.txt")
                && row.label == "D"));
        assert!(staged
            .iter()
            .any(|row| row.area == crate::git_inspect::GitChangeArea::Changes
                && row.relative == Path::new("a.txt")));
        assert_eq!(actions.unstage_files(&selection).unwrap(), 3);
        let remaining = crate::git_inspect::GitSnapshot::load(&root)
            .unwrap()
            .visible_rows("");
        assert!(remaining
            .iter()
            .all(|row| row.area != crate::git_inspect::GitChangeArea::Staged));
        assert!(remaining
            .iter()
            .any(|row| row.area == crate::git_inspect::GitChangeArea::Changes
                && row.relative == Path::new("removed.txt")));
        assert!(remaining.iter().any(|row| row.area
            == crate::git_inspect::GitChangeArea::Untracked
            && row.relative == Path::new("new.txt")));
        assert_eq!(
            fs::read_to_string(root.join("a.txt")).unwrap(),
            "later disk edit"
        );
        assert_eq!(
            fs::read_to_string(root.join("new.txt")).unwrap(),
            "untracked contents"
        );
        assert!(!root.join("removed.txt").exists());
        assert_eq!(actions.repo.head().unwrap().target(), before_head);
    }

    #[test]
    fn g01_unstage_many_rejects_unstaged_selected_row_without_index_change() {
        let (_dir, actions) = repo_fixture();
        let root = actions.root();
        fs::write(root.join("a.txt"), "staged content").unwrap();
        fs::write(root.join("other.txt"), "not staged").unwrap();
        actions.stage_file(Path::new("a.txt")).unwrap();
        let before = actions.repo.index().unwrap().write_tree().unwrap();
        assert!(actions
            .unstage_files(&[PathBuf::from("a.txt"), PathBuf::from("other.txt")])
            .is_err());
        assert_eq!(actions.repo.index().unwrap().write_tree().unwrap(), before);
        assert_eq!(
            fs::read_to_string(root.join("a.txt")).unwrap(),
            "staged content"
        );
    }
    #[test]
    fn explicit_stage_unstage_commit_do_not_stage_unrelated_file() {
        let (_dir, actions) = repo_fixture();
        fs::write(actions.root().join("a.txt"), "after").unwrap();
        fs::write(actions.root().join("extra.txt"), "untracked").unwrap();
        actions.stage_file(Path::new("a.txt")).unwrap();
        assert!(actions
            .repo
            .index()
            .unwrap()
            .get_path(Path::new("extra.txt"), 0)
            .is_none());
        actions.unstage_file(Path::new("a.txt")).unwrap();
        assert!(actions.commit("empty").is_err());
        actions.stage_file(Path::new("a.txt")).unwrap();
        assert!(!actions.commit("change").unwrap().is_empty());
        assert!(actions
            .repo
            .index()
            .unwrap()
            .get_path(Path::new("extra.txt"), 0)
            .is_none());
    }

    #[test]
    fn g03_initial_commit_then_history_and_preview_in_new_repo() {
        let temp = tempfile::tempdir().unwrap();
        let repo = Repository::init(temp.path()).unwrap();
        repo.config()
            .unwrap()
            .set_bool("core.autocrlf", false)
            .unwrap();
        repo.config()
            .unwrap()
            .set_str("user.name", "Git QA")
            .unwrap();
        repo.config()
            .unwrap()
            .set_str("user.email", "qa@example.invalid")
            .unwrap();
        assert!(repo.head().is_err(), "fresh repo must have no HEAD commit");
        let root = dunce::canonicalize(temp.path()).unwrap();
        fs::write(root.join("initial.txt"), "first saved content\n").unwrap();
        fs::write(root.join("unstaged.txt"), "private untracked content\n").unwrap();
        drop(repo);
        let actions = GitActions::open(&root).unwrap();
        assert!(actions.commit("empty initial commit").is_err());
        actions.stage_file(Path::new("initial.txt")).unwrap();
        let new_oid = actions.commit("first Native commit").unwrap();
        let head = actions.repo.head().unwrap().peel_to_commit().unwrap();
        assert_eq!(head.id().to_string(), new_oid);
        assert_eq!(head.parent_count(), 0);
        assert_eq!(head.message().unwrap(), "first Native commit");
        assert!(head
            .tree()
            .unwrap()
            .get_path(Path::new("initial.txt"))
            .is_ok());
        assert!(head
            .tree()
            .unwrap()
            .get_path(Path::new("unstaged.txt"))
            .is_err());
        let history = crate::git_history::GitHistorySnapshot::load(&root).unwrap();
        assert_eq!(history.commits.len(), 1);
        assert_eq!(history.commits[0].oid, new_oid);
        let preview = crate::git_history::preview_commit(&root, &new_oid).unwrap();
        assert!(preview.contains("first Native commit"), "{preview}");
        assert!(preview.contains("+first saved content"), "{preview}");
        assert_eq!(
            fs::read_to_string(root.join("unstaged.txt")).unwrap(),
            "private untracked content\n"
        );
        assert_eq!(
            fs::read_to_string(root.join("initial.txt")).unwrap(),
            "first saved content\n"
        );
    }

    #[test]
    fn g03_commit_amend_history_readback_preserves_unsaved_disk_changes() {
        let (_temp, actions) = repo_fixture();
        let root = actions.root().to_path_buf();
        fs::write(root.join("a.txt"), "staged version\n").unwrap();
        actions.stage_file(Path::new("a.txt")).unwrap();
        fs::write(root.join("a.txt"), "later worktree edit\n").unwrap();
        fs::write(root.join("untracked.txt"), "private not staged\n").unwrap();
        let new_oid = actions.commit("work in progress").unwrap();
        let new_commit = actions
            .repo
            .find_commit(Oid::from_str(&new_oid).unwrap())
            .unwrap();
        assert_eq!(new_commit.parent_count(), 1);
        let blob = new_commit
            .tree()
            .unwrap()
            .get_path(Path::new("a.txt"))
            .unwrap()
            .to_object(&actions.repo)
            .unwrap()
            .peel_to_blob()
            .unwrap();
        assert_eq!(blob.content(), b"staged version\n");
        assert_eq!(
            fs::read_to_string(root.join("a.txt")).unwrap(),
            "later worktree edit\n"
        );
        let preview = actions.preview_amend_commit("finished work").unwrap();
        assert_eq!(preview.head_oid, new_oid);
        actions.apply_amend_preview(&preview).unwrap();
        let amended_oid = actions.repo.head().unwrap().target().unwrap();
        assert_ne!(amended_oid.to_string(), new_oid);
        let history = crate::git_history::GitHistorySnapshot::load(&root).unwrap();
        assert_eq!(history.commits[0].oid, amended_oid.to_string());
        assert_eq!(history.commits[0].subject, "finished work");
        let changed = crate::git_history::preview_commit(&root, &amended_oid.to_string()).unwrap();
        assert!(changed.contains("+staged version"), "{changed}");
        assert!(!changed.contains("later worktree edit"));
        assert_eq!(
            fs::read_to_string(root.join("a.txt")).unwrap(),
            "later worktree edit\n"
        );
        assert_eq!(
            fs::read_to_string(root.join("untracked.txt")).unwrap(),
            "private not staged\n"
        );
    }
    #[test]
    fn offline_commit_draft_uses_staged_changes_only_and_never_moves_head() {
        let (_dir, actions) = repo_fixture();
        let before = actions.repo.head().unwrap().target();
        assert!(actions.draft_commit_message().is_err());
        fs::write(actions.root.join("a.txt"), "after").unwrap();
        fs::write(actions.root.join("private-untracked.txt"), "SECRET").unwrap();
        assert!(actions.draft_commit_message().is_err());
        actions.stage_file(Path::new("a.txt")).unwrap();
        let draft = actions.draft_commit_message().unwrap();
        assert_eq!(draft.text, "Update a.txt");
        assert_eq!(draft.staged_files, 1);
        assert_eq!(draft.head_oid, before.unwrap().to_string());
        assert!(!draft.text.contains("private"));
        assert_eq!(actions.repo.head().unwrap().target(), before);
        assert_eq!(
            fs::read(actions.root.join("private-untracked.txt")).unwrap(),
            b"SECRET"
        );
        fs::write(actions.root.join("second.txt"), "second").unwrap();
        actions.stage_file(Path::new("second.txt")).unwrap();
        let draft = actions.draft_commit_message().unwrap();
        assert_eq!(draft.text, "Update 2 staged files");
        assert_eq!(draft.staged_files, 2);
        assert_eq!(actions.repo.head().unwrap().target(), before);
    }

    #[test]
    fn offline_commit_draft_distinguishes_added_and_deleted_files() {
        let (_dir, actions) = repo_fixture();
        fs::write(actions.root.join("added.txt"), "new").unwrap();
        actions.stage_file(Path::new("added.txt")).unwrap();
        assert_eq!(
            actions.draft_commit_message().unwrap().text,
            "Add added.txt"
        );
        actions.unstage_file(Path::new("added.txt")).unwrap();
        fs::remove_file(actions.root.join("a.txt")).unwrap();
        actions.stage_file(Path::new("a.txt")).unwrap();
        assert_eq!(actions.draft_commit_message().unwrap().text, "Remove a.txt");
    }

    #[test]
    fn trash_preview_is_read_only_and_rejects_staged_symlink_and_stale_data() {
        let (_dir, actions) = repo_fixture();
        let root = actions.root();
        fs::write(root.join("new-note.txt"), "private untracked data").unwrap();
        let plan = actions
            .preview_untracked_trash(&[PathBuf::from("new-note.txt")])
            .unwrap();
        assert_eq!(plan.len(), 1);
        assert_eq!(plan[0].size, "private untracked data".len() as u64);
        assert_eq!(
            fs::read_to_string(root.join("new-note.txt")).unwrap(),
            "private untracked data"
        );
        assert!(actions
            .preview_untracked_trash(&[PathBuf::from("a.txt")])
            .is_err());
        assert!(actions
            .preview_untracked_trash(&[PathBuf::from("../escape")])
            .is_err());
        assert!(actions
            .preview_untracked_trash(&[PathBuf::from("missing.txt")])
            .is_err());
        fs::write(root.join("new-note.txt"), "changed after preview").unwrap();
        assert!(actions.apply_untracked_trash(&plan).is_err());
        assert_eq!(
            fs::read_to_string(root.join("new-note.txt")).unwrap(),
            "changed after preview"
        );
        actions.stage_file(Path::new("new-note.txt")).unwrap();
        assert!(actions
            .preview_untracked_trash(&[PathBuf::from("new-note.txt")])
            .is_err());
        assert!(actions.apply_untracked_trash(&plan).is_err());
        assert!(root.join("new-note.txt").exists());
    }

    #[test]
    fn trash_preview_rejects_invalid_batch_without_touching_other_files() {
        let (_dir, actions) = repo_fixture();
        fs::write(actions.root().join("valid.txt"), "keep").unwrap();
        let result =
            actions.preview_untracked_trash(&[PathBuf::from("valid.txt"), PathBuf::from("a.txt")]);
        assert!(result.is_err());
        assert_eq!(
            fs::read_to_string(actions.root().join("valid.txt")).unwrap(),
            "keep"
        );
        assert!(actions
            .repo
            .index()
            .unwrap()
            .get_path(Path::new("valid.txt"), 0)
            .is_none());
    }

    #[test]
    fn discard_restores_only_unstaged_tracked_files_and_preserves_index() {
        let (_dir, actions) = repo_fixture();
        let root = actions.root();
        // A file can have BOTH staged and unstaged changes. The discard must
        // retain the staged snapshot rather than resetting to HEAD.
        fs::write(root.join("a.txt"), "staged version").unwrap();
        actions.stage_file(Path::new("a.txt")).unwrap();
        fs::write(root.join("a.txt"), "unstaged version").unwrap();
        fs::write(root.join("untracked.txt"), "do not touch").unwrap();
        let staged = actions
            .repo
            .index()
            .unwrap()
            .get_path(Path::new("a.txt"), 0)
            .unwrap()
            .id;
        assert_eq!(
            actions
                .discard_unstaged_tracked(&[PathBuf::from("a.txt")])
                .unwrap(),
            1
        );
        assert_eq!(
            fs::read_to_string(root.join("a.txt")).unwrap(),
            "staged version"
        );
        assert_eq!(
            fs::read_to_string(root.join("untracked.txt")).unwrap(),
            "do not touch"
        );
        assert_eq!(
            actions
                .repo
                .index()
                .unwrap()
                .get_path(Path::new("a.txt"), 0)
                .unwrap()
                .id,
            staged
        );
        assert!(actions
            .repo
            .status_file(Path::new("a.txt"))
            .unwrap()
            .contains(git2::Status::INDEX_MODIFIED));
        assert!(!actions
            .repo
            .status_file(Path::new("a.txt"))
            .unwrap()
            .contains(git2::Status::WT_MODIFIED));
    }

    #[test]
    fn discard_preflight_rejects_entire_batch_on_invalid_target() {
        let (_dir, actions) = repo_fixture();
        let root = actions.root();
        fs::write(root.join("a.txt"), "keep this unstaged edit").unwrap();
        fs::write(root.join("untracked.txt"), "private new file").unwrap();
        for bad in ["untracked.txt", "../outside", ".git/config"] {
            assert!(
                actions
                    .discard_unstaged_tracked(&[PathBuf::from("a.txt"), PathBuf::from(bad)])
                    .is_err(),
                "{bad}"
            );
            assert_eq!(
                fs::read_to_string(root.join("a.txt")).unwrap(),
                "keep this unstaged edit"
            );
            assert_eq!(
                fs::read_to_string(root.join("untracked.txt")).unwrap(),
                "private new file"
            );
        }
        assert!(actions
            .discard_unstaged_tracked(&[PathBuf::from("a.txt")])
            .is_ok());
        assert_eq!(fs::read_to_string(root.join("a.txt")).unwrap(), "before");
    }

    #[test]
    fn batch_staging_validates_all_paths_before_writing_index() {
        let (_dir, actions) = repo_fixture();
        fs::write(actions.root().join("a.txt"), "changed").unwrap();
        fs::write(actions.root().join("new.txt"), "new").unwrap();
        assert!(actions
            .stage_files(&[PathBuf::from("a.txt"), PathBuf::from("../outside")])
            .is_err());
        let index = actions.repo.index().unwrap();
        let initial = index.get_path(Path::new("a.txt"), 0).unwrap().id;
        let head = actions.repo.head().unwrap().peel_to_tree().unwrap();
        assert_eq!(initial, head.get_path(Path::new("a.txt")).unwrap().id());
        drop(index);
        assert_eq!(
            actions
                .stage_files(&[
                    PathBuf::from("a.txt"),
                    PathBuf::from("new.txt"),
                    PathBuf::from("a.txt")
                ])
                .unwrap(),
            2
        );
        let index = actions.repo.index().unwrap();
        assert!(index.get_path(Path::new("new.txt"), 0).is_some());
        drop(index);
        assert_eq!(
            actions
                .unstage_files(&[PathBuf::from("a.txt"), PathBuf::from("new.txt")])
                .unwrap(),
            2
        );
        assert!(actions
            .repo
            .index()
            .unwrap()
            .get_path(Path::new("new.txt"), 0)
            .is_none());
        assert_eq!(
            fs::read_to_string(actions.root().join("a.txt")).unwrap(),
            "changed"
        );
        assert_eq!(
            fs::read_to_string(actions.root().join("new.txt")).unwrap(),
            "new"
        );
    }

    #[test]
    fn traversal_git_internals_and_wrong_workspace_are_refused() {
        let (_dir, actions) = repo_fixture();
        for path in [
            "../a.txt",
            ".git/config",
            "missing-file",
            "extra/../../a.txt",
        ] {
            assert!(actions.stage_file(Path::new(path)).is_err(), "{path}");
        }
        let child = actions.root().join("child");
        fs::create_dir(&child).unwrap();
        assert!(GitActions::open(&child).is_err());
        assert!(actions.switch_branch("missing").is_err());
        assert!(actions.commit(" ").is_err());
    }

    #[test]
    fn amend_requires_exact_head_index_and_replaces_only_local_commit() {
        let (_dir, actions) = repo_fixture();
        let old = actions.repo.head().unwrap().target().unwrap();
        let path = actions.root().join("a.txt");
        fs::write(&path, "amended content").unwrap();
        actions.stage_file(Path::new("a.txt")).unwrap();
        let preview = actions
            .preview_amend_commit("replace commit message")
            .unwrap();
        assert_eq!(preview.head_oid, old.to_string());
        assert!(preview.staged_changes);
        assert_eq!(actions.repo.head().unwrap().target(), Some(old));
        let message = actions.apply_amend_preview(&preview).unwrap();
        assert!(message.contains("Amended"));
        let new_oid = actions.repo.head().unwrap().target().unwrap();
        assert_ne!(new_oid, old);
        assert_eq!(
            actions
                .repo
                .find_commit(new_oid)
                .unwrap()
                .message()
                .unwrap(),
            "replace commit message"
        );
        assert_eq!(fs::read_to_string(path).unwrap(), "amended content");
        assert!(actions.repo.statuses(None).unwrap().is_empty());
        assert!(actions.apply_amend_preview(&preview).is_err());
    }

    #[test]
    fn amend_refuses_stale_index_and_no_op() {
        let (_dir, actions) = repo_fixture();
        let original = actions
            .repo
            .head()
            .unwrap()
            .peel_to_commit()
            .unwrap()
            .message()
            .unwrap()
            .to_owned();
        assert!(actions.preview_amend_commit(&original).is_err());
        assert!(actions.preview_amend_commit("").is_err());
        let preview = actions.preview_amend_commit("message-only amend").unwrap();
        assert!(!preview.staged_changes);
        fs::write(actions.root().join("a.txt"), "changed after preview").unwrap();
        actions.stage_file(Path::new("a.txt")).unwrap();
        assert!(actions.apply_amend_preview(&preview).is_err());
        assert_eq!(
            actions.repo.head().unwrap().target().unwrap().to_string(),
            preview.head_oid
        );
    }

    #[test]
    fn root_commit_cherry_pick_and_revert_are_reviewed_against_empty_parent_tree() {
        let (_dir, actions) = repo_fixture();
        let repo = &actions.repo;
        let original = repo.head().unwrap().target().unwrap();
        let original_index = repo.index().unwrap().write_tree().unwrap();
        let sig = Signature::now("Root Tester", "root@example.invalid").unwrap();
        let mut builder = repo.treebuilder(None).unwrap();
        builder.insert("root-only.txt", repo.blob(b"root content\n").unwrap(), 0o100644).unwrap();
        let tree = repo.find_tree(builder.write().unwrap()).unwrap();
        let source = repo.commit(Some("refs/heads/independent-root"), &sig, &sig, "independent root", &tree, &[]).unwrap();
        let sha = source.to_string();

        for kind in [GitCommitApplyKind::CherryPick, GitCommitApplyKind::Revert] {
            assert!(actions.preview_commit_apply_with_mainline(&sha, kind, 1).is_err());
        }
        let cherry = actions.preview_commit_apply(&sha, GitCommitApplyKind::CherryPick).unwrap();
        assert_eq!(cherry.mainline, 0);
        assert_eq!(cherry.changed_paths, vec!["root-only.txt"]);
        assert_eq!(repo.head().unwrap().target(), Some(original));
        assert_eq!(repo.index().unwrap().write_tree().unwrap(), original_index);
        assert!(!actions.root().join("root-only.txt").exists());
        assert!(repo.statuses(None).unwrap().is_empty());
        actions.apply_commit_preview(&cherry).unwrap();
        assert_eq!(fs::read_to_string(actions.root().join("root-only.txt")).unwrap(), "root content\n");
        assert_eq!(fs::read_to_string(actions.root().join("a.txt")).unwrap(), "before");
        assert!(actions.apply_commit_preview(&cherry).is_err());

        let picked = repo.head().unwrap().target().unwrap();
        let revert = actions.preview_commit_apply(&sha, GitCommitApplyKind::Revert).unwrap();
        assert_eq!(revert.changed_paths, vec!["root-only.txt"]);
        assert_eq!(repo.head().unwrap().target(), Some(picked));
        assert!(actions.root().join("root-only.txt").exists());
        actions.apply_commit_preview(&revert).unwrap();
        assert!(!actions.root().join("root-only.txt").exists());
        assert_eq!(repo.index().unwrap().write_tree().unwrap(), original_index);
        assert_eq!(fs::read_to_string(actions.root().join("a.txt")).unwrap(), "before");
        assert!(repo.statuses(None).unwrap().is_empty());
        assert_eq!(repo.find_reference("refs/heads/independent-root").unwrap().target(), Some(source));
    }

    #[test]
    fn octopus_merge_uses_exact_selected_parent_and_rejects_invalid_mainline() {
        let (_dir, actions) = repo_fixture();
        let repo = &actions.repo;
        let base = repo.head().unwrap().peel_to_commit().unwrap();
        let base_tree = base.tree().unwrap();
        let sig = Signature::now("Octopus Tester", "octopus@example.invalid").unwrap();
        let mut parents = Vec::new();
        let mut combined = repo.treebuilder(Some(&base_tree)).unwrap();
        for i in 1..=3 {
            let filename = format!("parent-{i}.txt");
            let blob = repo.blob(format!("from parent {i}\n").as_bytes()).unwrap();
            let mut builder = repo.treebuilder(Some(&base_tree)).unwrap();
            builder.insert(&filename, blob, 0o100644).unwrap();
            combined.insert(&filename, blob, 0o100644).unwrap();
            let tree = repo.find_tree(builder.write().unwrap()).unwrap();
            let oid = repo.commit(Some(&format!("refs/heads/parent-{i}")), &sig, &sig, &format!("parent {i}"), &tree, &[&base]).unwrap();
            parents.push(repo.find_commit(oid).unwrap());
        }
        let combined_tree = repo.find_tree(combined.write().unwrap()).unwrap();
        let merge = repo.commit(Some("refs/heads/octopus"), &sig, &sig, "three parent merge", &combined_tree, &[&parents[0], &parents[1], &parents[2]]).unwrap();
        actions.switch_branch("parent-3").unwrap();
        let current = parents[2].id();
        let original_tree = parents[2].tree_id();
        let sha = merge.to_string();

        for mainline in [0, 4, u32::MAX] {
            for kind in [GitCommitApplyKind::CherryPick, GitCommitApplyKind::Revert] {
                assert!(actions.preview_commit_apply_with_mainline(&sha, kind, mainline).is_err());
            }
        }
        let preview = actions.preview_commit_apply_with_mainline(&sha, GitCommitApplyKind::CherryPick, 3).unwrap();
        assert_eq!(preview.mainline, 3);
        assert_eq!(preview.changed_paths, vec!["parent-1.txt", "parent-2.txt"]);
        assert_eq!(repo.head().unwrap().target(), Some(current));
        assert_eq!(repo.index().unwrap().write_tree().unwrap(), original_tree);
        assert!(!actions.root().join("parent-1.txt").exists());
        assert!(!actions.root().join("parent-2.txt").exists());
        actions.apply_commit_preview(&preview).unwrap();
        for i in 1..=3 {
            assert_eq!(fs::read_to_string(actions.root().join(format!("parent-{i}.txt"))).unwrap(), format!("from parent {i}\n"));
        }
        assert!(actions.apply_commit_preview(&preview).is_err());

        let revert = actions.preview_commit_apply_with_mainline(&sha, GitCommitApplyKind::Revert, 3).unwrap();
        assert_eq!(revert.changed_paths, vec!["parent-1.txt", "parent-2.txt"]);
        actions.apply_commit_preview(&revert).unwrap();
        assert!(!actions.root().join("parent-1.txt").exists());
        assert!(!actions.root().join("parent-2.txt").exists());
        assert_eq!(fs::read_to_string(actions.root().join("parent-3.txt")).unwrap(), "from parent 3\n");
        assert_eq!(repo.index().unwrap().write_tree().unwrap(), original_tree);
        assert!(repo.statuses(None).unwrap().is_empty());
        assert_eq!(repo.find_reference("refs/heads/octopus").unwrap().target(), Some(merge));
    }

    #[test]
    fn two_parent_merge_requires_explicit_mainline_and_keeps_head_untouched_during_preview() {
        let (_dir, actions) = repo_fixture();
        let repo = &actions.repo;
        let base = repo.head().unwrap().peel_to_commit().unwrap();
        let original = base.id();
        let sig = git2::Signature::now("Merge Tester", "merge@example.invalid").unwrap();
        let base_tree = base.tree().unwrap();
        let mut builder = repo.treebuilder(Some(&base_tree)).unwrap();
        let topic_blob = repo.blob(b"topic data\n").unwrap();
        builder
            .insert("topic-file.txt", topic_blob, 0o100644)
            .unwrap();
        let topic_tree = repo.find_tree(builder.write().unwrap()).unwrap();
        let topic_oid = repo
            .commit(
                Some("refs/heads/topic"),
                &sig,
                &sig,
                "topic",
                &topic_tree,
                &[&base],
            )
            .unwrap();
        let topic = repo.find_commit(topic_oid).unwrap();
        let merge_oid = repo
            .commit(
                Some("refs/heads/merge-source"),
                &sig,
                &sig,
                "merge topic",
                &topic_tree,
                &[&base, &topic],
            )
            .unwrap();
        let sha = merge_oid.to_string();
        assert!(actions
            .preview_commit_apply(&sha, GitCommitApplyKind::CherryPick)
            .is_err());
        assert!(actions
            .preview_commit_apply_with_mainline(&sha, GitCommitApplyKind::CherryPick, 3)
            .is_err());
        assert!(actions
            .preview_commit_apply_with_mainline(&sha, GitCommitApplyKind::Revert, 0)
            .is_err());
        let preview = actions
            .preview_commit_apply_with_mainline(&sha, GitCommitApplyKind::CherryPick, 1)
            .unwrap();
        assert_eq!(preview.mainline, 1);
        assert_eq!(repo.head().unwrap().target(), Some(original));
        assert!(!actions.root().join("topic-file.txt").exists());
        assert!(actions.apply_commit_preview(&preview).is_ok());
        assert_eq!(
            fs::read_to_string(actions.root().join("topic-file.txt")).unwrap(),
            "topic data\n"
        );
        let revert = actions
            .preview_commit_apply_with_mainline(&sha, GitCommitApplyKind::Revert, 1)
            .unwrap();
        assert_eq!(revert.mainline, 1);
        assert!(actions.apply_commit_preview(&revert).is_ok());
        assert!(!actions.root().join("topic-file.txt").exists());
        assert!(repo.statuses(None).unwrap().is_empty());
    }

    #[test]
    fn commit_apply_preview_and_confirm_cherry_pick_and_revert() {
        let (_dir, actions) = repo_fixture();
        let base = actions.repo.head().unwrap().peel_to_commit().unwrap().id();
        let old_branch = actions.repo.head().unwrap().shorthand().unwrap().to_owned();
        actions
            .repo
            .branch("topic", &actions.repo.find_commit(base).unwrap(), false)
            .unwrap();
        actions.switch_branch("topic").unwrap();
        fs::write(actions.root().join("topic.txt"), "topic content\n").unwrap();
        actions.stage_file(Path::new("topic.txt")).unwrap();
        let topic_commit = actions.commit("topic change").unwrap();
        actions.switch_branch(&old_branch).unwrap();
        let initial = actions.repo.head().unwrap().peel_to_commit().unwrap().id();
        let cherry = actions
            .preview_commit_apply(&topic_commit, GitCommitApplyKind::CherryPick)
            .unwrap();
        assert_eq!(cherry.current_oid, initial.to_string());
        assert!(cherry.changed_paths.iter().any(|path| path == "topic.txt"));
        assert!(!actions.root().join("topic.txt").exists());
        assert_eq!(actions.repo.head().unwrap().target(), Some(initial));
        actions.apply_commit_preview(&cherry).unwrap();
        let cherry_oid = actions.repo.head().unwrap().peel_to_commit().unwrap().id();
        assert_ne!(cherry_oid, initial);
        assert_eq!(
            fs::read_to_string(actions.root().join("topic.txt")).unwrap(),
            "topic content\n"
        );
        let revert = actions
            .preview_commit_apply(&cherry_oid.to_string(), GitCommitApplyKind::Revert)
            .unwrap();
        assert_eq!(actions.repo.head().unwrap().target(), Some(cherry_oid));
        actions.apply_commit_preview(&revert).unwrap();
        assert!(!actions.root().join("topic.txt").exists());
        assert_ne!(
            actions.repo.head().unwrap().peel_to_commit().unwrap().id(),
            cherry_oid
        );
        assert!(actions.repo.statuses(None).unwrap().is_empty());
    }

    #[test]
    fn commit_apply_conflicts_and_stale_preview_never_overwrite_user_work() {
        let (_dir, actions) = repo_fixture();
        let current_name = actions.repo.head().unwrap().shorthand().unwrap().to_owned();
        let head = actions.repo.head().unwrap().peel_to_commit().unwrap();
        actions.repo.branch("conflicting", &head, false).unwrap();
        drop(head);
        actions.switch_branch("conflicting").unwrap();
        fs::write(actions.root().join("a.txt"), "theirs").unwrap();
        actions.stage_file(Path::new("a.txt")).unwrap();
        let conflicting = actions.commit("theirs").unwrap();
        actions.switch_branch(&current_name).unwrap();
        fs::write(actions.root().join("a.txt"), "ours").unwrap();
        actions.stage_file(Path::new("a.txt")).unwrap();
        actions.commit("ours").unwrap();
        let before_head = actions.repo.head().unwrap().target().unwrap();
        assert!(actions
            .preview_commit_apply(&conflicting, GitCommitApplyKind::CherryPick)
            .is_err());
        assert_eq!(actions.repo.head().unwrap().target(), Some(before_head));
        assert_eq!(
            fs::read_to_string(actions.root().join("a.txt")).unwrap(),
            "ours"
        );
        assert!(actions.repo.statuses(None).unwrap().is_empty());

        let commit = actions.repo.find_commit(before_head).unwrap();
        actions.repo.branch("separate", &commit, false).unwrap();
        drop(commit);
        actions.switch_branch("separate").unwrap();
        fs::write(actions.root().join("extra.txt"), "extra").unwrap();
        actions.stage_file(Path::new("extra.txt")).unwrap();
        let extra = actions.commit("extra").unwrap();
        actions.switch_branch(&current_name).unwrap();
        let stale = actions
            .preview_commit_apply(&extra, GitCommitApplyKind::CherryPick)
            .unwrap();
        fs::write(actions.root().join("a.txt"), "changed again").unwrap();
        actions.stage_file(Path::new("a.txt")).unwrap();
        actions.commit("advance current").unwrap();
        let advanced = actions.repo.head().unwrap().target().unwrap();
        assert!(actions.apply_commit_preview(&stale).is_err());
        assert_eq!(actions.repo.head().unwrap().target(), Some(advanced));
        assert!(!actions.root().join("extra.txt").exists());
        assert_eq!(
            fs::read_to_string(actions.root().join("a.txt")).unwrap(),
            "changed again"
        );
    }

    #[test]
    fn commit_apply_refuses_dirty_stale_and_invalid_preview() {
        let (_dir, actions) = repo_fixture();
        let base = actions.repo.head().unwrap().peel_to_commit().unwrap().id();
        assert!(actions
            .preview_commit_apply(&base.to_string(), GitCommitApplyKind::CherryPick)
            .is_err());
        assert!(actions
            .preview_commit_apply("abc", GitCommitApplyKind::Revert)
            .is_err());
        fs::write(actions.root().join("untracked.txt"), "private").unwrap();
        assert!(actions
            .preview_commit_apply(&base.to_string(), GitCommitApplyKind::Revert)
            .is_err());
        assert!(fs::read_to_string(actions.root().join("untracked.txt")).is_ok());
    }

    #[test]
    fn create_ref_at_commit_does_not_move_head_or_working_files() {
        let (_dir, actions) = repo_fixture();
        let head = actions.repo.head().unwrap().peel_to_commit().unwrap().id();
        let original = fs::read(actions.root().join("a.txt")).unwrap();
        let sha = head.to_string();
        let branch = actions
            .create_ref_at_commit(GitCommitRefKind::LocalBranch, &sha, "from-graph/topic")
            .unwrap();
        assert!(branch.contains("local branch"));
        assert_eq!(
            actions
                .repo
                .find_reference("refs/heads/from-graph/topic")
                .unwrap()
                .target(),
            Some(head)
        );
        let tag = actions
            .create_ref_at_commit(GitCommitRefKind::LightweightTag, &sha, "v1.0.0")
            .unwrap();
        assert!(tag.contains("lightweight tag"));
        assert_eq!(
            actions
                .repo
                .find_reference("refs/tags/v1.0.0")
                .unwrap()
                .target(),
            Some(head)
        );
        assert_eq!(actions.repo.head().unwrap().target(), Some(head));
        assert_eq!(fs::read(actions.root().join("a.txt")).unwrap(), original);
    }

    #[test]
    fn create_ref_at_commit_refuses_existing_unsafe_or_noncommit_target() {
        let (_dir, actions) = repo_fixture();
        let oid = actions.repo.head().unwrap().target().unwrap().to_string();
        actions
            .create_ref_at_commit(GitCommitRefKind::LocalBranch, &oid, "created")
            .unwrap();
        for kind in [
            GitCommitRefKind::LocalBranch,
            GitCommitRefKind::LightweightTag,
        ] {
            for name in [
                "",
                "../escape",
                "evil..branch",
                "-option",
                "bad name",
                "refs/heads/a.lock",
                "a//b",
            ] {
                assert!(
                    actions.create_ref_at_commit(kind, &oid, name).is_err(),
                    "{name}"
                );
            }
        }
        assert!(actions
            .create_ref_at_commit(GitCommitRefKind::LocalBranch, &oid, "created")
            .is_err());
        assert!(actions
            .create_ref_at_commit(GitCommitRefKind::LightweightTag, &oid, "v0")
            .is_ok());
        assert!(actions
            .create_ref_at_commit(GitCommitRefKind::LightweightTag, &oid, "v0")
            .is_err());
        assert!(actions
            .create_ref_at_commit(GitCommitRefKind::LocalBranch, "0123", "new")
            .is_err());
        assert!(actions
            .create_ref_at_commit(GitCommitRefKind::LightweightTag, &"0".repeat(40), "new")
            .is_err());
    }

    #[test]
    fn inactive_branch_rename_preserves_worktree_head_and_does_not_overwrite() {
        let (_dir, actions) = repo_fixture();
        let current = actions.repo.head().unwrap().shorthand().unwrap().to_owned();
        let head_id = actions.repo.head().unwrap().peel_to_commit().unwrap().id();
        let head_commit = actions.repo.find_commit(head_id).unwrap();
        actions.repo.branch("source", &head_commit, false).unwrap();
        actions
            .repo
            .branch("existing", &head_commit, false)
            .unwrap();
        assert!(actions
            .rename_inactive_branch("source", "existing")
            .is_err());
        assert!(actions
            .rename_inactive_branch("source", "../traversal")
            .is_err());
        assert!(actions
            .rename_inactive_branch(&current, "renamed-current")
            .is_err());
        assert!(actions
            .repo
            .find_branch("source", BranchType::Local)
            .is_ok());
        assert!(actions
            .rename_inactive_branch("source", "renamed-source")
            .is_ok());
        assert!(actions
            .repo
            .find_branch("source", BranchType::Local)
            .is_err());
        assert!(actions
            .repo
            .find_branch("renamed-source", BranchType::Local)
            .is_ok());
        assert_eq!(actions.repo.head().unwrap().shorthand().unwrap(), current);
        assert_eq!(
            actions.repo.head().unwrap().peel_to_commit().unwrap().id(),
            head_id
        );
    }

    #[test]
    fn current_branch_rename_preserves_head_and_refuses_other_worktree_ownership() {
        let (_dir, actions) = repo_fixture();
        let prior = actions.repo.head().unwrap().shorthand().unwrap().to_owned();
        let oid = actions.repo.head().unwrap().peel_to_commit().unwrap().id();
        assert!(actions
            .rename_owned_branch("not-current", "renamed")
            .is_err());
        assert!(actions.rename_owned_branch(&prior, "../unsafe").is_err());
        assert!(actions
            .rename_owned_branch(&prior, "renamed-current")
            .is_ok());
        assert_eq!(
            actions.repo.head().unwrap().shorthand().unwrap(),
            "renamed-current"
        );
        assert_eq!(actions.repo.head().unwrap().target(), Some(oid));
        assert!(actions.repo.find_branch(&prior, BranchType::Local).is_err());
        assert!(actions.rename_owned_branch(&prior, "again").is_err());
        assert_eq!(
            fs::read_to_string(actions.root().join("a.txt")).unwrap(),
            "before"
        );
    }

    #[test]
    fn linked_worktree_branch_rename_only_from_owning_checkout() {
        let (_dir, actions) = repo_fixture();
        let manager = crate::worktree_manager::WorktreeManager::discover(actions.root()).unwrap();
        let current = actions.repo.head().unwrap().shorthand().unwrap().to_owned();
        let original = actions.repo.head().unwrap().target();
        let linked = manager.create("linked-owned").unwrap();
        assert!(actions
            .rename_owned_branch("linked-owned", "not-allowed")
            .is_err());
        let owner = GitActions::open(&linked).unwrap();
        assert!(owner
            .rename_owned_branch("linked-owned", "linked-renamed")
            .is_ok());
        assert_eq!(
            owner.repo.head().unwrap().shorthand().unwrap(),
            "linked-renamed"
        );
        assert!(actions
            .repo
            .find_branch("linked-renamed", BranchType::Local)
            .is_ok());
        assert!(actions
            .repo
            .find_branch("linked-owned", BranchType::Local)
            .is_err());
        assert_eq!(actions.repo.head().unwrap().target(), original);
        assert_eq!(actions.repo.head().unwrap().shorthand().unwrap(), current);
        assert!(
            manager
                .list()
                .unwrap()
                .iter()
                .any(|entry| entry.path == linked
                    && entry.branch.as_deref() == Some("linked-renamed"))
        );
        drop(owner);
        manager.remove(&linked, true).unwrap();
    }

    #[test]
    fn branch_rename_refuses_linked_worktree_owner() {
        let (_dir, actions) = repo_fixture();
        let manager = crate::worktree_manager::WorktreeManager::discover(actions.root()).unwrap();
        let linked = manager.create("owned").unwrap();
        assert!(actions.rename_inactive_branch("owned", "renamed").is_err());
        assert!(linked.exists());
        assert!(actions.repo.find_branch("owned", BranchType::Local).is_ok());
        manager.remove(&linked, true).unwrap();
    }


    /// Create a real remote branch without touching local HEAD/index/worktree.
    fn graph_remote_commit(actions: &GitActions, parent: Oid, content: &str) -> Oid {
        let parent = actions.repo.find_commit(parent).unwrap();
        let parent_tree = parent.tree().unwrap();
        let blob = actions.repo.blob(content.as_bytes()).unwrap();
        let mut builder = actions.repo.treebuilder(Some(&parent_tree)).unwrap();
        builder.insert("a.txt", blob, 0o100644).unwrap();
        let tree = actions.repo.find_tree(builder.write().unwrap()).unwrap();
        let sig = Signature::now("Graph remote test", "fixture@example.invalid").unwrap();
        actions.repo.commit(None, &sig, &sig, content, &tree, &[&parent]).unwrap()
    }

    fn graph_push_remote_tip(actions: &GitActions, branch: &str, oid: Oid) {
        let refspec = format!("{oid}:refs/heads/{branch}");
        git_in_dir(actions.root(), &["push", "--no-follow-tags", "--", "origin", &refspec]).unwrap();
        let fetch = format!("refs/heads/{branch}:refs/remotes/origin/{branch}");
        git_in_dir(actions.root(), &["fetch", "--no-tags", "--", "origin", &fetch]).unwrap();
    }

    #[test]
    fn graph_remote_checkout_uses_reviewed_commit_and_configures_upstream() {
        let (_work, _remote, actions, current) = bare_remote_fixture();
        let original = actions.repo.head().unwrap().target().unwrap();
        let target = graph_remote_commit(&actions, original, "remote checkout contents");
        let name = "feature/remote-checkout";
        graph_push_remote_tip(&actions, name, target);
        let reference = format!("refs/remotes/origin/{name}");
        let action = GitGraphRefMutation::CheckoutRemoteBranch { current_branch: current.clone(), current_oid: original.to_string() };
        assert!(!action.is_worktree_independent());
        let index = fs::read(actions.repo.path().join("index")).unwrap();
        let original_file = fs::read(actions.root().join("a.txt")).unwrap();
        fs::write(actions.root().join("a.txt"), "dirty working file").unwrap();
        assert!(actions.apply_graph_ref_mutation(&reference, &target.to_string(), &action).is_err());
        assert_eq!(actions.repo.head().unwrap().target(), Some(original));
        assert_eq!(fs::read(actions.repo.path().join("index")).unwrap(), index);
        assert_eq!(fs::read_to_string(actions.root().join("a.txt")).unwrap(), "dirty working file");
        fs::write(actions.root().join("a.txt"), original_file).unwrap();
        assert!(actions.apply_graph_ref_mutation(&reference, &original.to_string(), &action).is_err());
        actions.apply_graph_ref_mutation(&reference, &target.to_string(), &action).unwrap();
        assert_eq!(actions.repo.head().unwrap().shorthand().ok(), Some(name));
        assert_eq!(actions.repo.head().unwrap().target(), Some(target));
        assert_eq!(actions.repo.find_branch(name, BranchType::Local).unwrap().upstream().unwrap().get().name().ok(), Some(reference.as_str()));
        assert_eq!(fs::read_to_string(actions.root().join("a.txt")).unwrap(), "remote checkout contents");
        git_in_dir(actions.root(), &["checkout", &current]).unwrap();
        assert!(actions.apply_graph_ref_mutation(&reference, &target.to_string(), &action).is_err(), "must never overwrite existing local branch");
        assert_eq!(actions.repo.head().unwrap().target(), Some(original));
    }

    #[test]
    fn graph_current_pull_fetches_and_fast_forwards_only_reviewed_checked_out_branch() {
        let (work, _remote, actions, current) = bare_remote_fixture();
        let original = actions.repo.head().unwrap().target().unwrap();
        let reference = format!("refs/heads/{current}");
        let tracking = format!("refs/remotes/origin/{current}");
        let incoming = graph_remote_commit(&actions, original, "current pull incoming");
        let refspec = format!("{incoming}:{reference}");
        git_in_dir(actions.root(), &["push", "--no-follow-tags", "--", "origin", &refspec]).unwrap();
        actions.repo.reference(&tracking, original, true, "stale upstream fixture").unwrap();
        let mutation = GitGraphRefMutation::PullCurrentBranch;
        assert!(!mutation.is_worktree_independent());
        let index_before = fs::read(actions.repo.path().join("index")).unwrap();
        let file_before = fs::read(work.path().join("a.txt")).unwrap();
        fs::write(work.path().join("untracked.txt"), "keep me").unwrap();
        assert!(actions.apply_graph_ref_mutation(&reference, &original.to_string(), &mutation).is_err());
        assert_eq!(actions.repo.find_reference(&tracking).unwrap().target(), Some(original));
        assert_eq!(actions.repo.head().unwrap().target(), Some(original));
        assert_eq!(fs::read(actions.repo.path().join("index")).unwrap(), index_before);
        assert_eq!(fs::read(work.path().join("a.txt")).unwrap(), file_before);
        assert_eq!(fs::read_to_string(work.path().join("untracked.txt")).unwrap(), "keep me");
        fs::remove_file(work.path().join("untracked.txt")).unwrap();

        actions.repo.branch("other", &actions.repo.find_commit(original).unwrap(), false).unwrap();
        actions.repo.set_head("refs/heads/other").unwrap();
        assert!(actions.apply_graph_ref_mutation(&reference, &original.to_string(), &mutation).is_err());
        assert_eq!(actions.repo.head().unwrap().name().ok(), Some("refs/heads/other"));
        actions.repo.set_head(&reference).unwrap();
        assert!(actions.apply_graph_ref_mutation(&reference, &incoming.to_string(), &mutation).is_err());

        let result = actions.apply_graph_ref_mutation(&reference, &original.to_string(), &mutation).unwrap();
        assert!(result.contains("fast-forward only"));
        assert_eq!(actions.repo.head().unwrap().name().ok(), Some(reference.as_str()));
        assert_eq!(actions.repo.head().unwrap().target(), Some(incoming));
        assert_eq!(fs::read_to_string(work.path().join("a.txt")).unwrap(), "current pull incoming");
        assert!(actions.repo.statuses(None).unwrap().is_empty());
        assert!(actions.apply_graph_ref_mutation(&reference, &original.to_string(), &mutation).is_err());
        assert!(actions.apply_graph_ref_mutation(&reference, &incoming.to_string(), &mutation).unwrap().contains("already up to date"));
    }

    #[test]
    fn graph_current_pull_rejects_divergence_and_preserves_local_files() {
        let (work, _remote, actions, current) = bare_remote_fixture();
        let original = actions.repo.head().unwrap().target().unwrap();
        let incoming = graph_remote_commit(&actions, original, "remote divergent contents");
        graph_push_remote_tip(&actions, &current, incoming);
        let local = fixture_commit(&actions, "a.txt", "local divergent contents", "local divergence");
        let reference = format!("refs/heads/{current}");
        let index = fs::read(actions.repo.path().join("index")).unwrap();
        let result = actions.apply_graph_ref_mutation(&reference, &local.to_string(), &GitGraphRefMutation::PullCurrentBranch);
        assert!(result.unwrap_err().contains("diverged"));
        assert_eq!(actions.repo.head().unwrap().target(), Some(local));
        assert_eq!(fs::read(work.path().join("a.txt")).unwrap(), b"local divergent contents");
        assert_eq!(fs::read(actions.repo.path().join("index")).unwrap(), index);
        assert!(actions.repo.statuses(None).unwrap().is_empty());
    }

    #[test]
    fn graph_remote_pull_rejects_stale_remote_and_head_before_fast_forward() {
        let (_work, _remote, actions, current) = bare_remote_fixture();
        let original = actions.repo.head().unwrap().target().unwrap();
        let old = graph_remote_commit(&actions, original, "reviewed incoming");
        graph_push_remote_tip(&actions, "topic-pull", old);
        let new = graph_remote_commit(&actions, old, "new remote tip");
        graph_push_remote_tip(&actions, "topic-pull", new);
        let reference = "refs/remotes/origin/topic-pull";
        actions.repo.reference(reference, old, true, "stale tracking fixture").unwrap();
        let action = GitGraphRefMutation::PullRemoteBranch { current_branch: current.clone(), current_oid: original.to_string() };
        assert!(!action.is_worktree_independent());
        let index = fs::read(actions.repo.path().join("index")).unwrap();
        let original_file = fs::read(actions.root().join("a.txt")).unwrap();
        assert!(actions.apply_graph_ref_mutation(reference, &old.to_string(), &action).is_err());
        assert_eq!(actions.repo.head().unwrap().target(), Some(original));
        assert_eq!(fs::read(actions.repo.path().join("index")).unwrap(), index);
        assert_eq!(fs::read(actions.root().join("a.txt")).unwrap(), original_file);
        assert_eq!(actions.repo.find_reference(reference).unwrap().target(), Some(new));
        fs::write(actions.root().join("untracked.txt"), "must keep").unwrap();
        assert!(actions.apply_graph_ref_mutation(reference, &new.to_string(), &action).is_err());
        fs::remove_file(actions.root().join("untracked.txt")).unwrap();
        actions.apply_graph_ref_mutation(reference, &new.to_string(), &action).unwrap();
        assert_eq!(actions.repo.head().unwrap().shorthand().ok(), Some(current.as_str()));
        assert_eq!(actions.repo.head().unwrap().target(), Some(new));
        assert_eq!(fs::read_to_string(actions.root().join("a.txt")).unwrap(), "new remote tip");
        assert!(actions.apply_graph_ref_mutation(reference, &new.to_string(), &action).is_err(), "reviewed HEAD changed");
        assert_eq!(actions.repo.find_branch(&current, BranchType::Local).unwrap().upstream().unwrap().get().name().ok(), Some(format!("refs/remotes/origin/{current}").as_str()), "pull selected branch must not replace current upstream");
    }

    #[test]
    fn graph_remote_delete_leases_exact_tip_and_protects_default_unmerged_and_live_upstream() {
        let (_work, remote, actions, current) = bare_remote_fixture();
        let head = actions.repo.head().unwrap().target().unwrap();
        let bare = Repository::open_bare(remote.path()).unwrap();
        let action = GitGraphRefMutation::DeleteRemoteBranch { current_branch: current.clone(), current_oid: head.to_string() };
        assert!(action.is_worktree_independent());
        let index = fs::read(actions.repo.path().join("index")).unwrap();
        fs::write(actions.root().join("a.txt"), "dirty but keep").unwrap();
        for branch in ["merged-topic", "moved-topic", "special-default", "trunk", "checked-upstream", "unmerged-topic"] {
            graph_push_remote_tip(&actions, branch, head);
        }
        // The remote default may have an arbitrary branch name.
        bare.set_head("refs/heads/special-default").unwrap();
        assert!(actions.apply_graph_ref_mutation("refs/remotes/origin/special-default", &head.to_string(), &action).is_err());
        bare.set_head(&format!("refs/heads/{current}")).unwrap();
        assert!(actions.apply_graph_ref_mutation("refs/remotes/origin/trunk", &head.to_string(), &action).is_err());
        git_in_dir(actions.root(), &["branch", "--set-upstream-to=refs/remotes/origin/checked-upstream", "--", &current]).unwrap();
        assert!(actions.apply_graph_ref_mutation("refs/remotes/origin/checked-upstream", &head.to_string(), &action).is_err());
        git_in_dir(actions.root(), &["branch", &format!("--set-upstream-to=refs/remotes/origin/{current}"), "--", &current]).unwrap();

        let next = graph_remote_commit(&actions, head, "unmerged remote work");
        graph_push_remote_tip(&actions, "unmerged-topic", next);
        assert!(actions.apply_graph_ref_mutation("refs/remotes/origin/unmerged-topic", &next.to_string(), &action).is_err());
        graph_push_remote_tip(&actions, "moved-topic", next);
        actions.repo.reference("refs/remotes/origin/moved-topic", head, true, "stale tracking fixture").unwrap();
        assert!(actions.apply_graph_ref_mutation("refs/remotes/origin/moved-topic", &head.to_string(), &action).is_err(), "server-side lease must reject concurrent move");
        assert_eq!(bare.find_reference("refs/heads/moved-topic").unwrap().target(), Some(next));

        actions.repo.branch("merged-topic", &actions.repo.find_commit(head).unwrap(), false).unwrap();
        actions.apply_graph_ref_mutation("refs/remotes/origin/merged-topic", &head.to_string(), &action).unwrap();
        assert!(bare.find_reference("refs/heads/merged-topic").is_err());
        assert!(actions.repo.find_reference("refs/remotes/origin/merged-topic").is_err());
        assert_eq!(actions.repo.find_reference("refs/heads/merged-topic").unwrap().target(), Some(head));
        for branch in ["special-default", "trunk", "checked-upstream", "unmerged-topic"] {
            assert!(bare.find_reference(&format!("refs/heads/{branch}")).is_ok());
        }
        assert_eq!(actions.repo.head().unwrap().target(), Some(head));
        assert_eq!(fs::read(actions.repo.path().join("index")).unwrap(), index);
        assert_eq!(fs::read_to_string(actions.root().join("a.txt")).unwrap(), "dirty but keep");
    }

    #[test]
    fn graph_tag_mutations_review_exact_annotated_object_and_never_force_or_follow_tags() {
        let (_work, remote, actions, _) = bare_remote_fixture();
        let repo = &actions.repo;
        let head = repo.head().unwrap().peel_to_commit().unwrap();
        let sig = Signature::now("Test", "test@example.invalid").unwrap();
        let tag = repo.tag("release/v1", head.as_object(), &sig, "reviewed release", false).unwrap();
        let unrelated = repo.tag("unrelated", head.as_object(), &sig, "do not publish", false).unwrap();
        repo.config().unwrap().set_bool("push.followTags", true).unwrap();
        let graph = crate::git_history::GitHistorySnapshot::load(actions.root()).unwrap();
        let loaded = graph.tags.iter().find(|tag| tag.name == "release/v1").unwrap();
        assert_eq!(loaded.oid, head.id().to_string());
        assert_eq!(loaded.object_oid, tag.to_string());
        assert_eq!(graph.remotes, vec!["origin".to_owned()]);
        let reference = "refs/tags/release/v1";
        let index = fs::read(repo.path().join("index")).unwrap();
        fs::write(actions.root().join("a.txt"), "dirty editor disk").unwrap();
        let push = GitGraphRefMutation::PushTag { remote: "origin".into() };
        assert!(actions.apply_graph_ref_mutation(reference, &head.id().to_string(), &push).is_err());
        assert!(actions.apply_graph_ref_mutation(reference, &tag.to_string(), &GitGraphRefMutation::PushTag { remote: "-bad".into() }).is_err());
        actions.apply_graph_ref_mutation(reference, &tag.to_string(), &push).unwrap();
        let bare = Repository::open_bare(remote.path()).unwrap();
        assert_eq!(bare.find_reference(reference).unwrap().target(), Some(tag));
        assert!(bare.find_reference("refs/tags/unrelated").is_err());
        // Retag the same commit: the peeled commit hash stays identical but
        // the annotation changed. Old review must refuse, and the new tag
        // cannot force-overwrite the already published tag.
        let retag = repo.tag("release/v1", head.as_object(), &sig, "new annotation", true).unwrap();
        assert_ne!(tag, retag);
        assert!(actions.apply_graph_ref_mutation(reference, &tag.to_string(), &GitGraphRefMutation::DeleteTag).is_err());
        assert!(actions.apply_graph_ref_mutation(reference, &retag.to_string(), &push).is_err());
        assert_eq!(repo.find_reference(reference).unwrap().target(), Some(retag));
        assert_eq!(bare.find_reference(reference).unwrap().target(), Some(tag));
        actions.apply_graph_ref_mutation(reference, &retag.to_string(), &GitGraphRefMutation::DeleteTag).unwrap();
        assert!(repo.find_reference(reference).is_err());
        assert_eq!(bare.find_reference(reference).unwrap().target(), Some(tag));
        assert_eq!(repo.find_reference("refs/tags/unrelated").unwrap().target(), Some(unrelated));
        assert_eq!(repo.head().unwrap().target(), Some(head.id()));
        assert_eq!(fs::read(repo.path().join("index")).unwrap(), index);
        assert_eq!(fs::read_to_string(actions.root().join("a.txt")).unwrap(), "dirty editor disk");
    }

    #[test]
    fn graph_reviewed_merged_branch_deletion_rejects_stale_and_protected_refs() {
        let (_dir, actions) = repo_fixture();
        let repo = &actions.repo;
        let head = repo.head().unwrap().peel_to_commit().unwrap();
        repo.branch("merged-exact", &head, false).unwrap();
        repo.branch("develop", &head, false).unwrap();
        let mutation = GitGraphRefMutation::DeleteMergedBranch;
        let expected = head.id().to_string();
        assert!(actions.apply_graph_ref_mutation("refs/heads/merged-exact", &"a".repeat(40), &mutation).is_err());
        assert!(actions.apply_graph_ref_mutation("refs/heads/develop", &expected, &mutation).is_err());
        assert!(repo.find_branch("merged-exact", BranchType::Local).is_ok());
        actions.apply_graph_ref_mutation("refs/heads/merged-exact", &expected, &mutation).unwrap();
        assert!(repo.find_branch("merged-exact", BranchType::Local).is_err());
        assert_eq!(repo.head().unwrap().target(), Some(head.id()));
    }

    #[test]
    fn safe_branch_delete_only_allows_merged_inactive_local() {
        let (_dir, actions) = repo_fixture();
        let repo = &actions.repo;
        let head = repo.head().unwrap().peel_to_commit().unwrap();
        let current_id = head.id();
        let active_name = repo.head().unwrap().shorthand().unwrap().to_owned();
        repo.branch("merged-safe", &head, false).unwrap();
        repo.branch("develop", &head, false).unwrap();
        assert!(actions.delete_merged_inactive_branch("develop").is_err());
        assert!(actions.delete_merged_inactive_branch(&active_name).is_err());
        assert!(actions.delete_merged_inactive_branch("../escape").is_err());
        assert!(actions.delete_merged_inactive_branch("merged-safe").is_ok());
        assert!(repo.find_branch("merged-safe", BranchType::Local).is_err());
        assert_eq!(repo.head().unwrap().target(), Some(current_id));
        assert_eq!(repo.head().unwrap().shorthand().unwrap(), active_name);

        // A unique branch commit not reachable from current HEAD is protected.
        let sig = git2::Signature::now("Test", "test@example.invalid").unwrap();
        let next = repo
            .commit(
                Some("refs/heads/unmerged-safe"),
                &sig,
                &sig,
                "unique commit",
                &head.tree().unwrap(),
                &[&head],
            )
            .unwrap();
        assert_ne!(next, current_id);
        assert!(actions
            .delete_merged_inactive_branch("unmerged-safe")
            .is_err());
        assert!(repo.find_branch("unmerged-safe", BranchType::Local).is_ok());
        assert_eq!(repo.head().unwrap().target(), Some(current_id));
    }

    #[test]
    fn safe_branch_delete_refuses_any_worktree_owner() {
        let (_dir, actions) = repo_fixture();
        let manager = crate::worktree_manager::WorktreeManager::discover(actions.root()).unwrap();
        let linked = manager.create("occupied-delete").unwrap();
        assert!(actions
            .delete_merged_inactive_branch("occupied-delete")
            .is_err());
        assert!(actions
            .repo
            .find_branch("occupied-delete", BranchType::Local)
            .is_ok());
        manager.remove(&linked, true).unwrap();
    }

    #[test]
    fn branch_switch_cannot_checkout_branch_owned_by_linked_worktree() {
        let (_dir, actions) = repo_fixture();
        let manager = crate::worktree_manager::WorktreeManager::discover(actions.root()).unwrap();
        let linked = manager.create("occupied").unwrap();
        let initial = actions.repo.head().unwrap().peel_to_commit().unwrap().id();
        let failure = actions.switch_branch("occupied").unwrap_err();
        assert!(failure.contains("another worktree"), "{failure}");
        assert_eq!(
            actions.repo.head().unwrap().peel_to_commit().unwrap().id(),
            initial
        );
        assert!(linked.exists());
        manager.remove(&linked, true).unwrap();
    }

    #[test]
    fn dirty_worktree_never_switches_branches() {
        let (_dir, actions) = repo_fixture();
        let head = actions.repo.head().unwrap().peel_to_commit().unwrap();
        actions.repo.branch("other", &head, false).unwrap();
        fs::write(actions.root().join("a.txt"), "dirty").unwrap();
        assert!(actions.switch_branch("other").is_err());
        assert_ne!(actions.repo.head().unwrap().shorthand().unwrap(), "other");
    }

    #[test]
    fn explicit_fast_forward_merge_advances_current_branch_without_switching() {
        let (dir, actions) = repo_fixture();
        let first = actions.repo.head().unwrap().peel_to_commit().unwrap();
        let initial_name = actions.repo.head().unwrap().shorthand().unwrap().to_owned();
        actions.repo.branch("feature", &first, false).unwrap();
        actions.repo.set_head("refs/heads/feature").unwrap();
        // Both local refs start at the same commit: there is no worktree
        // checkout needed before committing new fixture changes on feature.
        fs::write(dir.path().join("a.txt"), "feature changes").unwrap();
        let mut index = actions.repo.index().unwrap();
        index.add_path(Path::new("a.txt")).unwrap();
        let tree = actions.repo.find_tree(index.write_tree().unwrap()).unwrap();
        let signature = Signature::now("Fixture", "fixture@example.invalid").unwrap();
        let feature_oid = actions
            .repo
            .commit(
                Some("HEAD"),
                &signature,
                &signature,
                "feature",
                &tree,
                &[&first],
            )
            .unwrap();
        drop(tree);
        drop(index);
        actions
            .repo
            .set_head(&format!("refs/heads/{initial_name}"))
            .unwrap();
        // Fixture-only reset after switching symbolic HEAD; unlike the
        // production merge action this disposable checkout may discard the
        // fixture's previous feature-branch index/workdir contents.
        actions
            .repo
            .checkout_head(Some(CheckoutBuilder::new().force()))
            .unwrap();
        assert_eq!(
            fs::read_to_string(dir.path().join("a.txt")).unwrap(),
            "before"
        );
        let message = actions.merge_fast_forward("feature").unwrap();
        assert!(message.contains("Fast-forwarded"));
        assert_eq!(
            actions.repo.head().unwrap().shorthand().unwrap(),
            initial_name
        );
        assert_eq!(
            actions.repo.head().unwrap().peel_to_commit().unwrap().id(),
            feature_oid
        );
        assert_eq!(
            fs::read_to_string(dir.path().join("a.txt")).unwrap(),
            "feature changes"
        );
        assert!(actions
            .merge_fast_forward("feature")
            .unwrap()
            .contains("already up to date"));
    }

    #[test]
    fn fast_forward_refuses_dirty_or_divergent_histories() {
        let (dir, actions) = repo_fixture();
        let initial = actions.repo.head().unwrap().peel_to_commit().unwrap();
        actions.repo.branch("feature", &initial, false).unwrap();
        fs::write(dir.path().join("untracked.txt"), "do not change").unwrap();
        assert!(actions.merge_fast_forward("feature").is_err());
        assert_eq!(
            fs::read_to_string(dir.path().join("untracked.txt")).unwrap(),
            "do not change"
        );
        fs::remove_file(dir.path().join("untracked.txt")).unwrap();
        // The source is behind HEAD after another commit; it cannot be
        // fast-forwarded into the new HEAD.
        fs::write(dir.path().join("a.txt"), "new main").unwrap();
        actions.stage_file(Path::new("a.txt")).unwrap();
        actions.commit("main advanced").unwrap();
        let before = actions.repo.head().unwrap().peel_to_commit().unwrap().id();
        assert!(actions.merge_fast_forward("feature").is_err());
        assert_eq!(
            actions.repo.head().unwrap().peel_to_commit().unwrap().id(),
            before
        );
        assert_eq!(
            fs::read_to_string(dir.path().join("a.txt")).unwrap(),
            "new main"
        );
    }

    fn fixture_commit(actions: &GitActions, file: &str, content: &str, message: &str) -> git2::Oid {
        fs::write(actions.root.join(file), content).unwrap();
        let mut index = actions.repo.index().unwrap();
        index.add_path(Path::new(file)).unwrap();
        let tree = actions.repo.find_tree(index.write_tree().unwrap()).unwrap();
        index.write().unwrap();
        let parent = actions.repo.head().unwrap().peel_to_commit().unwrap();
        let signature = Signature::now("Merge Fixture", "merge@example.invalid").unwrap();
        actions
            .repo
            .commit(
                Some("HEAD"),
                &signature,
                &signature,
                message,
                &tree,
                &[&parent],
            )
            .unwrap()
    }

    fn fixture_divergence(
        conflicting: bool,
    ) -> (tempfile::TempDir, GitActions, git2::Oid, git2::Oid) {
        let (dir, actions) = repo_fixture();
        let initial_name = actions.repo.head().unwrap().shorthand().unwrap().to_owned();
        let first = actions.repo.head().unwrap().peel_to_commit().unwrap();
        actions.repo.branch("feature", &first, false).unwrap();
        let ours = fixture_commit(
            &actions,
            if conflicting { "a.txt" } else { "ours.txt" },
            "ours\n",
            "ours change",
        );
        actions.repo.set_head("refs/heads/feature").unwrap();
        // Force checkout is fixture-only, to restore the other disposable tree.
        actions
            .repo
            .checkout_head(Some(CheckoutBuilder::new().force()))
            .unwrap();
        let mut index = actions.repo.index().unwrap();
        index.read_tree(&first.tree().unwrap()).unwrap();
        index.write().unwrap();
        drop(index);
        let theirs = fixture_commit(
            &actions,
            if conflicting { "a.txt" } else { "theirs.txt" },
            "theirs\n",
            "theirs change",
        );
        actions
            .repo
            .set_head(&format!("refs/heads/{initial_name}"))
            .unwrap();
        actions
            .repo
            .checkout_head(Some(CheckoutBuilder::new().force()))
            .unwrap();
        let ours_tree = actions.repo.find_commit(ours).unwrap().tree().unwrap();
        let mut index = actions.repo.index().unwrap();
        index.read_tree(&ours_tree).unwrap();
        index.write().unwrap();
        drop(index);
        drop(ours_tree);
        drop(first);
        (dir, actions, ours, theirs)
    }

    #[test]
    fn non_fast_forward_without_conflicts_creates_two_parent_commit_and_clean_tree() {
        let (dir, actions, ours, theirs) = fixture_divergence(false);
        let name = actions.repo.head().unwrap().shorthand().unwrap().to_owned();
        let result = actions
            .merge_without_conflicts("feature")
            .unwrap_or_else(|error| {
                let statuses = actions.repo.statuses(None).unwrap();
                panic!(
                    "{error}; fixture statuses: {:?}",
                    statuses
                        .iter()
                        .map(|s| (s.path().map(str::to_owned), s.status()))
                        .collect::<Vec<_>>()
                );
            });
        assert!(result.contains("Merged"), "{result}");
        let merged = actions.repo.head().unwrap().peel_to_commit().unwrap();
        assert_eq!(merged.parent_count(), 2);
        assert_eq!(merged.parent_id(0).unwrap(), ours);
        assert_eq!(merged.parent_id(1).unwrap(), theirs);
        assert_eq!(actions.repo.head().unwrap().shorthand().unwrap(), name);
        assert_eq!(
            fs::read_to_string(dir.path().join("ours.txt")).unwrap(),
            "ours\n"
        );
        assert_eq!(
            fs::read_to_string(dir.path().join("theirs.txt")).unwrap(),
            "theirs\n"
        );
        assert!(actions.repo.statuses(None).unwrap().is_empty());
    }

    #[test]
    fn divergent_conflicts_do_not_modify_index_worktree_or_branch() {
        let (dir, actions, ours, theirs) = fixture_divergence(true);
        let index_tree = actions.repo.index().unwrap().write_tree().unwrap();
        let error = actions.merge_without_conflicts("feature").unwrap_err();
        assert!(error.contains("conflict"), "{error}");
        assert_eq!(
            actions.repo.head().unwrap().peel_to_commit().unwrap().id(),
            ours
        );
        assert_eq!(
            actions
                .repo
                .find_branch("feature", BranchType::Local)
                .unwrap()
                .get()
                .peel_to_commit()
                .unwrap()
                .id(),
            theirs
        );
        assert_eq!(
            actions.repo.index().unwrap().write_tree().unwrap(),
            index_tree
        );
        assert_eq!(
            fs::read_to_string(dir.path().join("a.txt")).unwrap(),
            "ours\n"
        );
        assert!(actions.repo.statuses(None).unwrap().is_empty());
    }

    #[test]
    fn divergent_merge_rejects_untracked_files_without_modifying_them() {
        let (dir, actions, ours, _) = fixture_divergence(false);
        fs::write(dir.path().join("private-notes.txt"), "leave me").unwrap();
        assert!(actions.merge_without_conflicts("feature").is_err());
        assert_eq!(
            actions.repo.head().unwrap().peel_to_commit().unwrap().id(),
            ours
        );
        assert_eq!(
            fs::read_to_string(dir.path().join("private-notes.txt")).unwrap(),
            "leave me"
        );
        assert!(!dir.path().join("theirs.txt").exists());
    }

    #[test]
    fn stash_save_and_apply_preserve_untracked_files_and_stash_identity() {
        let (dir, mut actions) = repo_fixture();
        let before = actions.repo.head().unwrap().target().unwrap();
        let original = fs::read(dir.path().join("a.txt")).unwrap();
        fs::write(dir.path().join("a.txt"), "unsaved tracked edits").unwrap();
        fs::write(dir.path().join("untracked.txt"), "personal untracked").unwrap();
        assert!(actions
            .stash_tracked_changes()
            .unwrap()
            .contains("Saved tracked"));
        assert_eq!(fs::read(dir.path().join("a.txt")).unwrap(), original);
        assert_eq!(
            fs::read_to_string(dir.path().join("untracked.txt")).unwrap(),
            "personal untracked"
        );
        // Failed application must not remove the stash or touch an untracked
        // file the user created after saving their tracked changes.
        assert!(actions.apply_latest_stash().is_err());
        fs::remove_file(dir.path().join("untracked.txt")).unwrap();
        assert!(actions.apply_latest_stash().unwrap().contains("retained"));
        assert_eq!(
            fs::read_to_string(dir.path().join("a.txt")).unwrap(),
            "unsaved tracked edits"
        );
        let mut entries = Vec::new();
        actions
            .repo
            .stash_foreach(|index, _message, oid| {
                entries.push((index, *oid));
                true
            })
            .unwrap();
        assert_eq!(entries.len(), 1, "Apply must never silently pop the stash");
        assert!(actions.apply_latest_stash().is_err());
        assert_eq!(actions.repo.head().unwrap().target().unwrap(), before);
        assert!(actions.stash_tracked_changes().is_ok());
    }

    #[test]
    fn classic_stash_pop_restores_changes_and_consumes_only_successful_stash() {
        let (dir, mut actions) = repo_fixture();
        fs::write(dir.path().join("a.txt"), "stash pop should restore this").unwrap();
        actions.stash_tracked_changes().unwrap();
        assert!(actions.pop_latest_stash().unwrap().contains("popped"));
        assert_eq!(
            fs::read_to_string(dir.path().join("a.txt")).unwrap(),
            "stash pop should restore this",
        );
        let mut count = 0usize;
        actions.repo.stash_foreach(|_, _, _| {
            count += 1;
            true
        }).unwrap();
        assert_eq!(count, 0, "Classic Stash Pop must consume the applied stash");
        assert!(actions.pop_latest_stash().is_err());
    }

    #[test]
    fn stash_refuses_missing_tracked_changes_and_keeps_untracked_files() {
        let (dir, mut actions) = repo_fixture();
        fs::write(dir.path().join("untracked.txt"), "only untracked").unwrap();
        assert!(actions
            .stash_tracked_changes()
            .unwrap_err()
            .contains("No tracked"));
        assert!(actions.apply_latest_stash().is_err());
        assert_eq!(
            fs::read_to_string(dir.path().join("untracked.txt")).unwrap(),
            "only untracked"
        );
    }

    fn bare_remote_fixture() -> (tempfile::TempDir, tempfile::TempDir, GitActions, String) {
        let (work, actions) = repo_fixture();
        let remote = tempfile::tempdir().unwrap();
        let bare = Repository::init_bare(remote.path()).unwrap();
        let current = actions.repo.head().unwrap().shorthand().unwrap().to_owned();
        bare.set_head(&format!("refs/heads/{current}")).unwrap();
        let remote_path = remote.path().to_str().unwrap();
        git_in_dir(actions.root(), &["remote", "add", "origin", remote_path]).unwrap();
        let refspec = format!("refs/heads/{current}");
        git_in_dir(actions.root(), &["push", "-u", "origin", &refspec]).unwrap();
        assert_eq!(
            actions.current_tracking().unwrap(),
            (current.clone(), "origin".into(), current.clone())
        );
        (work, remote, actions, current)
    }

    #[test]
    fn publish_branch_sets_upstream_without_touching_unsaved_worktree_files() {
        let (work, actions) = repo_fixture();
        let remote = tempfile::tempdir().unwrap();
        Repository::init_bare(remote.path()).unwrap();
        actions.repo.remote("origin", remote.path().to_str().unwrap()).unwrap();
        let branch = actions.repo.head().unwrap().shorthand().unwrap().to_owned();
        let oid = actions.repo.head().unwrap().target().unwrap();
        let index_before = fs::read(actions.repo.path().join("index")).unwrap();
        fs::write(work.path().join("untracked.txt"), "do not touch").unwrap();
        let response = actions.publish_current_branch().unwrap();
        assert!(response.contains("upstream configured"));
        let remote_repo = Repository::open_bare(remote.path()).unwrap();
        assert_eq!(
            remote_repo.find_reference(&format!("refs/heads/{branch}")).unwrap().target(),
            Some(oid),
        );
        let reopened = Repository::open(actions.root()).unwrap();
        let tracking = reopened.find_branch(&branch, BranchType::Local).unwrap()
            .upstream().unwrap();
        assert_eq!(tracking.name().unwrap(), Some(format!("origin/{branch}").as_str()));
        assert_eq!(reopened.head().unwrap().target(), Some(oid));
        assert_eq!(fs::read(reopened.path().join("index")).unwrap(), index_before);
        assert_eq!(fs::read_to_string(work.path().join("untracked.txt")).unwrap(), "do not touch");
        assert!(actions.publish_current_branch().is_err(), "repeating Publish must refuse tracking");
    }

    #[test]
    fn publish_branch_refuses_missing_remote_and_existing_remote_branch() {
        let (_work, actions) = repo_fixture();
        assert!(actions.publish_current_branch().unwrap_err().contains("No Git remote"));
        let remote = tempfile::tempdir().unwrap();
        Repository::init_bare(remote.path()).unwrap();
        actions.repo.remote("origin", remote.path().to_str().unwrap()).unwrap();
        let branch = actions.repo.head().unwrap().shorthand().unwrap().to_owned();
        let branch_ref = format!("refs/heads/{branch}");
        git_in_dir(actions.root(), &["push", "--", "origin", &branch_ref]).unwrap();
        let result = actions.publish_current_branch().unwrap_err();
        assert!(result.contains("already exists"), "{result}");
        assert!(actions.repo.config().unwrap().get_string(&format!("branch.{branch}.remote")).is_err());
    }

    #[test]
    fn explicit_push_and_ff_pull_exchange_commits_through_configured_local_remote() {
        let (work, remote, actions, branch) = bare_remote_fixture();
        let first = actions.repo.head().unwrap().peel_to_commit().unwrap().id();
        actions
            .fetch_current_remote()
            .expect("CLI Fetch works with configured local remote");
        let ours = fixture_commit(&actions, "a.txt", "local update", "local new");
        assert!(actions
            .push_current_upstream()
            .unwrap()
            .contains("without force"));
        assert_eq!(
            Repository::open_bare(remote.path())
                .unwrap()
                .find_reference(&format!("refs/heads/{branch}"))
                .unwrap()
                .target()
                .unwrap(),
            ours
        );
        assert_ne!(first, ours);
        let second = tempfile::tempdir().unwrap();
        let clone = second.path().join("clone");
        git_in_dir(
            second.path(),
            &[
                "clone",
                remote.path().to_str().unwrap(),
                clone.to_str().unwrap(),
            ],
        )
        .unwrap();
        let clone_actions = GitActions::open(&dunce::canonicalize(&clone).unwrap()).unwrap();
        let remote_tip = fixture_commit(&clone_actions, "a.txt", "remote update", "remote new");
        let refspec = format!("refs/heads/{branch}");
        git_in_dir(&clone, &["push", "origin", &refspec]).unwrap();
        assert!(actions.pull_ff_only().unwrap().contains("fast-forward"));
        assert_eq!(
            actions.repo.head().unwrap().peel_to_commit().unwrap().id(),
            remote_tip
        );
        assert_eq!(
            fs::read_to_string(work.path().join("a.txt")).unwrap(),
            "remote update"
        );
        assert!(actions.repo.statuses(None).unwrap().is_empty());
    }

    #[test]
    fn selected_branch_fetch_fast_forwards_ref_without_switching_or_touching_files() {
        let (work, remote, actions, current) = bare_remote_fixture();
        let original = actions.repo.head().unwrap().peel_to_commit().unwrap().id();
        actions
            .repo
            .branch("topic", &actions.repo.find_commit(original).unwrap(), false)
            .unwrap();
        git_in_dir(
            actions.root(),
            &["push", "-u", "origin", "refs/heads/topic"],
        )
        .unwrap();
        let clone_dir = tempfile::tempdir().unwrap();
        let clone = clone_dir.path().join("clone");
        git_in_dir(
            clone_dir.path(),
            &[
                "clone",
                remote.path().to_str().unwrap(),
                clone.to_str().unwrap(),
            ],
        )
        .unwrap();
        git_in_dir(
            &clone,
            &["checkout", "-b", "topic", "--track", "origin/topic"],
        )
        .unwrap();
        let clone_actions = GitActions::open(&dunce::canonicalize(&clone).unwrap()).unwrap();
        let upstream_oid =
            fixture_commit(&clone_actions, "topic.txt", "branch update", "topic new");
        git_in_dir(&clone, &["push", "origin", "refs/heads/topic"]).unwrap();
        let before_file = fs::read(work.path().join("a.txt")).unwrap();
        assert!(
            actions.pull_branch_without_switch(&current).is_err(),
            "checked-out current branch must not be advanced without updating its worktree"
        );
        assert!(actions
            .pull_branch_without_switch("topic")
            .unwrap()
            .contains("without switching"));
        assert_eq!(
            actions
                .repo
                .find_branch("topic", BranchType::Local)
                .unwrap()
                .get()
                .peel_to_commit()
                .unwrap()
                .id(),
            upstream_oid
        );
        assert_eq!(
            actions.repo.head().unwrap().peel_to_commit().unwrap().id(),
            original
        );
        assert_eq!(actions.repo.head().unwrap().shorthand().unwrap(), current);
        assert_eq!(fs::read(work.path().join("a.txt")).unwrap(), before_file);
        assert!(!work.path().join("topic.txt").exists());
    }

    #[test]
    fn g05_selected_pull_push_and_merge_preserve_active_branch_and_dirty_worktree() {
        let (work, remote, actions, current) = bare_remote_fixture();
        let original_head = actions.repo.head().unwrap().target().unwrap();
        let first = actions.repo.find_commit(original_head).unwrap();
        actions.repo.branch("topic", &first, false).unwrap();
        git_in_dir(
            actions.root(),
            &["push", "-u", "origin", "refs/heads/topic"],
        )
        .unwrap();
        let clone_dir = tempfile::tempdir().unwrap();
        let clone = clone_dir.path().join("clone");
        git_in_dir(
            clone_dir.path(),
            &[
                "clone",
                remote.path().to_str().unwrap(),
                clone.to_str().unwrap(),
            ],
        )
        .unwrap();
        git_in_dir(
            &clone,
            &["checkout", "-b", "topic", "--track", "origin/topic"],
        )
        .unwrap();
        let upstream = GitActions::open(&dunce::canonicalize(&clone).unwrap()).unwrap();
        let upstream_oid =
            fixture_commit(&upstream, "topic.txt", "topic from remote", "topic update");
        git_in_dir(&clone, &["push", "origin", "refs/heads/topic"]).unwrap();

        // The active Editor may have unsaved text and the active worktree
        // may contain unrelated dirty/untracked files. Neither selected
        // branch Pull nor Push may modify them.
        fs::write(work.path().join("a.txt"), "active workspace local edits").unwrap();
        fs::write(work.path().join("keep.txt"), "untouched untracked").unwrap();
        assert!(actions
            .pull_branch_without_switch("topic")
            .unwrap()
            .contains("without switching"));
        assert_eq!(
            actions
                .repo
                .find_reference("refs/heads/topic")
                .unwrap()
                .target(),
            Some(upstream_oid)
        );
        assert_eq!(actions.repo.head().unwrap().target(), Some(original_head));
        assert_eq!(actions.repo.head().unwrap().shorthand().unwrap(), current);
        assert_eq!(
            fs::read_to_string(work.path().join("a.txt")).unwrap(),
            "active workspace local edits"
        );
        assert_eq!(
            fs::read_to_string(work.path().join("keep.txt")).unwrap(),
            "untouched untracked"
        );
        assert!(!work.path().join("topic.txt").exists());

        let parent = actions.repo.find_commit(upstream_oid).unwrap();
        let original_tree = parent.tree().unwrap();
        let mut builder = actions.repo.treebuilder(Some(&original_tree)).unwrap();
        let content = actions.repo.blob(b"local topic commit").unwrap();
        builder
            .insert("topic-local.txt", content, 0o100644)
            .unwrap();
        let next_tree = actions.repo.find_tree(builder.write().unwrap()).unwrap();
        let sig = Signature::now("G05 QA", "g05@example.invalid").unwrap();
        let next = actions
            .repo
            .commit(None, &sig, &sig, "topic local", &next_tree, &[&parent])
            .unwrap();
        actions
            .repo
            .find_reference("refs/heads/topic")
            .unwrap()
            .set_target(next, "g05 topic ref update")
            .unwrap();

        assert!(actions
            .push_branch_without_switch("topic")
            .unwrap()
            .contains("without switching"));
        assert_eq!(
            Repository::open_bare(remote.path())
                .unwrap()
                .find_reference("refs/heads/topic")
                .unwrap()
                .target(),
            Some(next)
        );
        assert_eq!(actions.repo.head().unwrap().target(), Some(original_head));
        assert_eq!(
            fs::read_to_string(work.path().join("keep.txt")).unwrap(),
            "untouched untracked"
        );
        assert_eq!(
            fs::read_to_string(work.path().join("a.txt")).unwrap(),
            "active workspace local edits"
        );

        // Merge is different: it intentionally updates the current branch's
        // checked-out worktree and must refuse dirty files until saved.
        assert!(actions.merge_without_conflicts("topic").is_err());
        assert_eq!(actions.repo.head().unwrap().target(), Some(original_head));
        fs::write(work.path().join("a.txt"), "before").unwrap();
        fs::remove_file(work.path().join("keep.txt")).unwrap();
        let merged = actions.merge_without_conflicts("topic").unwrap();
        assert!(merged.contains(&current), "{merged}");
        assert_eq!(actions.repo.head().unwrap().shorthand().unwrap(), current);
        assert_eq!(actions.repo.head().unwrap().target(), Some(next));
        assert_eq!(
            fs::read_to_string(work.path().join("topic.txt")).unwrap(),
            "topic from remote"
        );
        assert_eq!(
            fs::read_to_string(work.path().join("topic-local.txt")).unwrap(),
            "local topic commit"
        );
    }
    #[test]
    fn selected_branch_push_uses_exact_upstream_and_never_moves_head() {
        let (work, remote, actions, _current) = bare_remote_fixture();
        let head = actions.repo.head().unwrap().peel_to_commit().unwrap();
        let original = head.id();
        actions.repo.branch("topic", &head, false).unwrap();
        git_in_dir(
            actions.root(),
            &["push", "-u", "origin", "refs/heads/topic"],
        )
        .unwrap();
        let tree = head.tree().unwrap();
        let signature = Signature::now("Test", "test@example.invalid").unwrap();
        let new = actions
            .repo
            .commit(None, &signature, &signature, "topic only", &tree, &[&head])
            .unwrap();
        actions
            .repo
            .find_reference("refs/heads/topic")
            .unwrap()
            .set_target(new, "test fixture advances non-checked-out topic")
            .unwrap();
        assert!(actions
            .push_branch_without_switch("topic")
            .unwrap()
            .contains("without switching"));
        assert_eq!(
            Repository::open_bare(remote.path())
                .unwrap()
                .find_reference("refs/heads/topic")
                .unwrap()
                .target()
                .unwrap(),
            new
        );
        assert_eq!(
            actions.repo.head().unwrap().peel_to_commit().unwrap().id(),
            original
        );
        assert_eq!(
            fs::read_to_string(work.path().join("a.txt")).unwrap(),
            "before"
        );
        assert!(actions.push_branch_without_switch("../unsafe").is_err());
    }

    #[test]
    fn pull_never_merges_divergence_or_overwrites_dirty_workspace() {
        let (work, remote, actions, branch) = bare_remote_fixture();
        let second = tempfile::tempdir().unwrap();
        let clone = second.path().join("clone");
        git_in_dir(
            second.path(),
            &[
                "clone",
                remote.path().to_str().unwrap(),
                clone.to_str().unwrap(),
            ],
        )
        .unwrap();
        let clone_actions = GitActions::open(&dunce::canonicalize(&clone).unwrap()).unwrap();
        fixture_commit(
            &clone_actions,
            "remote.txt",
            "remote change",
            "upstream diverges",
        );
        let refspec = format!("refs/heads/{branch}");
        git_in_dir(&clone, &["push", "origin", &refspec]).unwrap();
        let ours = fixture_commit(&actions, "a.txt", "local divergence", "local diverges");
        assert!(
            actions.pull_ff_only().is_err(),
            "Diverged histories must not auto merge"
        );
        assert_eq!(
            actions.repo.head().unwrap().peel_to_commit().unwrap().id(),
            ours
        );
        assert_eq!(
            fs::read_to_string(work.path().join("a.txt")).unwrap(),
            "local divergence"
        );
        assert!(!work.path().join("remote.txt").exists());
        assert!(
            actions.push_current_upstream().is_err(),
            "Non-FF push must be rejected"
        );
        fs::write(work.path().join("untracked.txt"), "private").unwrap();
        assert!(
            actions.pull_ff_only().is_err(),
            "Untracked files block Pull"
        );
        assert_eq!(
            fs::read_to_string(work.path().join("untracked.txt")).unwrap(),
            "private"
        );
        assert_eq!(
            actions.repo.head().unwrap().peel_to_commit().unwrap().id(),
            ours
        );
    }

    #[test]
    fn source_control_scope_remote_actions_use_only_child_tracking_repository() {
        let (_work, parent_remote, parent, parent_branch) = bare_remote_fixture();
        let parent_oid = parent.repo.head().unwrap().target().unwrap();
        let nested = parent.root.join("child");
        fs::create_dir(&nested).unwrap();
        let child = Repository::init(&nested).unwrap();
        child.config().unwrap().set_bool("core.autocrlf", false).unwrap();
        fs::write(nested.join("a.txt"), "child baseline").unwrap();
        let mut index = child.index().unwrap();
        index.add_path(Path::new("a.txt")).unwrap();
        index.write().unwrap();
        let tree = child.find_tree(index.write_tree().unwrap()).unwrap();
        let signature = Signature::now("Fixture", "fixture@example.invalid").unwrap();
        let base = child.commit(Some("HEAD"), &signature, &signature, "child base", &tree, &[]).unwrap();
        let branch = child.head().unwrap().shorthand().unwrap().to_owned();
        let child_remote = tempfile::tempdir().unwrap();
        let bare = Repository::init_bare(child_remote.path()).unwrap();
        bare.set_head(&format!("refs/heads/{branch}")).unwrap();
        child.remote("child-remote", child_remote.path().to_str().unwrap()).unwrap();
        let scope = crate::git_inspect::GitSourceControlScope::new(&parent.root, Some(Path::new("child"))).unwrap();
        let writer = GitActions::open_scoped(&scope).unwrap();
        writer.run_scoped_remote(ScopedRemoteAction::Publish, &branch, None).unwrap();
        let tracking = format!("child-remote/{branch}");
        assert_eq!(bare.find_reference(&format!("refs/heads/{branch}")).unwrap().target(), Some(base));
        // A competing origin must not override the configured upstream.
        child.remote("origin", parent_remote.path().to_str().unwrap()).unwrap();
        let clone = tempfile::tempdir().unwrap();
        let clone_path = clone.path().join("checkout");
        git_in_dir(clone.path(), &["clone", child_remote.path().to_str().unwrap(), clone_path.to_str().unwrap()]).unwrap();
        let peer = GitActions::open(&dunce::canonicalize(&clone_path).unwrap()).unwrap();
        peer.repo.config().unwrap().set_bool("core.autocrlf", false).unwrap();
        let next = fixture_commit(&peer, "peer.txt", "peer", "child upstream");
        peer.push_current_upstream().unwrap();
        writer.run_scoped_remote(ScopedRemoteAction::Fetch, &branch, Some(&tracking)).unwrap();
        assert_eq!(child.find_reference(&format!("refs/remotes/{tracking}")).unwrap().target(), Some(next));
        assert!(child.find_reference(&format!("refs/remotes/origin/{parent_branch}")).is_err());
        assert!(writer.run_scoped_remote(ScopedRemoteAction::Pull, &branch, Some("wrong/upstream")).is_err());
        fs::write(nested.join("untracked.txt"), "private").unwrap();
        assert!(writer.run_scoped_remote(ScopedRemoteAction::Pull, &branch, Some(&tracking)).is_err());
        fs::remove_file(nested.join("untracked.txt")).unwrap();
        writer.run_scoped_remote(ScopedRemoteAction::Pull, &branch, Some(&tracking)).unwrap();
        assert_eq!(child.head().unwrap().target(), Some(next));
        assert_eq!(fs::read_to_string(nested.join("peer.txt")).unwrap(), "peer");
        // Production opens a fresh scoped writer for each operation.
        // Do not reuse the index cached before the external Git pull.
        let writer = GitActions::open_scoped(&scope).unwrap();
        writer.require_clean_worktree().unwrap();
        let pushed = fixture_commit(&writer, "child.txt", "local", "child local");
        assert!(writer.repo.find_commit(pushed).unwrap().tree().unwrap().get_path(Path::new("peer.txt")).is_ok());
        writer.require_clean_worktree().unwrap();
        writer.run_scoped_remote(ScopedRemoteAction::Push, &branch, Some(&tracking)).unwrap();
        assert_eq!(bare.find_reference(&format!("refs/heads/{branch}")).unwrap().target(), Some(pushed));
        let writer = GitActions::open_scoped(&scope).unwrap();
        let synced = fixture_commit(&writer, "child.txt", "sync", "child sync");
        writer.require_clean_worktree().unwrap();
        writer.run_scoped_remote(ScopedRemoteAction::Sync, &branch, Some(&tracking)).unwrap();
        assert_eq!(bare.find_reference(&format!("refs/heads/{branch}")).unwrap().target(), Some(synced));
        let other = Repository::open_bare(parent_remote.path()).unwrap();
        assert_eq!(other.find_reference(&format!("refs/heads/{parent_branch}")).unwrap().target(), Some(parent_oid));
        assert_eq!(parent.repo.head().unwrap().target(), Some(parent_oid));
        assert_eq!(fs::read_to_string(parent.root.join("a.txt")).unwrap(), "before");
    }

    #[test]
    fn upstream_only_remote_actions_refuse_unpublished_branches() {
        let (dir, actions) = repo_fixture();
        let head = actions.repo.head().unwrap().peel_to_commit().unwrap().id();
        assert!(actions.pull_ff_only().is_err());
        assert!(actions.push_current_upstream().is_err());
        assert_eq!(
            actions.repo.head().unwrap().peel_to_commit().unwrap().id(),
            head
        );
        assert_eq!(
            fs::read_to_string(dir.path().join("a.txt")).unwrap(),
            "before"
        );
    }

    #[test]
    fn conflict_preview_is_read_only_and_exposes_two_text_sides() {
        let (dir, actions, ours, theirs) = fixture_divergence(true);
        let index_before = actions.repo.index().unwrap().write_tree().unwrap();
        let plan = actions.preview_merge_conflicts("feature").unwrap();
        assert_eq!(plan.current_oid, ours.to_string());
        assert_eq!(plan.source_oid, theirs.to_string());
        assert_eq!(plan.source_branch, "feature");
        assert_eq!(plan.conflicts.len(), 1);
        assert_eq!(plan.conflicts[0].path, "a.txt");
        assert_eq!(plan.conflicts[0].ours_preview, "ours\n");
        assert_eq!(plan.conflicts[0].theirs_preview, "theirs\n");
        assert_eq!(
            actions.repo.index().unwrap().write_tree().unwrap(),
            index_before
        );
        assert_eq!(
            actions.repo.head().unwrap().peel_to_commit().unwrap().id(),
            ours
        );
        assert_eq!(
            fs::read_to_string(dir.path().join("a.txt")).unwrap(),
            "ours\n"
        );
        assert!(actions.repo.statuses(None).unwrap().is_empty());
    }

    #[test]
    fn conflict_choice_commits_two_parents_without_losing_unrelated_files() {
        for (choice, content) in [
            (GitConflictChoice::Ours, "ours\n"),
            (GitConflictChoice::Theirs, "theirs\n"),
        ] {
            let (dir, actions, ours, theirs) = fixture_divergence(true);
            let original_name = actions.repo.head().unwrap().shorthand().unwrap().to_owned();
            let preview = actions.preview_merge_conflicts("feature").unwrap();
            let result = actions
                .merge_with_conflict_choices(&preview, &[("a.txt".into(), choice)])
                .unwrap();
            assert!(result.contains("Merged"), "{result}");
            let merged = actions.repo.head().unwrap().peel_to_commit().unwrap();
            assert_eq!(merged.parent_count(), 2);
            assert_eq!(merged.parent_id(0).unwrap(), ours);
            assert_eq!(merged.parent_id(1).unwrap(), theirs);
            assert_eq!(
                actions.repo.head().unwrap().shorthand().unwrap(),
                original_name
            );
            assert_eq!(
                fs::read_to_string(dir.path().join("a.txt")).unwrap(),
                content
            );
            assert!(actions.repo.statuses(None).unwrap().is_empty());
            assert!(!actions.repo.index().unwrap().has_conflicts());
        }
    }

    #[test]
    fn conflict_resolution_requires_exact_complete_choices_and_fresh_refs() {
        let (dir, actions, ours, _) = fixture_divergence(true);
        let plan = actions.preview_merge_conflicts("feature").unwrap();
        for choices in [
            vec![],
            vec![("wrong.txt".into(), GitConflictChoice::Ours)],
            vec![
                ("a.txt".into(), GitConflictChoice::Ours),
                ("a.txt".into(), GitConflictChoice::Theirs),
            ],
        ] {
            assert!(actions
                .merge_with_conflict_choices(&plan, &choices)
                .is_err());
            assert_eq!(
                actions.repo.head().unwrap().peel_to_commit().unwrap().id(),
                ours
            );
        }
        fs::write(dir.path().join("untracked-notes.txt"), "private").unwrap();
        assert!(actions
            .merge_with_conflict_choices(&plan, &[("a.txt".into(), GitConflictChoice::Ours)])
            .is_err());
        assert_eq!(
            fs::read_to_string(dir.path().join("untracked-notes.txt")).unwrap(),
            "private"
        );
        fs::remove_file(dir.path().join("untracked-notes.txt")).unwrap();
        // The UI could have kept an older plan while another agent advanced
        // the source branch. Never apply a stale selection to a new commit.
        let original = actions.repo.head().unwrap().peel_to_commit().unwrap();
        actions
            .repo
            .branch("feature-updated", &original, false)
            .unwrap();
        let mut feature_branch = actions.repo.find_reference("refs/heads/feature").unwrap();
        feature_branch
            .set_target(ours, "fixture: ref changed after preview")
            .unwrap();
        assert!(actions
            .merge_with_conflict_choices(&plan, &[("a.txt".into(), GitConflictChoice::Ours)])
            .is_err());
        assert_eq!(
            fs::read_to_string(dir.path().join("a.txt")).unwrap(),
            "ours\n"
        );
        assert!(actions.repo.statuses(None).unwrap().is_empty());
    }

    #[test]
    fn chosen_conflict_side_keeps_automatic_nonconflicting_source_additions() {
        let (dir, actions, ours, theirs) = fixture_divergence(true);
        let current = actions.repo.head().unwrap().shorthand().unwrap().to_owned();
        actions.repo.set_head("refs/heads/feature").unwrap();
        // Fixture-only force checkout while switching to the disposable
        // source branch, then restore its committed index before editing.
        actions
            .repo
            .checkout_head(Some(CheckoutBuilder::new().force()))
            .unwrap();
        let theirs_tree = actions.repo.find_commit(theirs).unwrap().tree().unwrap();
        let mut index = actions.repo.index().unwrap();
        index.read_tree(&theirs_tree).unwrap();
        index.write().unwrap();
        drop(index);
        let new_theirs = fixture_commit(
            &actions,
            "source-only.txt",
            "source auto-merged content\n",
            "source file addition",
        );
        actions
            .repo
            .set_head(&format!("refs/heads/{current}"))
            .unwrap();
        actions
            .repo
            .checkout_head(Some(CheckoutBuilder::new().force()))
            .unwrap();
        let ours_tree = actions.repo.find_commit(ours).unwrap().tree().unwrap();
        let mut index = actions.repo.index().unwrap();
        index.read_tree(&ours_tree).unwrap();
        index.write().unwrap();
        drop(index);
        let plan = actions.preview_merge_conflicts("feature").unwrap();
        assert_eq!(plan.source_oid, new_theirs.to_string());
        assert_eq!(plan.conflicts.len(), 1);
        actions
            .merge_with_conflict_choices(&plan, &[("a.txt".into(), GitConflictChoice::Ours)])
            .unwrap();
        let merged = actions.repo.head().unwrap().peel_to_commit().unwrap();
        assert_eq!(merged.parent_id(0).unwrap(), ours);
        assert_eq!(merged.parent_id(1).unwrap(), new_theirs);
        assert_eq!(
            fs::read_to_string(dir.path().join("a.txt")).unwrap(),
            "ours\n"
        );
        assert_eq!(
            fs::read_to_string(dir.path().join("source-only.txt")).unwrap(),
            "source auto-merged content\n"
        );
        assert!(actions.repo.statuses(None).unwrap().is_empty());
    }

    #[test]
    fn binary_merge_conflicts_are_never_offered_as_text_file_choices() {
        let (dir, actions, ours, _) = fixture_divergence(true);
        let new_ours = fixture_commit(&actions, "a.txt", "binary\0file", "binary ours");
        assert_ne!(new_ours, ours);
        let error = actions.preview_merge_conflicts("feature").unwrap_err();
        assert!(
            error.contains("Binary") || error.contains("binary"),
            "{error}"
        );
        assert_eq!(fs::read(dir.path().join("a.txt")).unwrap(), b"binary\0file");
        assert!(actions.repo.statuses(None).unwrap().is_empty());
    }
}
