use super::*;

#[derive(Clone, Debug)]
pub(super) enum GitUiAction {
    StageMany(Vec<PathBuf>),
    UnstageMany(Vec<PathBuf>),
    Discard(GitDiscardSelection),
    Commit(String),
    CommitPush(String),
    CommitSync(String),
    Amend(GitAmendPreview),
    SwitchBranch(String),
    Fetch,
    #[cfg_attr(
        not(all(feature = "workbench-graph-smoke", debug_assertions)),
        allow(dead_code)
    )]
    GraphRefMutation {
        scope: Option<String>,
        reference: String,
        expected: String,
        mutation: GitGraphRefMutation,
    },
    ApplyGraphCommit {
        repository: Option<String>,
        plan: GitGraphCommitPlan,
        source: GitGraphArchiveSource,
    },
    /// `repository` is a nested root below the workspace; `guard` the exact
    /// ref the menu showed.
    Graph {
        repository: Option<String>,
        guard: Option<(String, String)>,
        operation: alera_gpui_desktop::git_actions::GraphOperation,
    },
    #[cfg_attr(
        not(all(feature = "workbench-graph-smoke", debug_assertions)),
        allow(dead_code)
    )]
    GraphWorking(GitGraphWorkingPlan, String),
    GraphNamed {
        repository: Option<String>,
        source: GitGraphArchiveSource,
        operation: GitGraphNamedOperation,
        name: String,
    },
    PullSelected(String),
    PushSelected(String),
    StashSave,
    StashReviewed(
        alera_gpui_desktop::git_stash_review::StashTarget,
        alera_gpui_desktop::git_stash_review::StashRestoreMode,
    ),
    Pull,
    PushUpstream,
    Sync,
    PublishBranch,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum GitSourceControlMenuAction {
    Commit,
    CommitPush,
    CommitSync,
    Amend,
    AiCommitMessage,
    StageAll,
    UnstageAll,
    DiscardAll,
    Fetch,
    Pull,
    Push,
    Sync,
    PublishBranch,
    StashSave,
    StashApply,
    OpenChangesExternally,
}

/// A bulk action must cover the complete unfiltered snapshot. In particular,
/// a truncated status must never make "Discard All" discard only some files.
fn git_bulk_menu_paths(
    snapshot: &GitSnapshot,
    action: GitSourceControlMenuAction,
) -> Result<Vec<PathBuf>, String> {
    if snapshot.truncated {
        return Err("Git status is limited; act on individual files instead".into());
    }
    if !matches!(
        action,
        GitSourceControlMenuAction::StageAll | GitSourceControlMenuAction::UnstageAll
    ) {
        return Err("Not a bulk source control action".into());
    }
    let mut paths = snapshot
        .visible_rows("")
        .into_iter()
        .filter(|row| match action {
            GitSourceControlMenuAction::StageAll => row.can_stage(),
            GitSourceControlMenuAction::UnstageAll => row.area.can_unstage(),
            _ => false,
        })
        .map(|row| row.relative)
        .collect::<Vec<_>>();
    paths.sort();
    paths.dedup();
    Ok(paths)
}

#[cfg(test)]
mod gpui_git_toolbar_menu_tests {
    use super::{git_bulk_menu_paths, GitSourceControlMenuAction};
    use alera_gpui_desktop::git_inspect::{GitChange, GitSnapshot};
    use git2::Status;
    use std::path::PathBuf;

    fn changes(truncated: bool) -> GitSnapshot {
        GitSnapshot {
            branch: "main".into(),
            upstream: None,
            upstream_configured: false,
            has_stashes: false,
            has_head_commit: true,
            merge_in_progress: false,
            merge_message: None,
            repository_root: PathBuf::from("repo"),
            changed_files: vec![
                GitChange {
                    relative: PathBuf::from("staged-and-edited.rs"),
                    label: "M",
                    status: Status::INDEX_MODIFIED | Status::WT_MODIFIED,
                    ..alera_gpui_desktop::git_inspect::GitChange::new(
                        PathBuf::new(),
                        git2::Status::CURRENT,
                    )
                },
                GitChange {
                    relative: PathBuf::from("new-file.rs"),
                    label: "U",
                    status: Status::WT_NEW,
                    ..alera_gpui_desktop::git_inspect::GitChange::new(
                        PathBuf::new(),
                        git2::Status::CURRENT,
                    )
                },
                GitChange {
                    relative: PathBuf::from("conflict.rs"),
                    label: "C",
                    status: Status::CONFLICTED,
                    ..alera_gpui_desktop::git_inspect::GitChange::new(
                        PathBuf::new(),
                        git2::Status::CURRENT,
                    )
                },
            ],
            truncated,
        }
    }

