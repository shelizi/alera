//! Operations of the Git Graph menus, with Classic's rules: Git itself decides
//! whether a dirty working tree blocks them, and a conflict puts everything
//! back. A rewritten or deleted tip stays reachable through a recovery ref.

use super::GitActions;
use alera_core::git::{self, GitError, GitErrorKind, GitResetMode};
use alera_core::git_cli::git_in_dir;
use git2::{BranchType, Oid};

/// Classic asks a second time before it deletes such a branch.
pub const BRANCH_NOT_MERGED: &str = "The branch is not fully merged";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GraphResetMode { Soft, Mixed, Hard }

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GraphOperation {
    CreateBranch { name: String, commit: String },
    AddTag { name: String, message: String, commit: String },
    Checkout { commit: String },
    CherryPick { commit: String },
    Revert { commit: String },
    Drop { commit: String },
    Reset { commit: String, mode: GraphResetMode },
    /// `label` names the target in the result.
    Rebase { onto: String, label: String },
    Merge { reference: String, label: String },
    RenameBranch { from: String, to: String },
    DeleteBranch { name: String, force: bool },
    Switch { name: String },
    /// `current` is the checked-out branch, whose files change too.
    PullBranch { name: String, current: bool },
    PushBranch { name: String },
    CheckoutRemote { name: String },
    DeleteRemote { name: String },
    PushTag { name: String },
    DeleteTag { name: String },
    /// Classic's Discard All: staged, unstaged and untracked changes.
    DiscardAll,
}

impl GraphOperation {
    /// The rest never touches the files that open editors show.
    pub fn changes_working_tree(&self) -> bool {
        matches!(self, Self::Checkout { .. } | Self::CherryPick { .. } | Self::Revert { .. } | Self::Drop { .. }
            | Self::Reset { mode: GraphResetMode::Hard, .. } | Self::Rebase { .. } | Self::Merge { .. }
            | Self::CheckoutRemote { .. } | Self::Switch { .. } | Self::PullBranch { current: true, .. } | Self::DiscardAll)
    }

    /// Full name of a ref that no longer exists after this operation.
    pub fn removed_reference(&self) -> Option<String> {
        match self {
            Self::DeleteBranch { name, .. } => Some(format!("refs/heads/{name}")),
            Self::DeleteRemote { name } => Some(format!("refs/remotes/{name}")),
            Self::DeleteTag { name } => Some(format!("refs/tags/{name}")),
            _ => None,
        }
    }

    pub fn progress_label(&self) -> &'static str {
        match self {
            Self::PushBranch { .. } | Self::PushTag { .. } | Self::DeleteRemote { .. } => "pushing",
            Self::PullBranch { .. } => "pulling",
            Self::DiscardAll => "discarding",
            Self::Checkout { .. } | Self::CheckoutRemote { .. } | Self::Switch { .. } => "checking out",
            Self::Merge { .. } => "merging",
            Self::Rebase { .. } => "rebasing",
            _ => "updating",
        }
    }
}

fn short(oid: &str) -> &str { oid.get(..7).unwrap_or(oid) }

/// Classic's wording. Errors of the Git command line are replaced, because
/// its output can contain a remote address with an embedded credential.
fn describe(error: GitError) -> String {
    match error.kind {
        GitErrorKind::NotARepository => "This workspace is not a Git repository.".into(),
        GitErrorKind::DetachedHead => "Cannot run this action from detached HEAD.".into(),
        GitErrorKind::RemoteNotFound => "The remote was not found.".into(),
        GitErrorKind::Conflict => "Resolve conflicts before continuing.".into(),
        GitErrorKind::BranchNotFound => "The branch no longer exists.".into(),
        GitErrorKind::BranchAlreadyExists => "This name already exists.".into(),
        GitErrorKind::InvalidBranchName => "This name is not valid in Git.".into(),
        GitErrorKind::GitCli => REMOTE_FAILED.into(),
        _ if error.context.trim().is_empty() => "Git operation failed.".into(),
        _ => error.context,
    }
}

const REMOTE_FAILED: &str = "Git operation failed; check the network, remote access and Git credentials";

