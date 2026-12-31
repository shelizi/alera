//! Whether the window can leave the workspace it shows, and how it leaves one
//! whose folder or registration was removed.
use super::*;
use native_components::action_button;

const TRY_AGAIN: Duration = Duration::from_millis(500);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Leaving {
    /// The window shows something else.
    Left,
    /// Something was opened during the removal that has to end first.
    Waiting,
    /// The other workspace did not open. The status says why.
    Failed,
}

/// The first of these that is true keeps the window where it is. `leaves` is
/// false for the workspace that is already shown.
#[derive(Default)]
struct LeaveBlockers {
    replacing: bool,
    composer_drafts: bool,
    detached_editor: bool,
    detached_terminal: bool,
    detached_web_preview: bool,
    busy: bool,
}

impl LeaveBlockers {
    fn reason(&self, leaves: bool) -> Option<&'static str> {
        if self.replacing {
            Some("Finish or stop replacements before switching workspaces")
        } else if leaves && self.composer_drafts {
            Some("Send or clear terminal composer drafts before switching workspaces")
        } else if leaves && self.detached_editor {
            Some("Return the detached editor before switching workspaces")
        } else if leaves && self.detached_terminal {
            Some("Return the detached terminal before switching workspaces")
        } else if leaves && self.detached_web_preview {
            Some("Return the detached web preview before switching workspaces")
        } else if self.busy {
            Some("Finish current Git, Worktree or Host terminal create before switching projects")
        } else {
            None
        }
    }
}

/// Whether the sidebar would show `path` as a part of the removed project. A
/// project of its own inside of it stays.
fn belongs_to_removed(path: &Path, removed: &[PathBuf], kept: &[PathBuf]) -> bool {
    let depth = |roots: &[PathBuf]| {
        roots
            .iter()
            .filter(|root| path.starts_with(root))
            .map(|root| root.components().count())
            .max()
    };
    depth(removed).is_some_and(|gone| depth(kept).is_none_or(|kept| kept < gone))
}

/// Where the window may go, the best first.
fn workspaces_after_removal(
    groups: &[ProjectTreeGroup],
    recent: &[PathBuf],
    removed: &[PathBuf],
    kept: &[PathBuf],
) -> Vec<PathBuf> {
    groups
        .iter()
        .map(|group| &group.root)
        .chain(recent)
        .filter(|path| !belongs_to_removed(path, removed, kept))
        .cloned()
        .collect()
}

impl Workbench {
    pub(super) fn workspace_leave_refusal(&self, leaves: bool, cx: &App) -> Option<String> {
        LeaveBlockers {
            replacing: self.workspace_replace_applying(),
            composer_drafts: self.has_live_composer_drafts(cx),
            // Detached Editors retain their workspace's live draft owner.
            detached_editor: self.detached_editor_window.is_some(),
            // A single shared TerminalDock belongs to this workspace. Return
            // its detached window before replacing the workspace generation.
            detached_terminal: self.detached_host_window.is_some(),
            detached_web_preview: self.detached_web_preview_window.is_some(),
            busy: self.worktree_busy
                || self.mcp_workspace_create_busy
                || self.terminal_create_flow.is_creating()
                || self.git_action_busy
                || self.agent_launch_busy
                || self.mcp_compare_busy,
        }
        .reason(leaves)
        .map(|reason| tr(self.settings_menu_locale, reason))
    }

    /// Why the shown workspace may not be removed now. It is asked before
    /// anything is closed or deleted, because the window has to leave it after.
    pub(super) fn removal_leave_refusal(&self, cx: &App) -> Option<String> {
        self.workspace_leave_refusal(true, cx).or_else(|| {
            self.keep_unsaved_editors(cx)
                .err()
                .map(|error| tr_message(self.settings_menu_locale, &error))
        })
    }

    /// The last project was removed and nothing was opened since.
    pub(super) fn no_project_open(&self) -> bool {
        self.session_store
            .as_ref()
            .is_some_and(|store| store.is_no_project_folder(self.model.root()))
    }

    /// The folder shown meanwhile belongs to Alera, so nothing may be made in it.
    /// Everything that starts a Terminal or an Agent or makes a file asks here.
    pub(super) fn refuse_without_project(&mut self, cx: &mut Context<Self>) -> bool {
        let refused = self.no_project_open();
        if refused {
            self.model.set_info_status(tr(self.settings_menu_locale, "Open a project first"));
            cx.notify();
        }
        refused
    }

