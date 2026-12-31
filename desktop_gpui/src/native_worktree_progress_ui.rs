//! Removal of a Worktree and the progress that its row shows. Sleep uses the
//! same progress. Everything is kept per Worktree, so other work goes on.
use super::*;
use alera_gpui_desktop::worktree_progress::{BranchRemoval, RemovalOutcome, WorktreeOperation, WorktreeProgress, WorktreeStep};
use crate::native_spinner::Spinner;
use crate::native_workspace_leaving_ui::Leaving;
use crate::native_worktree_removal_dialog_ui::RemovalTarget;
use gpui_kit::component::Sizable;

const POLL: Duration = Duration::from_millis(100);
/// The list is normally read again within a second.
const LIST_POLLS: usize = 100;

enum RemovalNews {
    Step(WorktreeStep),
    Finished(std::io::Result<RemovalOutcome>),
}

fn short_label(progress: &WorktreeProgress, locale: UiLocale) -> String {
    let removing = progress.operation == WorktreeOperation::Remove;
    if progress.failure.is_some() {
        return tr(locale, if removing { "Removal Failed" } else { "Sleep Failed" });
    }
    let mut label = tr(locale, if removing { "Removing" } else { "Sleeping" });
    if let Some((place, total)) = progress.place {
        label = format!("{label} {place}/{total}");
    }
    match progress.step.label() {
        Some(step) => format!("{label} · {}", tr(locale, step)),
        None => label,
    }
}

fn keep_rows(groups: &mut [ProjectTreeGroup], previous: &[ProjectTreeGroup], keep: impl Fn(&Path) -> bool) {
    for group in groups {
        let Some(before) = previous.iter().find(|before| before.root == group.root) else { continue };
        for (index, entry) in before.worktrees.iter().enumerate() {
            if keep(&entry.path) && !group.worktrees.iter().any(|known| known.path == entry.path) {
                group.worktrees.insert(index.min(group.worktrees.len()), entry.clone());
            }
        }
    }
}

impl Workbench {
    pub(super) fn worktree_operation_running(&self, target: &Path) -> bool {
        self.worktree_progress.get(target).is_some_and(WorktreeProgress::is_running)
    }

    /// The Worktree whose folder or tabs are going away below `path`.
    pub(super) fn worktree_leaving(&self, path: &Path) -> Option<WorktreeOperation> {
        self.worktree_progress.iter()
            .find(|(target, progress)| progress.is_running() && path.starts_with(target))
            .map(|(_, progress)| progress.operation)
    }

    /// Git drops a Worktree before its folder is gone. Its row stays until the
    /// Host drops it too, or a failed removal could not be tried again.
    pub(super) fn keep_leaving_worktrees(&self, groups: &mut [ProjectTreeGroup]) {
        let registered = |path: &Path| self.runtime_catalog.iter()
            .flat_map(|catalog| &catalog.workspaces).any(|workspace| workspace.path == path);
        keep_rows(groups, &self.project_tree_groups, |path| {
            self.worktree_progress.get(path)
                .is_some_and(|progress| progress.operation == WorktreeOperation::Remove)
                && registered(path)
        });
    }

    /// The same for its Host registration, which a retry needs.
    pub(super) fn keep_leaving_workspaces(&self, catalog: &mut RuntimeCatalog) {
        let unlisted = std::mem::take(&mut catalog.unlisted);
        catalog.workspaces.extend(unlisted.into_iter().filter(|workspace| {
            self.worktree_progress.get(&workspace.path)
                .is_some_and(|progress| progress.operation == WorktreeOperation::Remove)
        }));
    }

    /// The user went on with this Worktree instead of trying again.
    pub(super) fn forget_settled_failure(&mut self, target: &Path) {
        if self.worktree_progress.get(target)
            .is_some_and(|progress| !progress.is_running() && !progress.continues_removal())
        {
            self.worktree_progress.remove(target);
        }
    }

    pub(super) fn set_worktree_step(&mut self, target: &Path, step: WorktreeStep) {
        if let Some(progress) = self.worktree_progress.get_mut(target) {
            progress.step = step;
        }
    }

    pub(super) fn fail_worktree_operation(&mut self, target: &Path, reason: String) {
        if let Some(progress) = self.worktree_progress.get_mut(target) {
            progress.failure = Some(reason);
        }
    }

    /// Replaces the badges at the end of a Worktree row.
    pub(super) fn render_worktree_progress(&self, target: &Path, locale: UiLocale) -> Option<gpui::AnyElement> {
        let progress = self.worktree_progress.get(target)?;
        let failed = progress.failure.is_some();
        let label = short_label(progress, locale);
        let tooltip = match &progress.failure {
            Some(reason) => format!("{label}\n{reason}"),
            None => label.clone(),
        };
        Some(div().id("worktree-progress").flex_shrink_0().max_w(px(190.0))
            .flex().items_center().gap_1().text_xs()
            .text_color(rgb(if failed { AGENT_WAITING } else { MUTED }))
            .child(if failed {
                icon(UiIcon::Warning, 12.0, AGENT_WAITING).into_any_element()
            } else {
                Spinner::new().with_size(px(12.0)).into_any_element()
            })
            .child(div().min_w_0().truncate().child(label))
            .tooltip(move |window, cx| native_agent_context_ui::build_agent_tooltip(tooltip.clone(), window, cx))
            .into_any_element())
    }