impl GitActions {
    /// `guard` is the ref the menu showed. A ref that moved since then is
    /// refused, so a menu never acts on a commit the user did not see.
    pub fn apply_graph_operation(&mut self, operation: &GraphOperation, guard: Option<&(String, String)>) -> Result<String, String> {
        if let Some((reference, expected)) = guard { self.exact_graph_ref(reference, expected)?; }
        let root = self.root.to_str().ok_or("Git worktree path is not Unicode")?.to_owned();
        let root = root.as_str();
        let undone = |what: &str, error: GitError| {
            if error.kind == GitErrorKind::Conflict { format!("{what} was aborted because of conflicts.") } else { describe(error) }
        };
        match operation {
            GraphOperation::CreateBranch { name, commit } => git::create_branch_at_commit(root, commit, name, false)
                .map(|()| format!("Created branch {name} at {}", short(commit))).map_err(describe),
            GraphOperation::AddTag { name, message, commit } => {
                let message = message.trim();
                if message.contains('\0') { return Err("This message is not valid in Git.".into()); }
                git::create_tag(root, commit, name, (!message.is_empty()).then_some(message))
                    .map(|()| format!("Added tag {name}")).map_err(describe)
            }
            GraphOperation::Checkout { commit } => git::checkout_commit(root, commit)
                .map(|()| format!("Checked out {}", short(commit))).map_err(describe),
            GraphOperation::CherryPick { commit } => {
                let mainline = self.mainline(commit)?;
                git::cherry_pick_commit(root, commit, mainline)
                    .map(|_| format!("Cherry-picked {}", short(commit))).map_err(|error| undone("Cherry pick", error))
            }
            GraphOperation::Revert { commit } => {
                let mainline = self.mainline(commit)?;
                git::revert_commit(root, commit, mainline)
                    .map(|_| format!("Reverted {}", short(commit))).map_err(|error| undone("Revert", error))
            }
            GraphOperation::Drop { commit } => {
                self.rewriting("drop", || git::drop_commit(root, commit).map_err(|error| undone("Drop", error)))?;
                Ok(format!("Dropped {}", short(commit)))
            }
            GraphOperation::Reset { commit, mode } => {
                let mode = match mode {
                    GraphResetMode::Soft => GitResetMode::Soft,
                    GraphResetMode::Mixed => GitResetMode::Mixed,
                    GraphResetMode::Hard => GitResetMode::Hard,
                };
                self.rewriting("reset", || git::reset_to_commit(root, commit, mode).map_err(describe))?;
                Ok(format!("Reset to {}", short(commit)))
            }
            GraphOperation::Rebase { onto, label } => {
                self.rewriting("rebase", || git::rebase_onto(root, onto).map_err(|error| undone("Rebase", error)))?;
                Ok(format!("Rebased onto {label}"))
            }
            GraphOperation::Merge { reference, label } => git::merge_ref(root, reference)
                .map(|_| format!("Merged {label}"))
                .map_err(|error| {
                    if error.kind != GitErrorKind::Conflict { return describe(error); }
                    match git::abort_merge_in_progress(root) {
                        Ok(()) => "Merge was aborted because of conflicts.".into(),
                        Err(_) => "Merge stopped with conflicts. Resolve them in this repository.".into(),
                    }
                }),
            GraphOperation::RenameBranch { from, to } => git::rename_branch(root, from, to)
                .map(|()| format!("Renamed {from} to {to}")).map_err(describe),
            GraphOperation::DeleteBranch { name, force } => {
                let tip = self.repo.find_branch(name, BranchType::Local).and_then(|branch| branch.get().peel_to_commit())
                    .map_err(|_| "The branch no longer exists.")?.id();
                if !force && !self.branch_merged(name, tip) { return Err(BRANCH_NOT_MERGED.into()); }
                git::delete_branch(root, name, *force).map_err(describe)?;
                if *force { let _ = self.graph_recovery_ref("delete", tip); }
                Ok(format!("Deleted branch {name}"))
            }
            GraphOperation::Switch { name } => self.switch_branch(name).map(|_| format!("Switched to branch {name}")),
            GraphOperation::PullBranch { name, .. } => {
                if self.current_branch_name().as_deref() == Some(name) {
                    self.pull_current_upstream()?;
                } else {
                    self.pull_branch_without_switch(name)?;
                }
                Ok(format!("Pulled {name}"))
            }
            GraphOperation::PushBranch { name } => self.push_named_branch(name).map(|()| format!("Pushed {name}")),
            GraphOperation::CheckoutRemote { name } => git::checkout_remote_branch(root, name)
                .map(|local| format!("Checked out {local}")).map_err(describe),
            GraphOperation::DeleteRemote { name } => {
                let (remote, branch) = self.split_remote_branch(name)?;
                git::delete_remote_branch(root, &remote, &branch).map(|()| format!("Deleted branch {name}")).map_err(describe)
            }
            GraphOperation::PushTag { name } => git::push_tag(root, name, Some("origin"))
                .map(|()| format!("Pushed tag {name}")).map_err(describe),
            GraphOperation::DeleteTag { name } => git::delete_tag(root, name)
                .map(|()| format!("Deleted tag {name}")).map_err(describe),
            GraphOperation::DiscardAll => self.discard_everything(),
        }
    }