    #[test]
    fn bulk_menu_uses_all_areas_without_touching_conflicts() {
        let snapshot = changes(false);
        assert_eq!(
            git_bulk_menu_paths(&snapshot, GitSourceControlMenuAction::StageAll).unwrap(),
            vec![
                PathBuf::from("new-file.rs"),
                PathBuf::from("staged-and-edited.rs")
            ]
        );
        assert_eq!(
            git_bulk_menu_paths(&snapshot, GitSourceControlMenuAction::UnstageAll).unwrap(),
            vec![PathBuf::from("staged-and-edited.rs")]
        );
    }

    #[test]
    fn truncated_snapshot_refuses_every_bulk_menu_action() {
        let snapshot = changes(true);
        for action in [
            GitSourceControlMenuAction::StageAll,
            GitSourceControlMenuAction::UnstageAll,
        ] {
            assert!(git_bulk_menu_paths(&snapshot, action).is_err());
        }
    }
}

#[cfg(test)]
mod g01_source_control_action_tests {
    use super::{GitDiscardSelection, GitUiAction};
    use std::path::PathBuf;

    #[test]
    fn stage_and_unstage_are_index_only_but_discard_checkout_and_merge_are_not() {
        assert!(GitUiAction::StageMany(vec![PathBuf::from("a.txt")]).is_index_only());
        assert!(GitUiAction::UnstageMany(vec![PathBuf::from("a.txt")]).is_index_only());
        assert!(!GitUiAction::Discard(GitDiscardSelection {
            tracked: vec!["a.txt".into()],
            ..Default::default()
        })
        .is_index_only());
        assert!(!GitUiAction::SwitchBranch("feature".into()).is_index_only());
        assert!(!super::reviewed_merge_action_for_test().is_index_only());
        assert!(!GitUiAction::Commit("message".into()).is_index_only());
    }
}

#[cfg(test)]
mod g05_branch_remote_ui_tests {
    use super::GitUiAction;

    #[test]
    fn selected_branch_remote_actions_do_not_require_saved_editor_buffers() {
        assert!(GitUiAction::Fetch.is_worktree_independent());
        assert!(GitUiAction::PullSelected("topic".into()).is_worktree_independent());
        assert!(GitUiAction::PushSelected("topic".into()).is_worktree_independent());
        assert!(GitUiAction::PushUpstream.is_worktree_independent());
        assert!(!super::reviewed_merge_action_for_test().is_worktree_independent());
        assert!(!GitUiAction::SwitchBranch("topic".into()).is_worktree_independent());
        assert!(!GitUiAction::Pull.is_worktree_independent());
        assert!(!GitUiAction::StashSave.is_worktree_independent());
    }
}

#[cfg(test)]
fn reviewed_merge_action_for_test() -> GitUiAction {
    let oid = "a".repeat(40);
    GitUiAction::ApplyGraphCommit {
        repository: None,
        plan: GitGraphCommitPlan {
            operation: GitGraphCommitOperation::Merge,
            head_ref: Some("refs/heads/current".into()),
            head_oid: "b".repeat(40),
            target_oid: oid.clone(),
            target_subject: "Reviewed target".into(),
            reset_guard: None,
            replay: Vec::new(),
            replay_subjects: Vec::new(),
            commit_apply: None,
            merge_tree: None,
            fast_forward: true,
        },
        source: GitGraphArchiveSource {
            commit_oid: oid,
            reference: None,
        },
    }
}

#[test]
fn g06_create_commit_worktree_may_proceed_with_unsaved_editor_but_merge_cannot() {
    let creation = GitUiAction::GraphNamed {
        repository: None,
        source: GitGraphArchiveSource {
            commit_oid: "a".repeat(40),
            reference: None,
        },
        operation: GitGraphNamedOperation::Worktree,
        name: "feat/g06-checkout".into(),
    };
    assert!(creation.is_worktree_independent());
    assert!(!GitUiAction::SwitchBranch("feat/g06-checkout".into()).is_worktree_independent());
    assert!(!reviewed_merge_action_for_test().is_worktree_independent());
}

impl GitUiAction {
    fn deleted_graph_ref(&self) -> Option<String> {
        match self {
            Self::Graph { operation, .. } => operation.removed_reference(),
            Self::GraphRefMutation {
                reference,
                mutation:
                    GitGraphRefMutation::DeleteTag
                    | GitGraphRefMutation::DeleteMergedBranch
                    | GitGraphRefMutation::DeleteRemoteBranch { .. },
                ..
            } => Some(reference.clone()),
            _ => None,
        }
    }