    pub(super) fn remove_worktree(&mut self, target: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        // Raw Git cannot prove that a background checkout has no Host PTY.
        let registered = self.runtime_catalog.as_ref().and_then(|catalog| {
            let mut matches = catalog.workspaces.iter().filter(|workspace| workspace.path == target);
            let workspace = matches.next()?;
            if matches.next().is_some() {
                return None;
            }
            let project = catalog.projects.iter().find(|project| project.id == workspace.project_id)?;
            Some((workspace.id.clone(), project.root.clone()))
        });
        let Some((id, root)) = registered else {
            self.model.set_status("Worktree must have a unique Host registration before removal");
            cx.notify();
            return;
        };
        self.ask_worktree_removal(RemovalTarget { id, root, path: target }, window, cx);
    }

    pub(super) fn begin_registered_worktree_removal(
        &mut self,
        removal: RemovalTarget,
        branch: Option<BranchRemoval>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let RemovalTarget { id, root, path: target } = removal.clone();
        if self.worktree_busy || self.mcp_workspace_create_busy || self.worktree_operation_running(&target) {
            self.model.set_status("Finish other worktree operations first");
            cx.notify();
            return;
        }
        let continued = self.worktree_progress.get(&target).is_some_and(WorktreeProgress::continues_removal);
        let resolved = match dunce::canonicalize(&target) {
            Ok(resolved) => resolved,
            // The earlier attempt deleted the folder and only its record is left.
            Err(error) if continued && error.kind() == std::io::ErrorKind::NotFound => target.clone(),
            Err(error) => {
                self.model.set_status(format!("Cannot inspect Worktree: {error}"));
                cx.notify();
                return;
            }
        };
        // Again, as the question may have been open for a while.
        if self.model.root().starts_with(&resolved) {
            if let Some(reason) = self.removal_leave_refusal(cx) {
                self.model.set_info_status(reason);
                cx.notify();
                return;
            }
        }
        let Some(bridge) = self.runtime_bridge.clone() else {
            self.model.set_status("Classic Host unavailable; Worktree removal refused");
            cx.notify();
            return;
        };
        let removing = self.worktree_progress.values()
            .filter(|progress| progress.is_running() && progress.operation == WorktreeOperation::Remove).count();
        if removing >= 4 {
            self.model.set_status("Four Worktree removals are already pending");
            cx.notify();
            return;
        }
        let (sender, receiver) = std::sync::mpsc::channel();
        let worker_target = resolved.clone();
        let fallback_root = root.clone();
        let worker_id = id.clone();
        let deletes_branch = branch.is_some();
        let worker = std::thread::Builder::new()
            .name("alera-worktree-removal".into())
            .spawn(move || {
                let result = bridge.remove_registered_worktree(&worker_id, &root, &worker_target, continued, branch.as_ref(), |step| {
                    let _ = sender.send(RemovalNews::Step(step));
                });
                let _ = sender.send(RemovalNews::Finished(result));
            });
        if let Err(error) = worker {
            self.model.set_status(format!("Cannot start Worktree removal: {error}"));
            cx.notify();
            return;
        }
        // Rows are found by the path the Host registered.
        let mut progress = WorktreeProgress::new(WorktreeOperation::Remove, WorktreeStep::Checking);
        progress.continued = continued;
        let earlier = self.worktree_progress.insert(target.clone(), progress);
        let window_handle = window.window_handle();
        self.model.set_quiet_status("Removing selected Worktree...");
        cx.notify();
        cx.spawn(async move |view, cx| {
            // No blocking Git/CLI wait on the executor that drives other
            // background services such as Terminal output and search.
            let result = loop {
                match receiver.try_recv() {
                    Ok(RemovalNews::Finished(result)) => break result,
                    Ok(RemovalNews::Step(step)) => {
                        let _ = view.update(cx, |view, cx| {
                            view.set_worktree_step(&target, step);
                            cx.notify();
                        });
                    }
                    Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                        break Err(std::io::Error::other("Worktree removal worker exited"));
                    }
                    Err(std::sync::mpsc::TryRecvError::Empty) => cx.background_executor().timer(POLL).await,
                }
            };
            let result = match result {
                Ok(RemovalOutcome::BranchNotMerged(unmerged)) => {
                    let _ = view.update(cx, |view, cx| {
                        match earlier {
                            Some(earlier) => view.worktree_progress.insert(target.clone(), earlier),
                            None => view.worktree_progress.remove(&target),
                        };
                        cx.notify();
                    });
                    let _ = window_handle.update(cx, |_, window, cx| {
                        let _ = view.update(cx, |view, cx| {
                            view.confirm_unmerged_branch_removal(removal, unmerged, window, cx);
                        });
                    });
                    return;
                }
                Ok(RemovalOutcome::Removed) => Ok(()),
                Err(error) => Err(error),
            };
            let removed = result.is_ok();
            // A workspace switch never cancels or forgets this operation.
            let _ = view.update(cx, |view, cx| {
                view.finish_worktree_removal(&target, &resolved, result, cx);
            });
            if !removed {
                return;
            }
            for _ in 0..LIST_POLLS {
                cx.background_executor().timer(POLL).await;
                let listed = view.update(cx, |view, _| {
                    view.project_tree_loading || view.runtime_catalog.as_ref()
                        .is_some_and(|catalog| catalog.workspaces.iter().any(|workspace| workspace.id == id))
                });
                if !matches!(listed, Ok(true)) {
                    break;
                }
            }
            let shown = view.update(cx, |view, _| {
                view.worktree_progress.remove(&target);
                let shown = view.model.root().to_path_buf();
                active_worktree_removal_fallback(&shown, &resolved, &fallback_root)
                    .map(|fallback| (shown, fallback))
            });
            if let Ok(Some((shown, fallback))) = shown {
                if Self::leave_after_removal(&view, &shown, &fallback, cx).await == Leaving::Failed {
                    return;
                }
            }
            let _ = view.update(cx, |view, cx| {
                let locale = view.settings_menu_locale;
                let name = target.file_name().unwrap_or_default().to_string_lossy();
                view.model.set_success_status(
                    tr(locale, if deletes_branch {
                        "Worktree {name} and its local branch removed"
                    } else {
                        "Worktree {name} removed; its branch is kept"
                    }).replace("{name}", &name),
                );
                cx.notify();
            });
        })
        .detach();
    }

    fn finish_worktree_removal(
        &mut self,
        target: &Path,
        resolved: &Path,
        result: std::io::Result<()>,
        cx: &mut Context<Self>,
    ) {
        match result {
            Ok(()) => {
                self.explorer_warm_cache.forget(&resolved.to_path_buf());
                self.set_worktree_step(target, WorktreeStep::UpdatingList);
                self.refresh_worktrees(cx);
            }
            Err(error) => {
                let locale = self.settings_menu_locale;
                let left = self.worktree_progress.get(target)
                    .map_or_else(|| WorktreeStep::Asked.removal_left(), WorktreeProgress::removal_left);
                let reason = format!(
                    "{}\n{}",
                    tr_message(locale, &format!("Worktree removal refused: {error}")),
                    tr(locale, left),
                );
                self.fail_worktree_operation(target, reason.clone());
                self.model.set_error_status(reason);
            }
        }
        // A session list from before the removal still names ended terminals.
        self.agent_presence_event_generation = self.agent_presence_event_generation.wrapping_add(1);
        self.refresh_terminals(cx);
        self.refresh_project_tree(cx);
        cx.notify();
    }
}