    /// Files Git has no committed copy of go to the OS trash first, so a
    /// mistaken Discard All only loses edits to tracked files.
    fn discard_everything(&self) -> Result<String, String> {
        let head = self.repo.head().and_then(|head| head.peel_to_commit()).map_err(|_| "Create the first commit before discarding all changes.")?;
        let mut options = git2::StatusOptions::new();
        options.include_untracked(true).recurse_untracked_dirs(true).include_ignored(false);
        let statuses = self.repo.statuses(Some(&mut options)).map_err(|error| error.to_string())?;
        if self.repo.state() != git2::RepositoryState::Clean { return Err("Finish the current Git operation first".into()); }
        let mut added = Vec::new();
        for entry in statuses.iter().filter(|entry| entry.status().intersects(git2::Status::WT_NEW | git2::Status::INDEX_NEW)) {
            let relative = std::path::PathBuf::from(entry.path().map_err(|_| "Non-Unicode Git path")?);
            // An untracked nested repository is listed as a folder and stays.
            if std::fs::symlink_metadata(self.root.join(&relative)).is_ok_and(|meta| !meta.is_dir()) {
                added.push(self.root.join(self.relative(&relative, true)?));
            }
        }
        for path in added {
            super::send_file_to_os_trash(&path).map_err(|error| format!("Discard stopped; the remaining changes are unchanged: {error}"))?;
        }
        let root = self.root.to_str().ok_or("Git worktree path is not Unicode")?;
        git::reset_to_commit(root, &head.id().to_string(), GitResetMode::Hard).map_err(describe)?;
        Ok("Discarded all changes".into())
    }

    /// Classic replays a merge commit against its first parent.
    fn mainline(&self, commit: &str) -> Result<Option<u32>, String> {
        let commit = Oid::from_str(commit).and_then(|oid| self.repo.find_commit(oid)).map_err(|_| "The commit no longer exists.")?;
        Ok((commit.parent_count() > 1).then_some(1))
    }

    /// Keep the replaced tip reachable once the branch really moved.
    fn rewriting(&self, operation: &str, run: impl FnOnce() -> Result<(), String>) -> Result<(), String> {
        let tip = || self.repo.head().ok().and_then(|head| head.target());
        let before = tip();
        run()?;
        if let Some(before) = before.filter(|before| tip() != Some(*before)) {
            // The change is done; a missing recovery ref must not report it as failed.
            let _ = self.graph_recovery_ref(operation, before);
        }
        Ok(())
    }

    fn current_branch_name(&self) -> Option<String> {
        let head = self.repo.head().ok()?;
        head.is_branch().then(|| head.shorthand().ok().map(str::to_owned))?
    }

    /// Git's own rule: contained in its upstream, or in HEAD without one.
    fn branch_merged(&self, name: &str, tip: Oid) -> bool {
        let upstream = self.repo.find_branch(name, BranchType::Local).and_then(|branch| branch.upstream())
            .ok().and_then(|upstream| upstream.get().target());
        let Some(target) = upstream.or_else(|| self.repo.head().ok().and_then(|head| head.target())) else { return false; };
        target == tip || self.repo.graph_descendant_of(target, tip).unwrap_or(false)
    }