    pub(super) fn render_no_project(&self, cx: &mut Context<Self>) -> gpui::Div {
        let locale = self.settings_menu_locale;
        div()
            .size_full()
            .bg(rgb(BG))
            .p_4()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap_2()
            .child(icon(UiIcon::FolderOpen, 28.0, MUTED))
            .child(div().text_center().child(tr(locale, "No Project Open")))
            .child(
                div()
                    .text_center()
                    .text_sm()
                    .text_color(rgb(MUTED))
                    .child(tr(
                        locale,
                        "Open a project to use its files, terminals, and Agents.",
                    )),
            )
            .child(
                div().mt_2().child(
                    action_button("no-project-open", tr(locale, "Open Project"), true, false)
                        .on_click(cx.listener(|view, _, _, cx| view.pick_workspace(cx))),
                ),
            )
    }

    /// Goes to another project, or to none, and only then forgets the removed
    /// one: leaving a workspace lists it among the recent ones again.
    pub(super) async fn finish_project_removal(
        view: &gpui::WeakEntity<Self>,
        removed: Vec<PathBuf>,
        shown: Option<PathBuf>,
        cx: &mut gpui::AsyncApp,
    ) {
        let targets = view
            .update(cx, |view, _| {
                let kept = view.kept_project_paths(&removed);
                let mut targets = workspaces_after_removal(
                    &view.project_tree_groups,
                    &view.recent_workspaces,
                    &removed,
                    &kept,
                );
                targets.retain(|path| path.is_dir());
                targets.truncate(1);
                targets.extend(
                    view.session_store
                        .as_ref()
                        .and_then(|store| store.open_no_project_folder().ok()),
                );
                targets
            })
            .unwrap_or_default();
        if let Some(shown) = shown {
            let mut left = Leaving::Failed;
            for target in &targets {
                left = Self::leave_after_removal(view, &shown, target, cx).await;
                if left != Leaving::Failed {
                    break;
                }
            }
            if left == Leaving::Failed {
                let _ = view.update(cx, |view, _| view.model.set_error_status(tr(
                    view.settings_menu_locale,
                    "The project was removed, but this window still shows its folder. Open another project to leave it.",
                )));
            }
        }
        let _ = view.update(cx, |view, cx| view.forget_removed_project(&removed, cx));
    }

    fn kept_project_paths(&self, removed: &[PathBuf]) -> Vec<PathBuf> {
        self.project_tree_groups
            .iter()
            .filter(|group| !removed.contains(&group.root))
            .flat_map(|group| {
                std::iter::once(&group.root)
                    .chain(group.worktrees.iter().map(|worktree| &worktree.path))
            })
            .cloned()
            .collect()
    }

    fn forget_removed_project(&mut self, removed: &[PathBuf], cx: &mut Context<Self>) {
        let kept = self.kept_project_paths(removed);
        let gone = |path: &PathBuf| belongs_to_removed(path, removed, &kept);
        if let Some(store) = &self.session_store {
            for path in store
                .saved_projects()
                .unwrap_or_default()
                .iter()
                .filter(|path| gone(path))
            {
                let _ = store.unsave_project(path);
            }
            for path in store
                .recent_workspaces()
                .unwrap_or_default()
                .iter()
                .filter(|path| gone(path))
            {
                let _ = store.forget_recent_workspace(path);
            }
        }
        self.saved_projects.retain(|path| !gone(path));
        self.recent_workspaces.retain(|path| !gone(path));
        // Back would open it again.
        self.sidebar_back.retain(|path| !gone(path));
        self.sidebar_forward.retain(|path| !gone(path));
        self.project_tree_groups.retain(|group| !gone(&group.root));
        self.refresh_project_tree(cx);
        cx.notify();
    }

    /// One try to go from the removed workspace to `next`.
    fn leave_removed_workspace(
        &mut self,
        removed: &Path,
        next: &Path,
        told: &mut bool,
        cx: &mut Context<Self>,
    ) -> Leaving {
        if self.model.root() != removed {
            return Leaving::Left;
        }
        if let Some(reason) = self.removal_leave_refusal(cx) {
            if !std::mem::replace(told, true) {
                self.model.set_info_status(reason);
                cx.notify();
            }
            return Leaving::Waiting;
        }
        self.switch_workspace(next.to_path_buf(), cx);
        if self.model.root() == removed {
            Leaving::Failed
        } else {
            Leaving::Left
        }
    }