fn active_worktree_removal_fallback(
    current_root: &Path,
    target: &Path,
    project_root: &Path,
) -> Option<PathBuf> {
    current_root
        .starts_with(target)
        .then(|| project_root.to_path_buf())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_worktree_that_git_dropped_keeps_its_row_while_it_is_leaving() {
        let entry = |name: &str| alera_gpui_desktop::worktree_manager::WorktreeEntry {
            path: PathBuf::from(name), branch: Some(name.into()),
            detached: false, locked: false, prunable: false, is_primary: false,
        };
        let group = |names: &[&str]| ProjectTreeGroup {
            root: PathBuf::from("repo"), label: "repo".into(), is_saved: true, is_active: true,
            worktrees: names.iter().map(|name| entry(name)).collect(), error: None,
        };
        let mut groups = [group(&["a", "c"])];
        keep_rows(&mut groups, &[group(&["a", "b", "c", "d"])], |path| path == Path::new("b"));
        assert_eq!(groups, [group(&["a", "b", "c"])]);
        keep_rows(&mut groups, &[group(&["a", "b", "c"])], |_| true);
        assert_eq!(groups, [group(&["a", "b", "c"])]);
    }

    #[test]
    fn removing_the_active_worktree_returns_to_its_project_root() {
        let root = PathBuf::from("repo");
        let target = root.join(".worktrees").join("feature");
        assert_eq!(
            active_worktree_removal_fallback(&target, &target, &root),
            Some(root.clone()),
        );
        assert_eq!(
            active_worktree_removal_fallback(Path::new("other"), &target, &root),
            None,
        );
    }

    #[test]
    fn a_row_names_the_operation_its_place_and_its_step() {
        let locale = UiLocale::TraditionalChinese;
        let mut progress = WorktreeProgress::new(WorktreeOperation::Remove, WorktreeStep::Asked);
        assert_eq!(short_label(&progress, locale), "刪除中");
        progress.step = WorktreeStep::RemovingFolder;
        assert_eq!(short_label(&progress, locale), "刪除中 · 移除資料夾");
        progress = WorktreeProgress { operation: WorktreeOperation::Sleep, step: WorktreeStep::ClosingSessions, place: Some((2, 3)), failure: None, continued: false };
        assert_eq!(short_label(&progress, locale), "休眠中 2/3 · 關閉對話");
        progress.failure = Some("x".into());
        assert_eq!(short_label(&progress, locale), "休眠失敗");
    }
}