    /// Index-only Git actions may proceed with a dirty Native Editor.
    /// They stage saved disk bytes, never the unsaved editor buffer.
    fn is_index_only(&self) -> bool {
        matches!(self, Self::StageMany(_) | Self::UnstageMany(_))
    }

    /// These actions leave the currently checked-out Workspace/Editor alone:
    /// Fetch updates remote refs, selected Pull changes an inactive branch,
    /// Push transfers committed objects, and commit-based Worktree creation
    /// checks out into an entirely separate managed directory.
    fn is_worktree_independent(&self) -> bool {
        if let Self::Graph { operation, .. } = self {
            return !operation.changes_working_tree();
        }
        if let Self::GraphRefMutation { mutation, .. } = self {
            return mutation.is_worktree_independent();
        }
        self.is_index_only()
            || matches!(
                self,
                Self::Fetch
                    | Self::PullSelected(_)
                    | Self::PushSelected(_)
                    | Self::PushUpstream
                    | Self::PublishBranch
                    | Self::GraphNamed { .. }
                    // These write only what is staged.
                    | Self::Commit(_)
                    | Self::CommitPush(_)
                    | Self::Amend(_)
            )
    }
}

/// Drop only the exact deleted ref; a same-named tag and local branch are distinct.
fn reset_deleted_graph_ref(options: &mut GitHistoryOptions, reference: &str) -> bool {
    let matches = |selected: &str| {
        selected == reference
            || reference
                .strip_prefix("refs/heads/")
                .is_some_and(|name| selected == name)
    };
    let mut changed = false;
    if options.selected_ref.as_deref().is_some_and(matches) {
        options.selected_ref = None;
        options.favorites_only = false;
        options.all_branches = true;
        changed = true;
    }
    if options.merged_target_ref.as_deref().is_some_and(matches) {
        options.merged_target_ref = None;
        changed = true;
    }
    changed
}

#[test]
fn deleting_graph_ref_resets_only_matching_perspective_and_merge_target() {
    let mut options = GitHistoryOptions {
        selected_ref: Some("refs/tags/topic".into()),
        merged_target_ref: Some("topic".into()),
        ..Default::default()
    };
    assert!(reset_deleted_graph_ref(&mut options, "refs/heads/topic"));
    assert_eq!(options.selected_ref.as_deref(), Some("refs/tags/topic"));
    assert!(options.merged_target_ref.is_none());
    assert!(reset_deleted_graph_ref(&mut options, "refs/tags/topic"));
    assert!(options.selected_ref.is_none() && options.all_branches);
    options.selected_ref = Some("refs/remotes/origin/topic".into());
    assert!(!reset_deleted_graph_ref(&mut options, "refs/heads/topic"));
}

/// Clear only a successfully submitted Commit or Amend message; keep edits
/// typed while the background Git operation was running.
fn should_clear_git_commit_input(submitted: Option<&str>, current: &str) -> bool {
    submitted.is_some_and(|message| current.trim() == message)
}

#[cfg(test)]
mod g03_commit_input_tests {
    use super::should_clear_git_commit_input;

    #[test]
    fn commit_success_clears_only_the_unmodified_submitted_message() {
        assert!(should_clear_git_commit_input(
            Some("create project"),
            " create project "
        ));
        assert!(!should_clear_git_commit_input(
            Some("create project"),
            "new pending message"
        ));
        assert!(!should_clear_git_commit_input(None, "create project"));
    }
}

