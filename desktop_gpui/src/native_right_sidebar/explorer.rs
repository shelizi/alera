//! The Explorer panel of the right sidebar.
use super::*;

impl Workbench {
    pub(super) fn render_explorer_panel(
        &self,
        context_width: f32,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let locale = crate::native_ui_language::ui_locale(cx);
        let workspace_root = self.model.root().to_path_buf();
        let index_loading = self.file_index_loading;
        let explorer_filter_query = self
            .explorer_filter_input
            .read(cx)
            .query()
            .trim()
            .to_owned();
        let explorer_filter_active = !explorer_filter_query.is_empty();
        let explorer_filter_results = if explorer_filter_active {
            self.file_index
                .as_ref()
                .filter(|index| index.root() == self.model.root())
                .map(|index| index.search_explorer(&explorer_filter_query, 200))
                .unwrap_or_default()
        } else {
            Vec::new()
        };
        let explorer_filter_empty = explorer_filter_results.is_empty();
        let explorer_git_badges = ExplorerGitBadges::from_snapshot(self.git_snapshot.as_ref());
        let tree_mode = self.tree_mode && self.tree.is_some();
        let tree_rows = if tree_mode && !explorer_filter_active {
            self.tree
                .as_ref()
                .map(|tree| tree.rows().to_vec())
                .unwrap_or_default()
        } else {
            Vec::new()
        };
        let entries = if !tree_mode && !explorer_filter_active {
            self.model.entries().to_vec()
        } else {
            Vec::new()
        };
        let tree_truncated = self.tree.as_ref().is_some_and(WorkspaceTree::truncated);
        let explorer_multi_selection = self.explorer_multi_selection.clone();
        let explorer_drag_selection: Arc<Vec<PathBuf>> =
            Arc::new(explorer_multi_selection.top_level_paths());
        let explorer_drag_generation = self.workspace_generation;
        let explorer_visible_paths: Arc<Vec<PathBuf>> = Arc::new(if explorer_filter_active {
            explorer_filter_results
                .iter()
                .map(|hit| hit.path.clone())
                .collect()
        } else if tree_mode {
            tree_rows
                .iter()
                .map(|row| self.model.root().join(&row.relative_path))
                .collect()
        } else {
            self.model
                .entries()
                .iter()
                .map(|row| row.path.clone())
                .collect()
        });
        div()
            .id("right-explorer-panel")
            .flex_1()
            .min_h_0()
            .track_focus(&self.explorer_keyboard_focus)
            // Search input must never inherit Explorer's
            // Enter, Delete, or Ctrl+A file actions.
            .key_context("AleraGpuiExplorer")
            .min_w_0()
            .overflow_hidden()
            .relative()
            .flex()
            .flex_col()
            .on_mouse_down(
                gpui::MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    if this.explorer_context_menu.take().is_some() {
                        cx.notify();
                    }
                }),
            )
            .child(
                div()
                    .id("right-explorer-header")
                    .h(px(SECTION_HEADER_HEIGHT))
                    .flex_shrink_0()
                    .px_2()
                    .flex()
                    .justify_between()
                    .items_center()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_size(px(13.0))
                            .font_weight(gpui::FontWeight::MEDIUM)
                            .child(
                                workspace_root
                                    .file_name()
                                    .map(|name| name.to_string_lossy().to_string())
                                    .unwrap_or_else(|| tr(locale, "Explorer")),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .gap_1()
                            .child(
                                sidebar_icon_button(
                                    ("explorer-file-action", 0usize),
                                    UiIcon::NewFile,
                                    tr(self.settings_menu_locale, "New file"),
                                    false,
                                )
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.begin_explorer_action_at_root(ExplorerAction::NewFile, window, cx);
                                })),
                            )
                            .child(
                                sidebar_icon_button(
                                    ("explorer-file-action", 1usize),
                                    UiIcon::NewFolder,
                                    tr(self.settings_menu_locale, "New folder"),
                                    false,
                                )
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.begin_explorer_action_at_root(ExplorerAction::NewFolder, window, cx);
                                })),
                            )
                            // Default 315px width: expose Classic's seven icon
                            // controls in the same order, with the same actions.
                            // Narrower panels retain all functions in More.
                            .when(context_width >= 315.0, |toolbar| {
                                toolbar
                                    .child(
                                        sidebar_icon_button(
                                            "explorer-save-all",
                                            UiIcon::Save,
                                            tr(self.settings_menu_locale, "Save all files"),
                                            false,
                                        )
                                        .on_click(cx.listener(|this, _, _, cx| this.save_all_editors(cx))),
                                    )
                                    .child(
                                        sidebar_icon_button(
                                            "explorer-toggle-ignored",
                                            if self.explorer_visibility.show_ignored {
                                                UiIcon::Visible
                                            } else {
                                                UiIcon::Hidden
                                            },
                                            tr(
                                                self.settings_menu_locale,
                                                if self.explorer_visibility.show_ignored {
                                                    "Hide ignored files"
                                                } else {
                                                    "Show ignored files"
                                                },
                                            ),
                                            self.explorer_visibility.show_ignored,
                                        )
                                        .on_click(cx.listener(
                                            |this, _, _, cx| {
                                                let mut next = this.explorer_visibility;
                                                next.show_ignored = !next.show_ignored;
                                                this.update_explorer_visibility(next, cx);
                                            },
                                        )),
                                    )
                                    .when(cfg!(windows), |toolbar| {
                                        toolbar.child(
                                            sidebar_icon_button(
                                                "explorer-toggle-hidden",
                                                if self.explorer_visibility.show_hidden {
                                                    UiIcon::Visible
                                                } else {
                                                    UiIcon::Hidden
                                                },
                                                tr(
                                                    self.settings_menu_locale,
                                                    if self.explorer_visibility.show_hidden {
                                                        "Hide hidden items"
                                                    } else {
                                                        "Show hidden items"
                                                    },
                                                ),
                                                self.explorer_visibility.show_hidden,
                                            )
                                            .on_click(cx.listener(
                                                |this, _, _, cx| {
                                                    let mut next = this.explorer_visibility;
                                                    next.show_hidden = !next.show_hidden;
                                                    this.update_explorer_visibility(next, cx);
                                                },
                                            )),
                                        )
                                    })
                                    .child(
                                        sidebar_icon_button(
                                            "explorer-collapse-all",
                                            UiIcon::CollapseAll,
                                            tr(self.settings_menu_locale, "Collapse All"),
                                            false,
                                        )
                                        .on_click(cx.listener(
                                            |this, _, _, cx| {
                                                if let Some(tree) = &mut this.tree {
                                                    if let Err(error) = tree.collapse_all() {
                                                        this.model.set_error_status(
                                                            tr(
                                                                this.settings_menu_locale,
                                                                "Collapse All failed: {error}",
                                                            )
                                                            .replace("{error}", &error.to_string()),
                                                        );
                                                    }
                                                }
                                                this.tree_mode = true;
                                                cx.notify();
                                            },
                                        )),
                                    )
                            })
                            .child(if context_width < 315.0 {
                                let owner = cx.entity().downgrade();
                                let ignored = self.explorer_visibility.show_ignored;
                                let hidden = self.explorer_visibility.show_hidden;
                                Button::new("explorer-visibility-options")
                                    .icon(IconName::Ellipsis)
                                    .tooltip(tr(self.settings_menu_locale, "Show/hide Explorer items"))
                                    .ghost()
                                    .dropdown_menu(move |menu, _, cx| {
                                        let locale = owner
                                            .upgrade()
                                            .map(|entity| entity.read(cx).settings_menu_locale)
                                            .unwrap_or_else(|| UiLocale::from_preference("system"));
                                        let ignored_owner = owner.clone();
                                        let mut menu = menu.item(
                                            PopupMenuItem::new(tr(
                                                locale,
                                                if ignored {
                                                    "Hide ignored files"
                                                } else {
                                                    "Show ignored files"
                                                },
                                            ))
                                            .on_click(move |_, _, cx| {
                                                let _ = ignored_owner.update(cx, |view, cx| {
                                                    let mut next = view.explorer_visibility;
                                                    next.show_ignored = !next.show_ignored;
                                                    view.update_explorer_visibility(next, cx);
                                                });
                                            }),
                                        );
                                        if cfg!(windows) {
                                            let hidden_owner = owner.clone();
                                            menu = menu.item(
                                                PopupMenuItem::new(tr(
                                                    locale,
                                                    if hidden {
                                                        "Hide hidden items"
                                                    } else {
                                                        "Show hidden items"
                                                    },
                                                ))
                                                .on_click(
                                                    move |_, _, cx| {
                                                        let _ = hidden_owner.update(cx, |view, cx| {
                                                            let mut next = view.explorer_visibility;
                                                            next.show_hidden = !next.show_hidden;
                                                            view.update_explorer_visibility(next, cx);
                                                        });
                                                    },
                                                ),
                                            );
                                        }
                                        let save_owner = owner.clone();
                                        menu = menu.item(PopupMenuItem::new(tr(locale, "Save all files")).on_click(
                                            move |_, _, cx| {
                                                let _ = save_owner.update(cx, |view, cx| view.save_all_editors(cx));
                                            },
                                        ));
                                        let collapse_owner = owner.clone();
                                        menu.item(PopupMenuItem::new(tr(locale, "Collapse All")).on_click(
                                            move |_, _, cx| {
                                                let _ = collapse_owner.update(cx, |view, cx| {
                                                    if let Some(tree) = &mut view.tree {
                                                        if let Err(error) = tree.collapse_all() {
                                                            view.model.set_error_status(
                                                                tr(
                                                                    view.settings_menu_locale,
                                                                    "Collapse All failed: {error}",
                                                                )
                                                                .replace("{error}", &error.to_string()),
                                                            );
                                                        }
                                                    }
                                                    view.tree_mode = true;
                                                    cx.notify();
                                                });
                                            },
                                        ))
                                    })
                                    .on_open_change(cx.listener(|view, open: &bool, _, cx| {
                                        view.native_popup_menu_open = *open;
                                        cx.notify();
                                    }))
                                    .into_any_element()
                            } else {
                                div().h(px(0.0)).into_any_element()
                            })
                            .child(
                                sidebar_icon_button(
                                    "explorer-refresh",
                                    UiIcon::Refresh,
                                    tr(self.settings_menu_locale, "Refresh"),
                                    false,
                                )
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.model.refresh_directory();
                                    if let Some(tree) = &mut this.tree {
                                        if let Err(error) = tree.refresh() {
                                            this.model.set_error_status(
                                                tr(this.settings_menu_locale, "Tree refresh failed: {error}")
                                                    .replace("{error}", &error.to_string()),
                                            );
                                        }
                                    }
                                    this.refresh_git(cx);
                                    cx.notify();
                                })),
                            ),
                    ),
            )
            .child(self.render_explorer_filter(explorer_filter_active, cx))
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .id("explorer-scroll")
                    .flex()
                    .flex_col()
                    .on_drop(cx.listener(|this, paths: &gpui::ExternalPaths, _, cx| {
                        this.import_explorer_drop(paths.paths().to_vec(), None, cx);
                    }))
                    .on_drop(cx.listener(|this, drag: &ExplorerDragBatch, _, cx| {
                        let root = this.model.root().to_path_buf();
                        this.drop_explorer_batch(drag, &root, cx);
                    }))
                    .on_mouse_down(
                        gpui::MouseButton::Left,
                        cx.listener(|this, _, _, cx| {
                            if this.explorer_context_menu.take().is_some() {
                                cx.notify();
                            }
                        }),
                    )
                    .when(explorer_filter_active && explorer_filter_empty, |view| {
                        view.child(div().px_3().py_3().text_xs().text_color(rgb(MUTED)).child(tr(
                            self.settings_menu_locale,
                            if index_loading {
                                "Indexing workspace files…"
                            } else {
                                "No matching files or folders"
                            },
                        )))
                    })
                    .child(self.render_explorer_list(
                        if explorer_filter_active {
                            ExplorerListRows::Filter(explorer_filter_results)
                        } else if tree_mode {
                            ExplorerListRows::Tree(tree_rows)
                        } else {
                            ExplorerListRows::Flat(entries)
                        },
                        ExplorerListContext {
                            root: workspace_root.clone(),
                            generation: explorer_drag_generation,
                            visible: explorer_visible_paths.clone(),
                            drag_paths: explorer_drag_selection.clone(),
                            selection: explorer_multi_selection.clone(),
                            badges: explorer_git_badges.clone(),
                            filter: explorer_filter_query.clone(),
                        },
                        cx,
                    ))
                    .when(!explorer_filter_active && tree_mode && tree_truncated, |view| {
                        view.child(div().text_color(rgb(MUTED)).child(
                            tr(self.settings_menu_locale, "Showing the first {count} items").replace(
                                "{count}",
                                &alera_gpui_desktop::workspace_tree::MAX_TREE_ROWS.to_string(),
                            ),
                        ))
                    })
                    .context_menu(Self::kit_explorer_context_menu(cx.entity().downgrade(), None)),
            )
            .into_any_element()
    }
}