    /// Goes on trying while something opened during the removal is in the way.
    pub(super) async fn leave_after_removal(
        view: &gpui::WeakEntity<Self>,
        removed: &Path,
        next: &Path,
        cx: &mut gpui::AsyncApp,
    ) -> Leaving {
        let mut told = false;
        loop {
            match view.update(cx, |view, cx| {
                view.leave_removed_workspace(removed, next, &mut told, cx)
            }) {
                Ok(Leaving::Waiting) => cx.background_executor().timer(TRY_AGAIN).await,
                Ok(done) => return done,
                Err(_) => return Leaving::Failed,
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn whatever_blocks_leaving_is_named_in_every_language() {
        assert_eq!(LeaveBlockers::default().reason(true), None);
        for blockers in [
            LeaveBlockers {
                replacing: true,
                ..Default::default()
            },
            LeaveBlockers {
                composer_drafts: true,
                ..Default::default()
            },
            LeaveBlockers {
                detached_editor: true,
                ..Default::default()
            },
            LeaveBlockers {
                detached_terminal: true,
                ..Default::default()
            },
            LeaveBlockers {
                detached_web_preview: true,
                ..Default::default()
            },
            LeaveBlockers {
                busy: true,
                ..Default::default()
            },
        ] {
            let reason = blockers.reason(true).unwrap();
            for locale in UiLocale::ALL
                .into_iter()
                .filter(|locale| *locale != UiLocale::English)
            {
                assert_ne!(tr(locale, reason), reason);
            }
        }
    }

    #[test]
    fn everything_the_sidebar_would_show_of_a_removed_project_is_forgotten() {
        let path = |text: &str| PathBuf::from(text);
        let removed = [path("repo"), path("elsewhere/feature")];
        let kept = [path("repo/own"), path("next")];
        for gone in ["repo", "repo/src", "elsewhere/feature"] {
            assert!(
                belongs_to_removed(Path::new(gone), &removed, &kept),
                "{gone}"
            );
        }
        for stays in [
            "repo/own",
            "repo/own/src",
            "next",
            "repository",
            "elsewhere",
        ] {
            assert!(
                !belongs_to_removed(Path::new(stays), &removed, &kept),
                "{stays}"
            );
        }
    }

    #[test]
    fn the_window_goes_to_another_project_or_recent_workspace() {
        let group = |root: &str| ProjectTreeGroup {
            root: PathBuf::from(root),
            label: root.into(),
            is_saved: false,
            is_active: false,
            worktrees: Vec::new(),
            error: None,
        };
        let removed = [PathBuf::from("removed"), PathBuf::from("removed-worktree")];
        let recent = [PathBuf::from("removed-worktree"), PathBuf::from("recent")];
        assert_eq!(
            workspaces_after_removal(
                &[group("removed"), group("next")],
                &recent,
                &removed,
                &[PathBuf::from("next")]
            ),
            [PathBuf::from("next"), PathBuf::from("recent")],
        );
        assert_eq!(
            workspaces_after_removal(&[group("removed")], &recent, &removed, &[]),
            [PathBuf::from("recent")]
        );
        assert!(
            workspaces_after_removal(&[group("removed")], &recent[..1], &removed, &[]).is_empty()
        );
    }

    #[test]
    fn nothing_starts_or_is_made_without_a_project() {
        let main = crate::workbench_sources::WORKBENCH_SOURCE;
        let explorer = include_str!("native_explorer_files_ui.rs");
        for (source, entrance) in [
            (main, "fn create_host_terminal_targeted_inner("),
            (main, "fn launch_selected_agent("),
            (main, "fn new_editor_in_pane("),
            (explorer, "fn begin_explorer_action("),
            (explorer, "fn apply_explorer_action("),
            (explorer, "fn begin_explorer_batch("),
        ] {
            let body = source.split_once(entrance).unwrap().1.split_once("{\n").unwrap().1;
            assert!(
                body.trim_start().starts_with("if self.refuse_without_project(cx) {"),
                "{entrance}"
            );
        }
        for locale in UiLocale::ALL.into_iter().filter(|locale| *locale != UiLocale::English) {
            assert_ne!(tr(locale, "Open a project first"), "Open a project first");
        }
    }

    #[test]
    fn a_detached_window_does_not_keep_the_shown_workspace_from_being_selected() {
        let blockers = LeaveBlockers {
            detached_editor: true,
            detached_terminal: true,
            detached_web_preview: true,
            composer_drafts: true,
            ..Default::default()
        };
        assert_eq!(blockers.reason(false), None);
        assert!(blockers.reason(true).is_some());
    }
}
