use super::*;

impl Workbench {
    pub(super) fn pin_current_project(&mut self, cx: &mut Context<Self>) {
        let Some(store) = &self.session_store else {
            self.model
                .set_status("Local project registry is unavailable");
            cx.notify();
            return;
        };
        match store
            .save_project(self.model.root())
            .and_then(|_| store.saved_projects())
        {
            Ok(projects) => {
                self.saved_projects = projects;
                self.model.set_status("Project added to saved projects");
                self.refresh_project_tree(cx);
            }
            Err(error) => self
                .model
                .set_status(format!("Cannot save project: {error}")),
        }
        cx.notify();
    }

    pub(super) fn unpin_project(&mut self, path: &std::path::Path, cx: &mut Context<Self>) {
        let Some(store) = &self.session_store else {
            return;
        };
        match store
            .unsave_project(path)
            .and_then(|_| store.saved_projects())
        {
            Ok(projects) => {
                self.saved_projects = projects;
                self.model
                    .set_status("Project removed from saved list (files kept)");
                self.refresh_project_tree(cx);
            }
            Err(error) => self
                .model
                .set_status(format!("Cannot unpin project: {error}")),
        }
        cx.notify();
    }

    pub(super) fn refresh_worktrees(&mut self, cx: &mut Context<Self>) {
        if self.worktree_loading || self.worktree_busy {
            return;
        }
        let root = self.model.root().to_path_buf();
        let generation = self.workspace_generation;
        self.worktree_loading = true;
        self.worktree_error = None;
        cx.spawn(async move |view, cx| {
            let result = cx
                .background_spawn(async move {
                    WorktreeManager::discover(&root).and_then(|manager| manager.list())
                })
                .await;
            view.update(cx, |view, cx| {
                if view.workspace_generation != generation {
                    return;
                }
                view.worktree_loading = false;
                match result {
                    Ok(entries) => {
                        view.worktrees = entries;
                        view.worktree_error = None;
                    }
                    Err(error) => {
                        view.worktrees.clear();
                        view.worktree_error = Some(error.to_string());
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    pub(super) fn toggle_worktree_creator(&mut self, cx: &mut Context<Self>) {
        if self.worktree_create_input.is_some() {
            self.worktree_create_input = None;
            self.worktree_create_root = None;
            self.worktree_create_from_existing = false;
        } else {
            self.begin_worktree_for_project(self.model.root().to_path_buf(), cx);
        }
        cx.notify();
    }

    pub(super) fn begin_worktree_for_project(&mut self, root: PathBuf, cx: &mut Context<Self>) {
        if self.worktree_busy || self.mcp_workspace_create_busy {
            return;
        }
        let project_root = self
            .project_tree_groups
            .iter()
            .find(|group| {
                group.root == root || group.worktrees.iter().any(|entry| entry.path == root)
            })
            .map(|group| group.root.clone())
            .unwrap_or(root);
        if WorktreeManager::discover(&project_root).is_err() {
            self.model
                .set_status("Only Git projects can create a Worktree");
            cx.notify();
            return;
        }
        self.load_source_branches(project_root.clone(), cx);
        self.worktree_create_root = Some(project_root);
        self.worktree_create_from_existing = false;
        self.worktree_error = None;
        self.worktree_create_input =
            Some(cx.new(|cx| QuickOpenInput::with_placeholder("feature/new-branch", cx)));
        self.show_project_management = true;
        cx.notify();
    }

    pub(super) fn create_worktree(&mut self, cx: &mut Context<Self>) {
        self.submit_worktree_creation(None, cx);
    }

    pub(super) fn create_worktree_in_window(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.submit_worktree_creation(Some(window.window_handle()), cx);
    }

    fn submit_worktree_creation(
        &mut self,
        dialog: Option<gpui::AnyWindowHandle>,
        cx: &mut Context<Self>,
    ) {
        if self.worktree_busy || self.mcp_workspace_create_busy {
            self.model
                .set_status("Finish other worktree operations first");
            cx.notify();
            return;
        }
        let Some(input) = &self.worktree_create_input else {
            return;
        };
        let branch = input.read(cx).query().trim().to_owned();
        let root = self
            .worktree_create_root
            .clone()
            .unwrap_or_else(|| self.model.root().to_path_buf());
        let use_existing = self.worktree_create_from_existing;
        let source = if use_existing {
            WorkspaceBranch::Existing
        } else {
            WorkspaceBranch::New {
                source: self.source_branches.chosen(cx),
            }
        };
        self.create_workspace_for_branch(root, branch, source, dialog, cx);
    }

    pub(super) fn switch_workspace(&mut self, root: PathBuf, cx: &mut Context<Self>) {
        self.switch_workspace_with_history(root, None, true, cx);
    }

    /// Existing-workspace MCP navigation must not create an initial PTY.
    /// Keep manual selection and new Workspace creation unchanged.
    pub(super) fn switch_workspace_without_terminal(
        &mut self,
        root: PathBuf,
        cx: &mut Context<Self>,
    ) {
        self.switch_workspace_with_history(root, None, false, cx);
    }

    pub(super) fn navigate_sidebar_history(&mut self, forward: bool, cx: &mut Context<Self>) {
        let history = if forward {
            &self.sidebar_forward
        } else {
            &self.sidebar_back
        };
        if let Some(root) = history.back().cloned() {
            self.switch_workspace_with_history(root, Some(forward), true, cx);
        }
    }

    fn switch_workspace_with_history(
        &mut self,
        root: PathBuf,
        forward: Option<bool>,
        initialize_empty_terminal: bool,
        cx: &mut Context<Self>,
    ) {
        let leaves = dunce::canonicalize(&root).is_ok_and(|path| path != self.model.root());
        if let Some(reason) = self.workspace_leave_refusal(leaves, cx) {
            self.model.set_info_status(reason);
            cx.notify();
            return;
        }
        let canonical = match dunce::canonicalize(&root) {
            Ok(root) => root,
            Err(error) => {
                self.model
                    .set_status(format!("Cannot open workspace {}: {error}", root.display()));
                cx.notify();
                return;
            }
        };
        if let Some(operation) = self.worktree_leaving(&canonical) {
            self.model.set_status(match operation {
                alera_gpui_desktop::worktree_progress::WorktreeOperation::Remove => {
                    "This Worktree is being removed"
                }
                alera_gpui_desktop::worktree_progress::WorktreeOperation::Sleep => {
                    "This Worktree is going to sleep"
                }
            });
            cx.notify();
            return;
        }
        self.forget_settled_failure(&canonical);
        if canonical == self.model.root() {
            self.uncover_workspace();
            self.initial_terminal_pending = initialize_empty_terminal;
            self.show_recent_workspaces = true;
            self.model.set_status("Workspace already open");
            cx.notify();
            return;
        }
        let unsaved_files = match self.keep_unsaved_editors(cx) {
            Ok(files) => files,
            Err(error) => {
                self.model.set_status(error);
                cx.notify();
                return;
            }
        };
        let keep_saved_preview = self.startup_preview_restore_pending;
        let result = if let Some(store) = &self.session_store {
            if keep_saved_preview {
                store.switch_workspace_keeping_saved_departing(&self.model, &canonical)
            } else {
                store.switch_workspace(&self.model, &canonical)
            }
        } else {
            WorkbenchModel::new(&canonical)
        };
        let next = match result {
            Ok(next) => next,
            Err(error) => {
                self.model
                    .set_status(format!("Workspace switch failed: {error}"));
                cx.notify();
                return;
            }
        };
        self.startup_preview_restore_pending = false;
        self.uncover_workspace();
        // Preserve only tab identities/display mode, never PTY output or
        // credentials. Other workspaces never inherit this local layout.
        self.save_mixed_pane_layout(cx);
        self.save_terminal_layout();
        self.remember_departing_tab_order();
        self.startup_editor_restore_pending = false;
        // Explicit workspace switches retire any queued or already-deferred
        // navigation into the old workspace. A navigation-triggered switch
        // requeues its exact verified target after the switch succeeds.
        self.agent_navigation.cancel();
        self.settle_terminal_creates_before_switch();
        let previous = self.model.root().to_path_buf();
        if !unsaved_files.is_empty() {
            let kept = self
                .unsaved_workspace_files
                .entry(previous.clone())
                .or_default();
            kept.retain(|path| !unsaved_files.contains(path));
            kept.extend(unsaved_files);
        }
        let from_no_project = self.no_project_open();
        let history = match forward {
            Some(true) => {
                self.sidebar_forward.pop_back();
                &mut self.sidebar_back
            }
            Some(false) => {
                self.sidebar_back.pop_back();
                &mut self.sidebar_forward
            }
            None => {
                self.sidebar_forward.clear();
                &mut self.sidebar_back
            }
        };
        if !from_no_project {
            history.push_back(previous);
        }
        if history.len() > 128 {
            history.pop_front();
        }
        // Take the destination first so admitting the departing snapshot
        // cannot evict the workspace we are about to display.
        use alera_gpui_desktop::workspace_warm_cache::{WarmExplorerState, WorkspaceCacheIdentity};
        let now = Instant::now();
        let next_identity = WorkspaceCacheIdentity::capture(next.root());
        let warm = self.explorer_warm_cache.take(
            next_identity.as_ref(),
            next.branch(),
            self.explorer_visibility,
            now,
        );
        if let Some(tree) = self.tree.take() {
            let branch = self
                .git_snapshot
                .as_ref()
                .filter(|snapshot| snapshot.repository_root == self.model.root())
                .map_or(self.model.branch(), |snapshot| snapshot.branch.as_str());
            self.explorer_warm_cache.remember(
                self.explorer_cache_identity.as_ref(),
                branch,
                WarmExplorerState {
                    tree: tree.into_warm_snapshot(),
                    index: self.file_index.take(),
                },
                now,
            );
        }
        self.explorer_cache_identity = next_identity;
        let (warm_tree, warm_index) = match warm {
            Some(state) => (Some(state.tree), state.index),
            None => (None, None),
        };
        let restored_warm_tree = warm_tree.is_some();
        self.model = next;
        self.refresh_review_browser_url();
        self.center_view = CenterView::Terminal;
        self.set_mcp_git_history_tab_open(false);
        self.git_history_sidebar_open = false;
        self.git_history_open = false;
        self.git_graph_center_open = false;
        self.git_compare_tabs.reset();
        self.working_diffs.reset();
        self.active_working_diff = None;
        self.markdown_previews.active = None;
        self.git_compare_viewports.clear();
        self.git_compare_page_restore.clear();
        for find in self.git_compare_find.values() {
            find.retire();
        }
        self.git_compare_find.clear();
        self.git_branch_range_tabs.clear();
        self.preview_editors.clear();
        self.git_branch_range_draft = None;
        // Keep a currently mounted picker dismissible during generation
        // changes. Its captured workspace/snapshot predicate rejects all
        // actions, and its close handler retires the exact instance.
        self.active_git_compare_tab = None;
        self.active_branch_range_tab = None;
        self.active_working_diff = None;
        self.markdown_previews.active = None;
        self.pinned_conflict_tabs.reset();
        self.markdown_previews.reset();
        self.active_pinned_conflict = None;
        self.git_branch_picker_mode = None;
        if let Some(viewport) = self.git_status_branch_picker_viewport.take() {
            viewport.close();
        }
        self.git_branch_picker_input
            .update(cx, |input, cx| input.clear(cx));
        self.mixed_tabs
            .reset(self.workspace_generation.wrapping_add(1));
        self.mixed_panes.reset();
        self.mixed_tab_context = None;
        self.tree = match warm_tree {
            Some(snapshot) => Some(snapshot.restore(self.session_store.as_ref())),
            None => WorkspaceTree::new_with_persisted_expansion(
                &canonical,
                self.explorer_visibility,
                self.session_store.as_ref(),
            )
            .ok(),
        };
        self.explorer_watch_loading = false;
        self.explorer_watch_pending = restored_warm_tree;
        self.explorer_multi_selection = ExplorerMultiSelection::new(&canonical);
        // Never inherit a remote worktree's vertical list position.
        self.explorer_scroll
            .scroll_to_item_strict(0, gpui::ScrollStrategy::Top);
        self.explorer_preview_active = false;
        self.explorer_filter_input
            .update(cx, |input, cx| input.clear(cx));
        self.explorer_selection = None;
        self.explorer_context_menu = None;
        self.explorer_clipboard = None;
        self.explorer_drop_request = self.explorer_drop_request.wrapping_add(1);
        self.explorer_drop_busy = false;
        self.cancel_explorer_action(cx);
        self.editor = None;
        self.secondary_editor = None;
        self.editor_transfer_in_progress = false;
        self.editor_file_layout_snapshot.clear();
        self.editor_active_layout_snapshot = None;
        self.restore_scratch_tabs(cx);
        self.load_mixed_pane_layout(cx);
        let unopened_files = self.reopen_unsaved_files(cx);
        self.restore_file_tabs_from_pane_layout(cx);
        if unopened_files > 0 {
            self.model.set_error_status(
                tr(
                    self.settings_menu_locale,
                    "Could not reopen {count} unsaved files. Their recovery drafts were kept.",
                )
                .replace("{count}", &unopened_files.to_string()),
            );
        }
        self.quick_open = None;
        self.quick_open_index.invalidate();
        self.file_index = warm_index;
        self.file_index_loading = false;
        self.file_index_dirty = self.file_index.is_some();
        self.file_index_request = self.file_index_request.wrapping_add(1);
        self.cancel_content_search_worker();
        self.content_search_subscriptions.clear();
        self.content_query =
            Some(cx.new(|cx| QuickOpenInput::with_placeholder("Search in files…", cx)));
        self.content_include_input =
            cx.new(|cx| QuickOpenInput::with_placeholder("Files to include", cx));
        self.content_exclude_input =
            cx.new(|cx| QuickOpenInput::with_placeholder("Files to exclude", cx));
        self.content_details_visible = false;
        self.content_include_ignored = false;
        self.install_content_search_observers(cx);
        self.workspace_replace = None;
        self.workspace_replace_ticket = self.workspace_replace_ticket.wrapping_add(1);
        self.content_search_scope = WorktreeContentScope::Current;
        self.content_search_options = ContentSearchOptions::classic();
        self.content_worktrees_searched = 0;
        self.content_worktrees_skipped = 0;
        self.content_loading = false;
        self.content_watch_pending = false;
        self.clear_content_search_matches();
        self.content_error = None;
        self.content_truncated = false;
        self.content_searched_query.clear();
        self.content_request = self.content_request.wrapping_add(1);
        self.semantic_navigation.reset();
        self.references_request = self.references_request.wrapping_add(1);
        self.references_symbol = None;
        self.clear_reference_search_matches();
        self.references_loading = false;
        self.references_error = None;
        self.references_truncated = false;
        self.git_snapshot = None;
        self.git_line_stats.clear();
        self.git_line_stats_request = self.git_line_stats_request.wrapping_add(1);
        self.git_open_resolver_pending = false;
        self.git_force_delete_pending = None;
        self.git_repository = native_git_repository_ui::GitRepositorySelection::new(&canonical);
        self.git_local_branches.clear();
        self.git_graph_selected_commit = None;
        self.git_graph_range_anchor = None;
        self.git_original_tabs.reset();
        self.git_original_active = false;
        self.git_original_request = self.git_original_request.wrapping_add(1);
        self.git_selected_changes.clear();
        self.git_selected_folders.clear();
        self.git_selection_anchor = None;
        self.git_sidebar_options.collapsed_sections.clear();
        self.git_sidebar_options.collapsed_folders.clear();
        self.git_sidebar_scroll
            .scroll_to_item_strict(0, gpui::ScrollStrategy::Top);
        self.git_loading = false;
        self.git_refresh_gate.reset();
        self.git_metadata_queue.reset();
        self.git_metadata_error = None;
        self.git_history = None;
        self.git_sidebar_history.clear();
        self.git_ref_lookup.get_mut().take();
        self.git_graph_render_cache = None;
        self.git_graph_rail_navigation = Default::default();
        self.git_sidebar_commit_inspector.close();
        self.git_history_loading = false;
        self.git_history_background_loading = false;
        self.git_history_watch_pending = false;
        self.git_history_error = None;
        self.git_history_options = GitHistoryOptions::default();
        if let Some(store) = &self.session_store {
            match store.load_git_favorites(&canonical) {
                Ok(favorites) => self.git_history_options.favorites = favorites,
                Err(error) => {
                    self.git_history_error =
                        Some(format!("Native Git favorites cannot be loaded: {error}"))
                }
            }
        }
        self.git_favorites_busy = false;
        self.git_favorites_scope = None;
        self.git_favorites_last_directory = None;
        self.git_favorites_request = self.git_favorites_request.wrapping_add(1);
        self.git_favorites_last_refresh = Instant::now()
            .checked_sub(Duration::from_secs(20))
            .unwrap_or_else(Instant::now);
        self.git_history_request = self.git_history_request.wrapping_add(1);
        self.git_history_cancel.store(true, Ordering::Release);
        self.git_action_request = self.git_action_request.wrapping_add(1);
        self.git_action_status.clear();
        self.git_filter_input
            .update(cx, |input, cx| input.clear(cx));
        self.git_graph_search_input
            .update(cx, |input, cx| input.clear(cx));
        self.git_commit_input
            .update(cx, |input, cx| input.clear(cx));
        self.git_commit_draft_request = self.git_commit_draft_request.wrapping_add(1);
        self.git_commit_draft_loading = false;
        self.git_ai_prompt_request = self.git_ai_prompt_request.wrapping_add(1);
        self.git_ai_prompt_preview = None;
        self.git_ai_prompt_loading = false;
        self.git_ai_auto_generate_after_preview = false;
        self.cancel_ai_commit_generation();
        self.git_branch_input
            .update(cx, |input, cx| input.clear(cx));
        self.git_diff = None;
        self.git_branch_comparison = None;
        self.git_graph_compare_center = false;
        self.git_graph_compare_all = false;
        self.git_graph_compare_selected = None;
        self.reset_center_branch_patch();
        self.git_branch_compare_loading = false;
        self.git_diff_loading = false;
        self.advance_git_diff_request();
        self.center_git_conflict_request = self.center_git_conflict_request.wrapping_add(1);
        self.center_git_conflict = None;
        // Agent profiles are Host-owned, but selection and an in-flight
        // launch response must never attach to a different GPUI workspace.
        self.agent_profiles_request = self.agent_profiles_request.wrapping_add(1);
        self.agent_profiles_loading = false;
        self.agent_launch_request = self.agent_launch_request.wrapping_add(1);
        self.agent_launch_busy = false;
        self.agent_pending_tab = None;
        self.agent_launch_pane = None;
        self.agent_prompt_input
            .update(cx, |input, cx| input.clear(cx));
        self.agent_status = "Select an Agent Profile and enter a task".into();
        self.mcp_host_workspaces.clear();
        self.mcp_host_workspaces_loading = false;
        self.mcp_host_workspaces_request = self.mcp_host_workspaces_request.wrapping_add(1);
        self.execution_plans.close();
        self.workspace_generation = self.workspace_generation.wrapping_add(1);
        // Editors restored above were observed under the retired generation.
        for editor in self.all_editor_owners() {
            self.observe_native_editor(&editor, cx);
        }
        self.git_reading_reopen.clear();
        self.project_settings_request = self.project_settings_request.wrapping_add(1);
        self.project_settings_mutation_request =
            self.project_settings_mutation_request.wrapping_add(1);
        self.project_settings_project_id = None;
        self.project_settings_config = None;
        self.project_settings_selected_project_id = None;

        self.project_settings_source = None;
        self.project_settings_repo_error = false;

        self.project_settings_editing = false;
        self.project_settings_loading = false;
        self.project_settings_save_busy = false;
        self.project_settings_save_status.clear();
        self.project_settings_error = None;
        self.project_settings_draft_provider = None;
        self.project_settings_copy_inputs.clear();
        self.project_settings_setup_inputs.clear();
        self.project_settings_prompt_input
            .update(cx, |input, cx| input.clear(cx));
        self.project_settings_dispatch_input
            .update(cx, |input, cx| input.clear(cx));
        self.host_pin_snapshots.clear();
        self.host_pins_loading = false;
        self.host_pins_busy = false;
        self.host_pins_request = self.host_pins_request.wrapping_add(1);
        self.host_pins_error = None;
        // Keep the global project tree visible during the asynchronous
        // refresh instead of removing every Worktree row on each click.
        // Repository-scoped Git rows only survive a same-repo switch.
        reconcile_sidebar_on_workspace_switch(
            &mut self.project_tree_groups,
            &mut self.worktrees,
            &canonical,
        );
        self.project_tree_loading = false;
        self.project_tree_request = self.project_tree_request.wrapping_add(1);
        self.worktree_error = None;
        self.worktree_loading = false;
        self.worktree_busy = false;
        self.worktree_create_input = None;
        // Terminal preview tabs are local UI state, never PTY owners. Drop
        // them on workspace changes to prevent cross-project output leakage.
        // Existing Host sessions remain alive and under Host ownership.
        self.cancel_local_dictation(cx);
        self.terminal_tool = None;
        self.terminal_composer_tool = None;
        self.composer_drafts.clear();
        self.terminals = TerminalDock::for_workspace_with_backend(
            self.workspace_generation,
            self.terminal_engine_ui.startup_policy(),
        );
        self.initial_terminal_pending = initialize_empty_terminal;
        self.terminals
            .set_scrollback_lines(self.native_settings.terminal_scrollback_lines as usize);
        self.terminal_auto_resize.clear();
        self.terminal_viewport_observations.borrow_mut().clear();
        self.terminal_line_selection = None;
        self.terminal_panes.reset();
        self.terminal_create_flow.cancel();
        self.terminal_create_pane = None;
        self.terminal_restore_loading = false;
        self.restore_host_create_journal();
        self.load_terminal_layout();
        self.terminal_key_queue.clear();
        self.terminal_key_queue_target = None;
        self.terminal_key_sending = false;
        self.clear_terminal_text_inputs(cx);
        self.terminal_poll = TerminalPollGate::default();
        self.terminal_poll_cadence = TerminalPollCadence::default();
        self.terminal_stream = None;
        self.terminal_stream_retry.recovered(Instant::now());
        self.terminal_stream_view_snapshot.clear();
        self.terminal_list_loading = false;
        self.terminal_read_loading = None;
        self.terminal_split_read_loading = false;
        self.terminal_tick = 0;
        self.show_recent_workspaces = true;
        if let Some(store) = &self.session_store {
            match store.recent_workspaces() {
                Ok(recent) => self.recent_workspaces = recent,
                Err(error) => self
                    .model
                    .set_status(format!("Recent workspace list: {error}")),
            }
        } else {
            self.recent_workspaces = vec![canonical];
        }
        self.refresh_terminals(cx);
        self.refresh_agent_profiles(cx);
        self.refresh_mcp_host_workspaces(cx);
        self.refresh_project_tree(cx);
        self.refresh_worktrees(cx);
        self.restore_git_repository(cx);
        self.start_git_watch(cx);
        // Retained rows/index can be painted before the background workers
        // reconcile changes that happened while the workspace was inactive.
        if self.explorer_watch_pending {
            self.refresh_watched_explorer(cx);
        }
        if self.file_index_dirty {
            self.ensure_file_index(cx);
        }
        self.refresh_git(cx);
        self.refresh_shared_git_favorites(cx);
        cx.notify();
    }

    pub(super) fn pick_workspace(&mut self, cx: &mut Context<Self>) {
        let locale = self.settings_menu_locale;
        if self.picking_workspace {
            return;
        }
        self.picking_workspace = true;
        let generation = self.workspace_generation;
        let selection = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some(tr(locale, "Open Alera workspace").into()),
        });
        cx.spawn(async move |view, cx| {
            let result = selection.await;
            view.update(cx, |view, cx| {
                view.picking_workspace = false;
                if view.workspace_generation != generation {
                    view.model.set_info_status(tr(
                        view.settings_menu_locale,
                        "Project picker context changed; try again",
                    ));
                    cx.notify();
                    return;
                }
                match result {
                    Ok(Ok(Some(paths))) => {
                        if let Some(path) = paths.into_iter().next() {
                            view.switch_workspace(path, cx);
                        }
                    }
                    Ok(Ok(None)) => {}
                    Ok(Err(error)) => view
                        .model
                        .set_status(format!("Workspace picker failed: {error}")),
                    Err(error) => view
                        .model
                        .set_status(format!("Workspace picker canceled: {error}")),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }
}