impl Workbench {
    /// Match Classic's Source Control action menu without bypassing the
    /// Native Git writer, snapshot bounds, or existing two-click confirmation.
    pub(super) fn run_git_source_control_menu_action(
        &mut self,
        action: GitSourceControlMenuAction,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // Cancelling an in-flight AI request must work even during a Git refresh.
        if action == GitSourceControlMenuAction::AiCommitMessage {
            if self.git_ai_generate_loading {
                self.generate_ai_commit_message(cx);
                return;
            }
            if self.git_ai_prompt_loading {
                self.git_ai_auto_generate_after_preview = false;
                self.prepare_staged_ai_prompt(cx);
                return;
            }
        }
        if self.git_loading || self.git_action_busy {
            self.git_action_status =
                "Finish refreshing or running Git before another action".into();
            cx.notify();
            return;
        }
        if !self.git_metadata_queue.ready()
            && matches!(
                action,
                GitSourceControlMenuAction::CommitPush
                    | GitSourceControlMenuAction::CommitSync
                    | GitSourceControlMenuAction::Pull
                    | GitSourceControlMenuAction::Push
                    | GitSourceControlMenuAction::Sync
                    | GitSourceControlMenuAction::PublishBranch
                    | GitSourceControlMenuAction::StashApply
            )
        {
            self.git_action_status = "Refresh Git metadata before this action".into();
            cx.notify();
            return;
        }
        match action {
            GitSourceControlMenuAction::Commit
            | GitSourceControlMenuAction::CommitPush
            | GitSourceControlMenuAction::CommitSync => {
                let message = self.git_commit_input.read(cx).query().trim().to_owned();
                let merge_in_progress = self
                    .git_snapshot
                    .as_ref()
                    .is_some_and(|snapshot| snapshot.merge_in_progress);
                let rows = self
                    .git_snapshot
                    .as_ref()
                    .map(|snapshot| snapshot.visible_rows(""))
                    .unwrap_or_default();
                let has_conflicts = rows.iter().any(|row| row.area == GitChangeArea::Conflicts);
                let has_staged = rows.iter().any(|row| row.area == GitChangeArea::Staged);
                if action == GitSourceControlMenuAction::Commit
                    && merge_in_progress
                    && !has_conflicts
                {
                    self.complete_merge_from_source_control(cx);
                } else if message.is_empty() || !has_staged || has_conflicts {
                    self.git_action_status =
                        "Enter a commit message and stage conflict-free changes first".into();
                    cx.notify();
                } else {
                    let operation = match action {
                        GitSourceControlMenuAction::CommitPush => GitUiAction::CommitPush(message),
                        GitSourceControlMenuAction::CommitSync => GitUiAction::CommitSync(message),
                        _ => GitUiAction::Commit(message),
                    };
                    self.run_git_action(operation, cx);
                }
            }
            GitSourceControlMenuAction::Amend => {
                self.open_git_amend_dialog(window, cx);
            }
            GitSourceControlMenuAction::AiCommitMessage => {
                if self.git_ai_prompt_loading {
                    self.git_ai_auto_generate_after_preview = false;
                    self.prepare_staged_ai_prompt(cx);
                } else if self.git_ai_prompt_preview.is_some() {
                    self.git_ai_auto_generate_after_preview = false;
                    self.generate_ai_commit_message(cx);
                } else {
                    self.git_ai_auto_generate_after_preview = true;
                    self.prepare_staged_ai_prompt(cx);
                }
            }
            GitSourceControlMenuAction::StageAll | GitSourceControlMenuAction::UnstageAll => {
                let paths = self
                    .git_snapshot
                    .as_ref()
                    .map(|snapshot| git_bulk_menu_paths(snapshot, action))
                    .unwrap_or_else(|| Err("Load Git status before running bulk actions".into()));
                match paths {
                    Ok(paths) if !paths.is_empty() => match action {
                        GitSourceControlMenuAction::StageAll => {
                            self.run_git_action(GitUiAction::StageMany(paths), cx);
                        }
                        GitSourceControlMenuAction::UnstageAll => {
                            self.run_git_action(GitUiAction::UnstageMany(paths), cx);
                        }
                        _ => unreachable!(),
                    },
                    Ok(_) => {
                        self.git_action_status = "No matching Git changes for this action".into();
                        cx.notify();
                    }
                    Err(error) => {
                        self.git_action_status = error;
                        cx.notify();
                    }
                }
            }
            GitSourceControlMenuAction::DiscardAll => {
                let Some(snapshot) = &self.git_snapshot else {
                    return;
                };
                if snapshot.truncated {
                    self.git_action_status =
                        "Git status is limited; act on individual files instead".into();
                    cx.notify();
                    return;
                }
                let selection = section_actions(&snapshot.visible_rows(""), None).discard;
                self.confirm_git_discard(selection, String::new(), window, cx);
            }
            GitSourceControlMenuAction::Fetch => {
                self.run_git_action(GitUiAction::Fetch, cx);
            }
            GitSourceControlMenuAction::Pull => {
                self.run_git_action(GitUiAction::Pull, cx);
            }
            GitSourceControlMenuAction::Push => {
                self.run_git_action(GitUiAction::PushUpstream, cx);
            }
            GitSourceControlMenuAction::Sync => {
                self.run_git_action(GitUiAction::Sync, cx);
            }
            GitSourceControlMenuAction::PublishBranch => {
                self.run_git_action(GitUiAction::PublishBranch, cx);
            }
            GitSourceControlMenuAction::OpenChangesExternally => {
                let Some(editor) = self
                    .settings_extra_values
                    .get("editor.externalEditor")
                    .and_then(serde_json::Value::as_str)
                    .filter(|name| matches!(*name, "zed" | "vscode"))
                    .map(str::to_owned)
                else {
                    self.git_action_status =
                        "Configure an external editor in Settings first".into();
                    cx.notify();
                    return;
                };
                let Some(snapshot) = &self.git_snapshot else {
                    self.git_action_status =
                        "Refresh Source Control before opening changed files".into();
                    cx.notify();
                    return;
                };
                if snapshot.truncated {
                    self.git_action_status =
                        "Git status is limited; open files individually".into();
                    cx.notify();
                    return;
                }
                let mut paths = snapshot
                    .visible_rows("")
                    .into_iter()
                    .filter(|row| row.area != GitChangeArea::Conflicts)
                    .map(|row| self.git_workspace_path(&row.relative))
                    .collect::<Vec<_>>();
                paths.sort();
                paths.dedup();
                if paths.is_empty() || paths.len() > 80 {
                    self.git_action_status =
                        "Select 1-80 changed files to open in the external editor".into();
                    cx.notify();
                    return;
                }
                self.open_local_external_files(paths, editor, true, cx);
            }
            GitSourceControlMenuAction::StashSave => {
                self.run_git_action(GitUiAction::StashSave, cx);
            }
            GitSourceControlMenuAction::StashApply => {
                self.open_git_stash_review(window, cx);
            }
        }
    }