    fn push_named_branch(&self, name: &str) -> Result<(), String> {
        let config = self.repo.config().map_err(|_| "Git operation failed.")?;
        let remote = config.get_string(&format!("branch.{name}.remote")).ok();
        let upstream = config.get_string(&format!("branch.{name}.merge")).ok();
        let set_upstream = remote.is_none() || upstream.is_none();
        let remote = remote.unwrap_or_else(|| "origin".into());
        if self.repo.find_remote(&remote).is_err() { return Err("The remote was not found.".into()); }
        let refspec = format!("refs/heads/{name}:{}", upstream.unwrap_or_else(|| format!("refs/heads/{name}")));
        let mut args = vec!["push"];
        if set_upstream { args.push("--set-upstream"); }
        args.extend(["--", remote.as_str(), refspec.as_str()]);
        git_in_dir(&self.root, &args).map(|_| ()).map_err(|error| {
            if error.to_string().contains("[rejected]") { "Push was rejected; pull the remote changes first" } else { REMOTE_FAILED }.into()
        })
    }

    /// A remote name may itself contain a slash; the longest one wins.
    fn split_remote_branch(&self, name: &str) -> Result<(String, String), String> {
        let remotes = self.repo.remotes().map_err(|_| "Git operation failed.")?;
        remotes.iter().flatten().flatten()
            .filter_map(|remote| Some((remote, name.strip_prefix(remote)?.strip_prefix('/')?)))
            .max_by_key(|(remote, _)| remote.len())
            .map(|(remote, branch)| (remote.to_owned(), branch.to_owned()))
            .ok_or_else(|| "The remote was not found.".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::{Path, PathBuf};

    fn git(root: &Path, args: &[&str]) -> String { git_in_dir(root, args).unwrap().trim().to_owned() }

    fn commit(root: &Path, file: &str, text: &str) -> String {
        std::fs::write(root.join(file), text).unwrap();
        git(root, &["add", "--", file]);
        git(root, &["commit", "-m", text]);
        git(root, &["rev-parse", "HEAD"])
    }

    fn repository() -> (tempfile::TempDir, PathBuf) {
        let dir = tempfile::tempdir().unwrap();
        let base = dunce::canonicalize(dir.path()).unwrap();
        git(&base, &["init", "--bare", "--initial-branch=main", "remote.git"]);
        git(&base, &["init", "--initial-branch=main", "work"]);
        let root = base.join("work");
        for (key, value) in [("user.name", "Test"), ("user.email", "test@example.invalid"), ("commit.gpgsign", "false")] {
            git(&root, &["config", key, value]);
        }
        git(&root, &["remote", "add", "origin", "../remote.git"]);
        commit(&root, "base.txt", "base");
        (dir, root)
    }

    fn run(root: &Path, operation: GraphOperation) -> Result<String, String> {
        GitActions::open(root).unwrap().apply_graph_operation(&operation, None)
    }

    #[test]
    fn an_unmerged_branch_is_deleted_only_by_force_and_stays_recoverable() {
        let (_dir, root) = repository();
        git(&root, &["switch", "-c", "topic"]);
        let tip = commit(&root, "topic.txt", "topic");
        git(&root, &["switch", "main"]);
        let delete = |force| run(&root, GraphOperation::DeleteBranch { name: "topic".into(), force });
        assert_eq!(delete(false).unwrap_err(), BRANCH_NOT_MERGED);
        assert_eq!(git(&root, &["rev-parse", "topic"]), tip);
        assert_eq!(delete(true).unwrap(), "Deleted branch topic");
        assert_eq!(git(&root, &["rev-parse", &format!("refs/alera/native-delete-backup/{tip}")]), tip);
        git(&root, &["branch", "merged"]);
        assert!(run(&root, GraphOperation::DeleteBranch { name: "merged".into(), force: false }).is_ok());
    }

    #[test]
    fn a_moved_ref_is_refused_before_anything_changes() {
        let (_dir, root) = repository();
        let old = git(&root, &["rev-parse", "HEAD"]);
        git(&root, &["branch", "topic"]);
        let guard = ("refs/heads/topic".to_owned(), old);
        let new = commit(&root, "next.txt", "next");
        git(&root, &["branch", "-f", "topic", &new]);
        let result = GitActions::open(&root).unwrap()
            .apply_graph_operation(&GraphOperation::DeleteBranch { name: "topic".into(), force: true }, Some(&guard));
        assert!(result.is_err());
        assert_eq!(git(&root, &["rev-parse", "topic"]), new);
    }

    #[test]
    fn hard_reset_moves_the_branch_and_keeps_the_old_tip() {
        let (_dir, root) = repository();
        let base = git(&root, &["rev-parse", "HEAD"]);
        let tip = commit(&root, "next.txt", "next");
        let operation = GraphOperation::Reset { commit: base.clone(), mode: GraphResetMode::Hard };
        assert!(operation.changes_working_tree());
        assert_eq!(run(&root, operation).unwrap(), format!("Reset to {}", &base[..7]));
        assert!(!root.join("next.txt").exists());
        assert_eq!(git(&root, &["rev-parse", &format!("refs/alera/native-reset-backup/{tip}")]), tip);
    }

    #[test]
    fn a_conflicting_rebase_or_pick_restores_the_branch() {
        let (_dir, root) = repository();
        git(&root, &["switch", "-c", "topic"]);
        let theirs = commit(&root, "base.txt", "theirs");
        git(&root, &["switch", "main"]);
        let ours = commit(&root, "base.txt", "ours");
        let error = run(&root, GraphOperation::Rebase { onto: theirs.clone(), label: "topic".into() }).unwrap_err();
        assert_eq!(error, "Rebase was aborted because of conflicts.");
        let error = run(&root, GraphOperation::CherryPick { commit: theirs.clone() }).unwrap_err();
        assert_eq!(error, "Cherry pick was aborted because of conflicts.");
        let error = run(&root, GraphOperation::Merge { reference: theirs, label: "topic".into() }).unwrap_err();
        assert_eq!(error, "Merge was aborted because of conflicts.");
        assert_eq!(git(&root, &["rev-parse", "HEAD"]), ours);
        assert_eq!(git(&root, &["status", "--porcelain"]), "");
        assert_eq!(std::fs::read_to_string(root.join("base.txt")).unwrap(), "ours");
    }

    #[test]
    fn a_dropped_commit_leaves_later_commits() {
        let (_dir, root) = repository();
        let dropped = commit(&root, "drop.txt", "drop");
        commit(&root, "keep.txt", "keep");
        run(&root, GraphOperation::Drop { commit: dropped }).unwrap();
        assert!(!root.join("drop.txt").exists() && root.join("keep.txt").exists());
    }

    #[test]
    fn first_push_sets_the_upstream_and_a_remote_branch_can_be_deleted() {
        let (_dir, root) = repository();
        git(&root, &["branch", "topic"]);
        assert_eq!(run(&root, GraphOperation::PushBranch { name: "topic".into() }).unwrap(), "Pushed topic");
        assert_eq!(git(&root, &["config", "branch.topic.merge"]), "refs/heads/topic");
        assert_eq!(run(&root, GraphOperation::DeleteRemote { name: "origin/topic".into() }).unwrap(), "Deleted branch origin/topic");
        assert_eq!(git(&root, &["ls-remote", "--heads", "origin"]), "");
    }

    #[test]
    fn tags_are_annotated_only_with_a_message() {
        let (_dir, root) = repository();
        let head = git(&root, &["rev-parse", "HEAD"]);
        for (name, message, kind) in [("light", "  ", "commit"), ("noted", "release", "tag")] {
            run(&root, GraphOperation::AddTag { name: name.into(), message: message.into(), commit: head.clone() }).unwrap();
            assert_eq!(git(&root, &["cat-file", "-t", name]), kind);
        }
        assert!(run(&root, GraphOperation::PushTag { name: "noted".into() }).is_ok());
        assert_eq!(run(&root, GraphOperation::DeleteTag { name: "light".into() }).unwrap(), "Deleted tag light");
    }
}
