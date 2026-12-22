//! Preview and apply the existing reviewed rebase and reset operations.
use super::{valid_branch, GitActions, GitRebasePreview, GitSoftResetPreview};
use alera_core::git_cli::git_in_dir;
use git2::{BranchType, Oid};

impl GitActions {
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
}