    /// Classic primary action: check the current Git snapshot again on click.
    pub(super) fn run_classic_primary_git_action(&mut self, cx: &mut Context<Self>) {
        let message = self.git_commit_input.read(cx).query().trim().to_owned();
        let action = status_first_primary_action(
            self.git_snapshot.as_ref(),
            &message,
            self.git_action_busy || self.git_loading,
            self.git_metadata_queue.ready(),
        );
        match action {
            Some(GitPrimaryAction::Commit) => {
                if self
                    .git_snapshot
                    .as_ref()
                    .is_some_and(|snapshot| snapshot.merge_in_progress)
                {
                    self.complete_merge_from_source_control(cx);
                } else {
                    self.run_git_action(GitUiAction::Commit(message), cx);
                }
            }
            Some(GitPrimaryAction::StageAll) => {
                let Some(snapshot) = self.git_snapshot.as_ref() else {
                    return;
                };
                if snapshot.truncated {
                    self.git_action_status =
                        "Git status is limited; stage files individually".into();
                    cx.notify();
                    return;
                }
                let paths = alera_gpui_desktop::git_sidebar_layout::change_actions(
                    &snapshot.visible_rows(""),
                )
                .stage;
                if !paths.is_empty() {
                    self.run_git_action(GitUiAction::StageMany(paths), cx);
                }
            }
            Some(GitPrimaryAction::Fetch) => self.run_git_action(GitUiAction::Fetch, cx),
            Some(GitPrimaryAction::PublishBranch) => {
                self.run_git_action(GitUiAction::PublishBranch, cx);
            }
            Some(GitPrimaryAction::Pull) => {
                self.run_git_action(GitUiAction::Pull, cx);
            }
            Some(GitPrimaryAction::Push) => {
                self.run_git_action(GitUiAction::PushUpstream, cx);
            }
            Some(GitPrimaryAction::Sync) => {
                self.run_git_action(GitUiAction::Sync, cx);
            }
            None if self.git_snapshot.is_some()
                && !self.git_metadata_queue.ready()
                && !self.git_loading
                && !self.git_action_busy =>
            {
                self.refresh_git(cx)
            }
            None => {}
        }
    }

