use super::*;

/// What the state of a window begins with.
pub(super) struct WorkbenchStart {
    /// Restores and starts nothing, as for tests and for a look at another worktree.
    pub(super) quiet: bool,
    pub(super) model: WorkbenchModel,
    pub(super) session_store: Option<PreviewSessionStore>,
    pub(super) runtime_bridge: Option<RuntimeCliBridge>,
    pub(super) recent_workspaces: Vec<PathBuf>,
    pub(super) saved_projects: Vec<PathBuf>,
    pub(super) native_settings_store: Option<NativeSettingsStore>,
    pub(super) native_settings: NativeSettings,
    pub(super) native_settings_error: Option<String>,
    pub(super) initial_review_url: Option<String>,
    pub(super) initial_visibility: ExplorerVisibilityOptions,
    pub(super) initial_native_scrollback_lines: usize,
    pub(super) terminal_engine_ui: native_terminal_engine_ui::TerminalEngineUi,
    pub(super) initial_terminal_backend:
        alera_gpui_desktop::ghostty_backend_policy::GhosttyBackendPolicy,
    pub(super) open_initial_terminal: bool,
    pub(super) startup_started: Instant,
}

pub(super) fn workbench_state(
    start: WorkbenchStart,
    window: &mut Window,
    cx: &mut Context<Workbench>,
) -> Workbench {
    let WorkbenchStart {
        quiet,
        model,
        session_store,
        runtime_bridge,
        recent_workspaces,
        saved_projects,
        native_settings_store,
        native_settings,
        native_settings_error,
        initial_review_url,
        initial_visibility,
        initial_native_scrollback_lines,
        terminal_engine_ui,
        initial_terminal_backend,
        open_initial_terminal,
        startup_started,
    } = start;
    let terminal_input = cx.new(QuickOpenInput::terminal);
    let secondary_terminal_input = cx.new(QuickOpenInput::terminal);
    let global_agent_inspector_input = cx.new(QuickOpenInput::terminal);
    cx.observe_in(
        &global_agent_inspector_input,
        window,
        |view: &mut Workbench, input, window, cx| {
            let focused = input.read(cx).focus_handle(cx).is_focused(window);
            let committed = input.update(cx, |input, _| input.take_terminal_committed());
            if focused && view.global_agent_inspector.is_some() {
                for text in committed {
                    view.enqueue_global_agent_inspector_key(text, cx);
                }
            }
        },
    )
    .detach();
    cx.observe_in(
        &terminal_input,
        window,
        |view: &mut Workbench, input, window, cx| {
            // GPUI TextInput delivers ASCII and finalized IME
            // characters here. Composing text never enters a
            // Host until its native input has committed while
            // still owning the actual window keyboard focus.
            let has_os_focus =
                window.is_window_active() && input.read(cx).focus_handle(cx).is_focused(window);
            let committed = input.update(cx, |input, _| input.take_terminal_committed());
            for text in committed {
                view.enqueue_terminal_ime_text_for_pane(PaneSlot::Primary, has_os_focus, text, cx);
            }
        },
    )
    .detach();
    cx.observe_in(
        &secondary_terminal_input,
        window,
        |view: &mut Workbench, input, window, cx| {
            let has_os_focus =
                window.is_window_active() && input.read(cx).focus_handle(cx).is_focused(window);
            let committed = input.update(cx, |input, _| input.take_terminal_committed());
            for text in committed {
                view.enqueue_terminal_ime_text_for_pane(
                    PaneSlot::Secondary,
                    has_os_focus,
                    text,
                    cx,
                );
            }
        },
    )
    .detach();
    // React to each Git filter keystroke, as Explorer does:
    // otherwise the source-control file list never repaints.
    let git_filter_input = cx.new(|cx| QuickOpenInput::with_placeholder("Filter files...", cx));
    cx.observe(&git_filter_input, |view: &mut Workbench, input, cx| {
        let query = input.read(cx).query().to_owned();
        // Focus and caret changes are not filter changes.
        // Keep selection and viewport stable until the logical set changes.
        if query != view.git_sidebar_scroll_filter {
            view.git_sidebar_scroll_filter = query;
            view.clear_git_change_selection();
            view.git_sidebar_scroll
                .scroll_to_item_strict(0, gpui::ScrollStrategy::Top);
        }
        cx.notify();
    })
    .detach();
    let explorer_filter_input = cx.new(|cx| QuickOpenInput::with_placeholder("Filter files…", cx));
    cx.observe(&explorer_filter_input, |view: &mut Workbench, _, cx| {
        // The visual result set has changed; never let hidden
        // stale selections enter a later batch mutation.
        view.explorer_multi_selection.clear();
        view.explorer_selection = None;
        if !view
            .explorer_filter_input
            .read(cx)
            .query()
            .trim()
            .is_empty()
        {
            view.ensure_file_index(cx);
        }
        cx.notify();
    })
    .detach();
    let git_graph_search_input =
        cx.new(|cx| QuickOpenInput::with_placeholder("Search Commits", cx));
    cx.observe(
        &git_graph_search_input,
        |view: &mut Workbench, input, cx| {
            let filter = input.read(cx).query().to_owned();
            view.cancel_obsolete_git_graph_filter(&filter);
            if view
                .git_graph_range_anchor
                .as_ref()
                .is_some_and(|anchor| anchor.filter != filter)
            {
                view.git_graph_range_anchor = None;
            }
            cx.notify();
        },
    )
    .detach();
    let git_branch_picker_input =
        cx.new(|cx| QuickOpenInput::with_placeholder("Search Branches...", cx));
    cx.observe(&git_branch_picker_input, |_: &mut Workbench, _, cx| {
        cx.notify()
    })
    .detach();
    let sidebar_search_input =
        cx.new(|cx| QuickOpenInput::with_placeholder("Search workspaces", cx));
    cx.observe(&sidebar_search_input, |view: &mut Workbench, input, cx| {
        let query = input.read(cx).query().trim().to_owned();
        if query != view.sidebar_tree_scroll_query {
            view.sidebar_tree_scroll_query = query;
            view.sidebar_tree_scroll
                .set_offset(gpui::point(px(0.), px(0.)));
        }
        cx.notify();
    })
    .detach();
    let global_agent_search_input =
        cx.new(|cx| QuickOpenInput::with_placeholder("Search Agents", cx));
    cx.observe(&global_agent_search_input, |_, _, cx| cx.notify())
        .detach();
    let global_agent_create_filter_input =
        cx.new(|cx| QuickOpenInput::with_placeholder("Filter choices", cx));
    cx.observe(&global_agent_create_filter_input, |_, _, cx| cx.notify())
        .detach();
    let settings_menu_search = cx.new(|cx| QuickOpenInput::with_placeholder("Search settings", cx));
    cx.observe(&settings_menu_search, |view: &mut Workbench, _, cx| {
        let query = view.settings_menu_search.read(cx).query().to_owned();
        // Updating the localized placeholder notifies observers too.
        // Only an actual query edit may reposition the settings list.
        if view.settings_menu_last_query == query {
            cx.notify();
            return;
        }
        let previous = std::mem::replace(&mut view.settings_menu_last_query, query.clone());
        view.open_searched_folds(&previous, &query);
        let visible = alera_gpui_desktop::settings_menu_catalog::matching_sections_localized(
            &query,
            view.settings_menu_locale,
        );
        let selected = view
            .settings_section
            .as_deref()
            .and_then(alera_gpui_desktop::settings_menu_catalog::section)
            .filter(|entry| visible.iter().any(|item| item.id == entry.id))
            .or_else(|| visible.first().copied());
        let shown = view.settings_section.as_deref();
        if let Some(next) = selected
            .map(|entry| entry.id)
            .filter(|id| shown.is_some_and(|shown| shown != *id))
        {
            // The search moved to another page: load its data too.
            let _ = view.show_native_settings_section(next, cx);
        }
        let target = selected
            .and_then(|entry| {
                alera_gpui_desktop::settings_menu_catalog::first_matching_group_index_localized(
                    entry,
                    &query,
                    view.settings_menu_locale,
                )
            })
            .unwrap_or(0);
        let page = selected.map_or("", |entry| entry.id);
        let target = view.catalog_group_position(page, target);
        view.settings_catalog_scroll.scroll_to_item(target);
        cx.notify();
    })
    .detach();
    let settings_shortcut_search =
        cx.new(|cx| QuickOpenInput::with_placeholder("Search shortcut or key…", cx));
    cx.observe(&settings_shortcut_search, |_, _, cx| cx.notify())
        .detach();
    let settings_exclusion_input =
        cx.new(|cx| QuickOpenInput::with_placeholder("Add directory name (e.g. generated)", cx));
    cx.observe(&settings_exclusion_input, |_, _, cx| cx.notify())
        .detach();
    let settings_font_family_input =
        cx.new(|cx| QuickOpenInput::with_placeholder("Font family name…", cx));
    cx.observe(&settings_font_family_input, |_, _, cx| cx.notify())
        .detach();
    let settings_dictation_language_input =
        cx.new(|cx| QuickOpenInput::with_placeholder("en-US · blank = automatic", cx));
    cx.observe(&settings_dictation_language_input, |_, _, cx| cx.notify())
        .detach();
    // GPUI only repaints an observed child by default. The
    // Classic primary action label depends on message text:
    // refresh the parent whenever the commit input changes.
    let git_commit_input = cx.new(|cx| QuickOpenInput::git_commit_message(cx));
    cx.observe(&git_commit_input, |_: &mut Workbench, _, cx| cx.notify())
        .detach();
    let native_web_preview = std::rc::Rc::new(std::cell::RefCell::new(
        native_web_preview_ui::NativeWebPreview::new(
            session_store
                .as_ref()
                .map(|store| store.state_dir().join("web-preview")),
        ),
    ));
    let web_preview_address_inputs = [
        cx.new(|cx| QuickOpenInput::with_placeholder("HTTP or HTTPS address", cx)),
        cx.new(|cx| QuickOpenInput::with_placeholder("HTTP or HTTPS address", cx)),
    ];
    let mut workbench = Workbench {
        management_panel: None,
        management_window: Default::default(),
        bot_tabs: Default::default(),
        chat_files: Default::default(),
        read_only_view: false,
        shown_places: Default::default(),
        tree: WorkspaceTree::new_with_persisted_expansion(
            model.root(),
            initial_visibility,
            session_store.as_ref(),
        )
        .ok(),
        explorer_warm_cache: Default::default(),
        explorer_cache_identity:
            alera_gpui_desktop::workspace_warm_cache::WorkspaceCacheIdentity::capture(model.root()),
        explorer_watch_loading: false,
        explorer_watch_pending: false,
        tree_mode: true,
        explorer_visibility: initial_visibility,
        explorer_selection: None,
        explorer_multi_selection: ExplorerMultiSelection::new(model.root()),
        explorer_preview_active: false,
        #[cfg(windows)]
        native_document_preview: Default::default(),
        native_web_preview,
        web_preview_records: Vec::new(),
        web_preview_records_root: None,
        web_preview_detached_page: None,
        web_preview_workspace_id: None,
        web_preview_workspace_root: None,
        web_preview_failed_root: None,
        web_preview_host_events_started: false,
        web_preview_navigation_started: false,
        web_preview_mutation_request: 0,
        web_preview_loading: false,
        web_preview_error: None,
        web_preview_request: 0,
        web_preview_address_inputs,
        web_preview_address_identity: [None, None],
        web_preview_address_last_location: [None, None],
        web_preview_prompt_open: false,
        web_preview_prompt_pane: PaneSlot::Primary,
        explorer_keyboard_focus: cx.focus_handle(),
        explorer_scroll: UniformListScrollHandle::new(),
        explorer_filter_scroll: UniformListScrollHandle::new(),
        explorer_clipboard: None,
        explorer_drop_busy: false,
        explorer_drop_request: 0,
        explorer_action: None,
        explorer_action_input: None,
        explorer_action_modal_focus: cx.focus_handle(),
        git_repository: native_git_repository_ui::GitRepositorySelection::new(model.root()),
        model,
        center_view: CenterView::Terminal,
        right_sidebar_view: if native_settings.sidebar_layout.context_is_agent_context {
            RightSidebarView::AgentContext
        } else if native_settings.sidebar_layout.context_is_pull_requests {
            RightSidebarView::PullRequests
        } else if native_settings.sidebar_layout.context_is_references {
            RightSidebarView::References
        } else if native_settings.sidebar_layout.context_is_search {
            RightSidebarView::Search
        } else if native_settings.sidebar_layout.context_is_git {
            RightSidebarView::Git
        } else {
            RightSidebarView::Explorer
        },
        projects_sidebar_collapsed: native_settings.sidebar_layout.projects_collapsed,
        projects_sidebar_width: native_settings.sidebar_layout.projects_width,
        right_sidebar_visible: native_settings.sidebar_layout.context_visible,
        right_sidebar_width: native_settings.sidebar_layout.context_width,
        sidebar_resize_drag: None,
        sidebar_save_busy: false,
        explorer_context_menu: None,
        show_project_management: false,
        host_tab_closing: HashSet::new(),
        host_tab_close_review_pending: false,
        editor: None,
        secondary_editor: None,
        detached_editor_window: None,
        detached_editor_ticket: 0,
        detached_web_preview_window: None,
        detached_web_preview_ticket: 0,
        editor_transfer_in_progress: false,
        editor_file_layout_snapshot: Vec::new(),
        editor_active_layout_snapshot: None,
        session_store: session_store.clone(),
        recent_workspaces,
        saved_projects,
        project_tree_groups: Vec::new(),
        runtime_catalog: None,
        sidebar_order_prefs: None,
        sidebar_order_busy: false,
        sidebar_sort_error: None,
        sidebar_reorder_hold: Arc::new(Mutex::new(SidebarReorderHoldGate::default())),
        sidebar_tree_scroll: gpui_kit::base::VirtualListScrollHandle::new(),
        sidebar_tree_scroll_query: String::new(),
        runtime_catalog_error: None,
        project_settings_project_id: None,
        project_settings_selected_project_id: None,
        project_settings_loading: false,
        project_settings_error: None,
        project_settings_request: 0,
        project_settings_config: None,
        project_settings_source: None,
        project_settings_repo_error: false,
        project_settings_editing: false,
        project_settings_draft_provider: None,
        project_settings_prompt_input: cx.new(|cx| QuickOpenInput::profile_multiline(cx)),
        project_settings_dispatch_input: cx.new(|cx| QuickOpenInput::profile_multiline(cx)),
        project_settings_copy_inputs: Vec::new(),
        project_settings_setup_inputs: Vec::new(),
        project_settings_save_busy: false,
        project_settings_save_status: String::new(),
        project_settings_mutation_request: 0,
        sidebar_pending_action: None,
        sidebar_rename_target: None,
        sidebar_rename_input: None,
        sidebar_selected_parent: None,
        sidebar_project_remove_pending: None,
        sidebar_create_target: None,
        sidebar_create_input: None,
        sidebar_options_modal_focus: cx.focus_handle(),
        sidebar_options_modal_open: false,
        project_tree_loading: false,
        project_tree_request: 0,
        collapsed_project_roots: HashSet::new(),
        collapsed_worktree_paths: HashSet::new(),
        expanded_sidebar_folds: HashSet::new(),
        sidebar_view_options: native_sidebar_view_options::SidebarViewOptions::new(
            native_settings.sidebar_layout.agents_as_list,
        ),
        sidebar_back: VecDeque::new(),
        sidebar_forward: VecDeque::new(),
        show_recent_workspaces: false,
        sidebar_search_input,
        worktrees: Vec::new(),
        worktree_error: None,
        worktree_loading: false,
        worktree_busy: false,
        worktree_progress: HashMap::new(),
        worktree_create_input: None,
        worktree_create_root: None,
        worktree_create_from_existing: false,
        source_branches: Default::default(),
        picking_workspace: false,
        external_workspace_launch_busy: false,
        quick_open: None,
        command_palette: None,
        command_palette_ticket: 0,
        quick_open_selected_index: 0,
        quick_open_selection_query: String::new(),
        quick_open_results_scroll: UniformListScrollHandle::new(),
        quick_open_include_ignored: native_settings.sidebar_layout.quick_open_include_ignored,
        quick_open_index: Default::default(),
        quick_open_path: Default::default(),
        explorer_filter_input,
        file_index: None,
        file_index_loading: false,
        file_index_dirty: false,
        file_index_request: 0,
        content_query: Some(cx.new(|cx| QuickOpenInput::with_placeholder("Search in files…", cx))),
        content_include_input: cx
            .new(|cx| QuickOpenInput::with_placeholder("Files to include", cx)),
        content_exclude_input: cx
            .new(|cx| QuickOpenInput::with_placeholder("Files to exclude", cx)),
        content_search_subscriptions: Vec::new(),
        content_input_snapshot: Default::default(),
        content_search_cancel: None,
        content_details_visible: false,
        content_include_ignored: false,
        workspace_replace: None,
        workspace_replace_ticket: 0,
        content_search_scope: WorktreeContentScope::Current,
        content_search_options: ContentSearchOptions::classic(),
        content_collapsed_files: std::collections::HashSet::new(),
        content_collapsed_dirs: std::collections::HashSet::new(),
        content_view_as_tree: false,
        content_worktrees_searched: 0,
        content_worktrees_skipped: 0,
        content_loading: false,
        content_watch_pending: false,
        open_file_refresh: Default::default(),
        content_matches: Arc::default(),
        content_results_scroll: UniformListScrollHandle::new(),
        content_truncated: false,
        content_error: None,
        content_searched_query: String::new(),
        content_request: 0,
        references_symbol: None,
        references_matches: Arc::default(),
        references_results_scroll: gpui_kit::base::VirtualListScrollHandle::new(),
        references_loading: false,
        references_error: None,
        references_truncated: false,
        references_request: 0,
        semantic_navigation: native_semantic_navigation_ui::SemanticNavigationUi::new(cx),
        external_editor_ui: native_external_editor_ui::ExternalEditorUi::new(cx),
        powershell_ui: native_powershell_ui::PowerShellUi::new(cx),
        review_browser_url: initial_review_url,
        review_browser_error: None,
        git_snapshot: None,
        git_local_branches: Vec::new(),
        git_graph_selected_commit: None,
        git_graph_range_anchor: None,
        git_original_tabs: GitOriginalTabs::default(),
        git_original_active: false,
        git_original_request: 0,
        git_selected_changes: HashSet::new(),
        git_selected_folders: HashSet::new(),
        git_keyboard_focus: cx.focus_handle(),
        git_selection_anchor: None,
        git_sidebar_options: GitSidebarOptions::default(),
        git_sidebar_scroll: UniformListScrollHandle::new(),
        git_sidebar_scroll_filter: String::new(),

        git_history: None,
        git_graph_render_cache: None,
        git_center_graph_scroll: UniformListScrollHandle::new(),
        git_graph_rail_navigation: Default::default(),
        git_sidebar_history: Default::default(),
        git_sidebar_commit_inspector: Default::default(),
        git_center_graph_filter: String::new(),
        git_history_open: false,
        git_graph_focus_pending: false,
        git_graph_search_open: false,
        git_history_sidebar_open: false,
        git_history_tab_open: false,
        mcp_git_history_instance: Default::default(),
        git_graph_center_open: false,
        git_history_options: GitHistoryOptions {
            ..Default::default()
        },
        git_favorites_busy: false,
        git_favorites_scope: None,
        git_favorites_last_directory: None,
        git_favorites_request: 0,
        git_favorites_last_refresh: Instant::now()
            .checked_sub(Duration::from_secs(20))
            .unwrap_or_else(Instant::now),
        git_history_loading: false,
        git_history_background_loading: false,
        git_history_watch_pending: false,
        git_history_error: None,
        git_history_request: 0,
        git_history_cancel: Arc::new(AtomicBool::new(false)),
        git_merge_message_prefilled: false,
        git_line_stats: Default::default(),
        git_line_stats_request: 0,
        git_action_progress: None,
        git_open_resolver_pending: false,
        git_force_delete_pending: None,
        git_context_item: None,
        git_clicked_diff: None,
        tab_strips: Default::default(),
        git_filter_input,
        git_graph_search_input,
        git_branch_picker_input,
        git_branch_picker_mode: None,
        git_branch_picker_ticket: 0,
        git_status_branch_picker_viewport: None,
        git_commit_input,
        git_commit_draft_loading: false,
        git_commit_draft_request: 0,
        git_ai_prompt_preview: None,
        git_ai_prompt_loading: false,
        git_ai_auto_generate_after_preview: false,
        git_ai_prompt_request: 0,
        git_ai_generate_loading: false,
        git_ai_generate_request: 0,
        git_ai_generate_cancel: Arc::new(AtomicBool::new(false)),
        git_branch_input: cx.new(|cx| QuickOpenInput::with_placeholder("Existing branch", cx)),
        git_action_busy: false,
        git_action_request: 0,
        git_action_status: String::new(),
        toasted_git_status: String::new(),
        toasts: cx.new(|_| native_toast_ui::ToastHost::default()),
        notified_shared_scratch_conflicts: HashSet::new(),
        status_branch_row_menu: None,
        native_context_menu_open: false,
        native_context_menus: HashSet::new(),
        native_popup_menu_open: false,
        git_loading: false,
        git_refresh_gate: GitRefreshGate::default(),
        git_metadata_queue: GitMetadataQueue::default(),
        git_metadata_error: None,
        git_watch_service: None,
        git_watch_signal: Arc::default(),
        git_error: None,
        git_diff: None,
        git_branch_comparison: None,
        git_branch_comparison_root: None,
        git_branch_compare_loading: false,
        git_graph_compare_center: false,
        git_graph_compare_scope: None,
        git_graph_compact_history_only: false,
        git_graph_compare_all: false,
        git_graph_compare_selected: None,
        git_graph_compare_patch: Arc::new(native_git_graph_compare_ui::CenterBranchPatch::default()),
        git_graph_preview_cache: Default::default(),
        git_graph_preview_queue: Default::default(),
        git_comparison_discovery: Default::default(),
        git_graph_compare_full: false,
        git_graph_compare_split: false,
        git_graph_compare_hunk: None,
        git_graph_compare_scroll: UniformListScrollHandle::new(),
        git_graph_compare_files_scroll: UniformListScrollHandle::new(),
        git_sidebar_compare_files_scroll: UniformListScrollHandle::new(),
        git_ref_lookup: std::cell::RefCell::new(None),
        git_diff_loading: false,
        git_diff_request: 0,
        git_reading: Default::default(),
        git_reading_reopen: Default::default(),
        git_file_compare_ticket: 0,
        git_file_compare_result: None,
        git_file_compare_split: true,
        git_file_compare_full: true,
        git_file_compare_rows: Arc::new(Vec::new()),
        git_file_compare_full_rows: Arc::new(Vec::new()),
        git_file_compare_patch_rows: None,
        git_file_compare_full_unified_rows: Arc::new(Vec::new()),
        git_file_compare_full_error: None,
        git_file_compare_additions: 0,
        git_file_compare_deletions: 0,
        git_file_compare_clipped: false,
        git_compare_tabs: GitFileCompareTabs::default(),
        working_diffs: WorkingDiffTabs::default(),
        markdown_previews: Default::default(),
        active_working_diff: None,
        working_diff_request: 0,
        git_compare_viewports: HashMap::new(),
        git_compare_page_restore: HashMap::new(),
        git_compare_find: HashMap::new(),
        active_git_compare_tab: None,
        git_branch_range_tabs: Vec::new(),
        preview_editors: Default::default(),
        active_branch_range_tab: None,
        next_branch_range_id: 0,
        git_branch_range_draft: None,
        git_committed_file_picker: None,
        center_git_conflict: None,
        center_git_conflict_request: 0,
        center_git_conflict_scroll: [
            UniformListScrollHandle::new(),
            UniformListScrollHandle::new(),
            UniformListScrollHandle::new(),
        ],
        pinned_conflict_tabs: native_git_conflict_ui::PinnedConflictTabs::default(),
        active_pinned_conflict: None,
        workspace_generation: 0,
        editor_epoch: 0,
        mixed_tabs: WorkbenchTabs::for_workspace(0),
        host_pin_snapshots: HashMap::new(),
        host_pins_loading: false,
        host_pins_busy: false,
        host_pins_request: 0,
        host_pins_error: None,
        mixed_panes: WorkbenchPaneLayout::default(),
        mixed_layout_restore: None,
        sidebar_tab_orders: Default::default(),
        startup_editor_restore_pending: false,
        startup_preview_restore_pending: false,
        mixed_layout_read_only: false,
        mixed_tab_context: None,
        detached_host_window: None,
        detached_host_ticket: 0,
        runtime_bridge,
        scratch_tabs_refresh_loading: false,
        scratch_tabs_refresh_request: 0,
        scratch_tabs_last_refresh: Instant::now(),
        status_bar: {
            let workbench = cx.weak_entity();
            cx.new(|_| native_status_bar::StatusBar::new(workbench, quiet))
        },
        right_sidebar: {
            let workbench = cx.weak_entity();
            cx.new(|_| native_right_sidebar::RightSidebar::new(workbench))
        },
        terminal_redraw: cx.new(|_| gpui::EmptyView),
        mcp_ui_bridge: None,
        mcp_ui_window_id: NativeMcpUiBridge::new_window_id(),
        mcp_ui_status: "Waiting for existing Runtime Host".into(),
        mcp_ui_ready: false,
        mcp_pending_terminal_focus: Vec::new(),
        mcp_host_workspaces: Vec::new(),
        mcp_host_workspaces_loading: false,
        mcp_host_workspaces_request: 0,
        mcp_compare_busy: false,
        mcp_compare_request: 0,
        mcp_workspace_create_busy: false,
        mcp_workspace_create_request: 0,
        native_settings_store,
        native_settings,
        terminal_engine_ui,
        native_settings_error,
        keep_alive_busy: false,
        keep_alive_active: false,
        keep_alive_status: String::new(),
        runtime_quit: Default::default(),
        diagnostics_ui: Default::default(),
        native_updates_ui: Default::default(),
        pull_request_ui: Default::default(),
        archive_sweep_ui: Default::default(),
        account_devices_ui: Default::default(),
        account_mobile_ui: native_account_mobile_ui::AccountMobileUi::new(cx),
        peer_access_ui: native_peer_access_ui::PeerAccessUi::new(cx),
        external_agents_ui: native_external_agents_ui::ExternalAgentsUi::new(cx),
        remote_hosts_ui: native_remote_hosts_ui::RemoteHostsUi::new(cx),
        quota_settings_ui: native_quota_settings_ui::QuotaSettingsUi::new(cx),
        skill_install_ui: Default::default(),
        privacy_support_ui: Default::default(),
        execution_plans: Default::default(),
        automations_ui: native_automations_ui::AutomationsUi::new(cx),
        native_scrollback_busy: false,
        native_scrollback_status: String::new(),
        native_code_copy_busy: false,
        native_code_copy_status: String::new(),
        native_osc52_busy: false,
        native_osc52_status: String::new(),
        native_close_confirmation_busy: false,
        native_close_confirmation_status: String::new(),
        shell_environment_reload_busy: false,
        shell_environment_reload_status: String::new(),
        private_cloud_snapshot: None,
        private_cloud_busy: false,
        private_cloud_status: String::new(),
        private_cloud_request: 0,
            private_cloud_watch: 0,
        private_cloud_input: cx
            .new(|cx| QuickOpenInput::with_placeholder("https://alera.example.com", cx)),
        private_cloud_preferences: native_private_cloud_ui::PrivatePreferenceState::default(),
        lead_settings: Default::default(),
        history_sync_snapshot: None,
        history_sync_loading: false,
        history_sync_busy: false,
        history_sync_request: 0,
        history_sync_status: String::new(),
        history_sync_edit: None,
        history_sync_input: cx
            .new(|cx| QuickOpenInput::with_placeholder("Group (empty = independent)", cx)),
        agy_accounts_snapshot: None,
        agy_account_edit: None,
        agy_account_remove_confirm: None,
        agy_account_id_input: cx
            .new(|cx| QuickOpenInput::with_placeholder("Local account ID (not an email)", cx)),
        agy_account_name_input: cx
            .new(|cx| QuickOpenInput::with_placeholder("Google account label", cx)),
        settings_section: None,
        settings_modal_focus: cx.focus_handle(),
        settings_catalog_scroll: ScrollHandle::new(),
        settings_nav_scroll: ScrollHandle::new(),
        settings_projects_scroll: ScrollHandle::new(),
        settings_kit_dialog_open: false,
        settings_menu_locale: UiLocale::from_preference("system"),
        settings_menu_language: "system".into(),
        settings_extra_values: serde_json::Map::new(),
        settings_shared_busy: false,
        settings_native_profile_migrated: false,
        settings_shared_request: 0,
        settings_shared_last_refresh: Instant::now()
            .checked_sub(Duration::from_secs(10))
            .unwrap_or_else(Instant::now),
        settings_shared_error: None,
        settings_menu_search,
        text_action_settings: native_text_action_settings_ui::TextActionSettingsUi::new(cx),
        ai_assist_settings: native_ai_assist_settings_ui::AiAssistSettingsUi::new(cx),
        settings_menu_last_query: String::new(),
        settings_shortcut_search,
        keyboard_settings: Default::default(),
        keyboard_recording: None,
        keyboard_recording_error: None,
        settings_exclusion_input,
        settings_font_family_input,
        settings_font_family_last_synced: String::new(),
        settings_dictation_language_input,
        settings_dictation_language_base: None,
        settings_reset: Default::default(),
        workspace_directory_ui: native_workspace_directory_ui::WorkspaceDirectoryUi::new(cx),
        remote_dictation: native_remote_dictation_ui::RemoteDictationUi::new(cx),
        whisper_models: Default::default(),
        settings_terminal_fonts: None,
        last_auto_git_fetch: Instant::now(),
        agent_profiles: Vec::new(),
        installed_agent_clis: Vec::new(),
        installed_agent_clis_loading: false,
        installed_agent_clis_request: 0,
        agent_profiles_loading: false,
        agent_profiles_request: 0,
        agent_selected_profile: None,
        agent_profiles_ui: Default::default(),
        agents_settings_ui: Default::default(),
        agent_prompt_input: cx
            .new(|cx| QuickOpenInput::with_placeholder("Task for selected Agent…", cx)),
        agent_launch_busy: false,
        agent_launch_request: 0,
        agent_pending_tab: None,
        agent_launch_pane: None,
        agent_status: "Select an Agent Profile and enter a task".into(),
        global_agent_history_open: false,
        global_agent_history_consent: false,
        global_agent_history_input: cx
            .new(|cx| QuickOpenInput::with_placeholder("Find a previous Agent session…", cx)),
        global_agent_history_account_input: cx
            .new(|cx| QuickOpenInput::with_placeholder("Account ID (optional)", cx)),
        global_agent_history_project_input: cx
            .new(|cx| QuickOpenInput::with_placeholder("Project ID (optional)", cx)),
        global_agent_history_workspace_input: cx
            .new(|cx| QuickOpenInput::with_placeholder("Worktree ID (optional)", cx)),
        global_agent_history_resume_profile_input: cx.new(|cx| {
            QuickOpenInput::with_placeholder("Official Claude/Codex Profile ID to resume…", cx)
        }),
        global_agent_history_resume_armed: None,
        global_agent_history_pending_mutations: std::collections::HashMap::new(),
        global_agent_history_located: std::collections::HashMap::new(),
        global_agent_history_provider: None,
        global_agent_history_filters_expanded: false,
        global_agent_history_resume_expanded: None,
        global_agent_history_clear_armed: false,
        global_agent_history_busy: false,
        global_agent_history_request: 0,
        global_agent_history_status: "Native history search is off until you explicitly opt in"
            .into(),
        global_agent_history_results: Vec::new(),
        global_agent_history_results_revision: 0,
        global_agent_history_results_list: gpui::ListState::new(
            0,
            gpui::ListAlignment::Top,
            px(48.0),
        ),
        global_agent_history_resume_dialog_ticket: 0,
        global_agent_transcript_target: None,
        global_agent_transcript_messages: Vec::new(),
        global_agent_transcript_list: gpui::ListState::new(0, gpui::ListAlignment::Top, px(64.0)),
        global_agent_transcript_message_origin: 0,
        global_agent_transcript_dialog_ticket: 0,
        open_long_texts: Default::default(),
        global_agent_transcript_before: None,
        global_agent_transcript_busy: false,
        global_agent_transcript_request: 0,
        global_agent_transcript_status: String::new(),
        global_agent_target: None,
        global_agent_inspector: None,
        global_agent_inspector_epoch: 0,
        global_agent_inspector_input,
        global_agent_inspector_focus: cx.focus_handle(),
        global_agent_submit_busy: false,
        global_agent_submit_status: String::new(),
        global_agent_control_armed: None,
        global_agent_control_busy: false,
        global_agent_control_status: String::new(),
        global_agent_pin_feedback: None,
        global_agent_pin_pending: None,
        global_agent_hidden: HashSet::new(),
        global_agent_show_hidden: false,
        global_agent_maximized: false,
        global_agent_collapsed_groups: HashSet::new(),
        global_agent_dashboard_lanes: std::cell::RefCell::new(
            native_global_agents_ui::DashboardLaneBoard::new(),
        ),
        global_agent_needs_review_only: false,
        global_agent_expanded_timeline: None,
        agent_completion_acknowledgements: HashMap::new(),
        agent_activity: native_global_agents_ui::AgentActivityUi::new_with_store(session_store),
        global_agent_search_input,
        global_agent_create_filter_input,
        global_agent_create_project: None,
        global_agent_create_picker: None,
        global_agent_create_open: false,
        global_agent_create_workspace: None,
        global_agent_create_profile: None,
        global_agent_create_agent: None,
        global_agent_create_prompt_input: cx.new(|cx| QuickOpenInput::profile_command(cx)),
        global_agent_create_busy: false,
        global_agent_create_request: 0,
        global_agent_create_pending: None,
        global_agent_create_expected_agent: None,
        global_agent_create_journal: None,
        global_agent_create_inventory_verified: false,
        global_agent_create_ack_armed: false,
        global_agent_create_status: String::new(),
        terminals: {
            let mut dock = TerminalDock::for_workspace_with_backend(0, initial_terminal_backend);
            dock.set_scrollback_lines(initial_native_scrollback_lines);
            dock
        },
        terminal_panes: TerminalPaneLayout::default(),
        terminal_input,
        terminal_tool: None,
        terminal_composer_tool: None,
        terminal_links: Default::default(),
        terminal_session_state: Default::default(),
        local_dictation: Default::default(),
        terminal_tool_ticket: 0,
        terminal_toolbar_moving: None,
        terminal_model_menu: Default::default(),
        terminal_cursor_blink: Default::default(),
        composer_drafts: Vec::new(),
        secondary_terminal_input,
        terminal_keyboard_focus: cx.focus_handle(),
        secondary_terminal_keyboard_focus: cx.focus_handle(),
        terminal_key_queue: VecDeque::new(),
        terminal_key_queue_target: None,
        terminal_key_sending: false,
        terminal_key_release_gate: Default::default(),
        terminal_focus_lease: None,
        terminal_auto_resize: TerminalAutoResizeGate::default(),
        terminal_viewport_observations: Default::default(),
        terminal_resize_signal: Arc::default(),
        main_terminal_resize_inflight: Vec::new(),
        terminal_line_selection: None,
        terminal_pointer_capture: None,
        terminal_drag_edge_pane: None,
        terminal_drag_edge_clock: Default::default(),
        terminal_create_flow: TerminalCreateFlow::default(),
        initial_terminal_pending: open_initial_terminal,
        terminal_create_journal: None,
        terminal_create_inventory_verified: false,
        terminal_create_pane: None,
        queued_terminal_creates: VecDeque::new(),
        unsaved_workspace_files: HashMap::new(),
        terminal_layout_restore: None,
        terminal_restore_loading: false,
        terminal_list_loading: false,
        agent_presence_event_generation: 0,
        agent_notification_delivery: AgentNotificationDelivery::new(),
        agent_notification_clock: Instant::now(),
        agent_hook_switches: None,
        agent_hook_write_loading: false,
        agent_hook_ui_status: String::new(),
        agent_hook_switches_loading: false,
        agent_hook_switches_request: 0,
        agent_hook_switches_last_refresh: Instant::now()
            .checked_sub(Duration::from_secs(30))
            .unwrap_or_else(Instant::now),
        #[cfg(windows)]
        agent_windows_toast: WindowsAgentToastPresenter::new(),
        agent_navigation: AgentNavigationQueue::default(),
        terminal_read_loading: None,
        terminal_split_read_loading: false,
        terminal_poll: TerminalPollGate::default(),
        terminal_poll_cadence: TerminalPollCadence::default(),
        terminal_pump_tally: Default::default(),
        terminal_output_signal: Arc::default(),
        terminal_stream: None,
        terminal_stream_retry: TerminalStreamRetryGate::default(),
        terminal_drivers: Default::default(),
        terminal_stream_view_snapshot: Vec::new(),
        terminal_tick: 0,
    };
    workbench.install_content_search_observers(cx);
    if !quiet {
        workbench.install_ui_language(cx);
        workbench.restore_scratch_tabs(cx);
        workbench.load_terminal_layout();
        workbench.load_mixed_pane_layout(cx);
        workbench.restore_file_tabs_after_first_paint(cx);
        workbench.defer_preview_session_restore(startup_started, cx);
        workbench.restore_host_create_journal();
        workbench.refresh_shared_desktop_settings(cx);
        workbench.refresh_agent_quotas(cx);
    }
    workbench.follow_with_status_bar(cx);
    workbench.follow_with_right_sidebar(cx);
    workbench
}
