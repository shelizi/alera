//! The Source Control panel of the right sidebar.
use super::*;

impl Workbench {
    pub(super) fn render_git_panel(
        &mut self,
        context_width: f32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let locale = crate::native_ui_language::ui_locale(cx);
        let git_filter_input = self.git_filter_input.clone();
        let git_filter = self.git_filter_input.read(cx).query().to_owned();
        let git_all_changes = self
            .git_snapshot
            .as_ref()
            .map(|snapshot| snapshot.visible_rows(""))
            .unwrap_or_default();
        let mut git_sidebar_options = self.git_sidebar_options.clone();
        git_sidebar_options.filter = git_filter.clone();
        let git_sidebar_layout = layout_git_sidebar(&git_all_changes, &git_sidebar_options);
        let git_sidebar_matches = git_sidebar_layout.matches;
        let git_sidebar_total = git_sidebar_layout.total;
        let git_visible_items = Arc::new(git_sidebar_layout.visible_items());
        let git_sidebar_entries = git_sidebar_layout.entries;
        let git_changes = git_sidebar_entries
            .iter()
            .filter_map(|entry| entry.file().cloned())
            .collect::<Vec<_>>();
        let git_selected = self.git_selected_changes.clone();
        let git_selected_folders = self.git_selected_folders.clone();
        let git_drag_root = self.git_root().to_path_buf();
        let git_drag_generation = self.workspace_generation;
        let git_drag_selection = Arc::new(
            git_visible_items
                .iter()
                .find(|item| match item {
                    GitSidebarSelectionItem::File(file) => git_selected.contains(file),
                    GitSidebarSelectionItem::Folder(folder) => {
                        git_selected_folders.contains(folder)
                    }
                })
                .map(|item| {
                    selected_worktree_paths(
                        &git_drag_root,
                        item,
                        &git_selected,
                        &git_selected_folders,
                        git_visible_items.as_ref(),
                    )
                })
                .unwrap_or_default(),
        );
        let git_changes_list = native_git_changes_ui::GitChangesList {
            entries: self.with_submodule_rows(git_sidebar_entries),
            visible: git_visible_items,
            all: git_all_changes.clone(),
            filter: git_filter,
            drag_paths: git_drag_selection,
        };
        // Branch comparison remains an explicit action, not part of the
        // Classic-style commit history footer.
        let git_branch_compare = self
            .git_branch_comparison
            .clone()
            .filter(|_| !self.git_graph_compare_center);
        let git_branch_compare_loading =
            self.git_branch_compare_loading && !self.git_graph_compare_center;
        let git_active = self.has_git_repository();
        let sidebar_history = (self.right_sidebar_visible && git_active).then(|| {
            self.render_sidebar_history_section((context_width - 16.).max(0.), window, cx)
        });
        div()
            .id("right-git-panel")
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .overflow_hidden()
            .min_w_0()
            .child(self.render_git_repository_selector(cx))
            .children(self.render_git_unavailable())
            // Classic keeps its Commits strip visible at the bottom;
            // only the file/commit-control body scrolls.
            .child(
                div()
                    .when(!git_active, |body| body.hidden())
                    .id("git-classic-scroll-body")
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .flex_col()
                    .overflow_y_scroll()
                    .child(self.render_git_toolbar(&git_all_changes, cx))
                    .children(self.render_git_merge_banner(&git_all_changes, cx))
                    .child(self.render_git_commit_form(&git_all_changes, cx))
                    .child(div().px_2().pb_1().flex_shrink_0().child(git_filter_input))
                    .children(self.render_git_selection_bar(&git_changes, cx))
                    .child(
                        div()
                            .id("git-change-list")
                            .key_context("AleraGpuiGit")
                            .track_focus(&self.git_keyboard_focus)
                            // Fit the available body above the docked commit list.
                            .flex_1()
                            .min_h_0()
                            .min_w_0()
                            .overflow_hidden()
                            .flex()
                            .flex_col()
                            .on_mouse_down(
                                gpui::MouseButton::Left,
                                cx.listener(|this, _, window, cx| {
                                    window.focus(&this.git_keyboard_focus, cx);
                                }),
                            )
                            .on_drop(cx.listener(move |this, drag: &ExplorerDragBatch, _, cx| {
                                cx.stop_propagation();
                                if this.workspace_generation != git_drag_generation {
                                    return;
                                }
                                let root = this.git_root().to_path_buf();
                                this.drop_explorer_batch(drag, &root, cx);
                            }))
                            .on_drop(cx.listener(move |this, paths: &gpui::ExternalPaths, _, cx| {
                                cx.stop_propagation();
                                if this.workspace_generation != git_drag_generation {
                                    return;
                                }
                                this.import_explorer_drop(paths.paths().to_vec(), None, cx);
                            }))
                            .when(git_sidebar_matches == 0, |list| {
                                list.child(div().px_2().py_3().text_xs().text_color(rgb(MUTED)).child(tr(
                                    self.settings_menu_locale,
                                    if git_sidebar_total == 0 {
                                        "No changes"
                                    } else {
                                        "No files match the current filter"
                                    },
                                )))
                            })
                            .child(self.render_git_changes_list(git_changes_list, cx)),
                    ),
            )
            // A requested comparison has its own section above history.
            .when(git_branch_compare_loading || git_branch_compare.is_some(), |sidebar| {
                sidebar.child(
                    div()
                        .id("git-sidebar-explicit-comparison")
                        .flex()
                        .flex_col()
                        .max_h(px(180.))
                        .overflow_y_scroll()
                        .when(git_branch_compare_loading, |panel| {
                            panel.child(
                                div()
                                    .text_xs()
                                    .text_color(rgb(MUTED))
                                    .child(tr(locale, "Comparing branch files…")),
                            )
                        })
                        .when_some(git_branch_compare, |panel, comparison| {
                            let target = comparison.selected_branch.clone();
                            let reverse = comparison.direction == CompareDirection::SelectedToCurrent;
                            let generation = self.workspace_generation;
                            let reverse_snapshot = comparison.clone();
                            let list = self.render_compared_file_list(comparison.clone(), false, cx);
                            panel.child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .gap_1()
                                    .child(
                                        div()
                                            .flex()
                                            .items_center()
                                            .gap_2()
                                            .child(
                                                div()
                                                    .flex_1()
                                                    .min_w_0()
                                                    .text_xs()
                                                    .text_color(rgb(TEXT))
                                                    .child(comparison.title()),
                                            )
                                            .child(
                                                icon_button(
                                                    "git-compare-flip",
                                                    UiIcon::History,
                                                    tr(
                                                        locale,
                                                        "Reverse comparison direction (merge-base to other branch)",
                                                    ),
                                                    false,
                                                )
                                                .on_click(cx.listener(
                                                    move |this, _, _, cx| {
                                                        if !this.comparison_snapshot_is_current(
                                                            generation,
                                                            &reverse_snapshot,
                                                            false,
                                                        ) {
                                                            return;
                                                        }
                                                        let next = if reverse {
                                                            CompareDirection::CurrentToSelected
                                                        } else {
                                                            CompareDirection::SelectedToCurrent
                                                        };
                                                        this.compare_git_branch_files(target.clone(), next, cx);
                                                    },
                                                )),
                                            ),
                                    )
                                    .child(
                                        div()
                                            .id("git-compare-files")
                                            .h(px((comparison.files.len() as f32
                                                * native_compared_file_ui::COMPARED_FILE_ROW_HEIGHT)
                                                .min(150.)))
                                            .min_h_0()
                                            .flex_shrink_0()
                                            .w_full()
                                            .child(list),
                                    ),
                            )
                        }),
                )
            })
            // Classic docks Git History after the changed-file list.
            .children(sidebar_history)
            .into_any_element()
    }
}