    pub(super) fn run_git_action(&mut self, action: GitUiAction, cx: &mut Context<Self>) {
        if self.git_action_busy {
            self.git_action_status = "Finish the current Git operation first".into();
            cx.notify();
            return;
        }
        // Remote operations require current tracking metadata. The native
        // writer still revalidates every mutation against the live repository.
        if !self.git_metadata_queue.ready()
            && matches!(
                &action,
                GitUiAction::CommitPush(_)
                    | GitUiAction::CommitSync(_)
                    | GitUiAction::Pull
                    | GitUiAction::PushUpstream
                    | GitUiAction::Sync
                    | GitUiAction::PublishBranch
            )
        {
            self.git_action_status = "Refresh Git metadata before this action".into();
            cx.notify();
            return;
        }
        // Classic routing: when another worktree already owns this branch,
        // opening that workspace replaces checkout in the current worktree.
        if let GitUiAction::SwitchBranch(branch) = &action {
            if self.git_scope().is_none()
                && self
                    .worktrees
                    .iter()
                    .any(|entry| entry.branch.as_deref() == Some(branch))
            {
                self.open_graph_branch_worktree(branch, cx);
                return;
            }
        }
        let unsaved_editors = self.editor_dirty(cx);
        let index_only = action.is_index_only();
        let worktree_independent = action.is_worktree_independent();
        let deleted_graph_ref = action.deleted_graph_ref();
        let renamed_graph_ref = match &action {
            GitUiAction::Graph {
                operation:
                    alera_gpui_desktop::git_actions::GraphOperation::RenameBranch { from, to },
                ..
            } => Some((format!("refs/heads/{from}"), to.clone())),
            GitUiAction::GraphNamed {
                source,
                operation: GitGraphNamedOperation::Rename { .. },
                name,
                ..
            } => source
                .reference
                .as_ref()
                .map(|(reference, _)| (reference.clone(), name.clone())),
            _ => None,
        };
        if renamed_graph_ref.is_some() && self.git_favorites_busy {
            self.git_action_status =
                "Wait for the current favorites synchronization before renaming".into();
            cx.notify();
            return;
        }
        let renamed_files = match (&action, &self.git_snapshot) {
            (GitUiAction::StageMany(paths) | GitUiAction::UnstageMany(paths), Some(snapshot)) => {
                let unstage = matches!(&action, GitUiAction::UnstageMany(_));
                let rows = snapshot.visible_rows("");
                alera_gpui_desktop::git_sidebar_layout::renamed_files_in(
                    rows.iter().filter(|row| row.area.can_unstage() == unstage),
                    paths,
                )
            }
            _ => 0,
        };
        let submitted_commit_message = match &action {
            GitUiAction::Commit(message)
            | GitUiAction::CommitPush(message)
            | GitUiAction::CommitSync(message) => Some(message.clone()),
            GitUiAction::Amend(preview) => Some(preview.replacement_message.clone()),
            GitUiAction::GraphWorking(plan, message)
                if plan.operation == GitGraphWorkingOperation::Commit =>
            {
                Some(message.clone())
            }
            _ => None,
        };
        if unsaved_editors && !worktree_independent {
            self.git_action_status = "Save unsaved editor buffers before changing Git".into();
            cx.notify();
            return;
        }
        let graph_action = matches!(action, GitUiAction::Graph { .. });
        // Favorites and the conflict resolver belong to the selected repository.
        let foreign_repository = match &action {
            GitUiAction::Graph { repository, .. }
            | GitUiAction::GraphNamed { repository, .. }
            | GitUiAction::ApplyGraphCommit { repository, .. } => *repository != self.git_scope(),
            _ => false,
        };
        let graph_base = match &action {
            GitUiAction::Graph { repository, .. }
            | GitUiAction::GraphNamed { repository, .. }
            | GitUiAction::ApplyGraphCommit { repository, .. } => self
                .graph_repository_base(repository.as_deref())
                .to_path_buf(),
            _ => self.model.root().to_path_buf(),
        };
        let favorites_scope = self.git_scope();
        let workspace = self.model.root().to_path_buf();
        let root = self.git_root().to_path_buf();
        let generation = self.workspace_generation;
        self.git_action_request = self.git_action_request.wrapping_add(1);
        let ticket = self.git_action_request;
        self.git_commit_draft_request = self.git_commit_draft_request.wrapping_add(1);
        self.git_commit_draft_loading = false;
        self.git_ai_prompt_request = self.git_ai_prompt_request.wrapping_add(1);
        self.git_ai_prompt_preview = None;
        self.git_ai_prompt_loading = false;
        self.git_ai_auto_generate_after_preview = false;
        self.cancel_ai_commit_generation();
        self.git_metadata_queue.invalidate();
        self.git_metadata_error = None;
        self.git_action_busy = true;
        let favorite_migration = renamed_graph_ref
            .as_ref()
            .filter(|_| !foreign_repository && favorites_scope.is_none())
            .map(|(reference, name)| {
                self.git_favorites_busy = true;
                self.git_favorites_request = self.git_favorites_request.wrapping_add(1);
                self.git_favorites_last_refresh = Instant::now();
                (
                    reference
                        .strip_prefix("refs/heads/")
                        .unwrap_or(reference)
                        .to_owned(),
                    name.clone(),
                    self.runtime_bridge.clone(),
                    self.session_store.clone(),
                    self.git_favorites_request,
                )
            });
        let favorite_ticket = favorite_migration
            .as_ref()
            .map(|(_, _, _, _, ticket)| *ticket);
        self.git_branch_comparison = None;
        self.git_graph_compare_all = false;
        self.git_graph_compare_selected = None;
        self.reset_center_branch_patch();
        self.git_branch_compare_loading = false;
        self.git_action_progress = action.progress_label();
        self.git_action_status = "Running explicit Git operation…".into();
        cx.notify();
        cx.spawn(async move |view, cx| {
            let (result,migrated_favorite) = cx
                .background_spawn(async move {
                    let result:Result<String,String>=(||{
                    let action_root = match &action {
                        GitUiAction::GraphRefMutation { scope, .. } => alera_gpui_desktop::git_branch_compare::range_comparison_root(&workspace, scope.as_deref())?,
                        _ => root.clone(),
                    };
                    let mut git = match &action {
                        GitUiAction::ApplyGraphCommit {repository,..} | GitUiAction::Graph {repository,..} =>
                            GitActions::open_reviewed_graph_repository(&graph_base,repository.as_deref())?,
                        GitUiAction::GraphNamed { repository, operation, .. } => {
                            if repository.is_some() && matches!(operation, GitGraphNamedOperation::Worktree) {
                                return Err("This Graph operation requires the root repository".into());
                            }
                            GitActions::open_reviewed_graph_repository(&graph_base, repository.as_deref())?
                        }
                        _ => GitActions::open(&action_root)?,
                    };
                    match action {
                        GitUiAction::StageMany(paths) => git
                            .stage_files(&paths)
                            .map(|count| format!("Staged {} selected files", count.saturating_sub(renamed_files))),
                        GitUiAction::UnstageMany(paths) => git
                            .unstage_files(&paths)
                            .map(|count| format!("Unstaged {} selected files", count.saturating_sub(renamed_files))),
                        GitUiAction::Discard(selection) => git
                            .discard_changes(&selection.tracked, &selection.untracked)
                            .map(|count| format!("Discarded {} file(s)", count.saturating_sub(selection.renamed))),
                        GitUiAction::Commit(message) => {
                            git.commit(&message).map(|id| format!("Committed {id}"))
                        }
                        GitUiAction::CommitPush(message) => {
                            let id = git.commit(&message)?;
                            git.push_or_publish_current().map_err(|error| format!(
                                "Commit {id} succeeded, but Push failed: {error}"
                            ))?;
                            Ok(format!("Committed {id} and pushed"))
                        }
                        GitUiAction::CommitSync(message) => {
                            let id = git.commit(&message)?;
                            git.pull_current_upstream().map_err(|error| format!(
                                "Commit {id} succeeded, but Sync Pull failed: {error}"
                            ))?;
                            git.push_current_upstream().map_err(|error| format!(
                                "Commit {id} succeeded, but Sync Push failed: {error}"
                            ))?;
                            Ok(format!("Committed {id} and synced"))
                        }
                        GitUiAction::Amend(plan) => git.apply_amend_preview(&plan),
                        GitUiAction::SwitchBranch(branch) => {
                            git.switch_branch(&branch)?;
                            Ok(format!("Switched to branch {branch}"))
                        }
                        GitUiAction::Fetch => {
                            git.fetch_current_remote()?;
                            Ok("Fetched remote refs; working tree unchanged".to_string())
                        }
                        GitUiAction::GraphRefMutation { reference, expected, mutation, .. } => git.apply_graph_ref_mutation(&reference, &expected, &mutation),
                        GitUiAction::ApplyGraphCommit{plan,source,..} => git.apply_graph_commit_review(&plan,&source),
                        GitUiAction::Graph{operation,guard,..} => git.apply_graph_operation(&operation,guard.as_ref()),
                        GitUiAction::GraphWorking(plan,message) => git.apply_graph_working(&plan,&message),
                        GitUiAction::GraphNamed { source, operation, name, .. } => git.apply_graph_named_operation(&source,&operation,&name),
                        GitUiAction::PullSelected(branch) => {
                            git.pull_branch_without_switch(&branch)
                        }
                        GitUiAction::PushSelected(branch) => {
                            git.push_branch_without_switch(&branch)
                        }
                        GitUiAction::StashSave => git.stash_tracked_changes(),
                        GitUiAction::StashReviewed(target, mode) => alera_gpui_desktop::git_stash_review::restore_reviewed_stash(&root, &target, mode),
                        GitUiAction::Pull => git.pull_current_upstream(),
                        GitUiAction::PushUpstream => git.push_or_publish_current(),
                        GitUiAction::Sync => {
                            git.pull_current_upstream()?;
                            git.push_current_upstream()?;
                            Ok("Synced with upstream".into())
                        }
                        GitUiAction::PublishBranch => git.publish_current_branch(),
                    }
                    })();
                    // Finish the Host-side migration even if the user has
                    // switched workspaces before the native callback returns.
                    let migrated=if result.is_ok() {
                        favorite_migration.map(|(old,new,bridge,store,_)|
                            native_git_favorites_ui::migrate_renamed_git_favorite(&workspace,bridge,store,&old,&new))
                    }else{None};
                    (result,migrated)
                })
                .await;
            view.update(cx, |view, cx| {
                if view.workspace_generation != generation || view.git_action_request != ticket {
                    return;
                }
                view.git_action_busy = false;
                if favorite_ticket==Some(view.git_favorites_request) {view.git_favorites_busy=false;}
                match result {
                    Ok(mut message) => {
                        match migrated_favorite {
                            Some(Ok((branches,changed))) => {
                                if favorite_ticket==Some(view.git_favorites_request) {
                                    view.git_history_options.favorites=branches;
                                    // Rename migration read a fresh Host scope; re-resolve
                                    // before permitting another star write.
                                    view.git_favorites_scope=None;
                                    if let Some(scoped)=view.git_history_options.scoped_favorites.as_mut(){scoped.confirmed=false;}
                                }
                                if changed {message.push_str("; shared favorite renamed");}
                            }
                            Some(Err(error)) => {
                                message.push_str(&format!("; branch renamed, but favorite synchronization failed: {error}. Refresh favorites and update the star if needed."));
                                view.refresh_shared_git_favorites(cx);
                            }
                            None => {}
                        }
                        if let Some(reference) = deleted_graph_ref.as_deref() {
                            if reset_deleted_graph_ref(&mut view.git_history_options, reference) && view.git_history_tab_open {
                                view.save_mixed_pane_layout(cx);
                            }
                        }
                        if let Some((reference,name)) = renamed_graph_ref.as_ref() {
                            let old_name = reference.strip_prefix("refs/heads/").unwrap_or(reference);
                            let replace = |value: &mut Option<String>| { if value.as_deref().is_some_and(|selected|selected == reference || selected == old_name) { *value = Some(format!("refs/heads/{name}")); } };
                            replace(&mut view.git_history_options.selected_ref);
                            replace(&mut view.git_history_options.merged_target_ref);
                            if view.git_branch_input.read(cx).query() == old_name {
                                view.git_branch_input.update(cx,|input,cx|input.set_query(name,cx));
                            }
                            if view.git_history_tab_open { view.save_mixed_pane_layout(cx); }
                        }
                        view.git_action_status = message;
                        if unsaved_editors && (index_only || submitted_commit_message.is_some()) {
                            view.model.set_status("Unsaved editor text was not staged");
                        }
                        if should_clear_git_commit_input(
                            submitted_commit_message.as_deref(),
                            view.git_commit_input.read(cx).query(),
                        ) {
                            view.git_commit_input.update(cx, |input, cx| input.clear(cx));
                        }
                        view.git_selected_changes.clear();
                        view.git_selected_folders.clear();
                        view.git_selection_anchor = None;
                        view.refresh_git(cx);
                        view.refresh_git_histories(cx);
                        view.refresh_worktrees(cx);
                    }
                    Err(error) => {
                        // Multi-step actions can commit before a remote step
                        // refuses. Always refresh instead of displaying stale
                        // staged files or inviting a duplicate Commit.
                        let conflicts = error == alera_gpui_desktop::git_actions::PULL_CONFLICTS;
                        view.git_open_resolver_pending = conflicts && !foreign_repository;
                        if graph_action {
                            view.refresh_git_histories(cx);
                            match view.git_force_delete_pending.as_mut().filter(|_| error == alera_gpui_desktop::git_actions::BRANCH_NOT_MERGED) {
                                Some((_, _, refused)) => {
                                    *refused = true;
                                    view.git_action_status.clear();
                                }
                                None => {
                                    view.model.set_error_status(error.clone());
                                    view.git_action_status = error;
                                }
                            }
                        } else {
                            view.git_action_status = if conflicts { error } else { format!("Git operation refused: {error}") };
                        }
                        view.refresh_git(cx);
                        view.refresh_worktrees(cx);
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }
}
